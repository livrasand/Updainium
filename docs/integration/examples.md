# Integration examples

Working snippets for common Updainium integrations, using the `upd` CLI. Each
example is annotated with the verification status against the `1.0` contract
implementation. Snippets marked *verified* were executed against the built
CLI and their output validated against
[the published schemas](schemas/); the PowerShell examples follow the same
contract but have not been executed on every platform — check `$LASTEXITCODE`
handling on your shell version.

Set-up assumed by every snippet: `upd` is on `PATH` (it ships with
Updainium), and you have at least one application tracked. To try the
examples without touching your real catalog, point the CLI at a scratch data
directory:

```bash
export UPDAINIUM_DATA_DIR=/tmp/updainium-examples   # see guide.md for defaults
```

All JSON snippets rely on the [contract envelope](contract.md#the-json-envelope):
`ok` tells success, `data` carries the payload, `error.code` is machine
readable, and the process exit code mirrors the envelope.

## Bash

### List pending updates

Verified. Exit code `0`; empty output means nothing to update.

```bash
upd list --filter update=available --json |
  jq -r '.data.apps[] | "\(.repo)  \(.installedVersion // "?") -> \(.latestVersion // "?")"'
```

### Desktop notification when updates exist

Verified (the `notify-send` / `osascript` call depends on your desktop).

```bash
#!/usr/bin/env bash
set -euo pipefail

count=$(upd review --json | jq '.data.total')

if [ "$count" -gt 0 ]; then
  if command -v notify-send >/dev/null; then
    notify-send "Updainium" "$count update(s) available"
  elif command -v osascript >/dev/null; then
    osascript -e "display notification \"$count update(s) available\" with title \"Updainium\""
  fi
fi
```

`upd review` never touches the network and never opens the GUI, so this is
safe to run from cron or a systemd timer as often as you like.

### Fail loudly on the right error

Verified. Read-only commands work with no instance; this wrapper shows how to
branch on the [exit codes](guide.md#exit-codes-and-errors).

```bash
#!/usr/bin/env bash
set -euo pipefail

if ! upd review --json > review.json; then
  case $? in
    2) echo "Usage problem — check the command line." >&2 ;;
    6) echo "Updainium's local state is unreadable." >&2 ;;
    *) echo "upd failed with exit code $?." >&2 ;;
  esac
  exit 1
fi

jq -e '.ok' review.json >/dev/null   # double-check the envelope itself
```

### Queue an application for installation

Verified for the error paths (`INVALID_URL` → exit 2, `INSTANCE_NOT_RUNNING`
→ exit 3). The success path opens the Updainium window, where the user
confirms the addition — the CLI only acknowledges the queue:

```bash
if upd add https://github.com/owner/repository; then
  echo "Queued. Confirm it in the Updainium window."
fi
```

Combine with `--no-launch` when your script must not start the GUI:

```bash
upd add https://github.com/owner/repository --no-launch
# exit 3 (INSTANCE_NOT_RUNNING) if Updainium is closed — never launches it
```

### Trigger an update check

Verified for the error path with `--no-launch`. The success path performs
network requests to the tracked forges and reports the post-check state:

```bash
upd check                     # every enabled application
upd check https://github.com/owner/repository   # one application, by URL or id
```

Batch checks over large catalogs may need more patience than the default
10 seconds:

```bash
upd check --timeout 120 --json | jq '.data.apps[] | select(.checkFailed)'
```

## PowerShell

Equivalent of the first Bash example:

```powershell
$updates = (upd list --filter 'update=available' --json | ConvertFrom-Json).data.apps
$updates | ForEach-Object {
  "{0}  {1} -> {2}" -f $_.repo, $_.installedVersion, $_.latestVersion
}
```

Update check with explicit exit-code handling:

```powershell
upd check --json | Out-Null
switch ($LASTEXITCODE) {
  0       { "Check finished." }
  3       { "Updainium is not running." }
  4       { "The instance did not answer in time." }
  default { "upd failed with exit code $LASTEXITCODE." }
}
```

Note for Windows: the CLI is `upd.exe` where the package provides it;
`ConvertFrom-Json` parses the single-line envelope directly.

## Launcher plugin

A generic launcher extension (the shape used by Ulauncher, Albert and similar
launchers) that searches the local catalog and hands a URL to the add flow.
Verified with Python 3 against the built CLI:

```python
import json
import subprocess


def search(query):
    """Return launcher items for apps matching the query. Never starts the GUI."""
    result = subprocess.run(
        ["upd", "search", query, "--json"],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        return []
    envelope = json.loads(result.stdout)
    if not envelope.get("ok"):
        return []
    return [
        {
            "title": app["repo"],
            "description": describe(app),
            "arg": app["url"],
            "icon": app["provider"],
        }
        for app in envelope["data"]["apps"]
    ]


def describe(app):
    installed = app.get("installedVersion") or "not installed"
    latest = app.get("latestVersion") or "no release data"
    marker = "  [update available]" if app.get("updateAvailable") else ""
    return f"{installed} / {latest}{marker}"


def add(url):
    """Open the Updainium add flow; the user confirms there."""
    subprocess.run(["upd", "add", url], check=False)


def add_without_launching(url):
    """Queue the add flow, or report — never launch the GUI yourself."""
    result = subprocess.run(["upd", "add", url, "--no-launch"], check=False)
    return result.returncode != 3
```

To wire it into a specific launcher:

- **Ulauncher / Albert** — return the `search()` items from the extension's
  query handler and call `add(item["arg"])` on activation.
- **Flow Launcher** — a C# or Python plugin can shell out to `upd` exactly the
  same way; map `search()` items to `Result` objects and `add()` to the
  action.
- **Protocol-only launchers** that cannot spawn processes can open deep links
  instead: `updainium://search?query=<text>` and `updainium://add?url=<url>`
  (see [deep link operations](contract.md#deep-link-operations)). They cannot
  read results back, so use them only for navigation.

## Verifying your own integration

Parse errors aside, every response must satisfy
[`envelope.schema.json`](schemas/) and the schema named by its `kind`. The
validation harness in [CONTRIBUTING.md](../../CONTRIBUTING.md#validating-json-output-against-the-schemas)
shows how to check real CLI output with `ajv`; reuse it as a test in your
integration's CI.
