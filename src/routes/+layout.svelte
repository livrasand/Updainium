<script lang="ts">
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
      const appWindow = getCurrentWindow();
      void appWindow
        .setBackgroundColor(darkQuery.matches ? "#151217" : "#fff8ff")
        .catch(() => {});
      void appWindow.setTheme(null).catch(() => {});
    };
    syncWindowBackground();
    darkQuery.addEventListener("change", syncWindowBackground);
    return () => darkQuery.removeEventListener("change", syncWindowBackground);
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
  :global(:root) { color-scheme: light; }
  :global(html) { background: #fff8ff; }
  @media (prefers-color-scheme: dark) {
    :global(:root) { color-scheme: dark; }
    :global(html) { background: #151217; }
  }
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
  .snackbar { position: fixed; right: 0; bottom: 24px; left: 0; z-index: 60; display: flex; width: fit-content; max-width: min(560px, calc(100vw - 40px)); max-height: 60vh; align-items: center; gap: 8px; margin: 0 auto; overflow-y: auto; padding: 12px 10px 12px 18px; border-radius: 10px; background: #2f2b36; box-shadow: 0 8px 24px rgb(24 19 32 / 28%); color: #f4f1f8; font: 13px/1.45 "Roboto", "Segoe UI", sans-serif; white-space: pre-line; }
  .snackbar.error { background: #7f2c2c; color: #fff; }
  .snackbar-label { min-width: 0; }
  .snackbar-action { flex: 0 0 auto; padding: 8px 14px; border: 0; border-radius: 7px; background: transparent; color: #d2b7ff; font: inherit; font-size: 12px; font-weight: 650; cursor: pointer; }
  .snackbar.error .snackbar-action { color: #ffe0e0; }
  .snackbar-action:hover { background: rgb(255 255 255 / 10%); }
  .snackbar-action:focus-visible { outline: 2px solid currentColor; outline-offset: 2px; }
</style>
