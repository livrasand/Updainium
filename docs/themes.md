# Custom themes and styling

A **theme** is a `.css` file that changes how Updainium looks (colors, surfaces, accents) by overriding CSS variables. Themes are local, optional, and do not require recompiling the app. Use a theme when you want to personalize the interface; use `styles.css` for small tweaks and `init.js` for startup behavior in the WebView.

Updainium includes a custom theme and script system that allows full control over the visual appearance and startup behavior of the application without recompiling the code.

## How it works

The styling and scripting system consists of:

- **Themes directory (`themes/`)**: A folder inside the application's configuration directory holding installable `.css` theme files.
- **Active theme marker (`theme`)**: A file inside the configuration directory containing the name of the currently active theme (for example, `nord.css`).
- **Injectable styles (`styles.css`)**: An optional `.css` file in the configuration directory loaded on startup for user-defined CSS overrides.
- **Init script (`init.js`)**: An optional `.js` file in the configuration directory executed inside the WebView environment when the application launches.

## Configuration locations

| System | Configuration directory |
| --- | --- |
| macOS | `~/Library/Application Support/com.livrasand.updainium` |
| Linux | `~/.config/com.livrasand.updainium` |
| Windows | `%APPDATA%\com.livrasand.updainium` |

Inside this folder, you can create:

- `theme`: A plain text file with the name of the active theme (e.g. `dracula.css`).
- `themes/`: A folder containing `.css` files.
- `styles.css`: Custom CSS rules loaded at startup.
- `init.js`: JavaScript code executed when the app loads.

In development mode (`npm run tauri dev`), Updainium can also read `themes/`, `styles.css`, `theme`, and `init.js` directly from the local project root.

## CSS variables

Updainium uses standard CSS variables for colors, surfaces, and accents. Custom themes can override these variables on `:root` to restyle the interface:

| Variable | Description |
| --- | --- |
| `--up-bg` | Main background color of the window |
| `--up-surface` | Background color for cards, panels, and lists |
| `--up-surface-raised` | Raised elements such as hover cards and dialogs |
| `--up-surface-muted` | Muted surfaces, chips, and sub-elements |
| `--up-text` | Primary body text color |
| `--up-muted` | Secondary or muted text color |
| `--up-subtle` | Subtle text, icons, and placeholder color |
| `--up-border` | Border and divider line color |
| `--up-accent` | Highlight and accent color for buttons and links |

The application automatically aliases `--page`, `--surface`, and other layout variables to these `--up-*` definitions.

### Example theme: `themes/dracula.css`

```css
:root {
  --up-bg: #282a36;
  --up-surface: #343746;
  --up-surface-raised: #44475a;
  --up-surface-muted: #21222c;
  --up-text: #f8f8f2;
  --up-muted: #bfbfbf;
  --up-subtle: #6272a4;
  --up-border: #6272a4;
  --up-accent: #bd93f9;
}
```

## Injectable styles: `styles.css`

If you only want quick tweaks rather than a full theme, create `styles.css` in the configuration directory. This file is injected into the `<head>` on startup after any active theme:

```css
body {
  font-family: monospace;
}

.snackbar {
  border-radius: 4px;
}
```

## Init script: `init.js`

You can place an `init.js` script in the configuration directory to run custom setup code when the application launches. The script runs in the WebView context with access to standard browser APIs.

```js
console.log("Updainium custom init script loaded");
```

## Managing themes

Use the command palette (`Cmd+Shift+P` on macOS, `Ctrl+Shift+P` on Windows/Linux) to manage themes:

- **Install local theme…** (`themes.installLocal`): Pick a `.css` file to copy it into `themes/` and activate it immediately.
- **List installed themes** (`themes.listInstalled`): View all themes currently installed in `themes/` and which one is active.
- **Select theme…** (`themes.select`): Switch to another installed theme from `themes/`.
- **Uninstall theme…** (`themes.uninstall`): Delete an installed theme file from `themes/`.
- **Open styles.css** (`config.openStylesCss`): Open or create `styles.css` in your default text editor.
- **Open init.js** (`config.openInitJs`): Open or create `init.js` in your default text editor.

## Security boundaries

- Themes and init scripts run exclusively in the frontend WebView and do not modify the Rust backend.
- Network requests from providers continue to enforce HTTPS validation and host allowlists.
- GitHub authentication tokens remain securely isolated in the operating system credential store and are never exposed to custom scripts.
- File system access is restricted by Tauri capabilities to the app configuration and theme paths.

## Material Web colors

Updainium's buttons, FABs, switches, menus, dialogs and focus rings read the Material Web color scheme (`--md-sys-color-*`). The application maps those roles to the `--up-*` variables above, so a theme changes the whole interface with the variables below. No Material-specific variables are needed.

| Theme variable | Material role(s) it drives | Notes |
| --- | --- | --- |
| `--up-accent` | `--md-sys-color-primary`, focus ring, text buttons, switches | The main brand color. |
| `--up-on-accent` | `--md-sys-color-on-primary` | Text and icon color on accent buttons. Falls back to `--up-bg`. Set it when `--up-bg` and `--up-accent` do not contrast. |
| `--up-error` | `--md-sys-color-error` | Destructive actions and error states. |
| `--up-bg` | `--md-sys-color-background`, `--md-sys-color-surface` | Window background. |
| `--up-text` | `--md-sys-color-on-background`, `--md-sys-color-on-surface` | Primary text. |
| `--up-surface` | `--md-sys-color-surface-container`, `--md-sys-color-surface-container-low` | Cards, lists, menus. |
| `--up-surface-raised` | `--md-sys-color-surface-container-high` | Dialogs and raised menus. |
| `--up-surface-muted` | `--md-sys-color-surface-container-highest` | Chips and muted containers. |
| `--up-muted` | `--md-sys-color-on-surface-variant` | Secondary text. |
| `--up-subtle` | `--md-sys-color-outline` | Icons and placeholders. |
| `--up-border` | `--md-sys-color-outline-variant` | Outlined buttons and dividers. |

Roles that have no theme variable (the pale FAB container, tonal button colors, tertiary, error container) keep Updainium's defaults. To change one of them, set the Material role on `:root` in your theme file, for example:

```css
:root {
  --md-sys-color-secondary-container: #cfe8e6;
  --md-sys-color-on-secondary-container: #0b2b2b;
}
```

Rules for theme authors:

- Define all `--up-*` variables in the same `:root` block. Missing values fall back to Updainium's palette, which may not match the rest of your theme.
- Keep `--up-on-accent` readable on `--up-accent` (at least 4.5:1 for normal text).
- Keep `--up-text` readable on `--up-bg` and `--up-surface` (at least 4.5:1).
- Test both light and dark system modes. Updainium switches its fallback palette with `prefers-color-scheme`, and your theme overrides it on both.

### Example theme with Material roles: `themes/dracula-material.css`

```css
:root {
  --up-bg: #282a36;
  --up-surface: #343746;
  --up-surface-raised: #44475a;
  --up-surface-muted: #21222c;
  --up-text: #f8f8f2;
  --up-muted: #bfbfbf;
  --up-subtle: #6272a4;
  --up-border: #44475a;
  --up-accent: #bd93f9;
  --up-on-accent: #282a36;
  --up-error: #ff5555;
}
```
