# Updainium external integration contract

This document defines the stable contract that every Updainium integration
surface must implement: the `upd` CLI, the local IPC channel and the
`updainium://` deep links. It covers commands, argument syntax, JSON
request/response shapes, the error model and exit codes.

This is a normative contract. Implementations (CLI, IPC transport, deep-link
extensions) must conform to it. The contract is agreed before implementation
starts; changes follow the compatibility rules in
[Compatibility and versioning](#compatibility-and-versioning).

- Contract version: `1.0`
- Status: proposed (v1.8.0 milestone)
- Applies to: `upd` CLI, local IPC, deep links

For a guided introduction with capabilities, limitations and portability
notes, see [guide.md](guide.md); working snippets for Bash, PowerShell and
launcher plugins live in [examples.md](examples.md).

## Principles

Every integration surface inherits the project principles stated in
[issue #205](https://github.com/livrasand/Updainium/issues/205):

1. **User control.** Operations that install, update or modify applications
   are always confirmed inside Updainium's existing interface. No integration
   surface can perform an unattended installation or update. See
   [The confirmation boundary](#the-confirmation-boundary).
2. **Privacy.** No external services and no telemetry. Read-only commands
   never trigger network requests. Network requests happen only when the user
   (or an explicitly invoked `check` command) asks for one.
3. **Consistency.** Integration surfaces reuse Updainium's existing
   application logic and state. They never maintain a parallel catalog.
4. **Compatibility.** Installed and portable distributions behave identically
   at the contract level.
5. **Security.** Local communication is restricted to the current user,
   requires no elevated privileges and exposes no arbitrary operations. See
   [The local IPC transport](#the-local-ipc-transport) and
   [security.md](security.md).

## Integration surfaces

| Surface | Entry point | Direction | Notes |
| --- | --- | --- | --- |
| CLI | `upd` (alias: `updainium`) | Request/response | Primary interface for launchers and scripts. |
| Local IPC | Unix socket / Windows named pipe | Request/response | Used by the CLI and third-party tools; see [The local IPC transport](#the-local-ipc-transport). |
| Deep links | `updainium://` URLs | One-way, fire and forget | Dependency-free fallback for launchers; see [Deep link operations](#deep-link-operations). |

Deep links cannot return data, so they exist only for operations whose result
is the GUI itself. Every command that maps to a deep link is listed in the
command reference.

## Global CLI syntax

```
upd <command> [arguments] [flags]
updainium <command> [arguments] [flags]   # equivalent alias
```

Global flags, valid for every command:

| Flag | Type | Description |
| --- | --- | --- |
| `--json` | boolean | Machine-readable output (default for `--json`-oriented tools). Human-readable output is the default on a terminal. |
| `--quiet` | boolean | Suppress non-essential output; the exit code carries the result. |
| `--verbose` | boolean | Show extra detail such as application ids and installed-version detection details. |
| `--timeout <seconds>` | integer (1–3600, default 10) | How long to wait for the running instance before failing with `TIMEOUT`. Batch `check` runs over large catalogs need a larger value. |
| `--no-launch` | boolean | Never start the Updainium instance; fail with `INSTANCE_NOT_RUNNING` instead. |
| `--help`, `-h` | boolean | Print usage. Exit code `0`. |
| `--version` | boolean | Print the CLI and contract versions. Exit code `0`. |

The CLI may be bundled with Updainium or installed separately; it must work in
both installed and portable distributions (issue #240).

### Output modes

- **Human mode** (default when stdout is a TTY): formatted text.
- **JSON mode** (`--json`, or always for non-TTY stdout where a consumer
  pipes the result): the versioned envelope described below, one document per
  invocation, terminated by a newline. Commands never emit partial JSON.

## Commands

| Command | Synopsis | Network | Opens GUI | Mutates catalog | Deep link |
| --- | --- | --- | --- | --- | --- |
| `add` | `upd add <repository-url>` | No | Yes, for confirmation | No (queued) | `updainium://add?url=...` |
| `list` | `upd list [--filter <expr>] [--page <n>] [--page-size <n>]` | No | No | No | — |
| `search` | `upd search <query>` | No | No | No | — |
| `check` | `upd check [<id-or-url>]` | Yes | No | Check metadata only | `updainium://refresh[?id=...]` |
| `review` | `upd review` | No | No | No | — |
| `status` | `upd status` | No | No | No | — |
| `cache clear` | `upd cache clear` | No | No | No (cache only) | — |

Classification rules:

- `list`, `search`, `review` and `status` are **read-only**: they never open
  the GUI (beyond what `--no-launch` forbids) and never make network requests.
- `add` and `check` interact with the running instance; if it is not running,
  the CLI starts it unless `--no-launch` is given.
- `cache clear` requires an already running instance and clears only the
  installed-version detection cache.
- There is deliberately **no** `install`, `update` or `remove` command. Those
  operations exist only inside the GUI (see
  [The confirmation boundary](#the-confirmation-boundary)).

### `add`

```
upd add <repository-url>
```

Queues the repository URL to be added and opens the Updainium window on the
standard add-app flow, where the user confirms or cancels. Equivalent to
`updainium://add?url=<repository-url>`.

The command returns as soon as the request is accepted by the instance; it
does not wait for the user to finish the flow. The response acknowledges the
queue, not the outcome of the confirmation.

Response `kind`: `ack.v1` with `status: "queued"`.

### `list`

```
upd list [--filter <expr>] [--page <n>] [--page-size <n>]
```

Lists tracked applications from the local catalog. No network access.

`--filter` accepts the same view filters the GUI offers, expressed as
`key=value` pairs joined by commas. The initial set is:

| Key | Values |
| --- | --- |
| `update` | `available`, `none` |
| `channel` | `stable`, `pre-release` |
| `state` | `enabled`, `disabled`, `favorite`, `discontinued` |

Response `kind`: `list.v1`.

### `search`

```
upd search <query> [--page <n>] [--page-size <n>]
```

Case-insensitive substring search over the local catalog, matching `repo`,
`url` and `assetName`. No network access; this searches
tracked applications, it does not query any forge.

Response `kind`: `list.v1` with `query` echoed in the data.

### `check`

```
upd check [<id-or-url>]
```

Runs the same update check the GUI runs for one application (by identifier or
URL) or, with no argument, for every enabled application. This performs
network requests to the configured forges and updates the check metadata
(`checkedAt`, latest release) exactly as the in-app check does. It never
downloads, installs or modifies anything else.

Response `kind`: `list.v1` containing the checked applications with their
post-check state. Checking one app includes detection details in human output;
`--verbose` includes them for batch checks too.

### `review`

```
upd review
```

Returns the applications that currently have an update available, computed the
same way the GUI computes it (version comparison plus channel rules). No
network access.

Response `kind`: `list.v1`.

### `status`

```
upd status
```

Reports whether the instance is reachable and its versions. No network access
beyond the local IPC handshake.

Response `kind`: `status.v1`. With `--verbose`, the response can include a
`detections` array with the installed-version source, confidence and detection
time for each tracked application.

### `cache clear`

```
upd cache clear
```

Clears the installed-version detection cache in the running Updainium instance.
It does not download, install or update applications. The instance must already
be running; this command does not launch it.

Response `kind`: `cache.v1` with `data.cleared` set to `true`.

## The JSON envelope

Every JSON response is a single envelope:

```json
{
  "schemaVersion": "1.0",
  "kind": "list.v1",
  "ok": true,
  "data": { },
  "error": null,
  "generatedAt": "2026-07-14T09:30:00Z"
}
```

| Field | Type | Always present | Description |
| --- | --- | --- | --- |
| `schemaVersion` | string | Yes | Contract version, `MAJOR.MINOR`. Bumped per the compatibility rules. |
| `kind` | string | Yes | Response type, `<name>.v<major>`. Consumers must dispatch on it and ignore unknown kinds. |
| `ok` | boolean | Yes | `true` when the command succeeded. |
| `data` | object \| null | Yes | Payload when `ok` is `true`, otherwise `null`. |
| `error` | object \| null | Yes | Error object when `ok` is `false`, otherwise `null`. |
| `generatedAt` | string | Yes | RFC 3339 UTC timestamp with second precision. |

Conventions:

- Field names are `camelCase`, matching the application's internal model.
- Timestamps are RFC 3339 UTC strings (`2026-07-14T09:30:00Z`).
- All strings are UTF-8; identifiers are opaque strings with no structure a
  consumer may rely on.
- **Unknown fields must be ignored.** Implementations may add fields at any
  time; consumers must not fail on fields they do not know.
- Booleans are never `null`; absence means "not applicable", never "false".
- Pagination (`list`, `search`) uses `page` (1-based, default 1) and
  `pageSize` (default 100, maximum 500).

### `status.v1`

```json
{
  "instance": true,
  "appVersion": "1.8.0",
  "contractVersion": "1.0",
  "catalogSize": 42,
  "pendingUpdates": 3,
  "distribution": "installed",
  "detections": []
}
```

- `instance` is `false` whenever no instance was reachable; `status` never
  launches one, and in that case `appVersion` is `null` and the remaining
  fields describe the local catalog (`catalogSize`, `pendingUpdates`) or keep
  their zero value.
- `distribution` is `installed` or `portable`. Discovery of a running
  instance across distributions follows
  [The local IPC transport](#the-local-ipc-transport).
- `detections` is optional. Each item contains `id`, `repo`, `source`,
  `confidence` and `detectedAt`; null means that the value is not available.

### `app` object

The application object is a stable projection of the internal
`TrackedSource` model (`src/lib/catalog.ts`). Only the fields below are part
of the contract:

```json
{
  "id": "9f1c...",
  "repo": "owner/repo",
  "url": "https://github.com/owner/repo",
  "provider": "github",
  "latestVersion": "2.1.0",
  "installedVersion": "2.0.1",
  "installedVersionSource": "detected",
  "installedVersionDetectionSource": "homebrew",
  "installedVersionDetectionConfidence": "high",
  "installedVersionDetectedAt": "2026-07-14T08:00:00Z",
  "updateAvailable": true,
  "updateChannel": "stable",
  "releaseDate": "2026-07-01T18:04:00Z",
  "checkedAt": "2026-07-14T09:00:00Z",
  "checkFailed": false,
  "disabled": false,
  "favorite": false,
  "discontinued": false,
  "assetName": "app-2.1.0.AppImage"
}
```

| Field | Type | Description |
| --- | --- | --- |
| `id` | string | Stable identifier of the tracked source. |
| `repo` | string | Provider-specific repository path (`owner/repo`). |
| `url` | string | Canonical repository URL; a valid alternate identifier in commands. |
| `provider` | string | Provider id: `github`, `gitlab`, `gitea` or a plugin provider id. |
| `latestVersion` | string \| null | Latest release version seen at the last check. |
| `installedVersion` | string \| null | Detected or manually set installed version. |
| `installedVersionSource` | string \| null | `detected` or `manual`, when known. |
| `installedVersionDetectionSource` | string \| null | Automatic detection source, such as `homebrew` or `macos-app-bundle`. |
| `installedVersionDetectionConfidence` | string \| null | `high`, `medium` or `low` confidence. |
| `installedVersionDetectedAt` | string \| null | Last automatic detection time, RFC 3339 UTC. |
| `updateAvailable` | boolean | Computed with the same rules as the GUI (`hasUpdate` in `src/lib/versionComparison.ts`, including channel rules). |
| `updateChannel` | string | `stable` or `pre-release`. |
| `releaseDate` | string \| null | Publication date of the latest release. |
| `checkedAt` | string \| null | Last successful check time. |
| `checkFailed` | boolean | The last check failed; `latestVersion` may be stale. |
| `disabled` | boolean | Excluded from batch operations. |
| `favorite` | boolean | Marked as favorite by the user. |
| `discontinued` | boolean | Upstream project discontinued or archived. |
| `assetName` | string \| null | Asset selected at the last check. |

### `list.v1`

```json
{
  "query": "libre",
  "apps": [ { "...app object": "..." } ],
  "page": 1,
  "pageSize": 100,
  "total": 42,
  "hasMore": false
}
```

- `apps` is a possibly empty array of `app` objects.
- `query` is present only for `search`.
- `total` counts matches across all pages; `hasMore` is `page * pageSize < total`.

### `ack.v1`

```json
{
  "status": "queued",
  "id": null,
  "deepLink": "updainium://add?url=https%3A%2F%2Fgithub.com%2Fowner%2Frepo"
}
```

- `status` is `queued` (accepted, waiting for user confirmation in the GUI).
- `id` is the identifier of the added source when it is already known, else
  `null`.
- `deepLink` echoes the equivalent deep link, for integrations that prefer to
  open it themselves.

## The error model

Errors use the same envelope with `ok: false`:

```json
{
  "schemaVersion": "1.0",
  "kind": "error.v1",
  "ok": false,
  "data": null,
  "error": {
    "code": "APP_NOT_FOUND",
    "message": "No tracked application matches the given identifier.",
    "retriable": false,
    "details": { "identifier": "deadbeef" }
  },
  "generatedAt": "2026-07-14T09:30:00Z"
}
```

| Field | Type | Description |
| --- | --- | --- |
| `code` | string | Machine-readable, `SCREAMING_SNAKE_CASE`, from the table below. |
| `message` | string | Human-readable English sentence, safe to display. |
| `retriable` | boolean | Whether retrying the same command may succeed. |
| `details` | object | Optional context; structure is code-specific and additive. |

### Error codes

| Code | Meaning | Retriable |
| --- | --- | --- |
| `USAGE_ERROR` | Unknown command, malformed flags or missing arguments. | No |
| `INVALID_URL` | The repository URL cannot be parsed or is not a valid web URL. | No |
| `UNSUPPORTED_PROVIDER` | The URL is valid but no provider matches its host. | No |
| `INVALID_IDENTIFIER` | The identifier is not a valid source id or repository URL. | No |
| `APP_NOT_FOUND` | No tracked application matches the identifier. | No |
| `INSTANCE_NOT_RUNNING` | No running instance and launching is disabled or failed. | Yes |
| `IPC_UNAVAILABLE` | The local IPC channel could not be opened (permissions, socket missing). | Yes |
| `IPC_FORBIDDEN` | The IPC peer was rejected by the security checks (missing or wrong session token). | No |
| `TIMEOUT` | The instance did not answer within `--timeout`. | Yes |
| `PAYLOAD_TOO_LARGE` | A request payload exceeded the size limit (2 MiB, as deep links). | No |
| `SCHEMA_UNSUPPORTED` | The consumer requires a contract major version the instance does not support. | No |
| `OPERATION_FAILED` | The instance started the operation but it failed internally. | Yes |
| `INTERNAL_ERROR` | Unexpected failure; the message contains diagnostic text. | No |

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success (`ok: true`). |
| `1` | Unspecified failure: `INTERNAL_ERROR` or any error without a specific code. |
| `2` | Usage error: `USAGE_ERROR`, `INVALID_URL`, `UNSUPPORTED_PROVIDER`, `INVALID_IDENTIFIER`, `PAYLOAD_TOO_LARGE`. |
| `3` | `INSTANCE_NOT_RUNNING`. |
| `4` | `TIMEOUT`. |
| `5` | `APP_NOT_FOUND`. |
| `6` | `IPC_UNAVAILABLE` or `IPC_FORBIDDEN`. |
| `7` | `SCHEMA_UNSUPPORTED`. |
| `8` | `OPERATION_FAILED`. |

In JSON mode the exit code always matches the envelope, so scripts can rely on
either. `--help` and `--version` exit with `0`.

## The local IPC transport

Third-party tools that need the running instance (the CLI's `add` and
`check`, or integrations of their own) use a lightweight local channel, not a
network server.

| Platform | Endpoint |
| --- | --- |
| macOS / Linux | `<config dir>/ipc.sock`, a Unix domain socket inside a `0700` directory |
| Windows | `\\.\pipe\com.livrasand.updainium-<user>`, a named pipe scoped to the user's session |

Rules, normative for every client and server implementation:

- **Protocol.** One JSON request object per line, one envelope per line back.
  Requests carry `id`, `command`, optional `args` and the `token` described
  below; the 2 MiB payload limit of the deep links applies.
- **Authentication.** The instance generates a fresh 256-bit random session
  token at every start and stores it in `<config dir>/ipc.token` (`0600` on
  Unix). Every request must carry it in its `token` field; a missing or wrong
  token is answered with `IPC_FORBIDDEN` and is never dispatched. The token
  rotates at every start, so clients must re-read the file after a rejection.
- **Same-user restriction.** On Unix the server verifies the peer's kernel
  credentials (`SO_PEERCRED` / `getpeereid`) and drops foreign-uid
  connections before reading from them. On Windows the token plus the
  per-user pipe name play that role.
- **Fail closed.** An instance that cannot prepare its token file does not
  start its IPC server at all.
- **Lifecycle.** Clients may launch the instance through `updainium://open`
  for mutating operations only; read-only queries must degrade gracefully
  (`instance: false`) or fail cleanly (`INSTANCE_NOT_RUNNING`) without
  starting the GUI or generating network traffic. When the channel is
  unusable, clients surface `IPC_UNAVAILABLE` or `IPC_FORBIDDEN` instead of
  hanging.

The full threat model and its limits are specified in
[security.md](security.md).

## Deep link operations

`updainium://` links are the dependency-free fallback for launchers and web
pages: they work from any context that can open a URL, need no local socket,
and always end in the GUI. They cannot return data; an operation whose result
is data belongs in the CLI or IPC. Every link is a fire-and-forget instruction
to the running (or starting) instance, which forwards it to the single
instance when one is already up.

### Grammar

The operation may be written in two equivalent forms: as the URL authority
(canonical, how browsers and OS handlers deliver it) or as the first path
segment:

```
updainium://<operation>?<parameters>     # canonical
updainium:///<operation>?<parameters>    # path form, same meaning
```

| Link | Operation | Parameters | Effect in the GUI |
| --- | --- | --- | --- |
| `updainium://` or `updainium://open` | `open` | none | Opens or focuses the window. |
| `updainium://add?url=<url>` | `add` | `url` (required) | Opens the add-app flow prefilled with the repository URL. Nothing is tracked until the user confirms. |
| `updainium://search?query=<text>` | `search` | `query` (optional) | Opens the window with the catalog filter set to the query. |
| `updainium://check` | `check` | `id` (optional: source id or repository URL) | Runs the update check for one app or all of them, inside the GUI, with its normal progress and notifications. |
| `updainium://review` | `review` | none | Opens the window filtered to the apps that have updates. |
| `updainium://app?id=<id>` or `updainium://app/<id>` | `app` | id or `json` payload | Shows one application. |
| `updainium://apps?json=<payload>` | `apps` | `json` payload | Imports a batch of applications; each one goes through the GUI's normal add flow. |
| `updainium://refresh?id=<id>` | `refresh` | `id` (optional) | **Deprecated alias of `check`.** Still works; new integrations must use `check`. |

### Validation rules

Normative for every implementation that routes these links:

- The operation name is matched case-insensitively; parameter names are
  case-sensitive.
- `add` URLs must parse as absolute `http` or `https` URLs; any other scheme
  (`file:`, `javascript:`, …) is rejected before it reaches the interface.
- Free-text parameters (search query, identifiers) are stripped of control
  characters, trimmed, and bounded: 256 characters for `query`, 512 for `id`,
  2048 for `url`. The overall payload limit is 2 MiB, shared with IPC.
- Links with an unknown operation, or parameters that fail validation, are
  rejected: the link is ignored (and logged server-side); the window is never
  opened as a side effect of a malformed link.
- No deep link installs, updates or removes anything by itself — see
  [the confirmation boundary](#the-confirmation-boundary).

## Compatibility and versioning

- `schemaVersion` follows `MAJOR.MINOR`. The major version changes only for
  breaking changes; the minor version changes for additive ones.
- **Additive changes** (allowed in any minor release): new commands; new
  response kinds; new optional envelope, `app` or error fields; new filter
  keys and accepted values; new error codes.
- **Breaking changes** (require a major bump and a migration note in this
  document): removing or renaming fields or commands; changing a field's type
  or semantics; changing the meaning of an error code or exit code; removing
  enum values.
- Consumers must treat unknown kinds, fields and error codes as non-fatal
  (unknown error codes fall back to exit code `1`).
- **Deprecation:** a deprecated command or field keeps working for at least
  one minor release and is marked in responses with a sibling field
  `<name>Deprecated: true` plus an entry in this document stating its
  replacement. Removal happens only in a major release.
- Deep links follow the same policy for their paths and query parameters
  (see [Deep link operations](#deep-link-operations)); existing operations
  (`add`, `refresh`, `app`, `apps`, `open` and the bare `updainium://` form)
  never change meaning, and `refresh` is deprecated in favour of `check`.

## The confirmation boundary

The boundary between external surfaces and the GUI is the core safety rule of
this contract:

1. External surfaces may **queue** operations; only the GUI may **execute**
   installs, updates and removals, always after explicit user confirmation.
2. `add` only opens the add-app flow; nothing is tracked until the user
   confirms in the GUI.
3. `check` performs read-only release checks and updates check metadata. It
   never downloads assets, never writes outside Updainium's own state and
   never launches anything.
4. No command exposes download, install, update, remove or settings-mutation
   functionality. Adding one would be a breaking change of the trust model,
   not an additive change.
5. IPC security requirements (same-user restriction, token authentication,
   no arbitrary command execution, payload limits) are normative; they are
   specified in [The local IPC transport](#the-local-ipc-transport) and
   [security.md](security.md).

## JSON Schemas

Normative JSON Schema (draft 2020-12) documents for every response type live
in [`schemas/`](./schemas/):

| File | Kind |
| --- | --- |
| `envelope.schema.json` | The envelope every response uses. |
| `error.schema.json` | `error.v1`. |
| `status.schema.json` | `status.v1`. |
| `app.schema.json` | The `app` object. |
| `list.schema.json` | `list.v1` (used by `list`, `search`, `check` and `review`). |
| `ack.schema.json` | `ack.v1`. |
| `cache.schema.json` | `cache.v1`. |

The schemas allow additional properties everywhere: they assert the shape of
known fields, never the absence of future ones.
