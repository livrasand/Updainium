# Package Manager FAQ

**Do I have to use a package manager?**
No. The app's own source (GitHub, GitLab, Codeberg, or another host) is always available. Package managers are only used when you choose them.

**Does Updainium update apps on its own?**
No. Every update needs your confirmation.

**Why does an app show only its own source?**
Either no enabled manager has the app installed, or the manager does not use the same package name as the repository.

**Why is a manager not listed even though I installed the app with it?**
Check that the manager is turned on in Settings, under **Package managers**. Then check that the package name matches the repository name.

**What does "no longer finds this app installed" mean?**
You selected a manager, but it no longer reports the app. Pick another source.

**Which setting should I change to use package managers by default?**
Settings, **Package managers**, **Default update method**, set to **Package manager when available**.

**Does an existing catalog still work?**
Yes. Apps without a saved method use their own source.

**Why do apt, pacman, dnf and apk ask for a password?**
They need administrator rights to install updates. macOS shows its own dialog. Linux uses `pkexec`.

**What happens if I cancel the password dialog?**
The update stops. Nothing is changed, and the app shows the error.

**Where is my update history?**
Each app keeps its last 10 update attempts, including the method and whether it worked.

**Why is there a delay when I open an app?**
Updainium asks each enabled manager in parallel. Each check waits at most 5 seconds.

**Can I use asdf or mise?**
Yes, if they are installed. Updainium checks the current version for the tool with the same name as the repository.

**Which commands does Updainium run?**
See the table in the [User Guide](package-managers.md#supported-managers).

**Does this work on Windows and Linux?**
The code is in place for all platforms, but it has only been tested on macOS so far.
