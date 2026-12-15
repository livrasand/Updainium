# Updainium integration guide

This guide is for developers who want other software — application launchers,
status bars, automation scripts, cron jobs — to talk to Updainium. It explains
what Updainium exposes, what it deliberately does not, and how to build
against it. The precise, normative rules live in
[the integration contract](contract.md); this page is the tour.

Documents in this directory:

| Document | Purpose |
| --- | --- |
| [guide.md](guide.md) (this page) | Concepts, capabilities, limitations, portability. |
| [contract.md](contract.md) | Normative contract: commands, JSON envelope, error and exit codes, deep links, versioning. |
| [security.md](security.md) | IPC security model and threat notes. |
| [examples.md](examples.md) | Working snippets: Bash, PowerShell, a launcher plugin. |
| [schemas/](schemas/) | JSON Schema (draft 2020-12) for every response type. |

## The mental model

Updainium tracks applications by watching their upstream releases. The
integration surfaces expose exactly two things:

1. **A read-only projection of your catalog.** What is tracked, which versions
   are installed and latest, whether an update is available. This is served
   from Updainium's local state file with no GUI and no network.
2. **A way to hand work to the GUI.** Adding a repository or running an update
   check puts the operation in front of the user inside Updainium's window.
   The user confirms or cancels there; external tools never see the
   confirmation itself.

Everything else is intentionally out of reach. There is no external way to
download, install, update or remove an application, and no way to change
settings. This is the **confirmation boundary** — see
[the contract's definition](contract.md#the-confirmation-boundary). If your
integration needs one of those operations, it opens the GUI and the user does
the rest. That limit is the feature: an integration built on Updainium can
never turn into an unattended installer.

## The three surfaces

| Surface | Use it when | Returns data | Needs a running instance |
| --- | --- | --- | --- |
| `upd` CLI | Scripts, launchers, cron — anything that can run a process. | Yes, JSON or human text. | Only for `add` and `check`; the CLI launches the instance when needed. |
| Local IPC | Your own daemon or long-lived tool wants to talk to the instance directly. | Yes, same envelopes. | Yes. |
| `updainium://` deep links | You cannot run a process (web pages, protocol handlers) or want zero dependencies. | No — fire and forget. | The instance is started or focused by the link. |

Start with the CLI. It implements the full contract, works everywhere
Updainium works, and needs no dependencies beyond the binary. Use IPC only if
you have a reason to skip a process spawn per call; use deep links when you
cannot spawn processes at all.

## Capabilities

Through the CLI (equivalent operations exist on the other surfaces):

- **Inventory.** `upd list` with filters (`update=available`,
  `channel=pre-release`, `state=favorite`, …) and pagination, or
  `upd search <query>` for a case-insensitive substring match over the
  tracked repositories, URLs and asset names.
- **Update review.** `upd review` lists exactly the applications the GUI
  would mark as having an update, with the same version-comparison and
  channel rules.
- **Status.** `upd status` reports whether the instance is running, the app
  and contract versions, catalog size and pending-update count. When no
  instance runs it still reports the local catalog with `"instance": false`
  instead of failing.
- **Hand work to the GUI.** `upd add <repository-url>` opens the add-app flow
  prefilled; `upd check [<id-or-url>]` runs the same network check the GUI
  runs and refreshes its metadata.
- **Machine-readable output.** Every command accepts `--json` and emits one
  versioned envelope document, validated by the published schemas, with
  stable exit codes (see below).

## Limitations

- **No installs, updates, removals or settings changes.** Not behind a flag,
  not over IPC, not via deep links. See the confirmation boundary above.
- **Read-only commands never touch the network.** `list`, `search`, `review`
  and `status` project local state only. Network happens only inside `check`
  (or when the GUI does its own checks).
- **Search is local.** It searches what you already track; it does not query
  GitHub, GitLab or any forge. To discover new software, open the GUI or use
  `upd add <url>` with a URL you already know.
- **One user, one machine.** IPC is restricted to the current user (peer
  credentials on Unix, per-user pipe name plus session token on Windows).
  There is no remote API and there will not be one.
- **Deep links cannot return data.** They are one-way. Anything that needs an
  answer belongs in the CLI or IPC.
- **The confirmation outcome is not observable.** `upd add` returns
  `ack.v1` when the flow is queued; whether the user confirms or cancels is
  visible only in the GUI (and afterwards in `upd list`).

## Exit codes and errors

Scripts should branch on exit codes, not parse text:

| Exit code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | Unexpected internal failure. |
| `2` | Usage error (bad command, flags, URL or identifier). |
| `3` | Instance not running (`--no-launch` or launch failed). |
| `4` | The instance did not answer within `--timeout`. |
| `5` | No tracked application matches the identifier. |
| `6` | Local IPC unavailable or forbidden. |
| `7` | Contract version unsupported by the instance. |
| `8` | The instance started the operation but it failed. |

In JSON mode every runtime failure is also an `error.v1` envelope with a
machine-readable `code` (`USAGE_ERROR`, `APP_NOT_FOUND`, …) — the full table
is in [the contract](contract.md#the-error-model). One nuance: errors caught
while *parsing* the command line (unknown command, missing argument) are
printed to stderr as plain text with exit code `2` even when `--json` is
given, because the parser has not yet seen the flag. Errors that happen after
parsing always respect `--json`.

## Portability: installed vs portable distributions

Integrations must not hard-code paths. Updainium behaves identically at the
contract level in both distribution modes, but its data directory differs:

| Platform | Installed default | Overridable with |
| --- | --- | --- |
| macOS | `~/Library/Application Support/com.livrasand.updainium` | `UPDAINIUM_DATA_DIR` |
| Linux | `$XDG_CONFIG_HOME/com.livrasand.updainium` (default `~/.config/...`) | `UPDAINIUM_DATA_DIR` |
| Windows | `%APPDATA%\com.livrasand.updainium` | `UPDAINIUM_DATA_DIR` |

- The same directory holds `settings.json` (the catalog the CLI projects),
  the IPC socket (`ipc.sock`, Unix only) and the rotated session token
  (`ipc.token`).
- Portable (AppImage-style) distributions typically set `UPDAINIUM_DATA_DIR`
  themselves so all state stays next to the binary. Integrations should
  simply call `upd`, which resolves the directory the same way the app does;
  only reach into the directory yourself for IPC.
- `upd status --verbose` reports `distribution: installed` or `portable` if
  you need to display or branch on it.
- The `upd` binary ships with Updainium in every distribution and is also
  buildable standalone (`npm run cli:build` in the repository). `updainium`
  is an alias for the same program where packaging provides it.

## Security and privacy guarantees

Summarized; the full model is in [security.md](security.md):

- **No telemetry, no external services.** Updainium contacts only the forge
  hosting each tracked application, only when a check is asked for. The
  integration surfaces add no new endpoints, accounts or analytics.
- **Local-only communication.** IPC is a Unix socket or a per-user named
  pipe, guarded by kernel peer credentials (Unix), a 256-bit session token
  rotated at every start, and a 2 MiB payload limit. Foreign-user
  connections are closed before a byte is read.
- **No unattended operations.** The confirmation boundary makes it
  structurally impossible for an integration to install or update anything
  without the user seeing and confirming it in the GUI.
- **Fail closed.** If the instance cannot prepare its token file, it disables
  IPC entirely; a client with a rejected token must re-read the token file,
  never retry blindly.

## Versioning and compatibility

The contract version is `1.0` and appears as `schemaVersion` in every JSON
response and in `upd --version` output. Additions (new commands, fields,
filter values, error codes) are minor releases; removals, renames and
semantic changes are major releases with migration notes. Consumers must
ignore unknown fields, kinds and error codes — code written against the
`1.0` contract keeps working across minor updates. The normative rules are in
[the contract's compatibility section](contract.md#compatibility-and-versioning).

## Getting started

1. Skim [the contract](contract.md) — at minimum the command table, the JSON
   envelope and the exit codes.
2. Copy a snippet from [examples.md](examples.md) and adapt it.
3. Validate your parsing against the schemas in
   [`schemas/`](schemas/) the way
   [CONTRIBUTING.md](../../CONTRIBUTING.md) describes.
4. Test with the instance closed: read-only commands must still work, and
   `add`/`check` must degrade to `INSTANCE_NOT_RUNNING` with `--no-launch`.

If you build something on these surfaces and something in the contract blocks
you, open an issue — additive changes to the contract are welcome and cheap.
