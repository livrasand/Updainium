<script lang="ts">
  import "#lib/litDevMode";
  import { onMount } from "svelte";
  import { fly } from "svelte/transition";
  import type { Snippet } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { setDockVisibility } from "@tauri-apps/api/app";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { open as openFileDialog, confirm as confirmDialog } from "@tauri-apps/plugin-dialog";
  import { copyFile, exists, mkdir, remove, writeTextFile } from "@tauri-apps/plugin-fs";
  import { appConfigDir, BaseDirectory } from "@tauri-apps/api/path";
  import { openPath } from "@tauri-apps/plugin-opener";
  import CommandPalette from "#lib/CommandPalette.svelte";
  import { registerCommand, executeCommand } from "#lib/commands";
  import { listInstalledPlugins, loadUserPlugins } from "#lib/registry";
  import { hideSnackbar, showSnackbar, snackbar } from "#lib/snackbar.svelte";
  import {
    getActiveThemeName,
    initThemeSystem,
    installLocalTheme,
    listInstalledThemes,
    setActiveTheme,
    uninstallTheme,
  } from "#lib/themes";
  import {
    eventToCombo,
    findCommandForKeymap,
    getActiveKeymap,
    initKeymap,
    isEditableTarget,
  } from "#lib/keymap";
  import { getSettings, loadSettings } from "#lib/settings.svelte";
  import { t } from "#lib/i18n";
  import "material-symbols/outlined.css";
  import "@material/web/all.js";
  import { styles as typescaleStyles } from "@material/web/typography/md-typescale-styles.js";
  if (typescaleStyles.styleSheet) document.adoptedStyleSheets.push(typescaleStyles.styleSheet);

  let { children }: { children: Snippet } = $props();
  let copied = $state(false);

  async function copyErrorMessage(): Promise<void> {
    try {
      await navigator.clipboard.writeText(snackbar.message);
      copied = true;
      setTimeout(() => {
        copied = false;
      }, 2000);
    } catch {}
  }

  onMount(() => {
    void initThemeSystem();
  });

  onMount(() => {
    const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
    const syncWindowBackground = () => {
      const dark = document.documentElement.classList.contains("dark");
      const appWindow = getCurrentWindow();
      void appWindow.setBackgroundColor(dark ? "#151217" : "#fff8ff").catch(() => {});
      void appWindow.setTheme(null).catch(() => {});
    };
    // The WebView's prefers-color-scheme only follows the desktop on
    // environments that implement the xdg-desktop-portal color scheme, so the
    // backend reports the real system appearance and we drive it from here.
    document.documentElement.classList.toggle("dark", darkQuery.matches);
    const syncSystemTheme = async () => {
      let appearance: string | null = null;
      try {
        appearance = await invoke<string | null>("get_system_appearance");
      } catch {}
      if (appearance !== "dark" && appearance !== "light") {
        appearance = darkQuery.matches ? "dark" : "light";
      }
      document.documentElement.classList.toggle("dark", appearance === "dark");
      syncWindowBackground();
    };
    void syncSystemTheme();
    darkQuery.addEventListener("change", syncSystemTheme);
    window.addEventListener("focus", syncSystemTheme);
    return () => {
      darkQuery.removeEventListener("change", syncSystemTheme);
      window.removeEventListener("focus", syncSystemTheme);
    };
  });

  onMount(() => {
    const window = getCurrentWindow();
    let unlisten: (() => void) | undefined;
    let disposed = false;
    let trayAvailable = true;

    void loadSettings()
      .then(() => invoke<{ tray: boolean }>("get_host_capabilities").catch(() => null))
      .then((capabilities) => {
        if (capabilities) trayAvailable = capabilities.tray;
        if (!trayAvailable) return;
        return invoke("set_background_mode", {
          enabled: getSettings().backgroundEnabled,
        }).catch((error: unknown) => {
          showSnackbar(
            t("errors.couldNotApplyBackgroundSettings", { error: error instanceof Error ? error.message : String(error) }),
            6000,
            "error",
          );
        });
      });

    void window
      .onCloseRequested((event) => {
        if (getSettings().backgroundEnabled && trayAvailable) {
          event.preventDefault();
          void setDockVisibility(false);
          void window.hide();
        }
      })
      .then((stopListening) => {
        if (disposed) stopListening();
        else unlisten = stopListening;
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  onMount(() => {
    function onWindowKeydown(event: KeyboardEvent): void {
      if (isEditableTarget(event.target)) return;
      const command = findCommandForKeymap(getActiveKeymap(), eventToCombo(event));
      if (!command) return;
      event.preventDefault();
      void executeCommand(command).catch(() => {});
    }
    window.addEventListener("keydown", onWindowKeydown);
    void initKeymap();
    return () => window.removeEventListener("keydown", onWindowKeydown);
  });

  onMount(() => {
    const disposers = [
      registerCommand({
        id: "plugins.installLocal",
        title: t("commands.plugins.installLocal"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "add", "js"],
        run: installLocalPlugin,
      }),
      registerCommand({
        id: "plugins.listInstalled",
        title: t("commands.plugins.listInstalled"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "installed", "show"],
        run: listPlugins,
      }),
      registerCommand({
        id: "plugins.uninstall",
        title: t("commands.plugins.uninstall"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "remove", "delete"],
        run: uninstallPlugin,
      }),
      registerCommand({
        id: "themes.installLocal",
        title: t("commands.themes.installLocal"),
        category: t("commands.themes.category"),
        keywords: ["theme", "css", "style", "install"],
        run: installThemeHandler,
      }),
      registerCommand({
        id: "themes.listInstalled",
        title: t("commands.themes.listInstalled"),
        category: t("commands.themes.category"),
        keywords: ["theme", "installed", "show", "css"],
        run: listThemesHandler,
      }),
      registerCommand({
        id: "themes.select",
        title: t("commands.themes.select"),
        category: t("commands.themes.category"),
        keywords: ["theme", "switch", "active", "apply"],
        run: selectThemeHandler,
      }),
      registerCommand({
        id: "themes.uninstall",
        title: t("commands.themes.uninstall"),
        category: t("commands.themes.category"),
        keywords: ["theme", "remove", "delete"],
        run: uninstallThemeHandler,
      }),
      registerCommand({
        id: "config.openSettingsJson",
        title: t("commands.config.openSettingsJson"),
        category: t("commands.config.category"),
        keywords: ["config", "json", "raw"],
        run: () => openConfigFile("settings.json"),
      }),
      registerCommand({
        id: "config.openKeymapJson",
        title: t("commands.config.openKeymapJson"),
        category: t("commands.config.category"),
        keywords: ["config", "json", "shortcuts", "raw"],
        run: () => openConfigFile("keymap.json"),
      }),
      registerCommand({
        id: "config.openStylesCss",
        title: t("commands.config.openStylesCss"),
        category: t("commands.config.category"),
        keywords: ["styles", "css", "custom", "theme"],
        run: () => openConfigFile("styles.css"),
      }),
      registerCommand({
        id: "config.openInitJs",
        title: t("commands.config.openInitJs"),
        category: t("commands.config.category"),
        keywords: ["init", "js", "script", "startup"],
        run: () => openConfigFile("init.js"),
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });

  async function openConfigFile(
    name: "settings.json" | "keymap.json" | "styles.css" | "init.js" | "theme",
  ): Promise<void> {
    const dir = await appConfigDir();
    const filePath = `${dir}/${name}`;
    if (!(await exists(filePath))) {
      await mkdir(dir, { recursive: true });
      await writeTextFile(filePath, name.endsWith(".json") ? "{}" : "");
    }
    await invoke("open_in_editor", { path: filePath }).catch(() => openPath(filePath));
  }

  async function listPlugins(): Promise<void> {
    const plugins = await listInstalledPlugins();
    showSnackbar(
      plugins.length
        ? t("plugins.installedList", { list: plugins.join("\n") })
        : t("plugins.noneInstalled"),
      10000,
    );
  }

  async function uninstallPlugin(): Promise<void> {
    const plugins = await listInstalledPlugins();
    if (!plugins.length) {
      showSnackbar(t("plugins.noneInstalled"));
      return;
    }

    const configDirectory = await appConfigDir();
    const pluginDirectory = `${configDirectory.replace(/[\\/]+$/, "")}/plugins`;
    const selected = await openFileDialog({
      defaultPath: pluginDirectory,
      multiple: false,
      filters: [{ name: t("plugins.filters.installedJs"), extensions: ["js"] }],
    });
    if (!selected || Array.isArray(selected)) return;

    const selectedPath = selected.replace(/\\/g, "/");
    const pluginPathPrefix = `${pluginDirectory.replace(/\\/g, "/")}/`;
    const name = selectedPath.startsWith(pluginPathPrefix)
      ? selectedPath.slice(pluginPathPrefix.length)
      : "";
    if (!name || name.includes("/") || !plugins.includes(name)) {
      throw new Error(t("plugins.chooseFromFolder"));
    }
    if (!(await confirmDialog(t("plugins.uninstallConfirm", { name })))) return;

    await remove(`plugins/${name}`, { baseDir: BaseDirectory.AppConfig });
    await loadUserPlugins();
    showSnackbar(t("plugins.uninstalled", { name }));
  }

  async function installLocalPlugin(): Promise<void> {
    const selected = await openFileDialog({
      multiple: false,
      filters: [{ name: t("plugins.filters.js"), extensions: ["js"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    const name = selected.split(/[\\/]/).pop();
    if (!name) throw new Error(t("plugins.chooseJsFile"));
    await mkdir("plugins", { baseDir: BaseDirectory.AppConfig, recursive: true });
    await copyFile(selected, `plugins/${name}`, { toPathBaseDir: BaseDirectory.AppConfig });
    await loadUserPlugins();
    showSnackbar(t("plugins.installedAndLoaded", { name }));
  }

  async function installThemeHandler(): Promise<void> {
    const selected = await openFileDialog({
      multiple: false,
      filters: [{ name: t("themes.filters.css"), extensions: ["css"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    const name = await installLocalTheme(selected);
    showSnackbar(t("themes.installedAndApplied", { name }));
  }

  async function listThemesHandler(): Promise<void> {
    const themes = await listInstalledThemes();
    const active = await getActiveThemeName();
    const message = themes.length
      ? t("themes.installedList", {
          list: themes
            .map((theme) => (theme === active ? `${theme} ${t("themes.activeSuffix")}` : theme))
            .join("\n"),
        })
      : t("themes.noneInstalled");
    showSnackbar(message, 10000);
  }

  async function selectThemeHandler(): Promise<void> {
    const themes = await listInstalledThemes();
    if (!themes.length) {
      showSnackbar(t("themes.installFirst"));
      return;
    }
    const configDirectory = await appConfigDir();
    const themeDirectory = `${configDirectory.replace(/[\\/]+$/, "")}/themes`;
    const selected = await openFileDialog({
      defaultPath: themeDirectory,
      multiple: false,
      filters: [{ name: t("themes.filters.css"), extensions: ["css"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    const name = selected.split(/[\\/]/).pop();
    if (!name || !themes.includes(name)) {
      throw new Error(t("themes.chooseFromFolder"));
    }
    await setActiveTheme(name);
    showSnackbar(t("themes.activeSet", { name }));
  }

  async function uninstallThemeHandler(): Promise<void> {
    const themes = await listInstalledThemes();
    if (!themes.length) {
      showSnackbar(t("themes.noneInstalled"));
      return;
    }

    const configDirectory = await appConfigDir();
    const themeDirectory = `${configDirectory.replace(/[\\/]+$/, "")}/themes`;
    const selected = await openFileDialog({
      defaultPath: themeDirectory,
      multiple: false,
      filters: [{ name: t("themes.filters.css"), extensions: ["css"] }],
    });
    if (!selected || Array.isArray(selected)) return;

    const selectedPath = selected.replace(/\\/g, "/");
    const themePathPrefix = `${themeDirectory.replace(/\\/g, "/")}/`;
    const name = selectedPath.startsWith(themePathPrefix)
      ? selectedPath.slice(themePathPrefix.length)
      : "";
    if (!name || name.includes("/") || !themes.includes(name)) {
      throw new Error(t("themes.chooseFromFolder"));
    }
    if (!(await confirmDialog(t("themes.uninstallConfirm", { name })))) return;

    await uninstallTheme(name);
    showSnackbar(t("themes.uninstalled", { name }));
  }

  type TooltipState = { text: string; x: number; y: number; flipped: boolean };
  let tooltip = $state<TooltipState | null>(null);
  let tooltipTarget: HTMLElement | null = null;
  let tooltipTimer: ReturnType<typeof setTimeout> | undefined;

  function tooltipOwner(node: EventTarget | null): HTMLElement | null {
    return node instanceof Element ? (node.closest("[data-tooltip]") as HTMLElement | null) : null;
  }

  function showTooltip(target: HTMLElement): void {
    clearTimeout(tooltipTimer);
    tooltipTarget = target;
    tooltipTimer = setTimeout(() => {
      const text = target.getAttribute("data-tooltip");
      if (!text || tooltipTarget !== target || !target.isConnected) return;
      const rect = target.getBoundingClientRect();
      const margin = 60;
      const x = Math.min(Math.max(rect.left + rect.width / 2, margin), window.innerWidth - margin);
      const flipped = rect.bottom + 40 > window.innerHeight;
      tooltip = { text, x, y: flipped ? rect.top - 6 : rect.bottom + 6, flipped };
    }, 300);
  }

  function hideTooltip(): void {
    clearTimeout(tooltipTimer);
    tooltipTarget = null;
    tooltip = null;
  }

  function onTooltipEnter(event: MouseEvent | FocusEvent): void {
    const owner = tooltipOwner(event.target);
    if (owner && owner !== tooltipTarget) showTooltip(owner);
  }

  function onTooltipLeave(event: MouseEvent | FocusEvent): void {
    const owner = tooltipOwner(event.target);
    if (!owner) return;
    const next = (event as MouseEvent).relatedTarget as Node | null;
    if (next && owner.contains(next)) return;
    hideTooltip();
  }
</script>

{@render children()}
<svelte:window
  onmouseover={onTooltipEnter}
  onmouseout={onTooltipLeave}
  onfocusin={onTooltipEnter}
  onfocusout={onTooltipLeave}
  onmousedown={hideTooltip}
  onkeydown={hideTooltip}
  onscroll={hideTooltip}
  onresize={hideTooltip}
/>
{#if tooltip}
  <div
    class="app-tooltip"
    class:flipped={tooltip.flipped}
    role="tooltip"
    style="left: {tooltip.x}px; top: {tooltip.y}px;"
  >{tooltip.text}</div>
{/if}
<CommandPalette />
{#if snackbar.open}
  <div
    class="snackbar"
    class:error={snackbar.kind === "error"}
    role={snackbar.kind === "error" ? "alert" : "status"}
    aria-live={snackbar.kind === "error" ? "assertive" : "polite"}
    aria-atomic="true"
    transition:fly={{ y: 16, duration: 200 }}
  >
    <span class="snackbar-label">{snackbar.message}</span>
    {#if snackbar.kind === "error"}
      <button class="snackbar-action" type="button" onclick={copyErrorMessage}>
        {copied ? t("actions.copied") : t("actions.copy")}
      </button>
    {/if}
    <button class="snackbar-action" type="button" onclick={hideSnackbar}>{t("actions.dismiss")}</button>
  </div>
{/if}

<style>
  @font-face {
    font-family: "Roboto Mono";
    font-style: normal;
    font-weight: 100 700;
    font-display: swap;
    src: url("../assets/fonts/Roboto_Mono/RobotoMono-VariableFont_wght.ttf") format("truetype");
  }
  @font-face {
    font-family: "Roboto Mono";
    font-style: italic;
    font-weight: 100 700;
    font-display: swap;
    src: url("../assets/fonts/Roboto_Mono/RobotoMono-Italic-VariableFont_wght.ttf") format("truetype");
  }
  @font-face {
    font-family: "Roboto";
    font-style: normal;
    font-weight: 100 900;
    font-display: swap;
    src: url("../assets/fonts/Roboto/Roboto-VariableFont_wdth,wght.ttf") format("truetype");
  }
  @font-face {
    font-family: "Roboto";
    font-style: italic;
    font-weight: 100 900;
    font-display: swap;
    src: url("../assets/fonts/Roboto/Roboto-Italic-VariableFont_wdth,wght.ttf") format("truetype");
  }
  :global(.ms) {
    font-family: "Material Symbols Outlined";
    font-weight: normal;
    font-style: normal;
    font-size: 20px;
    line-height: 1;
    letter-spacing: normal;
    text-transform: none;
    display: inline-block;
    white-space: nowrap;
    word-wrap: normal;
    direction: ltr;
    -webkit-font-smoothing: antialiased;
    font-feature-settings: "liga";
    font-variation-settings: "FILL" 0, "wght" 400, "GRAD" 0, "opsz" 24;
    flex: 0 0 auto;
    user-select: none;
  }
  :global(.ms.filled) { font-variation-settings: "FILL" 1, "wght" 400, "GRAD" 0, "opsz" 24; }

  :global(:root) { color-scheme: light; }
  :global(html) { background: #fff8ff; }
  :global(html.dark) { color-scheme: dark; background: #151217; }
  .app-tooltip {
    position: fixed;
    z-index: 2147483000;
    transform: translateX(-50%);
    padding: 6px 10px;
    border-radius: 6px;
    background: #3b3940;
    color: #fff;
    font-size: 12px;
    font-weight: 500;
    line-height: 1.2;
    white-space: nowrap;
    pointer-events: none;
    box-shadow: 0 2px 8px rgb(0 0 0 / 25%);
    animation: app-tooltip-in 0.15s ease;
  }
  .app-tooltip.flipped { transform: translate(-50%, -100%); }
  @keyframes app-tooltip-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  .snackbar { position: fixed; right: 0; bottom: 24px; left: 0; z-index: 60; display: flex; width: fit-content; max-width: min(560px, calc(100vw - 40px)); max-height: 60vh; align-items: center; gap: 8px; margin: 0 auto; overflow-y: auto; padding: 12px 10px 12px 18px; border-radius: 10px; background: #2f2b36; box-shadow: 0 8px 24px rgb(24 19 32 / 28%); color: #f4f1f8; font: 13px/1.45 "Roboto", sans-serif; white-space: pre-line; }
  .snackbar.error { background: #7f2c2c; color: #fff; }
  .snackbar-label { min-width: 0; }
  .snackbar-action { flex: 0 0 auto; padding: 8px 14px; border: 0; border-radius: 7px; background: transparent; color: #d2b7ff; font: inherit; font-size: 12px; font-weight: 650; cursor: pointer; }
  .snackbar.error .snackbar-action { color: #ffe0e0; }
  .snackbar-action:hover { background: rgb(255 255 255 / 10%); }
  .snackbar-action:focus-visible { outline: 2px solid currentColor; outline-offset: 2px; }

  :global(:root) {
    --md-sys-color-primary: var(--up-accent, #705394);
    --md-sys-color-on-primary: var(--up-on-accent, var(--up-bg, #fff8ff));
    --md-sys-color-primary-container: #e9dcff;
    --md-sys-color-on-primary-container: #503c71;
    --md-sys-color-secondary: #635b70;
    --md-sys-color-on-secondary: #ffffff;
    --md-sys-color-secondary-container: #ecdcff;
    --md-sys-color-on-secondary-container: #3e2960;
    --md-sys-color-tertiary: #7d5260;
    --md-sys-color-on-tertiary: #ffffff;
    --md-sys-color-tertiary-container: #ffd8e4;
    --md-sys-color-on-tertiary-container: #31111d;
    --md-sys-color-error: var(--up-error, #b3261e);
    --md-sys-color-on-error: #ffffff;
    --md-sys-color-error-container: #f9dedc;
    --md-sys-color-on-error-container: #410e0b;

    --md-sys-color-background: var(--up-bg, #fff8ff);
    --md-sys-color-on-background: var(--up-text, #24212a);
    --md-sys-color-surface: var(--up-bg, #fff8ff);
    --md-sys-color-surface-bright: #fff8ff;
    --md-sys-color-surface-dim: #e4d9e6;
    --md-sys-color-surface-container-lowest: #ffffff;
    --md-sys-color-surface-container-low: var(--up-surface, #f7f0f8);
    --md-sys-color-surface-container: var(--up-surface, #f7f0f8);
    --md-sys-color-surface-container-high: var(--up-surface-raised, #fffaff);
    --md-sys-color-surface-container-highest: var(--up-surface-muted, #eee7f0);
    --md-sys-color-surface-variant: #e7e0ec;
    --md-sys-color-on-surface: var(--up-text, #24212a);
    --md-sys-color-on-surface-variant: var(--up-muted, #56515d);
    --md-sys-color-outline: var(--up-subtle, #817b87);
    --md-sys-color-outline-variant: var(--up-border, #e9e0ec);
    --md-sys-color-inverse-surface: #322f35;
    --md-sys-color-inverse-on-surface: #f5eff7;
    --md-sys-color-inverse-primary: #d2b7ff;
    --md-sys-color-scrim: #000000;
    --md-sys-color-shadow: #000000;

    --md-ref-typeface-brand: "Roboto", sans-serif;
    --md-ref-typeface-plain: "Roboto", sans-serif;

    --md-filled-button-container-shape: 999px;
    --md-filled-tonal-button-container-shape: 999px;
    --md-outlined-button-container-shape: 999px;
    --md-text-button-container-shape: 999px;
    --md-elevated-button-container-shape: 999px;
    --md-fab-container-shape: 999px;
    --md-fab-small-container-shape: 999px;
    --md-fab-large-container-shape: 999px;
    --md-dialog-container-shape: 28px;
    --md-menu-container-shape: 16px;

    --md-filled-button-label-text-weight: 500;
    --md-filled-tonal-button-label-text-weight: 500;
    --md-outlined-button-label-text-weight: 500;
    --md-text-button-label-text-weight: 500;
    --md-filled-button-leading-space: 20px;
    --md-filled-button-trailing-space: 20px;
    --md-filled-button-with-leading-icon-leading-space: 16px;
    --md-filled-button-with-leading-icon-trailing-space: 20px;
    --md-filled-tonal-button-leading-space: 20px;
    --md-filled-tonal-button-trailing-space: 20px;
    --md-filled-tonal-button-with-leading-icon-leading-space: 16px;
    --md-filled-tonal-button-with-leading-icon-trailing-space: 20px;
    --md-outlined-button-leading-space: 20px;
    --md-outlined-button-trailing-space: 20px;
    --md-outlined-button-with-leading-icon-leading-space: 16px;
    --md-outlined-button-with-leading-icon-trailing-space: 20px;
    --md-text-button-leading-space: 12px;
    --md-text-button-trailing-space: 12px;

    --md-filled-button-container-color: var(--md-sys-color-primary);
    --md-filled-button-label-text-color: var(--md-sys-color-on-primary);
    --md-filled-button-icon-color: var(--md-sys-color-on-primary);
    --md-filled-tonal-button-container-color: var(--md-sys-color-secondary-container);
    --md-filled-tonal-button-label-text-color: var(--md-sys-color-on-secondary-container);
    --md-filled-tonal-button-icon-color: var(--md-sys-color-on-secondary-container);
    --md-outlined-button-outline-color: var(--md-sys-color-outline);
    --md-outlined-button-outline-width: 1px;
    --md-outlined-button-label-text-color: var(--md-sys-color-on-surface);
    --md-outlined-button-icon-color: var(--md-sys-color-on-surface);
    --md-text-button-label-text-color: var(--md-sys-color-primary);
    --md-text-button-icon-color: var(--md-sys-color-primary);
    --md-fab-primary-container-color: var(--md-sys-color-primary-container);
    --md-fab-primary-icon-color: var(--md-sys-color-on-primary-container);
    --md-fab-primary-label-text-color: var(--md-sys-color-on-primary-container);
    --md-dialog-container-color: var(--md-sys-color-surface-container-high);
    --md-menu-container-color: var(--md-sys-color-surface-container-high);
    --md-focus-ring-color: var(--md-sys-color-primary);
  }
  :global(html.dark) {
    --md-sys-color-primary: var(--up-accent, #d2b7ff);
      --md-sys-color-on-primary: var(--up-on-accent, var(--up-bg, #151217));
      --md-sys-color-primary-container: #503d70;
      --md-sys-color-on-primary-container: #f2e9ff;
      --md-sys-color-secondary: #cbc2db;
      --md-sys-color-on-secondary: #332d41;
      --md-sys-color-secondary-container: #3e2960;
      --md-sys-color-on-secondary-container: #d9bfff;
      --md-sys-color-tertiary: #efb8c8;
      --md-sys-color-on-tertiary: #492532;
      --md-sys-color-tertiary-container: #633b48;
      --md-sys-color-on-tertiary-container: #ffd8e4;
      --md-sys-color-error: var(--up-error, #f2b8b5);
      --md-sys-color-on-error: #601410;
      --md-sys-color-error-container: #8c1d18;
      --md-sys-color-on-error-container: #f9dedc;

      --md-sys-color-background: var(--up-bg, #151217);
      --md-sys-color-on-background: var(--up-text, #f0eaf3);
      --md-sys-color-surface: var(--up-bg, #151217);
      --md-sys-color-surface-bright: #3b383e;
      --md-sys-color-surface-dim: #151217;
      --md-sys-color-surface-container-lowest: #0f0d13;
      --md-sys-color-surface-container-low: var(--up-surface, #201d23);
      --md-sys-color-surface-container: var(--up-surface, #201d23);
      --md-sys-color-surface-container-high: var(--up-surface-raised, #252128);
      --md-sys-color-surface-container-highest: var(--up-surface-muted, #302b34);
      --md-sys-color-surface-variant: #4a4458;
      --md-sys-color-on-surface: var(--up-text, #f0eaf3);
      --md-sys-color-on-surface-variant: var(--up-muted, #c4bbc9);
      --md-sys-color-outline: var(--up-subtle, #a29aa8);
      --md-sys-color-outline-variant: var(--up-border, #39333d);
      --md-sys-color-inverse-surface: #e6e1e5;
      --md-sys-color-inverse-on-surface: #322f35;
      --md-sys-color-inverse-primary: #705394;
  }
  :global(md-icon-button) { --md-icon-button-icon-color: var(--md-sys-color-primary); }

  :global(:root) {
    --page: var(--md-sys-color-background);
    --surface: var(--md-sys-color-surface-container);
    --surface-raised: var(--md-sys-color-surface-container-high);
    --surface-muted: var(--md-sys-color-surface-container-highest);
    --text: var(--md-sys-color-on-surface);
    --muted: var(--md-sys-color-on-surface-variant);
    --subtle: var(--md-sys-color-outline);
    --border: var(--md-sys-color-outline-variant);
    --accent: var(--md-sys-color-primary);
    --accent-strong: #60427f;
    --shape-xs: 4px;
    --shape-sm: 8px;
    --shape-md: 12px;
    --shape-lg: 16px;
    --shape-xl: 28px;
    --shape-full: 999px;
    --status-info: var(--md-sys-color-primary);
    --status-neutral: var(--md-sys-color-outline);
    --status-error: var(--md-sys-color-error);
    --status-success: #4f8a67;
  }
  :global(html.dark) { --accent-strong: #c5a6fb; --status-success: #91d7ad; }
  :global(:root) {
    --md-outlined-text-field-container-shape: 16px;
    --md-outlined-select-text-field-container-shape: 16px;
    --md-outlined-text-field-outline-color: var(--md-sys-color-outline);
    --md-outlined-select-text-field-outline-color: var(--md-sys-color-outline);
  }
  :global(md-outlined-text-field), :global(md-outlined-select) { width: 100%; }
  :global(md-outlined-text-field.pill-field) { --md-outlined-text-field-container-shape: 28px; }
  :global(:root) {
    --md-sys-typescale-display-small-size: 29px;
    --md-sys-typescale-display-small-line-height: 36px;
    --md-sys-typescale-display-small-weight: 600;
    --md-sys-typescale-headline-medium-size: 24px;
    --md-sys-typescale-headline-medium-line-height: 32px;
    --md-sys-typescale-headline-medium-weight: 600;
    --md-sys-typescale-title-large-size: 20px;
    --md-sys-typescale-title-large-line-height: 28px;
    --md-sys-typescale-title-large-weight: 600;
    --md-sys-typescale-title-medium-size: 18px;
    --md-sys-typescale-title-medium-line-height: 24px;
    --md-sys-typescale-title-medium-weight: 500;
    --md-sys-typescale-title-small-size: 16px;
    --md-sys-typescale-title-small-line-height: 24px;
    --md-sys-typescale-title-small-weight: 500;
    --md-sys-typescale-body-medium-size: 14px;
    --md-sys-typescale-body-medium-line-height: 20px;
    --md-sys-typescale-label-large-size: 14px;
    --md-sys-typescale-label-large-line-height: 20px;
    --md-sys-typescale-label-large-weight: 500;
  }
  :global(:root) {
    --md-dialog-container-color: var(--md-sys-color-surface-container-high);
    --md-dialog-container-shape: 28px;
    --md-menu-container-color: var(--md-sys-color-surface-container-high);
    --md-menu-container-shape: 16px;
  }
</style>
