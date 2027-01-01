# Profiles

A profile is a named list of apps. You can keep several profiles, for example one for development and one for production, and switch between them.

## What works today

- Create, rename, duplicate and delete profiles. The last profile cannot be deleted.
- Switch profiles from the selector in the header. The app list changes without a restart.
- Export one profile to a JSON file, or all profiles to one ZIP file, and import them back from a JSON or ZIP file.
- Importing a profile whose name already exists asks you to merge its apps into that profile. Apps with a URL you already track are skipped. If you choose not to merge, the profile is imported as a copy with the suffix "(imported)".
- Per-profile settings:
  - Update check frequency: a profile can set its own value. If it does not, the global value is used.
  - Notifications: a profile can turn them on or off. If it does not, notifications stay on.
  - Update channel and preferred file type: used as the default for apps you add to the profile. Apps that already exist keep their own values.
  - Start with the system: applied when the profile becomes active.
  - Linux Debian install command and portable directory: a profile value is used before the global one.
- The last update check and the last notification are stored per profile, so each profile keeps its own timing.
- Backups (JSON file and GitHub Gist) include every profile and the active profile.
- `upd list` reads the apps of the active profile. `upd list --profile <name>` reads another profile. Both read the saved catalog directly, so the app does not need to be running.
- `upd add --profile <name> <url>` switches the app to that profile and then opens the add form. The app must be running.
- Header button: the profile switch button in the catalog header opens the same profile menu as the selector in the top bar.
- Tags: see the Tags section below.

## What does not work yet

- The GitHub token is global. It is not stored per profile.
- The global notifications setting has no control in the Settings page yet. Notifications are on by default.
- The tray icon setting is stored per profile, but the app does not use it. The tray icon is always created, and there is no switch for it yet.
- The `upd profile ...` command-line commands need the app to be running. They were added but not yet tested end to end.
- The app has not been tested with a real Gist, on Windows or on Linux for profiles.

## Profile types

- **Workflow**: grouped by use, such as dev, prod, utils, gaming or custom. The type is only a label.
- **Platform**: tied to one operating system (macOS, Linux or Windows). Platform profiles hold the system settings listed above.

## First launch

- If you used Updainium before profiles existed, your apps move into a profile named **Default**. Nothing is deleted.
- On the first launch with profiles, if no profile has apps yet, the app switches to the platform profile for your system (macOS, Linux or Windows). It creates that profile if it does not exist. After that, you change profiles yourself.
- If any profile already has apps, the app keeps the active profile as it is.

## Where to manage profiles

Open **Settings** and go to the **Profiles** section. There you can create, rename, duplicate, export, import and delete profiles. Deleting a profile asks for confirmation in the app.

## Backups and restore

A backup file or Gist contains all profiles and records which one is active. When you restore it:

- **Merge** adds the profiles and apps you do not have yet. Apps with a URL you already track are skipped. Your active profile does not change.
- **Replace** uses the profiles from the backup and makes the backup's active profile current.

Backups made before profiles existed restore their apps into your active profile.

## Tags

Each app can have tags. Open an app, go to the bottom of its details and press **+ Add tag** to add one. Each tag has a color. Pick it from the palette, use the dice button for a random color, or use the eyedropper for a custom color. To remove a tag, press the **-** button inside its chip.

- Tags are stored on each app, so they are part of the profile that the app belongs to.
- Tag colors are stored once for the whole catalog and are shared by all profiles.
- Tags are shown in the app details and in the category filter chips. Chips use the tag color when they are selected.
