# Logging User Guide

## Viewing an Application's Log

1. Select an application.
2. Scroll to the bottom of the details view to the **Audit Log** card.
3. The line under the title shows the last entry: operation, result, and local date and time. If nothing has been logged yet, it says so.
4. The table lists the most recent entries, 50 per page. Use **Previous** and **Next** to move between pages.

Each row has two buttons:

- **Expand** (arrow icon) shows the details of that entry: versions, update method, download size and duration, checksum result, and error message.
- **Copy** (copy icon) copies the entry as JSON.

### Searching and Filtering

- The search box looks in the application name, error message, and notes.
- The **Filters** button (tune icon) opens a panel with:
  - **Date range**
  - **Operations**: check, download, install, update, uninstall, and the others listed in the overview
  - **Results**: success, failure, skipped

### Exporting

The **JSON** and **CSV** buttons save the entries of the current application to a file named after the application and the export time. The export includes every entry that is still on disk, up to 10,000 per file, not only the current page.

### Clearing

The **Clear** button deletes all entries for that application after you confirm in a dialog. This cannot be undone. Export first if you need to keep them.

## Viewing the Global Log

Open Settings, go to **Advanced settings**, then **Logging**. The **Global Audit Log** card at the bottom shows entries from all applications. It has the same search, filters, exports, and Clear button.

## Settings

Settings > Advanced settings > Logging:

- **Per-application logging**: turn recording on or off.
- **Max log file size**: when a file reaches this size, it is rotated.
- **Max rotated files**: how many old files to keep.
- **Auto-clear logs**: delete entries older than the number of days you choose.
- **Verbosity**: how much detail to record. See the overview for what each level adds.
- **Timezone for timestamps**: system timezone, or a fixed offset.

## What You Will See

Not every action is logged yet. Today the log records:

- Downloads, with their result
- Updates made through a package manager
- Uninstalls

Checks for new versions and automatic operations do not appear in the log yet.

## Command Line

The `upd log` command is part of the CLI, but the running app does not answer its requests yet. Calls currently fail with `Unknown command 'log'`. The options below describe the intended behavior and will work once that is connected.

Planned commands:

```bash
upd log <app-id>                          # Last 50 entries for an application
upd log <app-id> --limit 100              # Up to 10000 entries
upd log <app-id> --filter operation=update
upd log --global                          # Last 50 entries from the global log
upd log <app-id> --clear                  # Delete the application's log
```

See [CLI Reference](./cli-reference.md) for all options.

## Troubleshooting

### I don't see any entries

1. Check that per-application logging is on in Settings > Advanced settings > Logging.
2. Make sure the operation is one that is logged today (see "What You Will See").
3. Check that the log folder exists (see the overview for the location).

### Entries are gone

- Auto-clear removes entries older than the number of days you set.
- Clear deletes all entries for the application or the global log.
- Application logs rotate into `.1.log`, `.2.log`, and so on. The oldest files are deleted when the limit is reached. The global log is not rotated yet.

### An export is empty

- The application may not have any logged operations yet.
- Check the filters. A filter that matches nothing gives an empty file.

## Privacy

Logs are stored only on your computer. Updainium does not send them anywhere, and you can delete them at any time.
