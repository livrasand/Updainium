# Application Logging Overview

Updainium keeps a local audit log for each application and a global log for all applications. Logs are stored on your computer only.

## What Gets Logged

Each entry is one JSON line with these fields:

| Field | Meaning |
| --- | --- |
| `timestamp` | ISO 8601 with UTC offset, for example `2027-01-15T14:30:45.123-05:00` |
| `operation` | `check`, `download`, `install`, `update`, or `uninstall` |
| `source` | `user` or `automatic` |
| `appId`, `appName` | Application identifier and name |
| `result` | `success` or `failure` |
| `installedVersion`, `availableVersion` | Versions known at the time of the operation |
| `updateMethod` | Package manager name, only for updates made through a package manager |
| `downloadSize`, `downloadDuration`, `checksumValid` | Only for successful downloads (see below) |
| `errorMessage` | Error text when the operation failed |
| `notes` | Reserved, currently empty |

### Current coverage

- **Downloads** are logged as `download` when they finish successfully or fail.
- **Updates through a package manager** are logged as `update`, with the manager in `updateMethod`.
- **Uninstalls** are logged as `uninstall`.
- **Checks** are logged as `check`, with `source` set to `automatic` for startup and scheduled checks.
- **Installs** are logged as `install` when the installer step finishes successfully, after the `download` entry.
- **`error` operations** are not written yet.

### Metrics on downloads

- `downloadSize` is the size of the downloaded file in bytes.
- `downloadDuration` is the time in seconds from the start of the download to the end, including retries and pauses.
- `checksumValid` is `true` when the file matched the expected SHA-256. It is omitted when the release did not publish a checksum.

## Where Logs Are Stored

- **macOS**: `~/Library/Application Support/com.livrasand.updainium/logs/`
- **Linux**: `~/.local/share/com.livrasand.updainium/logs/`
- **Windows**: `%APPDATA%\com.livrasand.updainium\logs\`

```
logs/
├── global.log        # Entries from all applications
└── apps/
    ├── <app-id>.log  # One file per application
    ├── <app-id>.1.log
    └── ...
```

## Rotation and Retention

- When an application's file reaches the maximum size, it is renamed to `.1.log`, older rotated files move up one number, and the oldest one is deleted.
- Rotation applies only to application files. `global.log` is not rotated yet and grows until it is cleared or auto-clear removes old entries.
- Defaults: 5 MB per file and 5 rotated files. Both can be changed in Settings.
- Auto-clear (optional, off by default) removes entries older than a number of days from every log file. It runs when Updainium starts and when the setting changes.

## Settings

All logging settings are in Settings > Advanced settings > Logging.

| Setting | Default | Range |
| --- | --- | --- |
| Per-application logging | On | On/off |
| Max log file size | 5 MB | 1–100 MB |
| Max rotated files | 5 | 1–20 |
| Auto-clear logs | Off | On/off, then 1–365 days |
| Verbosity | Info | Info, Debug, Trace |
| Timezone for timestamps | System timezone | System, or a fixed UTC offset from −12:00 to +14:00 |

Changing the timezone affects new entries only. Existing entries keep their timestamps.

### Verbosity

- **Info**: operation, result, and error message.
- **Debug**: adds versions, update method, download size, duration, and checksum result.
- **Trace**: currently records the same fields as Debug.

## Privacy

- Logs never leave your computer.
- Export is manual. Nothing is sent anywhere.
- You can clear the logs of one application or the global log at any time.

## Log Format

```json
{"timestamp":"2027-01-15T14:30:45.123-05:00","operation":"download","source":"user","appId":"example-app","appName":"Example","installedVersion":null,"availableVersion":"1.1.0","updateMethod":null,"downloadSize":52428800,"downloadDuration":15.5,"checksumValid":true,"result":"success","errorMessage":null,"notes":null,"metadata":null}
```
