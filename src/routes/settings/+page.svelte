<script lang="ts">
  import { onMount, tick } from "svelte";
  import { beforeNavigate, goto } from "$app/navigation";
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl, openPath } from "@tauri-apps/plugin-opener";
  import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
  import { createBackup, parseBackup, parseGistId, restoreSources, type Backup } from "#lib/backup";
  import { registerCommand } from "#lib/commands";
  import { cacheGists, clearCachedGists, readCachedGists, chooseMainBackup, type Gist, type GistRevision } from "#lib/gists";
  import { getSetting, getSettings, loadSettings, setSetting, updateSettings, type Settings } from "#lib/settings.svelte";
  import { normalizeUpdateCheckInterval, updateCheckIntervals, type UpdateCheckInterval } from "#lib/updateSchedule";
  import { showSnackbar } from "#lib/snackbar.svelte";
  import type { PackageKitRoles } from "#lib/packagekit";
  import { clearReleaseNotesTranslationCache, preloadTranslationModel } from "#lib/releaseNotes";
import { locale, locales, t } from "#lib/i18n";

  let backgroundEnabled = $state(false);
  let startOnLogin = $state(false);
  type HostCapabilities = { flatpak: boolean; tray: boolean; autostart: boolean; packages: boolean };
  let hostCapabilities = $state<HostCapabilities | null>(null);
  let linuxPlatform = $state(false);
  let urlHandlerEnabled = $state(false);
  let installDebWithCommand = $state(false);
  let updateCheckInterval = $state<UpdateCheckInterval>("disabled");
  let releaseNotesTranslationEnabled = $state(false);
  let releaseNotesTranslationLanguage = $state("en");
  let translationCacheStatus = $state("");
  type InstallerCacheInfo = {
    directory: string;
    installers: { fileName: string; path: string; size: number }[];
    totalSize: number;
  };
  type InstallerCacheCleanup = { removedCount: number; freedBytes: number };
  let installerCacheDirectory = $state("");
  let installerCacheSize = $state(0);
  let installerCacheCount = $state(0);
  let installerCacheBusy = $state(false);
  let installerCacheStatus = $state("");

  type PackageKitOutcome = {
    success: boolean;
    status: string;
    packages?: { packageId: string; name: string; version: string; arch: string; summary: string }[];
    error?: string | null;
  };
  type PackageKitState = {
    available: boolean | null;
    roles: PackageKitRoles | null;
    busy: boolean;
    operation: string | null;
    status: "idle" | "in-progress" | "success" | "failed" | "cancelled" | "timed-out" | "unsupported" | "opened";
    message: string;
    packages: { packageId: string; name: string; version: string; arch: string; summary: string }[];
  };
  let packagekit = $state<PackageKitState>({
    available: null,
    roles: null,
    busy: false,
    operation: null,
    status: "idle",
    message: "",
    packages: [],
  });
  let packageQuery = $state("");

  function clearTranslationCache(): void {
    const removed = clearReleaseNotesTranslationCache();
    translationCacheStatus = removed === 1 ? t("settingsPage.translationCacheCleared") : t("settingsPage.translationCacheClearedPlural", { count: removed });
  }

  function formatBytes(value: number): string {
    if (value >= 1024 ** 3) return `${(value / 1024 ** 3).toFixed(1)} GB`;
    if (value >= 1024 ** 2) return `${(value / 1024 ** 2).toFixed(1)} MB`;
    if (value >= 1024) return `${(value / 1024).toFixed(1)} kB`;
    return `${value} B`;
  }

  async function refreshInstallerCache(): Promise<void> {
    try {
      const info = await invoke<InstallerCacheInfo>("get_installer_cache_info");
      installerCacheDirectory = info.directory;
      installerCacheSize = info.totalSize;
      installerCacheCount = info.installers.length;
    } catch {
      // The cache summary is informational; downloads still work if it cannot be read.
    }
  }

  async function checkPackageKitAvailability(): Promise<void> {
    if (hostCapabilities?.packages === false) {
      packagekit.available = false;
      return;
    }
    try {
      packagekit.available = await invoke<boolean>("packagekit_available");
      if (packagekit.available) {
        packagekit.roles = await invoke<PackageKitRoles>("packagekit_roles");
      }
    } catch (cause) {
      packagekit.available = false;
      packagekit.message = messageOf(cause);
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }

  async function runPackageKitOperation(
    operation: string,
    command: string,
    args: Record<string, unknown>,
  ): Promise<void> {
    if (packagekit.busy) return;
    if (!packagekit.available) {
      showSnackbar(t("packagekit.notAvailableAction"), 6000, "error");
      return;
    }
    packagekit.busy = true;
    packagekit.operation = operation;
    packagekit.status = "in-progress";
    packagekit.message = "";
    packagekit.packages = [];
    try {
      const result = await invoke<PackageKitOutcome>(command, args as Record<string, unknown>);
      packagekit.packages = result.packages ?? [];
      const [first] = result.packages ?? [];
      const detail = first ? `${first.name} ${first.version}` : "";
      packagekit.status = result.success ? "success" : "failed";
      packagekit.message = result.success
        ? detail || t("packagekit.completed")
        : result.error || t("packagekit.failed");
      showSnackbar(packagekit.message, 6000, result.success ? "info" : "error");
    } catch (cause) {
      const errorMessage = messageOf(cause);
      packagekit.status = "failed";
      packagekit.message = errorMessage;
      showSnackbar(errorMessage, 6000, "error");
    } finally {
      packagekit.busy = false;
      packagekit.operation = null;
    }
  }

  async function resolvePackage(identifier: string): Promise<void> {
    await runPackageKitOperation(t("packagekit.resolve"), "packagekit_resolve", { identifier });
  }

  async function checkInstalledVersion(identifier: string): Promise<void> {
    await runPackageKitOperation(t("packagekit.installedVersion"), "packagekit_installed_version", { identifier });
  }

  async function installPackageFiles(files: string[]): Promise<void> {
    if (files.length === 0) return;
    if (hostCapabilities?.flatpak || !packagekit.roles?.installFiles) {
      await openFileFallback(files[0]);
      return;
    }
    await runPackageKitOperation(t("packagekit.installing"), "packagekit_install_files", { files });
  }

  async function selectAndInstallPackageFiles(): Promise<void> {
    const selected = await openFileDialog({
      multiple: false,
      filters: [{ name: "DEB/RPM packages", extensions: ["deb", "rpm"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    void installPackageFiles([selected]);
  }

  async function removePackages(packages: string[]): Promise<void> {
    if (packages.length === 0) return;
    if (!packagekit.roles?.removePackages) {
      showSnackbar(t("packagekit.notSupported"), 6000, "error");
      return;
    }
    await runPackageKitOperation(t("packagekit.removing"), "packagekit_remove_packages", { packages });
  }

  async function updatePackages(packages: string[]): Promise<void> {
    if (packages.length === 0) return;
    if (!packagekit.roles?.updatePackages) {
      showSnackbar(t("packagekit.notSupported"), 6000, "error");
      return;
    }
    await runPackageKitOperation(t("packagekit.updating"), "packagekit_update_packages", { packages });
  }

  async function openFileFallback(filePath: string): Promise<void> {
    packagekit.packages = [];
    packagekit.message = "";
    try {
      if (hostCapabilities?.flatpak) {
        await invoke("open_host_file", { path: filePath });
      } else {
        await openPath(filePath);
      }
      packagekit.status = "opened";
      packagekit.message = t("packagekit.openedInInstaller");
    } catch (cause) {
      const errorMessage = messageOf(cause);
      packagekit.status = "failed";
      packagekit.message = errorMessage;
      showSnackbar(errorMessage, 6000, "error");
    }
  }

  function clearPackageKitStatus(): void {
    packagekit.status = "idle";
    packagekit.message = "";
    packagekit.operation = null;
    packagekit.packages = [];
  }

  async function openInstallerCacheFolder(): Promise<void> {
    installerCacheStatus = "";
    try {
      await invoke("open_installer_cache_folder");
    } catch (cause) {
      installerCacheStatus = t("settingsPage.openInstallerCacheFolderFailed", { error: messageOf(cause) });
    }
  }

  async function clearInstallerCache(): Promise<void> {
    if (installerCacheBusy) return;
    installerCacheBusy = true;
    installerCacheStatus = "";
    try {
      const result = await invoke<InstallerCacheCleanup>("clear_installer_cache");
      if (result.removedCount === 0 && result.freedBytes > 0) {
        installerCacheStatus = t("settingsPage.installerCacheClearedLeftovers", { size: formatBytes(result.freedBytes) });
      } else if (result.removedCount === 0) {
        installerCacheStatus = t("settingsPage.installerCacheNothingToDelete");
      } else if (result.removedCount === 1) {
        installerCacheStatus = t("settingsPage.installerCacheClearedOne", { size: formatBytes(result.freedBytes) });
      } else {
        installerCacheStatus = t("settingsPage.installerCacheClearedMany", { count: result.removedCount, size: formatBytes(result.freedBytes) });
      }
      await refreshInstallerCache();
    } catch (cause) {
      installerCacheStatus = t("settingsPage.installerCacheClearFailed", { error: messageOf(cause) });
    } finally {
      installerCacheBusy = false;
    }
  }
  let releaseNotesTranslationConfirmOpen = $state(false);
  let releaseNotesTranslationPending = $state(false);
  let releaseNotesTranslationDownloadProgress = $state<string | null>(null);
  let releaseNotesTranslationDownloadPct = $state(0);
  let releaseNotesTranslationDialog = $state<HTMLDialogElement>();

  $effect(() => {
    if (!releaseNotesTranslationDialog) return;
    if (releaseNotesTranslationConfirmOpen && !releaseNotesTranslationDialog.open) {
      releaseNotesTranslationDialog.showModal();
    } else if (!releaseNotesTranslationConfirmOpen && releaseNotesTranslationDialog.open) {
      releaseNotesTranslationDialog.close();
    }
  });
  const updateCheckLabels: Record<UpdateCheckInterval, string> = {
    disabled: t("settingsPage.updateChecksDisabled"),
    hourly: t("settingsPage.updateChecksHourly"),
    daily: t("settingsPage.updateChecksDaily"),
    weekly: t("settingsPage.updateChecksWeekly"),
    monthly: t("settingsPage.updateChecksMonthly"),
  };
  const updateCheckDescriptions: Record<UpdateCheckInterval, string> = {
    disabled: t("settingsPage.updateChecksDisabledDesc"),
    hourly: t("settingsPage.updateChecksHourlyDesc"),
    daily: t("settingsPage.updateChecksDailyDesc"),
    weekly: t("settingsPage.updateChecksWeeklyDesc"),
    monthly: t("settingsPage.updateChecksMonthlyDesc"),
  };
  const updateCheckIndex = $derived(updateCheckIntervals.indexOf(updateCheckInterval));
  let ready = $state(false);
  let busy = $state(false);
  let githubBusy = $state(false);
  let connectionStatus = $state("");
  let githubDialog = $state<HTMLDialogElement>();
  let githubAttempt = 0;
  let cancellingGithub = $state(false);

  $effect(() => {
    if (!githubDialog) return;
    if (githubBusy && !githubDialog.open) githubDialog.showModal();
    else if (!githubBusy && githubDialog.open) githubDialog.close();
  });
  let pendingBackup = $state<Backup | null>(null);
  let importMode = $state<"merge" | "replace">("merge");
  let applyPreferences = $state(true);
  let login = $state("");
  let accessToken = $state("");
  let apiToken = $state("");
  let apiTokenSaved = $state(false);
  let apiTokenBusy = $state(false);
  let gists = $state<Gist[]>([]);
  let backupsLoaded = $state(false);
  let selectedGist = $state("");
  const mainBackup = $derived(gists.find((gist) => gist.id === selectedGist));
  let confirmUpload = $state(false);
  let expectedRevision = $state("");
  let showRestore = $state(false);
  let revisions = $state<GistRevision[]>([]);
  let selectedRevision = $state("");
  let gistVisibility = $state<"secret" | "public">("secret");
  let sharedGist = $state("");

  beforeNavigate((navigation) => {
    if (busy) navigation.cancel();
  });

  onMount(() => {
    const disposers = [
      registerCommand({
        id: "settings.home",
        title: t("settingsPage.backToApps"),
        category: t("settingsPage.settingsCategory"),
        keywords: ["library", "home"],
        when: () => !busy,
        run: () => goto("/"),
      }),
      registerCommand({
        id: "settings.export",
        title: t("settingsPage.exportSettings"),
        category: t("settingsPage.settingsCategory"),
        keywords: ["backup", "json"],
        when: () => !busy,
        run: () => run(exportJson),
      }),
      registerCommand({
        id: "settings.import",
        title: t("settingsPage.importSettings"),
        category: t("settingsPage.settingsCategory"),
        keywords: ["backup", "json"],
        when: () => !busy,
        run: () => run(importJson),
      }),
      registerCommand({
        id: "settings.loadBackups",
        title: t("settingsPage.loadGithubBackups"),
        category: t("settingsPage.githubCategory"),
        keywords: ["gists", "backup"],
        when: () => !busy,
        run: () => runGithub(loadGists),
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });

  onMount(() => {
    let disposed = false;
    void loadSettings().then(() => invoke<{ login: string } | null>("github_status")).then((account) => {
      if (disposed || !account) return;
      login = account.login;
      const cached = readCachedGists(login);
      if (cached !== undefined) {
        gists = cached;
        backupsLoaded = true;
        selectMainBackup(chooseMainBackup(gists, getSettings().mainBackups[login.toLowerCase()] ?? ""));
      }
    }).catch((cause) => {
      if (!disposed) showSnackbar(messageOf(cause), 6000, "error");
    });
    void invoke<boolean>("github_api_token_status").then((saved) => {
      if (disposed) return;
      apiTokenSaved = saved;
      if (saved) {
        void invoke<boolean>("github_api_token_validate")
          .then((valid) => {
            if (!disposed && !valid) {
              showSnackbar(t("settingsPage.tokenValidationFailed"), 10000, "error");
            }
          })
          .catch(() => { /* Token validation is informational only. */ });
      }
    }).catch(() => { /* Token status is informational only. */ });
    return () => {
      disposed = true;
    };
  });

  function messageOf(cause: unknown): string {
    return cause instanceof Error ? cause.message : String(cause);
  }

  async function run(action: () => Promise<void>): Promise<void> {
    if (busy) return;
    busy = true;
    try { await action(); }
    catch (cause) { showSnackbar(messageOf(cause), 6000, "error"); }
    finally { busy = false; }
  }

  async function setUpdateCheckInterval(interval: UpdateCheckInterval): Promise<void> {
    updateCheckInterval = interval;
    await setSetting("plugins.updateChecks.interval", interval);
  }

  async function runGithub(action: () => Promise<void>): Promise<void> {
    if (busy) return;
    const attempt = ++githubAttempt;
    busy = true;
    githubBusy = true;
    connectionStatus = t("settingsPage.connectingToGithub");
    try {
      await action();
    } catch (cause) {
      if (attempt === githubAttempt) {
        showSnackbar(messageOf(cause), 6000, "error");
      }
    } finally {
      if (attempt === githubAttempt) {
        connectionStatus = "";
        githubBusy = false;
        busy = false;
      }
    }
  }

  async function cancelGithub(): Promise<void> {
    if (cancellingGithub) return;
    cancellingGithub = true;
    githubAttempt++;
    try {
      await invoke("github_cancel_request");
      showSnackbar(connectionStatus === t("settingsPage.uploadingBackup")
        ? t("settingsPage.cancelledUpload")
        : t("settingsPage.cancelled"));
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    } finally {
      connectionStatus = "";
      githubBusy = false;
      busy = false;
      cancellingGithub = false;
    }
  }

  async function backupContent(): Promise<string> {
    return JSON.stringify(createBackup({
      sources: getSettings().sources,
      backgroundEnabled: getSettings().backgroundEnabled,
      mainBackups: getSettings().mainBackups,
      plugins: getSettings().plugins,
    }, await invoke<boolean>("host_autostart_status")), null, 2);
  }

  async function exportJson(): Promise<void> {
    const saved = await invoke<boolean>("export_settings_file", { content: await backupContent() });
    if (saved) showSnackbar(t("settingsPage.jsonBackupSaved"));
  }

  function previewImport(content: string, preferences = true): void {
    pendingBackup = parseBackup(content);
    importMode = "merge";
    applyPreferences = preferences;
    void tick().then(() => document.getElementById("preview-heading")?.scrollIntoView({ behavior: "smooth", block: "start" }));
  }

  async function importJson(): Promise<void> {
    const content = await invoke<string | null>("import_settings_file");
    if (content !== null) previewImport(content);
  }

  async function applyImport(): Promise<void> {
    if (!pendingBackup) return;
    const backup = pendingBackup;
    const oldSettings = JSON.parse(JSON.stringify(getSettings())) as Settings;
    const previousAutostart = await invoke<boolean>("host_autostart_status");
    const previousBackground = getSettings().backgroundEnabled;
    const autostartAvailable = hostCapabilities?.autostart !== false;
    const trayAvailable = hostCapabilities?.tray !== false;
    const current = importMode === "merge" ? getSettings().sources : [];
    const nextSources = restoreSources(backup, current, importMode);
    try {
      if (applyPreferences) {
        if (autostartAvailable) {
          if (backup.settings.startOnLogin) await invoke("host_set_autostart", { enabled: true }); else await invoke("host_set_autostart", { enabled: false });
        }
        if (trayAvailable) {
          await invoke("set_background_mode", { enabled: backup.settings.backgroundEnabled });
        }
      }
      await updateSettings((current) => ({
        ...current,
        sources: nextSources,
        backgroundEnabled: applyPreferences && trayAvailable ? backup.settings.backgroundEnabled : current.backgroundEnabled,
        startOnLogin: applyPreferences && autostartAvailable ? backup.settings.startOnLogin : current.startOnLogin,
        mainBackups: backup.settings.mainBackups ? { ...current.mainBackups, ...backup.settings.mainBackups } : current.mainBackups,
        plugins: backup.settings.plugins ? { ...current.plugins, ...backup.settings.plugins } : current.plugins,
      }));
    } catch (cause) {
      const rollbackErrors: string[] = [];
      try { await updateSettings(() => oldSettings); } catch (rollback) { rollbackErrors.push(messageOf(rollback)); }
      if (applyPreferences) {
        for (const restore of [
          ...(autostartAvailable ? [() => previousAutostart ? invoke("host_set_autostart", { enabled: true }) : invoke("host_set_autostart", { enabled: false })] : []),
          ...(trayAvailable ? [() => invoke("set_background_mode", { enabled: previousBackground })] : []),
        ]) {
          try { await restore(); } catch (rollback) { rollbackErrors.push(messageOf(rollback)); }
        }
      }
      throw new Error(t("settingsPage.importFailed", { cause: messageOf(cause), rollbackErrors: rollbackErrors.length ? ` Some settings could not be restored: ${rollbackErrors.join("; ")}` : " Your previous settings were restored." }));
    }
    if (applyPreferences) {
      if (trayAvailable) backgroundEnabled = backup.settings.backgroundEnabled;
      if (autostartAvailable) startOnLogin = backup.settings.startOnLogin;
    }
    pendingBackup = null;
    showSnackbar(t("settingsPage.importComplete", { count: nextSources.length }));
  }

  async function loadGists(): Promise<void> {
    connectionStatus = t("settingsPage.connectingAndLoading");
    const attempt = githubAttempt;
    const loaded = await invoke<Gist[]>("github_list_backups");
    if (attempt !== githubAttempt) return;
    gists = loaded;
    cacheGists(login, loaded);
    backupsLoaded = true;
    const remembered = getSettings().mainBackups[login.toLowerCase()] ?? "";
    selectMainBackup(chooseMainBackup(gists, remembered));
  }

  function selectMainBackup(id: string): void {
    selectedGist = id;
    confirmUpload = false;
    expectedRevision = "";
    showRestore = false;
    revisions = [];
    selectedRevision = "";
    void updateSettings((current) => {
      const mainBackups = { ...current.mainBackups };
      if (id) mainBackups[login.toLowerCase()] = id;
      else delete mainBackups[login.toLowerCase()];
      return { ...current, mainBackups };
    });
  }

  async function prepareUpdate(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.checkingLatestBackup");
    const info = await invoke<{ gist: Gist; revision: string }>("github_backup_info", { id: selectedGist });
    if (attempt !== githubAttempt) return;
    gists = gists.map((gist) => gist.id === info.gist.id ? info.gist : gist);
    cacheGists(login, gists);
    expectedRevision = info.revision;
    confirmUpload = true;
  }

  async function prepareRestore(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.loadingRevisionHistory");
    const history = await invoke<GistRevision[]>("github_backup_history", { id: selectedGist });
    if (attempt !== githubAttempt) return;
    revisions = history;
    selectedRevision = "";
    showRestore = true;
  }

  async function connectToken(): Promise<void> {
    const attempt = githubAttempt;
    const token = accessToken.trim();
    connectionStatus = t("settingsPage.validatingToken");
    const account = await invoke<{ login: string }>("github_connect_token", { accessToken: token });
    if (attempt !== githubAttempt) return;
    accessToken = "";
    login = account.login;
    connectionStatus = t("settingsPage.connectedAsSnackbar", { login });
    await loadGists();
    showSnackbar(t("settingsPage.connectedAsSnackbar", { login }));
  }

  async function disconnect(): Promise<void> {
    await invoke("github_disconnect");
    clearCachedGists(login);
    login = "";
    accessToken = "";
    gists = [];
    backupsLoaded = false;
    selectedGist = "";
    confirmUpload = false;
    showRestore = false;
    revisions = [];
    expectedRevision = "";
    showSnackbar(t("settingsPage.disconnectedGithub"));
  }

  async function runApiToken(action: () => Promise<void>): Promise<void> {
    if (busy) return;
    busy = true;
    apiTokenBusy = true;
    try {
      await action();
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    } finally {
      busy = false;
      apiTokenBusy = false;
    }
  }

  async function saveApiToken(): Promise<void> {
    await runApiToken(async () => {
      const token = apiToken.trim();
      await invoke("github_api_token_save", { accessToken: token });
      apiToken = "";
      apiTokenSaved = true;
      showSnackbar(t("settingsPage.tokenSaved"));
    });
  }

  async function clearApiToken(): Promise<void> {
    await runApiToken(async () => {
      await invoke("github_api_token_clear");
      apiTokenSaved = false;
      showSnackbar(t("settingsPage.tokenRemoved"));
    });
  }

  async function openGist(input: string): Promise<void> {
    await openUrl(`https://gist.github.com/${parseGistId(input)}`);
  }

  async function uploadGist(id: string | null): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.uploadingBackup");
    const content = await backupContent();
    if (attempt !== githubAttempt) return;
    const gist = await invoke<Gist>("github_write_backup", { id, content, isPublic: gistVisibility === "public", expectedRevision: id ? expectedRevision : null });
    if (attempt !== githubAttempt) return;
    confirmUpload = false;
    selectMainBackup(gist.id);
    await loadGists();
    showSnackbar(t("settingsPage.backupSavedToGist", { visibility: gist.public ? "public" : "secret", url: `https://gist.github.com/${gist.id}` }));
  }

  async function downloadGist(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.downloadingBackup");
    const content = await invoke<string>("github_read_backup", { id: parseGistId(selectedGist), revision: selectedRevision || null });
    if (attempt === githubAttempt) previewImport(content);
  }

  async function importSharedGist(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = t("settingsPage.downloadingSharedGist");
    const content = await invoke<string>("github_read_backup", { id: parseGistId(sharedGist) });
    if (attempt === githubAttempt) previewImport(content, false);
  }

  onMount(async () => {
    await loadSettings();
    void refreshInstallerCache();
    hostCapabilities = await invoke<HostCapabilities>("get_host_capabilities").catch(() => null);
    void checkPackageKitAvailability();
    backgroundEnabled = getSettings().backgroundEnabled;
    updateCheckInterval = normalizeUpdateCheckInterval(getSetting("plugins.updateChecks.interval"));
    releaseNotesTranslationEnabled = getSetting("plugins.releaseNotes.enabled") === true;
    releaseNotesTranslationLanguage = (getSetting("plugins.releaseNotes.language") as string) || "en";
    try {
      startOnLogin = await invoke<boolean>("host_autostart_status");
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
    installDebWithCommand = getSettings().installDebWithCommand;
    try {
      linuxPlatform = (await invoke<{ os: string }>("get_platform")).os === "linux";
      if (linuxPlatform) urlHandlerEnabled = await invoke<boolean>("get_url_handler_status");
    } catch {
      linuxPlatform = false;
    } finally {
      ready = true;
    }
  });

  async function setUrlHandlerEnabled(enabled: boolean): Promise<void> {
    try {
      await invoke("set_url_handler", { enabled });
      urlHandlerEnabled = enabled;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }

  async function setInstallDebWithCommand(enabled: boolean): Promise<void> {
    await updateSettings((current) => ({ ...current, installDebWithCommand: enabled }));
    installDebWithCommand = enabled;
  }

  async function setBackgroundEnabled(enabled: boolean): Promise<void> {
    try {
      await invoke("set_background_mode", { enabled });
      await updateSettings((current) => ({ ...current, backgroundEnabled: enabled }));
      backgroundEnabled = enabled;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }

  async function setStartOnLogin(enabled: boolean): Promise<void> {
    try {
      await invoke("host_set_autostart", { enabled });
      startOnLogin = enabled;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }

  async function requestReleaseNotesTranslationEnabled(enabled: boolean): Promise<void> {
    if (!enabled) {
      void setReleaseNotesTranslationEnabled(false);
      return;
    }
    releaseNotesTranslationConfirmOpen = true;
  }

  async function setReleaseNotesTranslationEnabled(enabled: boolean): Promise<void> {
    try {
      await setSetting("plugins.releaseNotes.enabled", enabled);
      releaseNotesTranslationEnabled = enabled;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }

  async function confirmReleaseNotesTranslation(): Promise<void> {
    releaseNotesTranslationPending = true;
    releaseNotesTranslationDownloadProgress = t("settingsPage.downloadingTranslationModel");
    releaseNotesTranslationDownloadPct = 0;
    try {
      await preloadTranslationModel("en", releaseNotesTranslationLanguage, (status) => {
        releaseNotesTranslationDownloadProgress = status;
        const match = status.match(/(\d+)%/);
        if (match) releaseNotesTranslationDownloadPct = Number(match[1]);
      });
      await setReleaseNotesTranslationEnabled(true);
      releaseNotesTranslationConfirmOpen = false;
      releaseNotesTranslationDownloadProgress = null;
      releaseNotesTranslationDownloadPct = 0;
      showSnackbar(t("settingsPage.localTranslationEnabled"), 4000, "info");
    } catch (cause) {
      releaseNotesTranslationDownloadProgress = `${t("settingsPage.modelDownloadFailed", { error: cause instanceof Error ? cause.message : String(cause) })}`;
      showSnackbar(t("settingsPage.modelDownloadFailed", { error: cause instanceof Error ? cause.message : String(cause) }), 6000, "error");
    } finally {
      releaseNotesTranslationPending = false;
    }
  }

  function cancelReleaseNotesTranslation(): void {
    releaseNotesTranslationConfirmOpen = false;
  }

  async function setReleaseNotesTranslationLanguage(language: string): Promise<void> {
    try {
      await setSetting("plugins.releaseNotes.language", language);
      releaseNotesTranslationLanguage = language;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }
</script>

<svelte:head>
  <title>{t("settingsPage.title")} \u2014 {t("app.name")}</title>
  <meta name="description" content={t("settingsPage.subtitle")} />
</svelte:head>

{#snippet backupVisibility()}
  <label class="field">{t("settingsPage.backupVisibility")}
    <select bind:value={gistVisibility} disabled={busy}>
      <option value="secret">{t("settingsPage.secretOption")}</option>
      <option value="public">{t("settingsPage.publicOption")}</option>
    </select>
  </label>
  {#if gistVisibility === "public"}<p class="warning">{t("settingsPage.publicWarning")}</p>{/if}
{/snippet}

<main class="settings-page">
  <section class="content">
      <div class="page-heading">
      <a class="back-button" href="/" aria-label={t("settingsPage.backToApps")} data-tooltip={t("settingsPage.backToApps")}>
        <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M640-80 240-480l400-400 71 71-329 329 329 329-71 71Z"/></svg>
      </a>
      <div>
        <h1>{t("settingsPage.title")}</h1>
        <p>{t("settingsPage.subtitle")}</p>
        </div>
      </div>

      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="language-heading" style="margin-bottom: 24px;">
        <h2 id="language-heading">{t("settingsPage.language")}</h2>
        <div class="group-body">
          <label class="field">{t("settingsPage.interfaceLanguage")}
            <select bind:value={$locale}>
              {#each locales as item (item.value)}
                <option value={item.value}>{item.label}</option>
              {/each}
            </select>
          </label>
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="startup-heading">
        <h2 id="startup-heading">{t("settingsPage.appBehavior")}</h2>
        <label class="setting-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.background")}</strong>
            <span>{t("settingsPage.backgroundDesc")}</span>
          </span>
          <span class="material-switch">
            <input
              type="checkbox"
              checked={backgroundEnabled}
              disabled={!ready || busy || hostCapabilities?.tray === false}
              onchange={(event) => run(() => setBackgroundEnabled(event.currentTarget.checked))}
            />
            <span class="switch-track"></span>
          </span>
        </label>
        <label class="setting-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.startOnLogin")}</strong>
            <span>{t("settingsPage.startOnLoginDesc")}</span>
          </span>
          <span class="material-switch">
            <input
              type="checkbox"
              checked={startOnLogin}
              disabled={!ready || busy || hostCapabilities?.autostart === false}
              onchange={(event) => run(() => setStartOnLogin(event.currentTarget.checked))}
            />
            <span class="switch-track"></span>
          </span>
        </label>
        {#if linuxPlatform && hostCapabilities?.flatpak === true}
          <div class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.urlHandlerFlatpak")}</strong>
              <span>{t("settingsPage.urlHandlerFlatpakDesc")}</span>
            </span>
          </div>
          <div class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.debFlatpak")}</strong>
              <span>{t("settingsPage.debFlatpakDesc")}</span>
            </span>
          </div>
        {:else if linuxPlatform}
          <label class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.urlHandler")}</strong>
              <span>{t("settingsPage.urlHandlerDesc")}</span>
            </span>
            <span class="material-switch">
              <input
                type="checkbox"
                checked={urlHandlerEnabled}
                disabled={!ready || busy}
                onchange={(event) => run(() => setUrlHandlerEnabled(event.currentTarget.checked))}
              />
              <span class="switch-track"></span>
            </span>
          </label>
          <label class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.installDebWithCommand")}</strong>
              <span>{t("settingsPage.installDebWithCommandDesc")}</span>
            </span>
            <span class="material-switch">
              <input
                type="checkbox"
                checked={installDebWithCommand}
                disabled={!ready || busy}
                onchange={(event) => run(() => setInstallDebWithCommand(event.currentTarget.checked))}
              />
              <span class="switch-track"></span>
            </span>
          </label>
        {/if}
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="update-checks-heading" style="margin-top: 24px;">
        <h2 id="update-checks-heading">{t("settingsPage.updateChecks")}</h2>
        <div class="setting-row interval-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.frequency")}: {updateCheckLabels[updateCheckInterval]}</strong>
            <span>{updateCheckDescriptions[updateCheckInterval]}</span>
          </span>
          <div class="interval-slider" style="--fill: calc(16px + (100% - 32px) * {updateCheckIndex / (updateCheckIntervals.length - 1)});">
            <div class="interval-control">
              <div class="interval-track" aria-hidden="true">
                {#each updateCheckIntervals as interval, index (interval)}
                  <span class="interval-stop" class:reached={index <= updateCheckIndex} style="left: calc(16px + (100% - 32px) * {index / (updateCheckIntervals.length - 1)});"></span>
                {/each}
              </div>
              <input
                class="interval-input"
                type="range"
                min="0"
                max={updateCheckIntervals.length - 1}
                step="1"
                value={updateCheckIndex}
                disabled={!ready || busy}
                aria-label={t("settingsPage.updateChecksFrequency")}
                aria-valuetext={updateCheckLabels[updateCheckInterval]}
                oninput={(event) => (updateCheckInterval = updateCheckIntervals[Number(event.currentTarget.value)])}
                onchange={(event) => run(() => setUpdateCheckInterval(updateCheckIntervals[Number(event.currentTarget.value)]))}
              />
            </div>
            <div class="interval-stops" aria-hidden="true">
              {#each updateCheckIntervals as interval, index (interval)}
                <span
                  class:active={interval === updateCheckInterval}


                  style="left: calc(16px + (100% - 32px) * {index / (updateCheckIntervals.length - 1)});"
                >{updateCheckLabels[interval]}</span>
              {/each}
            </div>
          </div>
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="release-notes-translation-heading" style="margin-top: 24px;">
        <h2 id="release-notes-translation-heading">{t("settingsPage.releaseNotesTranslation")}</h2>
        <div class="group-body">
          <label class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.translateReleaseNotes")}</strong>
              <span>{t("settingsPage.translateReleaseNotesDesc")}</span>
            </span>
            <span class="material-switch">
              <input
                type="checkbox"
                checked={releaseNotesTranslationEnabled}
                disabled={!ready || busy}
                onchange={(event) => {
                  const checked = event.currentTarget.checked;
                  event.currentTarget.checked = releaseNotesTranslationEnabled;
                  if (checked) run(() => requestReleaseNotesTranslationEnabled(true));
                  else run(() => requestReleaseNotesTranslationEnabled(false));
                }}
              />
              <span class="switch-track"></span>
            </span>
          </label>
          <label class="field">{t("settingsPage.preferredLanguage")}
            <select
              bind:value={releaseNotesTranslationLanguage}
              disabled={!ready || busy || !releaseNotesTranslationEnabled}
              onchange={() => run(() => setReleaseNotesTranslationLanguage(releaseNotesTranslationLanguage))}
            >
              <option value="sq">Shqip (Albanian)</option>
              <option value="ar">العربية (Arabic)</option>
              <option value="az">Azərbaycan (Azerbaijani)</option>
              <option value="bn">বাংলা (Bengali)</option>
              <option value="eu">Euskara (Basque)</option>
              <option value="bs">Bosanski (Bosnian)</option>
              <option value="bg">Български (Bulgarian)</option>
              <option value="ca">Català (Catalan)</option>
              <option value="zh-CN">简体中文 (Chinese Simplified)</option>
              <option value="zh-TW">繁體中文 (Chinese Traditional)</option>
              <option value="hr">Hrvatski (Croatian)</option>
              <option value="cs">Čeština (Czech)</option>
              <option value="da">Dansk (Danish)</option>
              <option value="nl">Nederlands (Dutch)</option>
              <option value="en">English</option>
              <option value="et">Eesti (Estonian)</option>
              <option value="fi">Suomi (Finnish)</option>
              <option value="fr">Français (French)</option>
              <option value="gl">Galego (Galician)</option>
              <option value="de">Deutsch (German)</option>
              <option value="el">Ελληνικά (Greek)</option>
              <option value="gu">ગુજરાતી (Gujarati)</option>
              <option value="he">עברית (Hebrew)</option>
              <option value="hi">हिन्दी (Hindi)</option>
              <option value="hu">Magyar (Hungarian)</option>
              <option value="is">Íslenska (Icelandic)</option>
              <option value="id">Bahasa Indonesia (Indonesian)</option>
              <option value="it">Italiano (Italian)</option>
              <option value="ja">日本語 (Japanese)</option>
              <option value="kn">ಕನ್ನಡ (Kannada)</option>
              <option value="ko">한국어 (Korean)</option>
              <option value="lv">Latviešu (Latvian)</option>
              <option value="lt">Lietuvių (Lithuanian)</option>
              <option value="ms">Bahasa Melayu (Malay)</option>
              <option value="ml">മലയാളം (Malayalam)</option>
              <option value="nb">Norsk bokmål (Norwegian Bokmål)</option>
              <option value="fa">فارسی (Persian)</option>
              <option value="pl">Polski (Polish)</option>
              <option value="pt">Português (Portuguese)</option>
              <option value="ro">Română (Romanian)</option>
              <option value="ru">Русский (Russian)</option>
              <option value="sr">Српски (Serbian)</option>
              <option value="sk">Slovenčina (Slovak)</option>
              <option value="sl">Slovenščina (Slovenian)</option>
              <option value="es">Español (Spanish)</option>
              <option value="sv">Svenska (Swedish)</option>
              <option value="ta">தமிழ் (Tamil)</option>
              <option value="te">తెలుగు (Telugu)</option>
              <option value="th">ไทย (Thai)</option>
              <option value="tr">Türkçe (Turkish)</option>
              <option value="uk">Українська (Ukrainian)</option>
              <option value="vi">Tiếng Việt (Vietnamese)</option>
            </select>
          </label>
          <div class="actions">
            <button class="secondary" type="button" disabled={busy} onclick={clearTranslationCache}>{t("settingsPage.clearTranslationCacheBtn")}</button>
          </div>
          {#if translationCacheStatus}
            <p style="margin: 0 26px 18px; font-size: 13px;">{translationCacheStatus}</p>
          {/if}
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="installer-cache-heading" style="margin-top: 24px;">
        <h2 id="installer-cache-heading">{t("settingsPage.installerCache")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.installerCacheDesc")}</p>
          <p class="installer-cache-summary">
            {installerCacheCount === 0
              ? t("settingsPage.installerCacheEmpty")
              : installerCacheCount === 1
                ? t("settingsPage.installerCacheUsageOne", { size: formatBytes(installerCacheSize) })
                : t("settingsPage.installerCacheUsageMany", { size: formatBytes(installerCacheSize), count: installerCacheCount })}
          </p>
          {#if installerCacheDirectory}
            <p class="installer-cache-path">{installerCacheDirectory}</p>
          {/if}
          <div class="actions">
            <button class="secondary" type="button" disabled={!ready || installerCacheBusy} onclick={() => void openInstallerCacheFolder()}>{t("settingsPage.openInstallerCacheFolder")}</button>
            <button class="secondary" type="button" disabled={!ready || installerCacheBusy} onclick={() => void clearInstallerCache()}>
              {installerCacheBusy ? t("settingsPage.installerCacheClearing") : t("settingsPage.clearInstallerCacheBtn")}
            </button>
          </div>
          {#if installerCacheStatus}
            <p role="status" aria-live="polite" style="font-size: 13px;">{installerCacheStatus}</p>
          {/if}
        </div>
      </section>
      {#if linuxPlatform}
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="packagekit-heading" style="margin-top: 24px;">
        <h2 id="packagekit-heading">{t("packagekit.title")}</h2>
        <div class="group-body">
          <p>{t("packagekit.subtitle")}</p>
          {#if packagekit.available === null}
            <p role="status" aria-live="polite">{t("settingsPage.working")}</p>
          {:else if !packagekit.available}
            <p role="status" aria-live="polite">{t("packagekit.notAvailable")}</p>
            {#if hostCapabilities?.flatpak}
              <div class="actions" style="margin-top: 12px;">
                <button type="button" disabled={packagekit.busy} onclick={selectAndInstallPackageFiles}>
                  {t("packagekit.installFiles")}
                </button>
              </div>
            {:else}
              <p class="warning">{t("packagekit.notAvailableAction")}</p>
            {/if}
          {:else if packagekit.roles}
            <p role="status" aria-live="polite">{t("packagekit.available")}</p>
            <ul style="margin: 12px 0 0; padding-left: 22px; color: var(--muted); font-size: 13px;">
              <li>{packagekit.roles.resolve ? t("packagekit.resolve") : t("packagekit.notSupported")}</li>
              <li>{packagekit.roles.installFiles ? t("packagekit.installFiles") : t("packagekit.notSupported")}</li>
              <li>{packagekit.roles.removePackages ? t("packagekit.removePackages") : t("packagekit.notSupported")}</li>
              <li>{packagekit.roles.updatePackages ? t("packagekit.updatePackages") : t("packagekit.notSupported")}</li>
            </ul>
            <label class="field" style="margin-top: 16px;">{t("packagekit.packageNameLabel")}<input bind:value={packageQuery} disabled={packagekit.busy} placeholder={t("packagekit.packageNamePlaceholder")} autocomplete="off" spellcheck="false" /></label>
            <div class="actions" style="margin-top: 16px;">
              <button type="button" disabled={packagekit.busy || !packagekit.roles?.resolve || !packageQuery.trim()} onclick={() => void resolvePackage(packageQuery.trim())}>
                {t("packagekit.resolve")}
              </button>
              <button type="button" disabled={packagekit.busy || !packagekit.roles?.resolve || !packageQuery.trim()} onclick={() => void checkInstalledVersion(packageQuery.trim())}>
                {t("packagekit.installedVersion")}
              </button>
              <button type="button" disabled={packagekit.busy || !packagekit.roles?.installFiles} onclick={selectAndInstallPackageFiles}>
                {t("packagekit.installFiles")}
              </button>
              <button type="button" disabled={packagekit.busy || !packagekit.roles?.removePackages || !packageQuery.trim()} onclick={() => void removePackages([packageQuery.trim()])}>
                {t("packagekit.removePackages")}
              </button>
              <button type="button" disabled={packagekit.busy || !packagekit.roles?.updatePackages || !packageQuery.trim()} onclick={() => void updatePackages([packageQuery.trim()])}>
                {t("packagekit.updatePackages")}
              </button>
            </div>
          {/if}
          {#if packagekit.status === "in-progress"}
            <p role="status" aria-live="polite" style="margin-top: 12px;">{packagekit.operation}</p>
          {:else if packagekit.status === "success"}
            <p role="status" aria-live="polite" style="margin-top: 12px; color: var(--accent);">{packagekit.message}</p>
          {:else if packagekit.status === "failed"}
            <p role="status" aria-live="polite" style="margin-top: 12px; color: #b45309;">{packagekit.message}</p>
          {:else if packagekit.status === "cancelled"}
            <p role="status" aria-live="polite" style="margin-top: 12px;">{t("packagekit.cancelled")}</p>
          {:else if packagekit.status === "timed-out"}
            <p role="status" aria-live="polite" style="margin-top: 12px; color: #b45309;">{t("packagekit.timedOut")}</p>
          {:else if packagekit.status === "unsupported"}
            <p role="status" aria-live="polite" style="margin-top: 12px; color: #b45309;">{t("packagekit.useSystemPackageManager")}</p>
          {:else if packagekit.status === "opened"}
            <p role="status" aria-live="polite" style="margin-top: 12px;">{packagekit.message}</p>
          {/if}
          {#if packagekit.packages.length > 0}
            <ul style="margin: 12px 0 0; padding: 0; list-style: none; display: grid; gap: 8px;">
              {#each packagekit.packages as item (item.packageId)}
                <li style="font-size: 13px;">
                  <strong>{item.name}</strong> {item.version} <span style="color: var(--muted);">({item.arch})</span>
                  {#if item.summary}<br /><span style="color: var(--muted);">{item.summary}</span>{/if}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </section>
      {/if}
      <section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="backup-heading">
        <h2 id="backup-heading">{t("settingsPage.backups")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.backupDesc")}</p>
          <div class="actions">
            <button disabled={!ready || busy} onclick={() => run(exportJson)}>{t("settingsPage.export")}</button>
            <button disabled={!ready || busy} onclick={() => run(importJson)}>{t("settingsPage.import")}</button>
          </div>
          <label class="field">{t("settingsPage.importFromSharedGist")}
            <input bind:value={sharedGist} disabled={busy} placeholder={t("settingsPage.sharedGistPlaceholder")} />
          </label>
          <p>{t("settingsPage.importSharedDesc")}</p>
          <div class="actions"><button class="secondary" disabled={!ready || busy || !sharedGist.trim()} onclick={() => runGithub(importSharedGist)}>{t("settingsPage.previewGistImport")}</button></div>
        </div>
      </section>

{#if pendingBackup}
      <section class="settings-group backup-group review-panel" aria-labelledby="preview-heading">
        <h2 id="preview-heading">{t("settingsPage.reviewBackup")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.appsExported", { count: pendingBackup.sources.length, date: pendingBackup.exportedAt })}</p>
          {#if pendingBackup.sources.length}
            <ul>{#each pendingBackup.sources.slice(0, 8) as source}<li>{source.repo}</li>{/each}</ul>
            {#if pendingBackup.sources.length > 8}<p>{t("settingsPage.andMoreApps", { count: pendingBackup.sources.length - 8 })}</p>{/if}
          {/if}
          <label class="field">{t("settingsPage.importBehavior")}
            <select bind:value={importMode} disabled={busy}>
              <option value="merge">{t("settingsPage.mergeOption")}</option>
              <option value="replace">{t("settingsPage.replaceOption")}</option>
            </select>
          </label>
          {#if importMode === "replace"}<p class="warning">{t("settingsPage.replaceWarning")}</p>{/if}
          <label class="check-field"><input type="checkbox" bind:checked={applyPreferences} disabled={busy} />{t("settingsPage.applyPreferences")}</label>
          <p>{t("settingsPage.backupPrefs", { background: pendingBackup.settings.backgroundEnabled ? "on" : "off", startOnLogin: pendingBackup.settings.startOnLogin ? "on" : "off" })}</p>
          <p>{t("settingsPage.identifiersPreserved")}</p>
          <div class="actions">
            <button disabled={busy} onclick={() => run(applyImport)}>{t("settingsPage.confirmImport")}</button>
            <button class="secondary" disabled={busy} onclick={() => pendingBackup = null}>{t("settingsPage.cancel")}</button>
          </div>
        </div>
      </section>
    {/if}

<section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="github-heading">
        <h2 id="github-heading">{t("settingsPage.githubBackups")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.githubDesc")}</p>
          {#if githubBusy}<p role="status" aria-live="polite">{connectionStatus || t("settingsPage.working")}</p>{/if}
          {#if login}
            <div class="account-row"><strong>{t("settingsPage.connectedAs", { login })}</strong><button class="secondary" disabled={busy} onclick={() => runGithub(disconnect)}>{t("settingsPage.disconnect")}</button></div>
            <p>{t("settingsPage.signInStored")}</p>
            {#if !backupsLoaded}
              <p>{t("settingsPage.loadBackupsDesc")}</p>
              <div class="actions"><button disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.loadBackups")}</button></div>
            {:else if !gists.length}
              <p>{t("settingsPage.createBackupDesc")}</p>
              {@render backupVisibility()}
              <div class="actions">
                <button disabled={!ready || busy} onclick={() => runGithub(() => uploadGist(null))}>{t("settingsPage.createBackup")}</button>
                <button class="secondary" disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.refresh")}</button>
              </div>
            {:else}
              {#if gists.length > 1}
                <label class="field">{t("settingsPage.mainBackup")}
                  <select value={selectedGist} disabled={busy} onchange={(event) => selectMainBackup(event.currentTarget.value)}>
                    <option value="">{t("settingsPage.chooseMainBackup")}</option>
                    {#each gists as gist}<option value={gist.id}>{t("settingsPage.backupDescription", { description: gist.description || t("settingsPage.updainiumBackup"), date: new Date(gist.updated_at).toLocaleString(), id: gist.id.slice(0, 8), visibility: gist.public ? t("settingsPage.public") : t("settingsPage.secret") })}</option>{/each}
                  </select>
                </label>
                <p>{t("settingsPage.backupChoiceRemembered")}</p>
              {/if}
              {#if mainBackup}
                <p><strong>{t("settingsPage.mainBackupUpdated", { visibility: mainBackup.public ? t("settingsPage.public") : t("settingsPage.secret") })}</strong><br />{t("settingsPage.lastUpdated", { date: new Date(mainBackup.updated_at).toLocaleString() })}</p>
                <p>{t("settingsPage.updatesReuseGist")}</p>
              {:else}
                <p>{t("settingsPage.selectGistToUpdate")}</p>
              {/if}
              <div class="actions">
                <button disabled={!ready || busy || !mainBackup} onclick={() => runGithub(prepareUpdate)}>{t("settingsPage.updateBackup")}</button>
                <button class="secondary" disabled={!ready || busy || !mainBackup} onclick={() => runGithub(prepareRestore)}>{t("settingsPage.restoreBackup")}</button>
                <button class="secondary" disabled={busy || !mainBackup} onclick={() => runGithub(() => openGist(selectedGist))}>{t("settingsPage.openGist")}</button>
                <button class="secondary" disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.refresh")}</button>
              </div>
              {#if confirmUpload && mainBackup}
                <div class="upload-confirm">
                  <p>{t("settingsPage.latestBackupUpdated", { date: new Date(mainBackup.updated_at).toLocaleString() })}</p>
                  <p>{t("settingsPage.uploadCurrentAsRevision")}</p>
                  <div class="actions">
                    <button disabled={busy} onclick={() => runGithub(() => uploadGist(selectedGist))}>{t("settingsPage.confirmUpdate")}</button>
                    <button class="secondary" disabled={busy} onclick={() => confirmUpload = false}>{t("settingsPage.cancel")}</button>
                  </div>
                </div>
              {/if}
              {#if showRestore}
                <div class="upload-confirm">
                  <label class="field">{t("settingsPage.versionToRestore")}
                    <select bind:value={selectedRevision} disabled={busy}>
                      <option value="">{t("settingsPage.latestVersion")}</option>
                      {#each revisions.slice(1) as revision}<option value={revision.version}>{t("settingsPage.revisionOption", { date: new Date(revision.committed_at).toLocaleString(), id: revision.version.slice(0, 8) })}</option>{/each}
                    </select>
                  </label>
                  <p>{t("settingsPage.chooseLatestOrOlder")}</p>
                  <div class="actions">
                    <button disabled={busy} onclick={() => runGithub(downloadGist)}>{t("settingsPage.previewRestore")}</button>
                    <button class="secondary" disabled={busy} onclick={() => showRestore = false}>{t("settingsPage.cancel")}</button>
                  </div>
                </div>
              {/if}
              <details class="additional-backup">
                <summary>{t("settingsPage.createSeparateBackup")}</summary>
                <p>{t("settingsPage.separateBackupDesc")}</p>
                {@render backupVisibility()}
                <div class="actions"><button class="secondary" disabled={!ready || busy} onclick={() => runGithub(() => uploadGist(null))}>{t("settingsPage.createSeparateBackupBtn")}</button></div>
              </details>
            {/if}
          {:else}
            <p>{t("settingsPage.createTokenDesc")}</p>
            <div class="actions">
              <button type="button" class="secondary" disabled={busy} onclick={() => runGithub(() => openUrl("https://github.com/settings/tokens/new?scopes=gist&description=Updainium"))}>{t("settingsPage.createGithubToken")}</button>
            </div>
            <form onsubmit={(event) => { event.preventDefault(); if (accessToken.trim()) void runGithub(connectToken); }}>
              <label class="field">{t("settingsPage.githubTokenLabel")}<input type="password" bind:value={accessToken} disabled={busy} autocomplete="off" spellcheck="false" /></label>
              <div class="actions"><button type="submit" disabled={busy || !accessToken.trim()}>{githubBusy ? t("settingsPage.connecting") : t("settingsPage.connectToken")}</button></div>
            </form>
          {/if}
        </div>
      </section>

<section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="api-token-heading">
        <h2 id="api-token-heading">{t("settingsPage.apiToken")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.apiTokenDesc")}</p>
          {#if apiTokenSaved}
            <div class="account-row">
              <strong>{t("settingsPage.apiTokenSaved")}</strong>
              <button class="secondary" disabled={busy} onclick={clearApiToken}>{apiTokenBusy ? t("settingsPage.removing") : t("settingsPage.removeToken")}</button>
            </div>
            <p>{t("settingsPage.apiTokenStored")}</p>
          {:else}
            <p>{t("settingsPage.createTokenNoScopes")}</p>
            <div class="actions">
              <button type="button" class="secondary" disabled={busy} onclick={() => void openUrl("https://github.com/settings/tokens/new?description=Updainium")}>{t("settingsPage.createGithubTokenAlt")}</button>
            </div>
            <form onsubmit={(event) => { event.preventDefault(); if (apiToken.trim()) void saveApiToken(); }}>
              <label class="field">{t("settingsPage.githubTokenLabel2")}<input type="password" bind:value={apiToken} disabled={busy} autocomplete="off" spellcheck="false" /></label>
              <div class="actions"><button type="submit" disabled={busy || !apiToken.trim()}>{apiTokenBusy ? t("settingsPage.verifying") : t("settingsPage.saveToken")}</button></div>
            </form>
          {/if}
        </div>
      </section>
      {#if busy}<p role="status" class="busy-status">{t("settingsPage.working")}</p>{/if}
  </section>
</main>

<dialog bind:this={githubDialog} class="github-progress" aria-labelledby="github-progress-title" oncancel={(event) => { event.preventDefault(); void cancelGithub(); }}>
  <h2 id="github-progress-title">{t("settingsPage.connectingToGithub")}</h2>
  <div class="group-body">
    <div class="progress-track" aria-hidden="true"><span></span></div>
    <p role="status" aria-live="polite">{connectionStatus || t("settingsPage.waitingForGithub")}</p>
    <div class="actions"><button class="secondary" disabled={cancellingGithub} onclick={cancelGithub}>{cancellingGithub ? t("settingsPage.cancelling") : t("settingsPage.cancel")}</button></div>
  </div>
</dialog>
{#if releaseNotesTranslationConfirmOpen}
  <dialog bind:this={releaseNotesTranslationDialog} class="release-notes-translation-dialog" aria-labelledby="rnt-dialog-title" oncancel={(event) => { event.preventDefault(); cancelReleaseNotesTranslation(); }}>
    <h2 id="rnt-dialog-title">{t("settingsPage.enableLocalTranslation")}</h2>
    <div class="group-body">
      <p>{t("settingsPage.localTranslationDesc1")}</p>
      <p>{t("settingsPage.localTranslationDesc2")}</p>
      {#if releaseNotesTranslationDownloadProgress}
        <p class="release-notes-translation-legend">{releaseNotesTranslationDownloadProgress}</p>
        <div class="progress-track" aria-hidden="true">
          <span style="width: {releaseNotesTranslationDownloadPct}%"></span>
        </div>
      {/if}
      <div class="actions">
        <button class="secondary" type="button" disabled={releaseNotesTranslationPending} onclick={cancelReleaseNotesTranslation}>{t("settingsPage.cancel")}</button>
        <button type="button" disabled={releaseNotesTranslationPending} onclick={confirmReleaseNotesTranslation}>
          {releaseNotesTranslationPending ? t("settingsPage.downloading") : t("settingsPage.downloadAndEnable")}
        </button>
      </div>
    </div>
  </dialog>
{/if}

<style>
  :global(*) { box-sizing: border-box; }
  :global(:root) { --page: #fff8ff; --surface: #f7f0f8; --surface-raised: #fffaff; --surface-muted: #eee7f0; --text: #24212a; --muted: #56515d; --subtle: #817b87; --border: #e9e0ec; --accent: #705394; }
  :global(body) { margin: 0; color: var(--text); background: var(--page); font-family: "Roboto", "Segoe UI", sans-serif; font-size: 14px; -webkit-font-smoothing: antialiased; }
  .settings-page { min-height: 100vh; }
  .github-progress { width: min(440px, calc(100vw - 40px)); padding: 0; border: 1px solid var(--border); border-radius: 24px; color: var(--text); background: var(--surface-raised); box-shadow: 0 16px 64px #0004; }
  .github-progress::backdrop { background: #0006; }
  .progress-track { height: 4px; overflow: hidden; border-radius: 4px; background: var(--surface-muted); margin-top: 12px; }
  .progress-track span { display: block; height: 100%; background: var(--accent); animation: github-progress 1.2s ease-in-out infinite alternate; }
  .progress-track span[style] { animation: none; transition: width 0.2s ease; }
  @keyframes github-progress { from { transform: translateX(-100%); } to { transform: translateX(250%); } }
  @media (prefers-reduced-motion: reduce) { .progress-track span { animation: none; width: 100%; } }
  .backup-group { margin-top: 24px; }
  .group-body { padding: 0 26px 24px; }
  .group-body p { color: var(--muted); line-height: 1.55; }
  .group-body .installer-cache-summary { margin: 12px 0 0; color: var(--text); font-weight: 500; }
  .group-body .installer-cache-path { margin: 6px 0 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; overflow-wrap: anywhere; }
  .group-body ul { padding-left: 22px; line-height: 1.7; overflow-wrap: anywhere; }
  .actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 16px; }
  button { border: 1px solid transparent; border-radius: 22px; padding: 11px 18px; background: var(--accent); color: var(--page); font: inherit; font-weight: 500; cursor: pointer; }
  button.secondary { color: var(--text); border-color: var(--border); background: var(--surface-raised); }
  button:disabled { opacity: .5; cursor: default; }
  button:focus-visible, input:focus-visible, select:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
  .field { display: grid; gap: 8px; margin: 16px 0; font-weight: 500; }
  .field input, .field select { width: 100%; min-width: 0; padding: 12px 16px; border: 1px solid var(--border); border-radius: 12px; color: var(--text); background: var(--surface-raised); font: inherit; transition: border-color .16s ease, box-shadow .16s ease; }
  .field select { appearance: none; -webkit-appearance: none; -moz-appearance: none; background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='20' height='20' viewBox='0 0 24 24' fill='none' stroke='%2356515d' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpolyline points='6 9 12 15 18 9'%3E%3C/polyline%3E%3C/svg%3E"); background-repeat: no-repeat; background-position: right 12px center; background-size: 20px; padding-right: 40px; cursor: pointer; }
  .field select:hover:not(:disabled) { border-color: var(--accent); }
  .field select:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 15%, transparent); }
  .field select:disabled { opacity: .5; cursor: default; }
  .check-field { display: flex; align-items: center; gap: 10px; margin: 20px 0 0; }
  .check-field input { accent-color: var(--accent); }
  .account-row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; margin-top: 12px; }
  .additional-backup { margin-top: 24px; }
  .additional-backup summary { cursor: pointer; color: var(--muted); }
  .upload-confirm { margin-top: 18px; padding: 4px 16px 16px; border: 1px solid var(--border); border-radius: 16px; overflow-wrap: anywhere; }
  .group-body .warning { color: #b45309; }
  .busy-status { color: var(--muted); }
  .content { width: min(880px, 100%); margin: 0 auto; padding: 72px 52px 60px; }
  .page-heading { display: flex; align-items: center; gap: 15px; margin-bottom: 34px; }
  .back-button { display: grid; width: 38px; height: 38px; flex: 0 0 auto; place-items: center; border-radius: 50%; color: var(--text); text-decoration: none; transition: background .16s ease, transform .16s ease; }
  .back-button:hover { background: var(--surface-muted); }
  .back-button:active { transform: translateX(-2px); }
  .back-button svg { width: 23px; height: 23px; fill: currentColor; stroke: none; }
  h1 { margin: 0; color: var(--text); font-size: 36px; font-weight: 500; letter-spacing: -.8px; }
  .page-heading p { margin: 9px 0 0; color: var(--muted); font-size: 14px; }
  .settings-group { max-width: 760px; overflow: hidden; border: 1px solid transparent; border-radius: 24px; background: var(--surface); }
  .settings-group { transition: opacity .2s ease; }
  .release-notes-translation-legend { margin: 12px 0 0; padding: 0; color: var(--muted, #56515d); font-size: 13px; line-height: 1.5; }
  .settings-group .field { margin-top: 12px; }
  .release-notes-translation-dialog { width: min(480px, calc(100vw - 40px)); padding: 0; border: 1px solid var(--border); border-radius: 24px; color: var(--text); background: var(--surface-raised); box-shadow: 0 16px 64px #0004; }
  .release-notes-translation-dialog::backdrop { background: #0006; }
  .release-notes-translation-dialog h2 { margin: 0; padding: 22px 26px 12px; color: var(--text); font-size: 20px; font-weight: 500; }
  .release-notes-translation-dialog .group-body { padding: 0 26px 24px; }
  .release-notes-translation-dialog .group-body p { color: var(--muted); line-height: 1.55; margin: 0 0 12px; }
  .settings-group.review-dimmed { opacity: .3; }
  .review-panel { border-color: var(--accent); box-shadow: 0 4px 24px color-mix(in srgb, var(--accent) 12%, transparent); scroll-margin-top: 24px; }
  @media (prefers-reduced-motion: reduce) {
    .settings-group { transition: none; }
  }
  h2 { margin: 0; padding: 22px 26px 12px; color: var(--text); font-size: 20px; font-weight: 500; }
  .setting-row { display: flex; min-height: 86px; align-items: center; justify-content: space-between; gap: 24px; padding: 17px 26px; cursor: pointer; }
  .setting-row + .setting-row { border-top: 1px solid color-mix(in srgb, var(--border) 70%, transparent); }
  .interval-row { align-items: flex-start; }
  .interval-slider { display: grid; flex: 0 0 320px; gap: 6px; min-width: 220px; padding-top: 4px; }
  .interval-control { position: relative; height: 44px; }
  .interval-track { position: absolute; top: 50%; right: 0; left: 0; height: 16px; transform: translateY(-50%); border-radius: 999px; background: linear-gradient(to right, var(--accent, #705394) var(--fill), #e2ddf6 var(--fill)); }
  .interval-stop { position: absolute; top: 50%; width: 4px; height: 4px; margin: -2px 0 0 -2px; border-radius: 50%; background: var(--accent, #705394); }
  .interval-stop.reached { background: #fff; }
  .interval-input { position: absolute; inset: 0 14px; height: 100%; margin: 0; background: transparent; appearance: none; -webkit-appearance: none; cursor: pointer; }
  .interval-input::-webkit-slider-runnable-track { height: 100%; background: transparent; }
  .interval-input::-webkit-slider-thumb { -webkit-appearance: none; width: 4px; height: 28px; margin-top: 8px; border: 0; border-radius: 2px; background: var(--accent, #705394); }
  .interval-input::-moz-range-track { height: 100%; background: transparent; }
  .interval-input::-moz-range-thumb { width: 4px; height: 28px; margin-top: 8px; border: 0; border-radius: 2px; background: var(--accent, #705394); }
  .interval-input:focus-visible { outline: none; }
  .interval-input:focus-visible::-webkit-slider-thumb { box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent, #705394) 25%, transparent); }
  .interval-input:disabled { cursor: default; opacity: .5; }
  .interval-stops { position: relative; height: 40px; font-size: 12px; color: var(--muted); }
  .interval-stops span { position: absolute; top: 8px; transform: translateX(-50%); white-space: nowrap; width: 64px; text-align: center; letter-spacing: 0.3px; font-weight: 500; }


  .interval-stops .active { color: var(--accent); font-weight: 600; }
  .setting-copy { display: grid; gap: 6px; }
  .setting-copy strong { color: var(--text); font-size: 15px; font-weight: 500; }
  .setting-copy span { color: var(--muted); font-size: 13px; line-height: 1.45; }
  .material-switch { position: relative; display: grid; width: 52px; height: 32px; flex: 0 0 auto; place-items: center; }
  .material-switch input { position: absolute; z-index: 1; inset: 0; width: 100%; height: 100%; margin: 0; opacity: 0; cursor: pointer; }
  .switch-track { display: flex; width: 52px; height: 32px; align-items: center; padding: 0 4px; border: 2px solid var(--muted); border-radius: 16px; background: transparent; transition: background .16s ease, border-color .16s ease; }
  .switch-track::before { width: 16px; height: 16px; border-radius: 50%; background: var(--muted); content: ""; transition: width .16s ease, height .16s ease, transform .16s ease, background .16s ease; }
  .material-switch input:checked + .switch-track { border-color: var(--accent); background: var(--accent); }
  .material-switch input:checked + .switch-track::before { width: 24px; height: 24px; transform: translateX(18px); background: var(--surface-raised); }
  .material-switch input:focus-visible + .switch-track { outline: 3px solid color-mix(in srgb, var(--accent) 35%, transparent); outline-offset: 3px; }
  .material-switch input:disabled { cursor: wait; }
  .material-switch input:disabled + .switch-track { opacity: .55; }
  @media (max-width: 760px) {
    .content { padding: 48px 20px 40px; }
    .page-heading { margin-bottom: 24px; }
    .back-button { width: 34px; height: 34px; }
    h1 { font-size: 30px; }
    .settings-group { border-radius: 22px; }
    h2 { padding: 19px 20px 10px; }
    .setting-row { min-height: 78px; gap: 14px; padding: 15px 20px; }
  }
  @media (max-width: 420px) {
    .content { padding: 32px 16px; }
    .setting-row { align-items: flex-start; }
    .setting-copy span { max-width: 250px; }
  }
  @media (prefers-color-scheme: dark) {
    :global(:root) { --page: #151217; --surface: #201d23; --surface-raised: #252128; --surface-muted: #302b34; --text: #f0eaf3; --muted: #c4bbc9; --subtle: #a29aa8; --border: #39333d; --accent: #d2b7ff; }
  }
</style>
