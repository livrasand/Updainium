# Updainium Flatpak

The manifest builds Updainium from the source tree of this repository. It does not use precompiled binaries or packages.

## Files

- `com.livrasand.updainium.json`: the Flatpak manifest. It builds the tray libraries (libdbusmenu, ayatana-ido, libayatana-indicator, libayatana-appindicator) and then Updainium itself.
- `cargo-sources.json`: every Cargo crate from `src-tauri/Cargo.lock`, plus the patched `glib` git source. The build runs with `--locked --offline`.
- `node-sources.json`: every npm package from `package-lock.json`. The build runs `npm ci --offline`.
- `src-tauri/linux/com.livrasand.updainium.metainfo.xml`: AppStream metadata shared with the `.deb` package. The Flatpak installs it to `/app/share/metainfo/`.
- `com.livrasand.updainium.desktop`: desktop entry, installed to `/app/share/applications/`.
- `generate-sources.sh`: regenerates `cargo-sources.json` and `node-sources.json`.

## Regenerating the offline sources

Run this after changing `src-tauri/Cargo.lock` or `package-lock.json`, and commit the result:

```
packaging/flatpak/generate-sources.sh
```

## Building locally

Requires `flatpak` and `flatpak-builder`. Run from the repository root:

```
flatpak install --user flathub org.gnome.Platform//51 org.gnome.Sdk//51
flatpak-builder --user --install --force-clean --branch=stable flatpak_app packaging/flatpak/com.livrasand.updainium.json
flatpak run com.livrasand.updainium
```

## Branch policy

The manifest carries no toplevel `branch` because `flatpak-builder-lint` rejects one. Instead, the branch is pinned at build time: the release workflow passes `branch: stable` to `flatpak-builder`, and local builds must pass `--branch=stable` as shown above. Every release (canary, beta, stable) therefore installs into the single `stable` branch of `com.livrasand.updainium` and replaces the previous installation. Never build a channel-specific release with a different branch: Flatpak treats app ID plus branch as the install key, so a different branch installs side by side instead of upgrading.

If an older setup left a second branch installed, list and remove the obsolete one:

```
flatpak list --app | grep updainium
flatpak uninstall com.livrasand.updainium//master
```

## Permissions

- `--share=network`: checks GitHub, GitLab and Gitea for releases and downloads the packages you choose.
- `--share=ipc`, `--socket=wayland`, `--socket=fallback-x11`, `--device=dri`: the window and graphics.
- `--talk-name=org.freedesktop.Notifications`: desktop notifications.
- `--talk-name=org.freedesktop.secrets`: stores the GitHub token in the system keyring.
- `--talk-name=org.kde.StatusNotifierWatcher`, `--talk-name=org.freedesktop.StatusNotifierWatcher`: the system tray icon.
- `--own-name=com.livrasand.updainium.*`: D-Bus names under the app id, used by the single-instance plugin (`tauri-plugin-single-instance` depends on zbus).
- `--system-talk-name=org.freedesktop.PackageKit`: native package management through PackageKit. Downloaded `.deb`/`.rpm` files are installed with `InstallFiles`, and detection, versions, updates and removal go through PackageKit as well, because `dpkg`/`rpm`/`pkexec` are not available inside the sandbox. Transactions are marked interactive so the host's polkit agent can ask for authorization; nothing is run on the host without that prompt.
- `--talk-name=org.freedesktop.Flatpak`: lets `flatpak-spawn --host` look up installed executables on the host and launch them outside the sandbox, so the Open action works for apps installed through native package managers. The Flatpak linter warns about this access on purpose; it is the standard mechanism for launching host apps and is accepted here knowingly.
- `--env=LD_LIBRARY_PATH=/app/lib`: lets the tray code load the tray libraries from `/app/lib`.

Files are accessed through portals (OpenURI, Background). The manifest grants no filesystem access.

## Status

Not verified yet: a clean-system install, the PackageKit authorization flow, autostart through the Background portal, and the tray inside the sandbox. The CI workflow runs the build and the linters on each release.
