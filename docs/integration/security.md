# IPC security model and threat notes

This document describes how the local IPC channel between Updainium and
external tools (the `upd` CLI and third-party launchers) is protected, which
threats it defends against, and where its limits are. The channel exists to
let trusted tools running **as the same user** ask the running Updainium
instance questions and queue GUI-confirmed actions. It is not a network API
and must never become one.

## Architecture in one paragraph

The transport is newline-delimited JSON over a Unix domain socket
(`<config dir>/ipc.sock`) on macOS and Linux, or a per-user named pipe
(`\\.\pipe\com.livrasand.updainium-<user>`) on Windows. Both endpoints follow
[the integration contract](contract.md). Three independent controls guard the
channel, and a connection is served only when all of them pass.

## The three authorization layers

1. **Filesystem placement.** The socket lives inside Updainium's config
   directory, which the server restricts to `0700` on Unix. On Windows the
   pipe inherits the DACL of the user profile; the user-name suffix in the
   pipe name keeps concurrent sessions of different users from colliding on
   the machine-wide pipe namespace.
2. **Kernel peer credentials (Unix).** After `accept()`, the server asks the
   kernel who is on the other end (`SO_PEERCRED` on Linux, `getpeereid` on
   macOS and the BSDs) and closes the connection immediately if the peer's
   effective user id differs from the instance's. No byte of the request is
   read from foreign connections.
3. **Session token.** On every start the instance generates a fresh 32-byte
   random token (`getrandom`), writes it to `<config dir>/ipc.token` with
   `0600` permissions on Unix, and requires it in every request. Requests
   with a missing or wrong token are answered with an `IPC_FORBIDDEN` error
   envelope and never dispatched. Clients must re-read the file after a
   rejection instead of caching, because the token rotates at every start.

The layering is deliberate: the token alone would be enough while the file is
unreadable to others, the peer-credential check alone would be enough on
Unix, and either still holds if the other layer fails (for example a
misconfigured directory, or Windows where the kernel check is not
implemented).

## Threats considered

| Threat | Defense |
| --- | --- |
| Another local user connecting to the socket or pipe | Peer-credential check (Unix) closes the connection; the token file is `0600` inside a `0700` directory, so they cannot learn the token either. |
| Another process running as the same user (malware in the account) | **Out of scope.** Such a process can read the token file and do everything the user can, including reading the whole config. No local protocol can defend against this; Updainium does not pretend otherwise. |
| Token guessing or brute force | 256 bits of CSPRNG output, rotated per session; failures are answered without rate-limit side channels worth exploiting. |
| Malformed or hostile request bodies | The pipeline is size-limited (2 MiB, same as deep links) and every line is parsed as JSON before dispatch; anything invalid gets `USAGE_ERROR` and the connection ends after one response. |
| Symlink or pre-bind attacks on the socket path | The server removes a stale socket before binding, creates the parent directory itself and tightens its mode; the token file is written (not appended) with `0600`. On Unix a non-empty stale socket left by a foreign process is replaced. |
| Unattended installs or updates through IPC | Impossible by construction: the only catalog-mutating command is `add`, which merely queues the GUI's add-app flow. `cache_clear` only clears the in-memory detection cache. See [the confirmation boundary](contract.md#the-confirmation-boundary). |
| Privilege escalation | The channel performs no filesystem paths, shell commands or URL schemes supplied by the peer beyond validating `add` URLs as http(s); nothing runs with elevated rights. |

## Fallback behaviour

- `list`, `search` and `review` never use IPC at all: they project the
  persisted catalog locally, so they work with no instance running, without
  opening the GUI and without network access.
- `status` asks the running instance when it is reachable; when it is not, it
  falls back to the local catalog and reports `"instance": false` instead of
  failing. It never launches the GUI and never touches the network.
- **Mutating commands** (`add`, `check`) launch the instance through the
  `updainium://open` deep link when it is not running (disable with
  `--no-launch`), then wait for the socket and the token file to appear.
- `cache_clear` requires a running instance and never launches one. It only
  clears the installed-version detection cache.
- If the token file exists but is unreadable to the caller, or the instance
  never publishes one, clients get `IPC_FORBIDDEN` (exit code `6`) instead of
  hanging. If the channel is otherwise unusable (permissions, socket missing,
  platform unsupported), the error is `IPC_UNAVAILABLE`.
- If the instance could not prepare its token file, it **disables the IPC
  server entirely** (fail closed) and logs why on stderr.

## Known limitations

- The peer-credential check is Unix-only. On Windows the token is the
  operating control; the named pipe's default DACL plus the per-user pipe
  name are the secondary ones.
- The token file is readable by any process running as the same user (and by
  administrators). This matches the trust model: IPC is for the user's own
  tools, not a security boundary between processes of the same account.
- The response to an unauthorized request is an `IPC_FORBIDDEN` envelope. On
  Unix, foreign-uid connections are dropped before reading anything, so they
  do not even receive that.
