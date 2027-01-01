# Package Manager Updates

Updainium can detect when an app was installed by a system package manager and update it with that manager instead of downloading from GitHub.

## How it works

1. Open an app in the app details view.
2. Updainium asks each enabled package manager if it has the app installed.
3. Found managers appear under **Update Sources**, with the version each one reports.
4. Pick a source. The app's own source is always available.
5. Click update. Updainium asks you to confirm, then runs the manager's own update command.

Updates are never automatic. You confirm every update.

## Supported managers

| Manager | Platform | Checks with | Updates with |
|---------|----------|-------------|--------------|
| Homebrew | macOS, Linux | `brew list --versions` | `brew upgrade` |
| apt | Debian, Ubuntu | `dpkg-query` | `apt-get install --only-upgrade` |
| pacman | Arch Linux | `pacman -Q` | `pacman -S` |
| dnf | Fedora, RHEL | `rpm -q` | `dnf upgrade` |
| apk | Alpine | `apk info -v` | `apk add --upgrade` |
| nix | NixOS, Nix | `nix-env -q` | `nix-env -u` |
| winget | Windows | `winget list` | `winget upgrade` |
| Chocolatey | Windows | `choco list` | `choco upgrade` |
| asdf | All | `asdf current` | `asdf install <tool> latest` |
| mise | All | `mise current` | `mise upgrade` |

A manager that is not installed is skipped silently.

## Choosing a method

- **Per app:** select a source in the app details. Your choice is remembered for that app.
- **Default for all apps:** in Settings, under **Package managers**, set **Default update method**:
  - **The app's own source:** apps start on their own source (GitHub, GitLab, Codeberg, or another host) unless you chose otherwise.
  - **Package manager when available:** apps start on the first manager found.
- **Turn managers off:** in Settings, switch off any manager you do not want Updainium to use.

If the manager you chose no longer finds the app, the update stops and shows a message.

## Permissions

Some managers need administrator rights (apt, pacman, dnf, apk).

- **macOS:** the system administrator dialog appears.
- **Linux:** the `pkexec` password dialog appears. It must be installed.
- **Windows:** winget and Chocolatey ask for permission through Windows (UAC) when needed.

If you cancel the dialog, the update stops and nothing changes.

## Update history

Each app keeps its last 10 update attempts, with the method used, the date and whether it worked. A failed update shows the error on the app card.

## Known limits

- Managers are matched by the repository name. If the package has a different name in the manager, it will not be found.
- winget is matched with its package name. Version detection for winget reads the table output and may return no version.
- pacman updates only the app package (`pacman -S`). Arch recommends full upgrades (`pacman -Syu`) to avoid partial upgrade problems. Run a full system upgrade yourself when needed.
- Each manager query waits at most 5 seconds.
