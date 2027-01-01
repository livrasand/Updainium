# Package Manager Architecture

## Layers

```
Svelte UI (src/routes, src/lib/components)
        |
TypeScript (src/lib/packageManagers)
        |  Tauri invoke
Rust (src-tauri/src/package_managers.rs)
        |
Native CLI (brew, apt-get, pacman, dnf, apk, nix-env, winget, choco, asdf, mise)
```

All command lines are built in Rust. The frontend sends only a manager name and a package name.

## Rust backend

File: `src-tauri/src/package_managers.rs`

Two commands are registered in `src-tauri/src/lib.rs`:

- `detect_package_manager(manager, package_name) -> Option<String>`
  Runs the manager's availability check, then its query. Returns the installed version, or nothing if the app is not installed or the manager is missing.
- `update_package_manager(manager, package_name) -> String`
  Runs the manager's update command and returns its output. On failure it returns stderr.

Each manager has a `Spec` with:

- `probe`: argument list that proves the manager exists (for example `brew --version`).
- `query`: argument list that reports the installed app.
- `update`: argument list that updates the app.
- `elevated`: whether the update needs administrator rights.
- `parse`: function that reads the version from the query output.

### Safety rules

- Commands are argument lists. No shell is used, so package names cannot inject commands.
- Package names must match `[A-Za-z0-9._+@-]`, up to 128 characters, and must not start with `-`. This stops option injection (for example `--force`).
- Manager names are checked against a fixed list. Unknown names are rejected.
- Queries run with a 5-second timeout. Updates have no timeout because they can take a long time.
- On Windows, child processes are started without a console window.

### Elevation

| Platform | Method |
|----------|--------|
| macOS | `osascript` with `do shell script ... with administrator privileges` |
| Linux | `pkexec` in front of the argument list |
| Windows | none; winget and Chocolatey handle UAC themselves |

Arguments are shell-quoted before they are passed to `osascript`.

## TypeScript layer

Directory: `src/lib/packageManagers`

| File | Role |
|------|------|
| `types.ts` | `PackageManagerName` enum, `UpdateSource`, `DetectionResult` |
| `detector.ts` | Calls `detect_package_manager` for each enabled manager in parallel. Failed calls are ignored. |
| `executor.ts` | Calls `update_package_manager`. Errors are thrown to the caller. |
| `preferences.ts` | `UpdatePreferencesManager`: records update attempts on the app (history capped at 10) and computes success rate. |
| `storage.ts` | `UpdateMethodStorage`: saves each app's chosen method in `localStorage`. |
| `index.ts` | Public exports. |

## Data

Per app (persisted in `settings.json` with the source):

- `preferredUpdateMethod`, `lastUpdateMethod`
- `updateMethodHistory`: list of `{ method, date, success }`

Per app in `localStorage`:

- `upd_method_<sourceId>`: the chosen method.

Global (in `settings.json`):

- `packageManagerDefault`: `"source"` (the app's own source) or `"package-manager"`
- `disabledPackageManagers`: manager names that are not checked

Older catalogs without these fields load with the app's own source as the default and no managers disabled. The old value `"github"` is read as `"source"`.

The app's own source is resolved from the app URL. Known hosts show their name and icon (github.com, gitlab.com, codeberg.org). Any other host, including self-hosted Gitea or Forgejo and plugin providers, shows the host name with a generic icon.

## Update flow

1. `downloadAndOpen` in `src/routes/+page.svelte` reads the app's chosen method.
2. If it is a manager, `updateWithPackageManager` runs:
   1. Re-detects the manager for the app. If not found, it stops with a message.
   2. Asks for confirmation.
   3. Calls `update_package_manager`.
   4. Re-detects the installed version and updates the app.
   5. Records the attempt in the history and saves.
3. If it is `"source"`, the normal download flow runs, whatever the app's provider is.

## Tests

- `tests/packageManagers.test.mjs`: preference history, success rate and method storage (Node test runner).
- `src-tauri/src/package_managers.rs` (`mod tests`): package name validation, unknown managers, apt argument list and output parsing for Homebrew, Chocolatey, apk, nix and asdf.
