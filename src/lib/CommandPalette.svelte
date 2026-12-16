<script lang="ts">
  import { onMount } from "svelte";
  import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
  import { copyFile, mkdir, remove } from "@tauri-apps/plugin-fs";
  import { BaseDirectory } from "@tauri-apps/api/path";
  import { executeCommand, findCommands, registerCommand, type Command } from "./commands";
  import { listInstalledPlugins, loadUserPlugins } from "./registry";
  import {
    getActiveThemeName,
    installLocalTheme,
    listInstalledThemes,
    setActiveTheme,
    uninstallTheme,
  } from "./themes";
  import { showSnackbar } from "./snackbar.svelte";
  import { t } from "./i18n.ts";

  type View = "commands" | "plugins" | "themes";

  const BASIC_COMMAND_IDS = [
    "app.add",
    "app.checkAll",
    "settings.open",
    "plugins.manage",
    "themes.manage",
  ];

  let open = $state(false);
  let view = $state<View>("commands");
  let query = $state("");
  let selected = $state(0);
  let input = $state<HTMLInputElement>();
  let showAdvancedCommands = $state(false);
  let plugins = $state<string[]>([]);
  let pluginsLoading = $state(false);
  let pluginBusy = $state<string | null>(null);
  let pendingUninstall = $state<string | null>(null);
  let themes = $state<string[]>([]);
  let activeTheme = $state<string | null>(null);
  let themesLoading = $state(false);
  let themeBusy = $state<string | null>(null);
  let pendingThemeUninstall = $state<string | null>(null);

  const matchedCommands = $derived(findCommands(query));
  const basicCommands = $derived(
    BASIC_COMMAND_IDS.map((id) => matchedCommands.find((command) => command.id === id)).filter(
      (command): command is Command => Boolean(command),
    ),
  );
  const advancedCommands = $derived(
    matchedCommands.filter((command) => !BASIC_COMMAND_IDS.includes(command.id)),
  );
  const commands = $derived(
    query.trim() || showAdvancedCommands
      ? [...basicCommands, ...advancedCommands]
      : basicCommands,
  );
  const basicEnd = $derived(basicCommands.length);
  const filteredPlugins = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return plugins;
    return plugins.filter((name) => name.toLowerCase().includes(q));
  });
  const filteredThemes = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return themes;
    return themes.filter((name) => name.toLowerCase().includes(q));
  });

  async function refreshPlugins(): Promise<void> {
    pluginsLoading = true;
    try {
      plugins = await listInstalledPlugins();
    } finally {
      pluginsLoading = false;
    }
  }

  async function refreshThemes(): Promise<void> {
    themesLoading = true;
    try {
      [themes, activeTheme] = await Promise.all([listInstalledThemes(), getActiveThemeName()]);
    } finally {
      themesLoading = false;
    }
  }

  function openPalette(nextView: View = "commands"): void {
    view = nextView;
    query = "";
    selected = 0;
    if (nextView === "commands") showAdvancedCommands = false;
    pendingUninstall = null;
    pendingThemeUninstall = null;
    open = true;
    if (nextView === "plugins") void refreshPlugins();
    if (nextView === "themes") void refreshThemes();
  }

  function closePalette(): void {
    open = false;
    pendingUninstall = null;
    pendingThemeUninstall = null;
  }

  function togglePalette(): void {
    if (open) closePalette();
    else openPalette("commands");
  }

  function openManager(nextView: "plugins" | "themes"): void {
    if (open && view === nextView) {
      query = "";
      selected = 0;
      if (nextView === "plugins") void refreshPlugins();
      else void refreshThemes();
      return;
    }
    openPalette(nextView);
  }

  function openPluginsManager(): void {
    openManager("plugins");
  }

  function openThemesManager(): void {
    openManager("themes");
  }

  function toggleAdvancedCommands(): void {
    showAdvancedCommands = !showAdvancedCommands;
    selected = 0;
  }

  async function runCommand(command: Command): Promise<void> {
    if (!command) return;
    closePalette();
    try {
      await executeCommand(command.id);
    } catch (cause) {
      showSnackbar(cause instanceof Error ? cause.message : String(cause), 6000, "error");
    }
  }

  async function installPlugin(): Promise<void> {
    try {
      const selectedFile = await openFileDialog({
        multiple: false,
        filters: [{ name: t("plugins.filters.js"), extensions: ["js"] }],
      });
      if (!selectedFile || Array.isArray(selectedFile)) return;
      const name = selectedFile.split(/[\\/]/).pop();
      if (!name) throw new Error(t("plugins.chooseJsFile"));
      pluginBusy = name;
      await mkdir("plugins", { baseDir: BaseDirectory.AppConfig, recursive: true });
      await copyFile(selectedFile, `plugins/${name}`, { toPathBaseDir: BaseDirectory.AppConfig });
      await loadUserPlugins();
      await refreshPlugins();
      showSnackbar(t("plugins.installedAndLoaded", { name }));
    } catch (cause) {
      showSnackbar(cause instanceof Error ? cause.message : String(cause), 6000, "error");
    } finally {
      pluginBusy = null;
    }
  }

  function requestUninstall(name: string): void {
    pendingUninstall = name;
  }

  function cancelUninstall(): void {
    pendingUninstall = null;
  }

  async function confirmUninstall(name: string): Promise<void> {
    try {
      pluginBusy = name;
      await remove(`plugins/${name}`, { baseDir: BaseDirectory.AppConfig });
      await loadUserPlugins();
      pendingUninstall = null;
      await refreshPlugins();
      showSnackbar(t("plugins.uninstalled", { name }));
      if (selected >= filteredPlugins.length) selected = Math.max(0, filteredPlugins.length - 1);
    } catch (cause) {
      showSnackbar(cause instanceof Error ? cause.message : String(cause), 6000, "error");
    } finally {
      pluginBusy = null;
    }
  }

  async function installTheme(): Promise<void> {
    try {
      const selectedFile = await openFileDialog({
        multiple: false,
        filters: [{ name: t("themes.filters.css"), extensions: ["css"] }],
      });
      if (!selectedFile || Array.isArray(selectedFile)) return;
      themeBusy = selectedFile;
      const name = await installLocalTheme(selectedFile);
      await refreshThemes();
      showSnackbar(t("themes.installedAndApplied", { name }));
    } catch (cause) {
      showSnackbar(cause instanceof Error ? cause.message : String(cause), 6000, "error");
    } finally {
      themeBusy = null;
    }
  }

  async function applyTheme(name: string): Promise<void> {
    try {
      themeBusy = name;
      await setActiveTheme(name);
      activeTheme = name;
      showSnackbar(t("themes.activeSet", { name }));
    } catch (cause) {
      showSnackbar(cause instanceof Error ? cause.message : String(cause), 6000, "error");
    } finally {
      themeBusy = null;
    }
  }

  async function resetTheme(): Promise<void> {
    try {
      await setActiveTheme(null);
      activeTheme = null;
      showSnackbar(t("themes.resetToDefault"));
    } catch (cause) {
      showSnackbar(cause instanceof Error ? cause.message : String(cause), 6000, "error");
    }
  }

  function requestThemeUninstall(name: string): void {
    pendingThemeUninstall = name;
  }

  function cancelThemeUninstall(): void {
    pendingThemeUninstall = null;
  }

  async function confirmThemeUninstall(name: string): Promise<void> {
    try {
      themeBusy = name;
      await uninstallTheme(name);
      pendingThemeUninstall = null;
      await refreshThemes();
      showSnackbar(t("themes.uninstalled", { name }));
      if (selected >= filteredThemes.length) selected = Math.max(0, filteredThemes.length - 1);
    } catch (cause) {
      showSnackbar(cause instanceof Error ? cause.message : String(cause), 6000, "error");
    } finally {
      themeBusy = null;
    }
  }

  function focusInput(): void {
    requestAnimationFrame(() => input?.focus());
  }

  function goBackToCommands(): void {
    view = "commands";
    query = "";
    selected = 0;
    pendingUninstall = null;
    pendingThemeUninstall = null;
    focusInput();
  }

  function commandIcon(id: string): string {
    if (id === "app.add") return "add_circle";
    if (id === "app.checkAll") return "sync";
    if (id === "settings.open") return "settings";
    if (id === "plugins.manage") return "extension";
    if (id === "themes.manage") return "palette";
    if (id.startsWith("config.")) return "code";
    if (id.startsWith("source.")) return "apps";
    if (id.startsWith("themes.")) return "palette";
    if (id.startsWith("plugins.")) return "extension";
    if (id.startsWith("settings.")) return "settings";
    return "bolt";
  }

  function commandDescription(id: string): string {
    const key = `commandPalette.descriptions.${id.replaceAll(".", "_")}`;
    const value = t(key);
    return value === key ? t("commandPalette.defaultDescription") : value;
  }

  function onInput(): void {
    selected = 0;
    pendingUninstall = null;
    pendingThemeUninstall = null;
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      if (pendingUninstall) {
        pendingUninstall = null;
        return;
      }
      if (pendingThemeUninstall) {
        pendingThemeUninstall = null;
        return;
      }
      if (view !== "commands") {
        goBackToCommands();
        return;
      }
      closePalette();
      return;
    }
    if (view === "plugins") {
      const count = filteredPlugins.length;
      if (event.key === "ArrowDown") {
        event.preventDefault();
        if (count) selected = (selected + 1) % count;
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        if (count) selected = (selected - 1 + count) % count;
        return;
      }
      if (event.key === "Enter" && filteredPlugins[selected]) {
        // Enter only highlights the row; removal always uses the explicit delete button.
        event.preventDefault();
        pendingUninstall = null;
        return;
      }
      return;
    }
    if (view === "themes") {
      const count = filteredThemes.length;
      if (event.key === "ArrowDown") {
        event.preventDefault();
        if (count) selected = (selected + 1) % count;
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        if (count) selected = (selected - 1 + count) % count;
        return;
      }
      if (event.key === "Enter" && filteredThemes[selected]) {
        event.preventDefault();
        const name = filteredThemes[selected];
        if (pendingThemeUninstall === name) pendingThemeUninstall = null;
        else if (activeTheme === name) showSnackbar(t("themes.alreadyActive"));
        else void applyTheme(name);
        return;
      }
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (commands.length) selected = (selected + 1) % commands.length;
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      if (commands.length) selected = (selected - 1 + commands.length) % commands.length;
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      const command = commands[selected];
      if (command) void runCommand(command);
    }
  }

  $effect(() => {
    if (open) input?.focus();
  });

  $effect(() => {
    if (open && filteredPlugins.length && selected >= filteredPlugins.length) selected = 0;
    if (open && filteredThemes.length && selected >= filteredThemes.length) selected = 0;
  });

  onMount(() => {
    const disposers = [
      registerCommand({
        id: "command.palette",
        title: t("commandPalette.toggle"),
        category: t("commandPalette.category"),
        keywords: ["commands", "search"],
        run: togglePalette,
      }),
      registerCommand({
        id: "plugins.manage",
        title: t("commands.plugins.manage"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "extensions", "install", "uninstall", "manage", "list"],
        run: openPluginsManager,
      }),
      // Keep the legacy command ids working for existing keymaps and automations.
      registerCommand({
        id: "plugins.installLocal",
        title: t("commands.plugins.installLocal"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "add", "js", "install"],
        run: openPluginsManager,
      }),
      registerCommand({
        id: "plugins.listInstalled",
        title: t("commands.plugins.listInstalled"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "installed", "show", "list"],
        run: openPluginsManager,
      }),
      registerCommand({
        id: "plugins.uninstall",
        title: t("commands.plugins.uninstall"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "remove", "delete", "uninstall"],
        run: openPluginsManager,
      }),
      registerCommand({
        id: "themes.manage",
        title: t("commands.themes.manage"),
        category: t("commands.themes.category"),
        keywords: ["theme", "appearance", "install", "uninstall", "apply", "manage", "list"],
        run: openThemesManager,
      }),
      // Keep the legacy theme command ids working for existing keymaps and automations.
      registerCommand({
        id: "themes.installLocal",
        title: t("commands.themes.installLocal"),
        category: t("commands.themes.category"),
        keywords: ["theme", "css", "style", "install"],
        run: openThemesManager,
      }),
      registerCommand({
        id: "themes.listInstalled",
        title: t("commands.themes.listInstalled"),
        category: t("commands.themes.category"),
        keywords: ["theme", "installed", "show", "css"],
        run: openThemesManager,
      }),
      registerCommand({
        id: "themes.select",
        title: t("commands.themes.select"),
        category: t("commands.themes.category"),
        keywords: ["theme", "switch", "active", "apply"],
        run: openThemesManager,
      }),
      registerCommand({
        id: "themes.uninstall",
        title: t("commands.themes.uninstall"),
        category: t("commands.themes.category"),
        keywords: ["theme", "remove", "delete", "uninstall"],
        run: openThemesManager,
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });
</script>

{#if open}
  <div
    class="palette-backdrop"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) closePalette();
    }}
  >
    <div class="palette" role="dialog" aria-modal="true" aria-label={view === "plugins" ? t("plugins.managerTitle") : view === "themes" ? t("themes.managerTitle") : t("commandPalette.title")}>
      <div class="palette-header">
        <div class="palette-input-row">
          <span class="palette-leading-icon" aria-hidden="true">
            {#if view === "plugins"}
              <md-icon>extension</md-icon>
            {:else if view === "themes"}
              <md-icon>palette</md-icon>
            {:else}
              <md-icon>search</md-icon>
            {/if}
          </span>
          <input
            bind:this={input}
            bind:value={query}
            oninput={onInput}
            onkeydown={onKeydown}
            placeholder={view === "plugins" ? t("plugins.searchPlaceholder") : view === "themes" ? t("themes.searchPlaceholder") : t("commandPalette.placeholder")}
            aria-label={view === "plugins" ? t("plugins.searchLabel") : view === "themes" ? t("themes.searchLabel") : t("commandPalette.search")}
            role="combobox"
            aria-expanded="true"
            aria-controls={view === "plugins" ? "plugin-list" : view === "themes" ? "theme-list" : "command-list"}
            aria-autocomplete="list"
            aria-activedescendant={view === "commands" && commands[selected]
              ? `command-${selected}`
              : view === "plugins" && filteredPlugins[selected]
                ? `plugin-${selected}`
                : view === "themes" && filteredThemes[selected]
                  ? `theme-${selected}`
                  : undefined}
            autocomplete="off"
            spellcheck="false"
          />
          {#if view !== "commands"}
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-icon-button class="header-action" type="button" onclick={goBackToCommands} aria-label={t("plugins.backToCommands")} data-tooltip={t("plugins.backToCommands")}>
              <md-icon>arrow_back</md-icon>
            </md-icon-button>
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-filled-tonal-button type="button" onclick={view === "themes" ? installTheme : installPlugin} disabled={(view === "themes" ? themeBusy : pluginBusy) !== null}>
              <md-icon slot="icon">add</md-icon>
              {view === "themes" ? t("themes.install") : t("plugins.install")}
            </md-filled-tonal-button>
          {/if}
          <kbd>Esc</kbd>
        </div>
        {#if view !== "commands"}
          <div class="palette-subhead">
            <div class="palette-subhead-copy">
              <span class="palette-title">{view === "plugins" ? t("plugins.managerTitle") : t("themes.managerTitle")}</span>
              <span class="palette-subtitle">{view === "plugins" ? t("plugins.managerSubtitle") : t("themes.managerSubtitle")}</span>
            </div>
            <span class="palette-count">{view === "plugins" ? t("plugins.count", { count: plugins.length }) : t("themes.count", { count: themes.length })}</span>
          </div>
        {/if}
      </div>

      {#if view === "commands"}
        {#if !query.trim() && !showAdvancedCommands}
          <div class="command-guide">
            <md-icon class="guide-icon" aria-hidden="true">lightbulb</md-icon>
            <span>{t("commandPalette.guide")}</span>
          </div>
        {/if}
        {#if query.trim()}
          <div class="search-scope-note">{t("commandPalette.searchAllHint")}</div>
        {/if}
        <div class="palette-list" id="command-list" role="listbox" aria-label={t("commandPalette.commands")}>
          {#each commands as command, index (command.id)}
            {#if index === basicEnd && showAdvancedCommands && !query.trim()}
              <div class="section-divider" role="presentation">
                <span>{t("commandPalette.advancedSection")}</span>
              </div>
            {/if}
            <button
              class="palette-item"
              class:selected={index === selected}
              id={`command-${index}`}
              type="button"
              role="option"
              aria-selected={index === selected}
              tabindex="-1"
              onclick={() => runCommand(command)}
              onmousemove={() => (selected = index)}
            >
              <span class="palette-item-main">
                <span class="palette-lead-icon" aria-hidden="true">
                  <md-icon>{commandIcon(command.id)}</md-icon>
                </span>
                <span class="palette-item-copy">
                  <span class="palette-item-title">{command.title}</span>
                  <span class="palette-item-desc">{commandDescription(command.id)}</span>
                </span>
              </span>
              {#if command.category}
                <span class="palette-item-category">{command.category}</span>
              {/if}
            </button>
          {:else}
            <div class="palette-empty">{t("commandPalette.noMatches", { query })}</div>
          {/each}
        </div>
        {#if !query.trim()}
          <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
          <md-outlined-button class="advanced-toggle" type="button" trailing-icon aria-expanded={showAdvancedCommands} onclick={toggleAdvancedCommands}>
            {showAdvancedCommands ? t("commandPalette.hideAdvanced") : t("commandPalette.showAdvanced")}
            <md-icon slot="icon" class="adv-chevron" class:expanded={showAdvancedCommands}>expand_more</md-icon>
          </md-outlined-button>
        {/if}
        <div class="palette-footer">
          <span><kbd>↑</kbd><kbd>↓</kbd> {t("commandPalette.navigate")}</span>
          <span><kbd>Enter</kbd> {t("commandPalette.run")}</span>
          <span><kbd>Esc</kbd> {t("commandPalette.close")}</span>
        </div>
      {:else}
        {#if view === "plugins"}
          <div class="palette-list plugin-list" id="plugin-list" role="listbox" aria-label={t("plugins.installedLabel")} aria-busy={pluginsLoading}>
            {#if pluginsLoading}
              <div class="palette-empty">{t("plugins.loading")}</div>
            {:else}
              {#each filteredPlugins as name, index (name)}
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div
                  class="plugin-row"
                  class:selected={index === selected}
                  id={`plugin-${index}`}
                  role="option"
                  aria-selected={index === selected}
                  tabindex="-1"
                  onmousemove={() => (selected = index)}
                >
                  <div class="plugin-icon" aria-hidden="true">
                    <md-icon>extension</md-icon>
                  </div>
                  <div class="plugin-main">
                    <span class="plugin-name">{name}</span>
                    <span class="plugin-meta">{t("plugins.jsPlugin")}</span>
                  </div>
                  <div class="plugin-actions">
                    {#if pendingUninstall === name}
                      <span class="plugin-confirm-label">{t("plugins.confirmRemove")}</span>
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <md-text-button type="button" onclick={cancelUninstall} disabled={pluginBusy !== null}>
                        {t("actions.cancel")}
                      </md-text-button>
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <md-filled-button class="destructive-md-button" type="button" onclick={() => void confirmUninstall(name)} disabled={pluginBusy !== null}>
                        {t("plugins.uninstallAction")}
                      </md-filled-button>
                    {:else}
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <md-icon-button
                        class="destructive-icon"
                        type="button"
                        aria-label={t("plugins.uninstallNamed", { name })}
                        data-tooltip={t("plugins.uninstallAction")}
                        onclick={() => requestUninstall(name)}
                        disabled={pluginBusy !== null}
                      >
                        <md-icon>delete</md-icon>
                      </md-icon-button>
                    {/if}
                  </div>
                </div>
              {:else}
                <div class="palette-empty">
                  {#if query.trim()}
                    {t("plugins.noMatches", { query })}
                  {:else}
                    <div class="empty-stack">
                      <md-icon class="empty-icon">extension_off</md-icon>
                      <span class="empty-title">{t("plugins.emptyTitle")}</span>
                      <span class="empty-body">{t("plugins.emptyBody")}</span>
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <md-filled-tonal-button type="button" onclick={installPlugin} disabled={pluginBusy !== null}>
                        <md-icon slot="icon">add</md-icon>
                        {t("plugins.install")}
                      </md-filled-tonal-button>
                    </div>
                  {/if}
                </div>
              {/each}
            {/if}
          </div>
          <div class="palette-footer">
            <span><kbd>↑</kbd><kbd>↓</kbd> {t("commandPalette.navigate")}</span>
            <span class="footer-note">{t("plugins.footerNote")}</span>
            <span><kbd>Esc</kbd> {t("plugins.back")}</span>
          </div>
        {:else}
          <div class="palette-list plugin-list" id="theme-list" role="listbox" aria-label={t("themes.installedLabel")} aria-busy={themesLoading}>
            {#if themesLoading}
              <div class="palette-empty">{t("themes.loading")}</div>
            {:else}
              {#if !activeTheme}
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="plugin-row theme-row selected-theme">
                  <div class="plugin-icon active-theme-icon" aria-hidden="true">
                    <md-icon>check</md-icon>
                  </div>
                  <div class="plugin-main">
                    <span class="plugin-name">{t("themes.defaultTheme")}</span>
                    <span class="plugin-meta">{t("themes.defaultThemeMeta")}</span>
                  </div>
                  <span class="active-chip">{t("themes.active")}</span>
                </div>
              {/if}
              {#each filteredThemes as name, index (name)}
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div
                  class="plugin-row theme-row"
                  class:selected={index === selected}
                  class:selected-theme={activeTheme === name}
                  id={`theme-${index}`}
                  role="option"
                  aria-selected={index === selected}
                  tabindex="-1"
                  onmousemove={() => (selected = index)}
                >
                  <div class="plugin-icon" aria-hidden="true">
                    <md-icon>palette</md-icon>
                  </div>
                  <div class="plugin-main">
                    <span class="plugin-name">{name}</span>
                    <span class="plugin-meta">{t("themes.cssTheme")}</span>
                  </div>
                  <div class="plugin-actions">
                    {#if activeTheme === name}
                      <span class="active-chip">{t("themes.active")}</span>
                    {/if}
                    {#if pendingThemeUninstall === name}
                      <span class="plugin-confirm-label">{t("themes.confirmRemove")}</span>
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <md-text-button type="button" onclick={cancelThemeUninstall} disabled={themeBusy !== null}>
                        {t("actions.cancel")}
                      </md-text-button>
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <md-filled-button class="destructive-md-button" type="button" onclick={() => void confirmThemeUninstall(name)} disabled={themeBusy !== null}>
                        {t("themes.uninstallAction")}
                      </md-filled-button>
                    {:else}
                      {#if activeTheme !== name}
                        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                        <md-text-button type="button" onclick={() => void applyTheme(name)} disabled={themeBusy !== null}>
                          {t("themes.apply")}
                        </md-text-button>
                      {/if}
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <md-icon-button
                        class="destructive-icon"
                        type="button"
                        aria-label={t("themes.uninstallNamed", { name })}
                        data-tooltip={t("themes.uninstallAction")}
                        onclick={() => requestThemeUninstall(name)}
                        disabled={themeBusy !== null}
                      >
                        <md-icon>delete</md-icon>
                      </md-icon-button>
                    {/if}
                  </div>
                </div>
              {:else}
                <div class="palette-empty">
                  {#if query.trim()}
                    {t("themes.noMatches", { query })}
                  {:else}
                    <div class="empty-stack">
                      <md-icon class="empty-icon">palette</md-icon>
                      <span class="empty-title">{t("themes.emptyTitle")}</span>
                      <span class="empty-body">{t("themes.emptyBody")}</span>
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <md-filled-tonal-button type="button" onclick={installTheme} disabled={themeBusy !== null}>
                        <md-icon slot="icon">add</md-icon>
                        {t("themes.install")}
                      </md-filled-tonal-button>
                    </div>
                  {/if}
                </div>
              {/each}
              {#if themes.length > 0 && activeTheme}
                <div class="theme-reset-row">
                  <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                  <md-text-button type="button" onclick={resetTheme}>
                    {t("themes.resetToDefault")}
                  </md-text-button>
                </div>
              {/if}
            {/if}
          </div>
          <div class="palette-footer">
            <span><kbd>↑</kbd><kbd>↓</kbd> {t("commandPalette.navigate")}</span>
            <span class="footer-note">{t("themes.footerNote")}</span>
            <span><kbd>Esc</kbd> {t("themes.back")}</span>
          </div>
        {/if}
      {/if}
    </div>
  </div>
{/if}

<style>
  .palette-backdrop {
    position: fixed;
    z-index: 50;
    inset: 0;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 10vh 16px 16px;
    background: color-mix(in srgb, var(--md-sys-color-scrim, #000) 32%, transparent);
    backdrop-filter: blur(4px);
  }

  .palette {
    width: min(720px, 100%);
    overflow: hidden;
    border: 1px solid var(--md-sys-color-outline-variant, var(--border));
    border-radius: var(--md-dialog-container-shape, 28px);
    background: var(--md-sys-color-surface-container-high, var(--surface-raised));
    color: var(--md-sys-color-on-surface, var(--text));
    box-shadow: 0 24px 80px rgb(20 16 24 / 24%);
  }

  .palette-header {
    border-bottom: 1px solid var(--md-sys-color-outline-variant, var(--border));
    background: var(--md-sys-color-surface-container-high, var(--surface-raised));
  }

  .palette-input-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 16px;
  }

  .palette-leading-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    flex: 0 0 auto;
    border-radius: 10px;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    background: var(--md-sys-color-surface-container-highest, var(--surface-muted));
  }

  .palette-leading-icon md-icon {
    --md-icon-size: 20px;
  }

  .palette-input-row input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--md-sys-color-on-surface, var(--text));
    font: inherit;
    font-size: 16px;
    line-height: 24px;
  }

  .palette-input-row input::placeholder {
    color: var(--md-sys-color-on-surface-variant, var(--muted));
  }

  .header-action {
    --md-icon-button-icon-color: var(--md-sys-color-on-surface-variant, var(--muted));
    --md-icon-button-hover-icon-color: var(--md-sys-color-on-surface, var(--text));
    flex: 0 0 auto;
  }

  .palette kbd {
    padding: 2px 7px;
    border: 1px solid var(--md-sys-color-outline-variant, var(--border));
    border-radius: 8px;
    background: var(--md-sys-color-surface-container-highest, var(--surface-muted));
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    font-family: inherit;
    font-size: 11px;
    line-height: 1.4;
    white-space: nowrap;
  }

  .palette-subhead {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    padding: 0 16px 14px 60px;
  }

  .palette-subhead-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .palette-title {
    font-size: 14px;
    font-weight: 500;
    color: var(--md-sys-color-on-surface, var(--text));
  }

  .palette-subtitle {
    font-size: 12px;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
  }

  .palette-count {
    flex: 0 0 auto;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--md-sys-color-secondary-container, #ecdcff);
    color: var(--md-sys-color-on-secondary-container, #3e2960);
    font-size: 12px;
    font-weight: 500;
  }

  .palette-list {
    max-height: min(52vh, 440px);
    overflow-y: auto;
    padding: 8px;
  }

  .palette-item {
    display: flex;
    width: 100%;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 14px;
    border: 0;
    border-radius: 14px;
    background: transparent;
    color: var(--md-sys-color-on-surface, var(--text));
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .palette-item:hover,
  .palette-item.selected {
    background: var(--md-sys-color-surface-container-highest, var(--surface-muted));
  }

  .palette-item.selected {
    outline: 1px solid color-mix(in srgb, var(--md-sys-color-primary) 28%, transparent);
    outline-offset: -1px;
  }

  .palette-item-main {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .palette-lead-icon {
    display: inline-flex;
    width: 32px;
    height: 32px;
    flex: 0 0 auto;
    align-items: center;
    justify-content: center;
    border-radius: 10px;
    background: var(--md-sys-color-surface-container, var(--surface));
    color: var(--md-sys-color-primary);
  }

  .palette-lead-icon md-icon {
    --md-icon-size: 20px;
  }

  .palette-item-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .palette-item-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .palette-item-desc {
    overflow: hidden;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    font-size: 12px;
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .palette-item-category {
    align-self: flex-start;
    flex: 0 0 auto;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--md-sys-color-surface-container, var(--surface));
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    font-size: 12px;
  }

  .command-guide {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 4px 6px 8px;
    padding: 10px 12px;
    border-radius: 14px;
    background: var(--md-sys-color-secondary-container, #ecdcff);
    color: var(--md-sys-color-on-secondary-container, #3e2960);
    font-size: 13px;
    line-height: 1.4;
  }

  .guide-icon {
    --md-icon-size: 20px;
    flex: 0 0 auto;
  }

  .search-scope-note {
    margin: 4px 6px 8px;
    padding: 6px 12px;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    font-size: 12px;
  }

  .section-divider {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 12px 6px;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  .section-divider::after {
    content: "";
    height: 1px;
    flex: 1;
    background: var(--md-sys-color-outline-variant, var(--border));
  }

  .advanced-toggle {
    width: calc(100% - 12px);
    margin: 6px;
  }

  .adv-chevron {
    transition: transform 0.2s ease;
  }

  .adv-chevron.expanded {
    transform: rotate(180deg);
  }

  .palette-empty {
    padding: 28px 16px;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    text-align: center;
    font-size: 14px;
  }

  .palette-footer {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 10px 16px;
    border-top: 1px solid var(--md-sys-color-outline-variant, var(--border));
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    font-size: 11px;
  }

  .palette-footer span {
    display: inline-flex;
    gap: 6px;
    align-items: center;
  }

  .footer-note {
    margin-left: auto;
    margin-right: auto;
  }

  /* Plugin manager list */
  .plugin-list {
    padding: 8px;
  }

  .plugin-row {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 12px 12px 10px;
    border-radius: 16px;
    cursor: default;
  }

  .plugin-row:hover,
  .plugin-row.selected {
    background: var(--md-sys-color-surface-container-highest, var(--surface-muted));
  }

  .plugin-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    flex: 0 0 auto;
    border-radius: 12px;
    background: var(--md-sys-color-secondary-container, #ecdcff);
    color: var(--md-sys-color-on-secondary-container, #3e2960);
  }

  .plugin-icon md-icon {
    --md-icon-size: 20px;
  }

  .plugin-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .plugin-name {
    font-size: 14px;
    font-weight: 500;
    color: var(--md-sys-color-on-surface, var(--text));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plugin-meta {
    font-size: 12px;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
  }

  .plugin-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: 0 0 auto;
    margin-left: auto;
  }

  .plugin-confirm-label {
    margin-right: 8px;
    font-size: 12px;
    color: var(--md-sys-color-error, #b3261e);
    font-weight: 500;
    white-space: nowrap;
  }

  .destructive-md-button {
    --md-filled-button-container-color: var(--md-sys-color-error);
    --md-filled-button-label-text-color: var(--md-sys-color-on-error);
    --md-filled-button-icon-color: var(--md-sys-color-on-error);
    --md-filled-button-hover-label-text-color: var(--md-sys-color-on-error);
    --md-filled-button-hover-icon-color: var(--md-sys-color-on-error);
    --md-filled-button-pressed-label-text-color: var(--md-sys-color-on-error);
    --md-filled-button-pressed-icon-color: var(--md-sys-color-on-error);
    --md-filled-button-focus-label-text-color: var(--md-sys-color-on-error);
    --md-filled-button-focus-icon-color: var(--md-sys-color-on-error);
  }

  .destructive-icon {
    --md-icon-button-icon-color: var(--md-sys-color-error);
    --md-icon-button-hover-icon-color: var(--md-sys-color-error);
    --md-icon-button-pressed-icon-color: var(--md-sys-color-error);
    --md-icon-button-focus-icon-color: var(--md-sys-color-error);
  }

  .theme-row.selected-theme {
    background: color-mix(in srgb, var(--md-sys-color-primary) 8%, var(--md-sys-color-surface-container-highest, var(--surface-muted)));
  }

  .active-theme-icon {
    background: var(--md-sys-color-primary);
    color: var(--md-sys-color-on-primary);
  }

  .active-chip {
    flex: 0 0 auto;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--md-sys-color-primary-container, #e9dcff);
    color: var(--md-sys-color-on-primary-container, #503c71);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
  }

  .theme-reset-row {
    display: flex;
    justify-content: center;
    padding: 4px 8px 8px;
    border-top: 1px solid var(--md-sys-color-outline-variant, var(--border));
    margin-top: 4px;
  }

  .empty-stack {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 12px 8px;
  }

  .empty-icon {
    --md-icon-size: 32px;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    margin-bottom: 4px;
  }

  .empty-title {
    font-size: 14px;
    font-weight: 500;
    color: var(--md-sys-color-on-surface, var(--text));
  }

  .empty-body {
    max-width: 320px;
    font-size: 12px;
    line-height: 1.5;
    color: var(--md-sys-color-on-surface-variant, var(--muted));
    margin-bottom: 6px;
  }

  @media (max-width: 640px) {
    .palette-subhead {
      padding-left: 16px;
    }
    .palette-footer {
      flex-wrap: wrap;
      gap: 8px 14px;
    }
    .footer-note {
      order: 3;
      width: 100%;
      margin: 0;
    }
    .plugin-row {
      flex-wrap: wrap;
    }
    .plugin-actions {
      width: 100%;
      justify-content: flex-end;
      padding-left: 54px;
    }
  }
</style>