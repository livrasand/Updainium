# Features

Updainium is an open-source update manager for tracked applications. It is built with **Tauri v2 (Rust)** for the native backend and **SvelteKit 5 + Vite + TypeScript** for the frontend. Project version: `1.7.0-canary.10` (GPL-3.0-only).

## Release tracking

### Supported providers

Out of the box Updainium tracks releases from:

- **GitHub** — including self-hosted GitHub Enterprise and `api.github.com` bearer-token authentication.
- **GitLab** — self-hosted instances and GitLab.com.
- **Gitea** — self-hosted instances.
- **Codeberg** — reachable through the Gitea provider (Codeberg runs Gitea).

> Forgejo is listed in project materials but is **not** a separately implemented provider in the current codebase (`src/lib/providers/` contains `github.ts`, `gitlab.ts`, `gitea.ts` only).

Provider definitions live in `src/lib/providers/` and are registered in `src/lib/registry.ts` (`src/lib/registry.ts:55`). The frontend calls the Rust command `fetch_release_metadata` (`src-tauri/src/lib.rs`), which fetches release data over HTTPS only (`https_client()` with a strict redirect policy and `parse_https_url`), sends a bearer token for `api.github.com` when configured, falls back to anonymous access otherwise, and returns the release JSON payload.

### What is tracked per app

- **Latest release metadata** — tag name, publication date, release notes/body, and the list of downloadable assets (name, URL, size, content type).
- **Update badges and last-checked times** — shown in the library so you can see at a glance which apps have updates pending and when each source was last polled.
- **Installed-version detection** — resolved locally so Updainium can compare the installed version against the latest release:
  - **macOS:** locates app bundles via `mdfind` by `CFBundleIdentifier`, reads `Contents/Info.plist`, and resolves `CFBundleIdentifier`, `CFBundleShortVersionString`, and `CFBundleVersion` with `defaults read` (plus `pkgutil` as a fallback). Path-based identification uses `identify_app_identifier_from_path`.
  - **Windows:** queries the uninstall registry roots `HKLM` and `HKCU` under `...\Uninstall` (including `WOW6432Node`) via `reg query` and reads `DisplayVersion`.
  - **Linux:** reads package metadata with `dpkg-query` (deb) and `rpm` (rpm). Inside the Flatpak sandbox those commands are unavailable, so identification and version detection go through PackageKit on the host system bus instead.
  - You can also **manually set an older installed version** to preview an available update.

### Update checking behavior

- **Tray mode** and **start on login** are both optional and off by default.
- Release checks run when the app opens and when you press **Check for updates**.
- Release-check scheduling and channel logic live in `src/lib/releaseCheck.ts` and `src/lib/releaseChannels.ts`; release notes rendering is in `src/lib/releaseNotes.ts`.

## Downloads and verification

### Download pipeline

- **Platform-aware asset selection** — picks the best asset for your OS, architecture, and preferred file extension.
- **HTTPS-only downloads** through the Rust backend, with progress reporting and a local cache.
- Commands in `src-tauri/src/lib.rs`:
  - `download_release_asset` — basic download.
  - `download_release_asset_resilient` — pause/resume/cancel/retry with HTTP range requests, a `.meta` sidecar for resume state, and exponential backoff.
- Files are written to a `.download` temp file in the app cache dir (`app.path().app_cache_dir()`), then atomically renamed into place. `.appimage` files are `chmod 755`.
- Progress is emitted as `download-progress` events with phase `downloading` / `verifying` and `received` / `total` bytes.
- Controls: `cancel_download`, `pause_download`, `resume_download`, backed by a `DownloadsState` manager.

### Checksum verification

- **SHA-256 hash certificate** — computed with `sha2::Sha256` and compared against the checksum published by the source. The expected digest accepts a `sha256:` prefix and is normalized before comparison. On mismatch the temp file is deleted.

### Installation policy

- **No silent installs.** Updainium opens the downloaded installer; it never runs an unattended/unattended installation.
- **Flatpak builds** cannot run `dpkg`/`rpm`/`pkexec`, so downloaded `.deb`/`.rpm` files are installed through PackageKit `InstallFiles`. Transactions are marked interactive, so the host's polkit agent shows its authorization prompt before PackageKit touches the system.
- **Graceful update flow** — if the tracked app is running, Updainium can close it before the download and reopen it after the update.
- **Updating Updainium itself stays manual** (it is not self-updating).
- **Reopen downloaded installers** without re-downloading them.

## Uninstall

Command `uninstall_app` (`src-tauri/src/lib.rs`) dispatches to platform-specific routines, always after user confirmation:

- **macOS** (`uninstall_macos_app`) — finds the bundle via `mdfind` by `CFBundleIdentifier` and moves it to the Trash using AppleScript (`Finder delete`).
- **Windows** — reads `UninstallString` from the app's uninstall registry entry and runs it via `cmd /C`.
- **Linux** — `pkexec apt-get remove -y` (deb) or `pkexec rpm -e` (rpm). Inside the Flatpak sandbox removal goes through PackageKit `RemovePackages` instead.

## Library and desktop integration

- **Searchable app library** — repository icons, source details, release notes, and update state per tracked app.
- **Drag and drop** — drop an installed app, executable, or package-owned file to help identify its source (`identify_app_identifier_from_path` / platform-specific resolvers).
- **Per-app source settings** — extension, architecture, and installed-app identifier are configurable per tracked app.
- **Start on login** and **keep running in the background** (tray) options.
- **Persistent settings** — stored in a versioned `settings.json` in the app configuration directory (`BaseDirectory.AppConfig`). Schema version is `1`; other versions are rejected by `parseSettings`. Legacy `localStorage` keys (`updainium.sources.v1`, etc.) are migrated into `settings.json` (`src/lib/settings.svelte.ts`).

## Backups and migration

- **JSON import and export** — commands `export_settings_file` and `import_settings_file` (`src-tauri/src/backup.rs`) use native file dialogs, write/read JSON, and cap files at `MAX_BACKUP_BYTES` (5 MB). Supports full preview, merge, and replace modes.
- **GitHub Gist backups** — commands `github_*` (`src-tauri/src/github.rs`) for connect/disconnect, token management, backup list, history, read, and write. Frontend support in `src/lib/gists.ts` and `src/lib/backup.ts` (gist-ID parsing). Includes revision history, restore previews, shared-gist imports, and optional main-backup selection per account. Full details: [backups.md](backups.md).
- **Credential-safe by design** — tokens live in the OS credential store via the `keyring` crate:
  - macOS: Keychain (`apple-native`)
  - Windows: Credential Manager (`windows-native`)
  - Linux: Secret Service (`sync-secret-service`)
  - Tokens are never stored in `localSettings`/`localStorage` or inside backup files.

## Customization and extensibility

### Themes

- **Custom themes** through CSS variables and installable `.css` files. Drop a theme into `themes/` (AppConfig dir, or the dev `themes/` folder) and activate it from the command palette.
- The active theme name is stored in a `theme` file; CSS is injected via `<style id="updainium-active-theme">`, mapping `--up-*` variables to page/surface tokens (`THEME_BRIDGE_CSS` in `src/lib/themes.ts`).
- See [themes.md](themes.md).

### Injectable styles

- **`styles.css`** for quick UI tweaks without a full theme; injected into `#updainium-custom-styles`.

### Startup scripts

- **`init.js`** executed when Updainium launches in the WebView context via `new Function`.

### Command palette and keybindings

- **Command palette** opened with `Cmd/Ctrl+Shift+P` (default binding `command.palette` = `mod+shift+p` in `src/lib/keymap.ts`).
- **Customizable keybindings** stored in `keymap.json` in the AppConfig directory (`src/lib/keymap.ts`).
- UI: `src/lib/CommandPalette.svelte`, command registry in `src/lib/commands.ts`.

### Local plugins (platform extension point)

- Plugins are Updainium's competitive advantage — they turn it into a platform, not just an updater.
- A plugin is either a directory with an `updainium.json` manifest (`PluginManifest` in `src/lib/registry.ts`) or a single `.js` file, loaded from `plugins/` (AppConfig) or the dev `plugins/` folder.
- Plugins can register **providers** (`registerProvider`), **commands** (`registerCommand`), and **keybindings** (`registerKeybinding`).
- Engine version gating via `engines.updainium` with `satisfiesEngine`.
- Anyone can write a plugin for their preferred forge — GitLab, Codeberg, Gitea, Bitbucket, Sourcehut, or any Git hosting platform. See [providers.md](providers.md).

### Deep links

- Updainium registers the `updainium://` scheme (`SCHEME` in `src-tauri/src/deep_link.rs`).
- Validated actions in the native layer: `Open`, `Add`, `App`, `Apps`, `Refresh` (paths `/add`, `/refresh`, `/app`, `/apps`, `/add/...`; query params `url`, `id`, `json`).
- A pending queue plus `take_pending_deep_links` command; the frontend consumes `deep-link://action` events. Ready for launcher and automation integrations.

## Security notice

> [!WARNING]
> Themes, `init.js`, and plugins are trusted code. They run in the WebView with the same access as the application UI and are **not sandboxed**. Install only code you have reviewed.

## Project stance

This project aims to be a fast, reliable, and hackable tool for developers. It will **never** contain, support, or condone: AI, telemetry, proprietary server components, third-party service integrations, contributor license agreements, terms of service, or subscription fees. See [AI_POLICY.md](../AI_POLICY.md).
