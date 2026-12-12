# Limitations

Known limitations of Updainium. See also the [wiki Known Limitations page](https://github.com/livrasand/Updainium/wiki/Known-Limitations) for the complete reference.

- Updainium is **not a package manager** and does not compete with apt, dnf, pacman, winget, or Homebrew. It only tracks release assets from Git hosting platforms (GitHub, GitLab, Gitea, Forgejo, Codeberg), and only **public** repositories with published releases.
- **No unattended installs:** Updainium downloads and opens the installer only after you approve it; you finish the installation yourself. Release checks run at launch or when you press **Check for updates**. A new `.AppImage` is downloaded and opened, but the old file is never replaced for you.
- For some sources that lack standardized APIs, Updainium gathers data using web scraping. This means tracking can occasionally break if the source website changes its design. In these specific edge cases, more reliable methods may temporarily be unavailable. See [LEGAL.md](../LEGAL.md): users are responsible for evaluating the software they choose to download and run.
- Checksums are verified only when the source publishes a SHA-256 value Updainium can read; when none is published, nothing is verified. Installed-version detection (macOS bundles, Windows uninstall entries, Linux package metadata) is partial — you can also set a version by hand.
- macOS builds are not yet notarized, so macOS may show a security warning. Approve the app in **System Settings → Privacy & Security → Open Anyway**.
- On some Linux setups, WebKitGTK's DMABUF renderer is disabled by default to avoid rendering artifacts.
- **Linux specifics:** native `.deb`/`.rpm` auto-selection only covers the distribution families listed in the wiki; there is no published, tested desktop-environment matrix yet (see [Linux support](https://github.com/livrasand/Updainium/wiki/Linux)); and the **Flatpak build is in beta** (marked with the beta icon in the README) — a clean-system install, the PackageKit authorization flow, sandbox autostart, and the in-sandbox tray have not yet been verified in detail.
