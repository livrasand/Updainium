# Design

## Components and icons

- UI components come from **Material Web** (`@material/web`), bundled locally. The Tauri CSP does not allow CDN scripts or fonts, so do not load them from esm.run or Google Fonts.
- Icons come from **Material Symbols** (`material-symbols`, self-hosted). Use `<span class="ms">name</span>`, with `slot="icon"` when the icon sits inside an `md-*` button.

## Buttons

Every action in the app uses one of these Material Web buttons. Do not add new button styles.

| Role | Component | Use for |
| --- | --- | --- |
| Primary | `md-filled-button` | The one action that completes a flow: Save, Connect, Confirm, Install |
| Secondary | `md-filled-tonal-button` | Supporting actions: Update all, Export, Create backup, Refresh |
| Outlined | `md-outlined-button` | Alternatives next to a primary action, such as Remove token |
| Text | `md-text-button` | Cancel, Back, Copy, inline or low-priority actions |
| Icon | `md-icon-button` | Icon-only actions. Always set `aria-label` and `data-tooltip` |

Rules:

- At most one primary (`md-filled-button`) per panel or dialog.
- Destructive actions (Remove, Delete) use the destructive variant (`.destructive-md-button`).
- Cancel is always a text button.
- Lists, menus, chips, and segmented controls keep their own components. They are not buttons.
- Use `type="button"` unless the button submits a form.

## Floating action button

- The floating **Add** button on the apps screen is an extended FAB: `md-fab` with `variant="primary"` and a `label`. In selection mode it switches to **Actions** with a `more_horiz` icon.
- Do not use a button for this role. A FAB has an icon and a label, and it is positioned fixed in the bottom-right corner.

## Icon buttons

- Use `md-icon-button` for icon-only actions (back, refresh, edit, delete, open, close, sort). Put the icon in the default slot as a ligature: `<md-icon>edit</md-icon>`. Always set `aria-label` and `data-tooltip`.
- Icon-only buttons are standard (no container). Use `md-filled-icon-button` or `md-filled-tonal-icon-button` only when one icon action needs more emphasis than the rest of its toolbar.
- Use `toggle` with a second `slot="selected"` icon for on/off state, not two separate buttons.
- Icons inside text buttons, filled buttons, and FABs go in `slot="icon"`: `<md-icon slot="icon">download</md-icon>`.
- Decorative icons outside buttons (nav, section headings, hints) keep the `.ms` class.

## Selects

- Use `md-outlined-select` for every choice from a fixed list. Do not use a native `<select>`.
- Put the field's label in the `label` attribute, not in a wrapping `<label>`.
- Each option is `<md-select-option value="..."><div slot="headline">Text</div></md-select-option>`.
- Svelte does not allow `bind:value` on a custom element. Use `value={x}` with an `onchange` that assigns `x = (event.currentTarget as HTMLInputElement).value as typeof x`.

## Switches

- Use `md-switch` for any setting or filter that turns something on or off. Use a checkbox only when the user picks several items from a list.
- Each switch needs an `aria-label`. A wrapping `<label>` does not name a switch in Material Web.
- Read the new state from the switch's `selected` property in `onchange`, and assign it to the variable. Svelte does not allow `bind:checked` on a custom element.

## Visual base (keep this look)

- Every button, FAB, and chip-like action is a full pill: `border-radius: 999px` (100%). The tokens for this live in `src/routes/+layout.svelte`.
- Colors come from the app palette: primary `#705394` (light) / `#d2b7ff` (dark). Secondary buttons are neutral with a thin outline. The FAB uses the pale primary container, as the original Add pill did.
- Typography is the bundled Roboto (`src/assets/fonts/Roboto`), declared in the layout and not in any page, so it renders the same on macOS, Windows and Linux. Do not reference system fonts for UI text.
- Icons are the bundled Material Symbols Outlined font. Do not load fonts or scripts from a CDN: the Tauri CSP blocks them.

## Menus and dialogs

- Sort is an `md-menu` anchored to its icon button (`anchor` + `positioning="popover"`). The current choice is shown with `selected` on the `md-menu-item`. Direction (ascending/descending) sits below a `md-divider`.
- Views and filters is an `md-dialog` with a headline, the views and filter switches as content, and two actions: Reset (text button) and Done (filled button).
- Container colors and radius for menus and dialogs live in `src/routes/+layout.svelte`, so they match the app surfaces.
- Keep `open` one-way from state and sync state back with `closed` or `close`, so Escape and outside clicks update the app.

## Typography

- Typefaces: `--md-ref-typeface-plain` and `--md-ref-typeface-brand` are both bundled Roboto. Code and paths use bundled Roboto Mono. Every `@font-face` lives in `src/routes/+layout.svelte`, so it loads on every route.
- Font stacks use Roboto with a generic `sans-serif` fallback only. No platform-specific fallbacks such as "Segoe UI" or `system-ui`.
- Typescale roles are sized to the app's hierarchy in the layout: display-small 29px (page title), headline-medium 24px (form and settings titles), title-large 20px (app name), title-medium 18px (section headings), title-small 16px, body 14px, label 14px / 500 (buttons).
- Apply roles with the `md-typescale-*` classes. Do not set `font-size` on the same element, because the class wins.

## Color scheme

Colors come from Material Web color roles (`--md-sys-color-*`). Components never use hex values directly. Every role is defined once, in `src/routes/+layout.svelte`, for light and dark mode.

### Theme-driven roles

Each role that reads a `--up-*` variable falls back to the Updainium palette. A theme that sets `--up-*` (see `docs/themes.md`) recolors the app and every Material component, without any code change.

| Material role | Theme variable | Updainium fallback (light / dark) | Used by |
| --- | --- | --- | --- |
| `--md-sys-color-primary` | `--up-accent` | `#705394` / `#d2b7ff` | Filled buttons, text buttons, switches, focus ring |
| `--md-sys-color-on-primary` | `--up-on-accent` | `#fff8ff` / `#151217` | Label and icon on filled buttons |
| `--md-sys-color-error` | `--up-error` | `#b3261e` / `#f2b8b5` | Destructive actions, error states |
| `--md-sys-color-background` | `--up-bg` | `#fff8ff` / `#151217` | Page background |
| `--md-sys-color-on-background` | `--up-text` | `#24212a` / `#f0eaf3` | Primary text |
| `--md-sys-color-surface-container` | `--up-surface` | `#f7f0f8` / `#201d23` | Cards, menus, list surfaces |
| `--md-sys-color-surface-container-high` | `--up-surface-raised` | `#fffaff` / `#252128` | Dialogs, raised menus |
| `--md-sys-color-surface-container-highest` | `--up-surface-muted` | `#eee7f0` / `#302b34` | Chips, muted containers |
| `--md-sys-color-on-surface-variant` | `--up-muted` | `#56515d` / `#c4bbc9` | Secondary text |
| `--md-sys-color-outline` | `--up-subtle` | `#817b87` / `#a29aa8` | Icons, placeholders |
| `--md-sys-color-outline-variant` | `--up-border` | `#e9e0ec` / `#39333d` | Outlined buttons, dividers |

### Fixed roles

These roles have no theme variable. They keep the Updainium look:

- `primary-container` and `on-primary-container` (the pale container behind the FAB): `#e9dcff` / `#503c71` in light, `#503d70` / `#f2e9ff` in dark.
- `secondary`, `secondary-container`, and their `on-*` pairs (tonal buttons): `#ecdcff` with text `#3e2960` in light.
- `tertiary` family and `error-container` family.
- Inverse, scrim, and shadow roles.

### Rules

- Use roles, never hex values, in components. A hard-coded color will not follow a theme.
- Keep each `on-*` role next to its container: text on `primary` uses `on-primary`, text on `surface-container` uses `on-surface`. Check contrast at least 4.5:1 for body text.
- Pick a surface role by elevation, not by look: `surface-container-low` for the page, `surface-container` for cards, `surface-container-high` for dialogs and menus.
- Destructive buttons use `--md-sys-color-error` (see `.destructive-md-button`), not a red value.

## Shape

Updainium follows the Material 3 shape scale. The variables live in `src/routes/+layout.svelte`.

| Token | Value | Use |
| --- | --- | --- |
| `--shape-xs` | 4px | Small tags and inline details |
| `--shape-sm` | 8px | Compact elements |
| `--shape-md` | 12px | Cards, list items, images |
| `--shape-lg` | 16px | Text fields, selects, panels |
| (24px) | 24px | Large surfaces: settings groups, detail cards |
| `--shape-xl` | 28px | Dialogs |
| `--shape-full` | 999px | Buttons, FAB, chips, search bar |

Rules:

- Every control you click is a pill (`999px`): buttons, FAB, icon buttons, the search bar, status indicators. This is Updainium's signature, so do not square off a button.
- Containers use the scale above. Do not introduce new values such as 9px, 18px or 22px.
- Avatars are circles (`50%`), except the large detail icon (20px).

## Form fields

- Text input is `md-outlined-text-field`. Choice from a list is `md-outlined-select`. Both use a 16px outline, so they line up.
- The main "add app" link field is the one pill-shaped field (`class="pill-field"`).
- The field name goes in the `label` attribute. Do not use a placeholder as the label, and do not wrap fields in a `<label>`.
- Svelte does not allow `bind:value` on a custom element. Use `value={x}` with an `oninput` that assigns `x = (event.currentTarget as HTMLInputElement).value as typeof x`.
- Two controls intentionally stay custom: the search bar (a pill that also holds the sort and filter icons) and the update-interval slider (it has labelled stops under the track).

## Status colors

Status indicators use roles, not raw colors. They are defined in the layout.

| Role | Meaning | Source |
| --- | --- | --- |
| `--status-info` | Checking, in progress | `--md-sys-color-primary` |
| `--status-success` | Up to date | `#4f8a67` light, `#91d7ad` dark |
| `--status-error` | Failed, destructive | `--md-sys-color-error` |
| `--status-neutral` | Disabled, ignored | `--md-sys-color-outline` |

## One variable system

The short names used by pages (`--page`, `--surface`, `--surface-raised`, `--surface-muted`, `--text`, `--muted`, `--subtle`, `--border`, `--accent`) are aliases of Material roles, defined once in the layout. Do not redefine them in a page. Use them in new CSS instead of hex values, so dark mode and themes reach every surface.

## Checklist for new UI

1. Buttons are `md-*-button` pills, with one filled button per panel.
2. Icons are Material Symbols, through `md-icon`.
3. Fields are `md-outlined-text-field` or `md-outlined-select` with a `label`.
4. On/off settings are `md-switch` with an `aria-label`.
5. Dialogs are `md-dialog`, menus are `md-menu`.
6. Colors are variables or `--md-sys-color-*`, never hex. Radii come from the shape scale. Type uses `md-typescale-*` classes.
7. Check it in light and dark mode, and with a theme from `docs/themes.md` applied.
