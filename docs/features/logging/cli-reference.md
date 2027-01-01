# CLI Logging Reference

## Status

The `upd log` command is implemented in the CLI, but the running Updainium app does not handle its requests yet. Until that is connected, every `upd log` call fails with `Unknown command 'log'`. The behavior below is what the command is meant to do.

## Syntax

```bash
upd log <app-id> [options]
upd log --global [options]
```

## Options

| Option | Works with | Description |
| --- | --- | --- |
| `--limit <n>` | app or global | Number of entries to return. Default 50. Maximum 10000. |
| `--filter operation=<name>` | app only | Keep only one operation. `<name>` is `check`, `download`, `install`, `update`, `uninstall`, or `error`. |
| `--export csv` or `--export json` | app only | Print all entries in the chosen format. |
| `--clear` | app only | Delete the application's log. There is no confirmation prompt. |
| `--global` | alone | Show the global log instead of an application's log. |

`--filter` cannot be combined with `--global`.

## Examples

```bash
upd log github-com-livrasand-updainium
upd log myapp --limit 100
upd log myapp --filter operation=update
upd log myapp --export json > myapp-log.json
upd log myapp --export csv > myapp-log.csv
upd log --global --limit 200
upd log myapp --clear
```

`--export` prints to standard output. Redirect it with `>` to save a file. The CLI does not choose a file name.

## Output

- Default output is the raw JSON of the entries, pretty-printed. There is no table view.
- `--json` prints the full response envelope, which is useful for scripts.
- Errors are printed to standard error.

Each entry has the fields described in the [overview](./overview.md#what-gets-logged).

## Exit Codes

These codes are shared by all CLI commands.

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | Internal error |
| `2` | Invalid input, such as a bad option or an unsupported value |
| `3` | Updainium is not running |
| `4` | Timed out waiting for Updainium |
| `5` | Application not found |
| `6` | Updainium could not be reached, or the request was refused |
| `7` | Protocol version not supported |
| `8` | The operation failed |

## Related

- [Logging Overview](./overview.md): what is logged, storage, rotation, and settings
- [User Guide](./user-guide.md): using logs in the app
</content>
