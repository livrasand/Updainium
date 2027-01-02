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
  import UpdateIntervalSlider from "#lib/components/UpdateIntervalSlider.svelte";
  import { LogViewer } from "#lib/components/index.js";
  import { applyLoggingConfig, getLogVerbosity, getUtcOffsetMinutes, GLOBAL_LOG_ID, isLoggingEnabled, type LogVerbosity } from "#lib/logging/index.ts";
  import { allPackageManagers } from "../../lib/packageManagers/index.js";
  import ProfilesSection from "./ProfilesSection.svelte";
  import { backupCatalog, getActiveProfile, loadCatalog, restoreFromBackup, restoreProfilesFromBackup, updateProfileApps } from "#lib/profiles/storage";
  import { showSnackbar } from "#lib/snackbar.svelte";
  import type { PackageKitRoles } from "#lib/packagekit";
  import { clearReleaseNotesTranslationCache, preloadTranslationModel } from "#lib/releaseNotes";
  import { clearInstalledVersionCache } from "#lib/installedDetection";
import { locale, locales, t } from "#lib/i18n";

  let backgroundEnabled = $state(false);
  let startOnLogin = $state(false);
  type HostCapabilities = { flatpak: boolean; tray: boolean; autostart: boolean; packages: boolean };
  let hostCapabilities = $state<HostCapabilities | null>(null);
  let linuxPlatform = $state(false);
  let urlHandlerEnabled = $state(false);
  let cliToolEnabled = $state(false);
  let cliToolPath = $state("");
  let cliToolUnavailable = $state(false);
  let installDebWithCommand = $state(false);
  let packageManagerDefault = $state<"source" | "package-manager">("source");
  let disabledPackageManagers = $state<string[]>([]);
  let autoLaunchAfterDownload = $state(true);
  let portableDirectory = $state("");
  let updateCheckInterval = $state<UpdateCheckInterval>("disabled");
  let releaseNotesTranslationEnabled = $state(false);
  let loggingEnabled = $state(true);
  let loggingMaxFileSizeMb = $state(5);
  let loggingMaxRotatedFiles = $state(5);
  let loggingAutoClearEnabled = $state(false);
  let loggingAutoClearDays = $state(30);
  let loggingVerbosity = $state<LogVerbosity>("info");
  let loggingUtcOffsetMinutes = $state<number | null>(null);
  const utcOffsetOptions = Array.from({ length: 27 }, (_, index) => -720 + index * 60);

  function formatUtcOffset(minutes: number): string {
    const sign = minutes < 0 ? "-" : "+";
    const absolute = Math.abs(minutes);
    return `UTC${sign}${String(Math.floor(absolute / 60)).padStart(2, "0")}:${String(absolute % 60).padStart(2, "0")}`;
  }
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
  let versionCacheSeconds = $state(3600);
  let versionDetectionTimeoutMs = $state(5000);
  let versionDetectionDebug = $state(false);
  let iconCacheSeconds = $state(3600);
  let detectionCacheStatus = $state("");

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
    if (!packagekit.roles?.installFiles) {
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

  function numberSetting(path: string, fallback: number): number {
    const value = Number(getSetting(path));
    return Number.isFinite(value) ? value : fallback;
  }

  async function setVersionCacheSeconds(value: string): Promise<void> {
    const seconds = Number(value);
    if (!Number.isFinite(seconds) || seconds < 0) return;
    versionCacheSeconds = seconds;
    await setSetting("plugins.versionDetection.cacheSeconds", seconds);
  }

  async function setVersionDetectionTimeoutMs(value: string): Promise<void> {
    const timeout = Number(value);
    if (!Number.isFinite(timeout) || timeout < 1) return;
    versionDetectionTimeoutMs = timeout;
    await setSetting("plugins.versionDetection.timeoutMs", timeout);
  }

  async function setVersionDetectionDebug(enabled: boolean): Promise<void> {
    versionDetectionDebug = enabled;
    await setSetting("plugins.versionDetection.debug", enabled);
  }

  async function setIconCacheSeconds(value: string): Promise<void> {
    const seconds = Number(value);
    if (!Number.isFinite(seconds) || seconds < 0) return;
    iconCacheSeconds = seconds;
    await setSetting("plugins.iconCache.seconds", seconds);
  }

  function clearDetectionCache(): void {
    clearInstalledVersionCache();
    detectionCacheStatus = t("settingsPage.detectionCacheCleared");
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
    const catalog = await loadCatalog();
    return JSON.stringify(createBackup({
      sources: catalog.profiles[catalog.activeProfile].apps,
      backgroundEnabled: getSettings().backgroundEnabled,
      mainBackups: getSettings().mainBackups,
      plugins: getSettings().plugins,
      profiles: Object.values(catalog.profiles),
      activeProfileId: catalog.activeProfile,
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
    const oldCatalog = await backupCatalog();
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
      if (backup.profiles?.length) await restoreProfilesFromBackup(backup.profiles, backup.activeProfileId, importMode);
      await updateProfileApps((await getActiveProfile()).id, nextSources);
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
      try { await restoreFromBackup(oldCatalog); } catch (rollback) { rollbackErrors.push(messageOf(rollback)); }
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
    versionCacheSeconds = numberSetting("plugins.versionDetection.cacheSeconds", 3600);
    versionDetectionTimeoutMs = numberSetting("plugins.versionDetection.timeoutMs", 5000);
    versionDetectionDebug = getSetting("plugins.versionDetection.debug") === true;
    iconCacheSeconds = numberSetting("plugins.iconCache.seconds", 3600);
    releaseNotesTranslationEnabled = getSetting("plugins.releaseNotes.enabled") === true;
    releaseNotesTranslationLanguage = (getSetting("plugins.releaseNotes.language") as string) || "en";
    loggingEnabled = isLoggingEnabled();
    loggingMaxFileSizeMb = Number(getSetting("plugins.logging.maxFileSizeMb") ?? 5);
    loggingMaxRotatedFiles = Number(getSetting("plugins.logging.maxRotatedFiles") ?? 5);
    loggingAutoClearEnabled = getSetting("plugins.logging.autoClearEnabled") === true;
    loggingAutoClearDays = Number(getSetting("plugins.logging.autoClearDays") ?? 30);
    loggingVerbosity = getLogVerbosity();
    loggingUtcOffsetMinutes = getUtcOffsetMinutes();
    try {
      startOnLogin = await invoke<boolean>("host_autostart_status");
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
    installDebWithCommand = getSettings().installDebWithCommand;
    packageManagerDefault = getSettings().packageManagerDefault;
    disabledPackageManagers = getSettings().disabledPackageManagers;
    autoLaunchAfterDownload = getSetting("plugins.autoLaunchAfterDownload") !== false;
    try {
      const configured = getSetting("plugins.portableDirectory");
      portableDirectory = typeof configured === "string" && configured.trim()
        ? configured.trim()
        : await invoke<string>("portable_default_directory");
    } catch {
      portableDirectory = "";
    }
    try {
      linuxPlatform = (await invoke<{ os: string }>("get_platform")).os === "linux";
      if (linuxPlatform) urlHandlerEnabled = await invoke<boolean>("get_url_handler_status");
      const cliTool = await invoke<{ installed: boolean; path: string; unavailable: boolean }>("get_cli_tool_info");
      cliToolEnabled = cliTool.installed;
      cliToolPath = cliTool.path;
      cliToolUnavailable = cliTool.unavailable;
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
      showSnackbar(t(enabled ? "settingsPage.urlHandlerEnabled" : "settingsPage.urlHandlerDisabled"));
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }

  async function setInstallDebWithCommand(enabled: boolean): Promise<void> {
    await updateSettings((current) => ({ ...current, installDebWithCommand: enabled }));
    installDebWithCommand = enabled;
    showSnackbar(t(enabled ? "settingsPage.installDebWithCommandEnabled" : "settingsPage.installDebWithCommandDisabled"));
  }

  async function setPackageManagerDefault(value: "source" | "package-manager"): Promise<void> {
    await updateSettings((current) => ({ ...current, packageManagerDefault: value }));
    packageManagerDefault = value;
  }

  async function setPackageManagerEnabled(name: string, enabled: boolean): Promise<void> {
    const next = enabled
      ? disabledPackageManagers.filter((item) => item !== name)
      : [...disabledPackageManagers, name];
    await updateSettings((current) => ({ ...current, disabledPackageManagers: next }));
    disabledPackageManagers = next;
  }

  async function setAutoLaunchAfterDownload(enabled: boolean): Promise<void> {
    await setSetting("plugins.autoLaunchAfterDownload", enabled);
    autoLaunchAfterDownload = enabled;
  }

  async function choosePortableDirectory(): Promise<void> {
    try {
      const selected = await openFileDialog({
        multiple: false,
        directory: true,
        title: t("settingsPage.portableDirectory"),
      });
      if (typeof selected !== "string") return;
      await setSetting("plugins.portableDirectory", selected);
      portableDirectory = selected;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
  }

  async function setCliToolInstalled(enabled: boolean): Promise<void> {
    try {
      await invoke("set_cli_tool_installed", { enabled });
      const cliTool = await invoke<{ installed: boolean; path: string; unavailable: boolean }>("get_cli_tool_info");
      cliToolEnabled = cliTool.installed;
      cliToolPath = cliTool.path;
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    }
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

  async function saveLoggingSetting(path: string, value: string | number | boolean | null): Promise<void> {
    await setSetting(path, value);
    await applyLoggingConfig();
  }

  async function setLoggingUtcOffsetMinutes(value: number | null): Promise<void> {
    loggingUtcOffsetMinutes = value;
    await saveLoggingSetting("plugins.logging.utcOffsetMinutes", value);
  }

  async function setLoggingEnabled(enabled: boolean): Promise<void> {
    loggingEnabled = enabled;
    await saveLoggingSetting("plugins.logging.enabled", enabled);
  }

  async function setLoggingMaxFileSizeMb(value: number): Promise<void> {
    loggingMaxFileSizeMb = Math.min(100, Math.max(1, Math.round(value) || 5));
    await saveLoggingSetting("plugins.logging.maxFileSizeMb", loggingMaxFileSizeMb);
  }

  async function setLoggingMaxRotatedFiles(value: number): Promise<void> {
    loggingMaxRotatedFiles = Math.min(20, Math.max(1, Math.round(value) || 5));
    await saveLoggingSetting("plugins.logging.maxRotatedFiles", loggingMaxRotatedFiles);
  }

  async function setLoggingAutoClearEnabled(enabled: boolean): Promise<void> {
    loggingAutoClearEnabled = enabled;
    await saveLoggingSetting("plugins.logging.autoClearEnabled", enabled);
  }

  async function setLoggingAutoClearDays(value: number): Promise<void> {
    loggingAutoClearDays = Math.min(365, Math.max(1, Math.round(value) || 30));
    await saveLoggingSetting("plugins.logging.autoClearDays", loggingAutoClearDays);
  }

  async function setLoggingVerbosity(level: LogVerbosity): Promise<void> {
    loggingVerbosity = level;
    await saveLoggingSetting("plugins.logging.verbosity", level);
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
  let showAdvancedSettings = $state(false);
</script>

<svelte:head>
  <title>{t("settingsPage.title")} \u2014 {t("app.name")}</title>
  <meta name="description" content={t("settingsPage.subtitle")} />
</svelte:head>

{#snippet backupVisibility()}
  <md-outlined-select label={t("settingsPage.backupVisibility")} value={gistVisibility} disabled={busy} onchange={(event: Event) => { gistVisibility = (event.currentTarget as HTMLInputElement).value as typeof gistVisibility; }}>
      <md-select-option value="secret"><div slot="headline">{t("settingsPage.secretOption")}</div></md-select-option>
      <md-select-option value="public"><div slot="headline">{t("settingsPage.publicOption")}</div></md-select-option>
    </md-outlined-select>
  {#if gistVisibility === "public"}<p class="warning">{t("settingsPage.publicWarning")}</p>{/if}
{/snippet}

<main class="settings-page">
  <section class="content">
      <div class="page-heading">
      <a class="back-button" href="/" aria-label={t("settingsPage.backToApps")} data-tooltip={t("settingsPage.backToApps")}>
        <md-icon aria-hidden="true">arrow_back</md-icon>
      </a>
      <div>
        <h1 class="md-typescale-headline-medium">{t("settingsPage.title")}</h1>
        <p>{t("settingsPage.subtitle")}</p>
        </div>
      </div>

      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="language-heading" style="margin-bottom: var(--space-24);">
        <h2 id="language-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">translate</span>{t("settingsPage.language")}</h2>
        <p class="section-guide">{t("guide.language")}</p>
        <div class="group-body">
          <md-outlined-select label={t("settingsPage.interfaceLanguage")} value={$locale} onchange={(event: Event) => { $locale = (event.currentTarget as HTMLInputElement).value as typeof $locale; }}>
              {#each locales as item (item.value)}
                <md-select-option value={item.value}><div slot="headline">{item.label}</div></md-select-option>
              {/each}
            </md-outlined-select>
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="startup-heading">
        <h2 id="startup-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">tune</span>{t("settingsPage.appBehavior")}</h2>
        <p class="section-guide">{t("guide.appBehavior")}</p>
        <!-- svelte-ignore a11y_label_has_associated_control -->
        <label class="setting-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.background")}</strong>
            <span>{t("settingsPage.backgroundDesc")}</span>
          </span>
          <md-switch selected={backgroundEnabled} disabled={!ready || busy || hostCapabilities?.tray === false} onchange={(event: Event) => run(() => setBackgroundEnabled((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.background")}></md-switch>
        </label>
        <!-- svelte-ignore a11y_label_has_associated_control -->
        <label class="setting-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.startOnLogin")}</strong>
            <span>{t("settingsPage.startOnLoginDesc")}</span>
          </span>
          <md-switch selected={startOnLogin} disabled={!ready || busy || hostCapabilities?.autostart === false} onchange={(event: Event) => run(() => setStartOnLogin((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.startOnLogin")}></md-switch>
        </label>
        <!-- svelte-ignore a11y_label_has_associated_control -->
        <label class="setting-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.autoLaunchAfterDownload")}</strong>
            <span>{t("settingsPage.autoLaunchAfterDownloadDesc")}</span>
          </span>
          <md-switch selected={autoLaunchAfterDownload} disabled={!ready || busy} onchange={(event: Event) => run(() => setAutoLaunchAfterDownload((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.autoLaunchAfterDownload")}></md-switch>
        </label>
        <div class="setting-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.portableDirectory")}</strong>
            <span>{t("settingsPage.portableDirectoryDesc")}</span>
            {#if portableDirectory}
              <span class="installer-cache-path">{portableDirectory}</span>
            {/if}
          </span>
          <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
          <md-outlined-button type="button" disabled={!ready || busy} onclick={() => void choosePortableDirectory()}>{t("settingsPage.choosePortableDirectory")}</md-outlined-button>
        </div>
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
          <!-- svelte-ignore a11y_label_has_associated_control -->
          <label class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.urlHandler")}</strong>
              <span>{t("settingsPage.urlHandlerDesc")}</span>
            </span>
            <md-switch selected={urlHandlerEnabled} disabled={!ready || busy} onchange={(event: Event) => run(() => setUrlHandlerEnabled((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.urlHandler")}></md-switch>
          </label>
          <!-- svelte-ignore a11y_label_has_associated_control -->
          <label class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.installDebWithCommand")}</strong>
              <span>{t("settingsPage.installDebWithCommandDesc")}</span>
            </span>
            <md-switch selected={installDebWithCommand} disabled={!ready || busy} onchange={(event: Event) => run(() => setInstallDebWithCommand((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.installDebWithCommand")}></md-switch>
          </label>
        {/if}
        {#if hostCapabilities?.flatpak !== true}
          <!-- svelte-ignore a11y_label_has_associated_control -->
          <label class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.cliTool")}</strong>
              <span>{t("settingsPage.cliToolDesc")}{cliToolPath ? ` (${cliToolPath})` : ""}</span>
            </span>
            <md-switch selected={cliToolEnabled} disabled={!ready || busy || cliToolUnavailable} onchange={(event: Event) => run(() => setCliToolInstalled((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.cliTool")}></md-switch>
          </label>
        {/if}
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="update-checks-heading" style="margin-top: var(--space-24);">
        <h2 id="update-checks-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">schedule</span>{t("settingsPage.updateChecks")}</h2>
        <p class="section-guide">{t("guide.updateChecks")}</p>
        <div class="setting-row interval-row">
          <span class="setting-copy">
            <strong>{t("settingsPage.frequency")}: {updateCheckLabels[updateCheckInterval]}</strong>
            <span>{updateCheckDescriptions[updateCheckInterval]}</span>
          </span>
          <div class="interval-slot">
            <UpdateIntervalSlider bind:value={updateCheckInterval} disabled={!ready || busy} onCommit={(interval) => run(() => setUpdateCheckInterval(interval))} />
          </div>
        </div>
      </section>
      <!-- Advanced settings toggle -->
      <div class="advanced-settings-toggle-row" style="margin-top: var(--space-32);">
        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
        <md-outlined-button
          class="adv-toggle"
          type="button"
          trailing-icon
          aria-expanded={showAdvancedSettings}
          onclick={() => (showAdvancedSettings = !showAdvancedSettings)}
        >
          {t("settingsPage.advancedSystemTitle")}
          <md-icon slot="icon" class="adv-chevron" class:expanded={showAdvancedSettings}>expand_more</md-icon>
        </md-outlined-button>
        <p class="adv-settings-hint">{t("settingsPage.tabAdvancedDesc")}</p>
      </div>

      {#if showAdvancedSettings}
        <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="package-managers-heading" style="margin-top: var(--space-24);">
          <h2 id="package-managers-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">inventory_2</span>{t("settingsPage.packageManagers")}</h2>
          <p class="section-guide">{t("guide.packageManagers")}</p>
          <md-outlined-select label={t("settingsPage.packageManagerDefault")} value={packageManagerDefault} disabled={!ready || busy} onchange={(event: Event) => run(() => setPackageManagerDefault((event.currentTarget as HTMLInputElement).value as "source" | "package-manager"))}>
            <md-select-option value="source"><div slot="headline">{t("settingsPage.packageManagerDefaultSource")}</div></md-select-option>
            <md-select-option value="package-manager"><div slot="headline">{t("settingsPage.packageManagerDefaultPackageManager")}</div></md-select-option>
          </md-outlined-select>
          {#each allPackageManagers as manager (manager)}
            <!-- svelte-ignore a11y_label_has_associated_control -->
            <label class="setting-row">
              <span class="setting-copy">
                <strong>{manager}</strong>
              </span>
              <md-switch selected={!disabledPackageManagers.includes(manager)} disabled={!ready || busy} onchange={(event: Event) => run(() => setPackageManagerEnabled(manager, (event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={manager}></md-switch>
            </label>
          {/each}
        </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="detection-cache-heading" style="margin-top: 24px;">
        <h2 id="detection-cache-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">cached</span>{t("settingsPage.detectionCache")}</h2>
        <p class="section-guide">{t("guide.detectionCache")}</p>
        <div class="group-body">
          <div class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.versionCacheSeconds")}</strong>
              <span>{t("settingsPage.versionCacheSecondsDesc")}</span>
            </span>
            <input type="number" min="0" step="1" value={versionCacheSeconds} disabled={!ready || busy} aria-label={t("settingsPage.versionCacheSeconds")} onchange={(event: Event) => void setVersionCacheSeconds((event.currentTarget as HTMLInputElement).value)} />
          </div>
          <div class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.versionDetectionTimeoutMs")}</strong>
              <span>{t("settingsPage.versionDetectionTimeoutMsDesc")}</span>
            </span>
            <input type="number" min="1" step="1" value={versionDetectionTimeoutMs} disabled={!ready || busy} aria-label={t("settingsPage.versionDetectionTimeoutMs")} onchange={(event: Event) => void setVersionDetectionTimeoutMs((event.currentTarget as HTMLInputElement).value)} />
          </div>
          <div class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.iconCacheSeconds")}</strong>
              <span>{t("settingsPage.iconCacheSecondsDesc")}</span>
            </span>
            <input type="number" min="0" step="1" value={iconCacheSeconds} disabled={!ready || busy} aria-label={t("settingsPage.iconCacheSeconds")} onchange={(event: Event) => void setIconCacheSeconds((event.currentTarget as HTMLInputElement).value)} />
          </div>
          <div class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.versionDetectionDebug")}</strong>
              <span>{t("settingsPage.versionDetectionDebugDesc")}</span>
            </span>
            <md-switch selected={versionDetectionDebug} disabled={!ready || busy} onchange={(event: Event) => run(() => setVersionDetectionDebug((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.versionDetectionDebug")}></md-switch>
          </div>
          <div class="actions">
            <md-outlined-button type="button" role="button" tabindex="0" disabled={!ready || busy} onclick={clearDetectionCache} onkeydown={(event: KeyboardEvent) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); clearDetectionCache(); } }}>{t("settingsPage.clearDetectionCacheBtn")}</md-outlined-button>
          </div>
          {#if detectionCacheStatus}
            <p role="status" aria-live="polite" style="font-size: 13px;">{detectionCacheStatus}</p>
          {/if}
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="release-notes-translation-heading" style="margin-top: var(--space-24);">
        <h2 id="release-notes-translation-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">notes</span>{t("settingsPage.releaseNotesTranslation")}</h2>
        <p class="section-guide">{t("guide.releaseNotesTranslation")}</p>
        <div class="group-body">
          <!-- svelte-ignore a11y_label_has_associated_control -->
          <label class="setting-row">
            <span class="setting-copy">
              <strong>{t("settingsPage.translateReleaseNotes")}</strong>
              <span>{t("settingsPage.translateReleaseNotesDesc")}</span>
            </span>
            <md-switch selected={releaseNotesTranslationEnabled} disabled={!ready || busy} onchange={(event: Event) => { const checked = (event.currentTarget as HTMLElement & { selected: boolean }).selected; (event.currentTarget as HTMLElement & { selected: boolean }).selected = releaseNotesTranslationEnabled; if (checked) run(() => requestReleaseNotesTranslationEnabled(true)); else run(() => requestReleaseNotesTranslationEnabled(false)); }} aria-label={t("settingsPage.translateReleaseNotes")}></md-switch>
          </label>
          <md-outlined-select label={t("settingsPage.preferredLanguage")}
              value={releaseNotesTranslationLanguage}
              disabled={!ready || busy || !releaseNotesTranslationEnabled}
              onchange={(event: Event) => { releaseNotesTranslationLanguage = (event.currentTarget as HTMLInputElement).value as typeof releaseNotesTranslationLanguage; run(() => setReleaseNotesTranslationLanguage(releaseNotesTranslationLanguage)); }}
            >
              <md-select-option value="sq"><div slot="headline">Shqip (Albanian)</div></md-select-option>
              <md-select-option value="ar"><div slot="headline">العربية (Arabic)</div></md-select-option>
              <md-select-option value="az"><div slot="headline">Azərbaycan (Azerbaijani)</div></md-select-option>
              <md-select-option value="bn"><div slot="headline">বাংলা (Bengali)</div></md-select-option>
              <md-select-option value="eu"><div slot="headline">Euskara (Basque)</div></md-select-option>
              <md-select-option value="bs"><div slot="headline">Bosanski (Bosnian)</div></md-select-option>
              <md-select-option value="bg"><div slot="headline">Български (Bulgarian)</div></md-select-option>
              <md-select-option value="ca"><div slot="headline">Català (Catalan)</div></md-select-option>
              <md-select-option value="zh-CN"><div slot="headline">简体中文 (Chinese Simplified)</div></md-select-option>
              <md-select-option value="zh-TW"><div slot="headline">繁體中文 (Chinese Traditional)</div></md-select-option>
              <md-select-option value="hr"><div slot="headline">Hrvatski (Croatian)</div></md-select-option>
              <md-select-option value="cs"><div slot="headline">Čeština (Czech)</div></md-select-option>
              <md-select-option value="da"><div slot="headline">Dansk (Danish)</div></md-select-option>
              <md-select-option value="nl"><div slot="headline">Nederlands (Dutch)</div></md-select-option>
              <md-select-option value="en"><div slot="headline">English</div></md-select-option>
              <md-select-option value="et"><div slot="headline">Eesti (Estonian)</div></md-select-option>
              <md-select-option value="fi"><div slot="headline">Suomi (Finnish)</div></md-select-option>
              <md-select-option value="fr"><div slot="headline">Français (French)</div></md-select-option>
              <md-select-option value="gl"><div slot="headline">Galego (Galician)</div></md-select-option>
              <md-select-option value="de"><div slot="headline">Deutsch (German)</div></md-select-option>
              <md-select-option value="el"><div slot="headline">Ελληνικά (Greek)</div></md-select-option>
              <md-select-option value="gu"><div slot="headline">ગુજરાતી (Gujarati)</div></md-select-option>
              <md-select-option value="he"><div slot="headline">עברית (Hebrew)</div></md-select-option>
              <md-select-option value="hi"><div slot="headline">हिन्दी (Hindi)</div></md-select-option>
              <md-select-option value="hu"><div slot="headline">Magyar (Hungarian)</div></md-select-option>
              <md-select-option value="is"><div slot="headline">Íslenska (Icelandic)</div></md-select-option>
              <md-select-option value="id"><div slot="headline">Bahasa Indonesia (Indonesian)</div></md-select-option>
              <md-select-option value="it"><div slot="headline">Italiano (Italian)</div></md-select-option>
              <md-select-option value="ja"><div slot="headline">日本語 (Japanese)</div></md-select-option>
              <md-select-option value="kn"><div slot="headline">ಕನ್ನಡ (Kannada)</div></md-select-option>
              <md-select-option value="ko"><div slot="headline">한국어 (Korean)</div></md-select-option>
              <md-select-option value="lv"><div slot="headline">Latviešu (Latvian)</div></md-select-option>
              <md-select-option value="lt"><div slot="headline">Lietuvių (Lithuanian)</div></md-select-option>
              <md-select-option value="ms"><div slot="headline">Bahasa Melayu (Malay)</div></md-select-option>
              <md-select-option value="ml"><div slot="headline">മലയാളം (Malayalam)</div></md-select-option>
              <md-select-option value="nb"><div slot="headline">Norsk bokmål (Norwegian Bokmål)</div></md-select-option>
              <md-select-option value="fa"><div slot="headline">فارسی (Persian)</div></md-select-option>
              <md-select-option value="pl"><div slot="headline">Polski (Polish)</div></md-select-option>
              <md-select-option value="pt"><div slot="headline">Português (Portuguese)</div></md-select-option>
              <md-select-option value="ro"><div slot="headline">Română (Romanian)</div></md-select-option>
              <md-select-option value="ru"><div slot="headline">Русский (Russian)</div></md-select-option>
              <md-select-option value="sr"><div slot="headline">Српски (Serbian)</div></md-select-option>
              <md-select-option value="sk"><div slot="headline">Slovenčina (Slovak)</div></md-select-option>
              <md-select-option value="sl"><div slot="headline">Slovenščina (Slovenian)</div></md-select-option>
              <md-select-option value="es"><div slot="headline">Español (Spanish)</div></md-select-option>
              <md-select-option value="sv"><div slot="headline">Svenska (Swedish)</div></md-select-option>
              <md-select-option value="ta"><div slot="headline">தமிழ் (Tamil)</div></md-select-option>
              <md-select-option value="te"><div slot="headline">తెలుగు (Telugu)</div></md-select-option>
              <md-select-option value="th"><div slot="headline">ไทย (Thai)</div></md-select-option>
              <md-select-option value="tr"><div slot="headline">Türkçe (Turkish)</div></md-select-option>
              <md-select-option value="uk"><div slot="headline">Українська (Ukrainian)</div></md-select-option>
              <md-select-option value="vi"><div slot="headline">Tiếng Việt (Vietnamese)</div></md-select-option>
            </md-outlined-select>
          <div class="actions">
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-outlined-button type="button" disabled={busy} onclick={clearTranslationCache}>{t("settingsPage.clearTranslationCacheBtn")}</md-outlined-button>
          </div>
          {#if translationCacheStatus}
            <p style="margin: 0 var(--space-24) var(--space-16); font-size: var(--text-body);">{translationCacheStatus}</p>
          {/if}
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="installer-cache-heading" style="margin-top: var(--space-24);">
        <h2 id="installer-cache-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">download</span>{t("settingsPage.installerCache")}</h2>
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
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-outlined-button type="button" disabled={!ready || installerCacheBusy} onclick={() => void openInstallerCacheFolder()}>{t("settingsPage.openInstallerCacheFolder")}</md-outlined-button>
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-outlined-button type="button" disabled={!ready || installerCacheBusy} onclick={() => void clearInstallerCache()}>
              {installerCacheBusy ? t("settingsPage.installerCacheClearing") : t("settingsPage.clearInstallerCacheBtn")}
            </md-outlined-button>
          </div>
          {#if installerCacheStatus}
            <p role="status" aria-live="polite" style="font-size: var(--text-body);">{installerCacheStatus}</p>
          {/if}
        </div>
      </section>
      {#if linuxPlatform}
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="packagekit-heading" style="margin-top: var(--space-24);">
        <h2 id="packagekit-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">package_2</span>{t("packagekit.title")}</h2>
        <div class="group-body">
          <p>{t("packagekit.subtitle")}</p>
          {#if packagekit.available === null}
            <p role="status" aria-live="polite">{t("settingsPage.working")}</p>
          {:else if !packagekit.available}
            <p role="status" aria-live="polite">{t("packagekit.notAvailable")}</p>
            {#if hostCapabilities?.flatpak}
              <div class="actions" style="margin-top: var(--space-16);">
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-filled-tonal-button type="button" disabled={packagekit.busy} onclick={selectAndInstallPackageFiles}>
                  {t("packagekit.installFiles")}
                </md-filled-tonal-button>
              </div>
            {:else}
              <p class="warning">{t("packagekit.notAvailableAction")}</p>
            {/if}
          {:else if packagekit.roles}
            <p role="status" aria-live="polite">{t("packagekit.available")}</p>
            <ul style="margin: var(--space-16) 0 0; padding-left: var(--space-24); color: var(--muted); font-size: var(--text-body);">
              <li>{packagekit.roles.resolve ? t("packagekit.resolve") : t("packagekit.notSupported")}</li>
              <li>{packagekit.roles.installFiles ? t("packagekit.installFiles") : t("packagekit.notSupported")}</li>
              <li>{packagekit.roles.removePackages ? t("packagekit.removePackages") : t("packagekit.notSupported")}</li>
              <li>{packagekit.roles.updatePackages ? t("packagekit.updatePackages") : t("packagekit.notSupported")}</li>
            </ul>
            <md-outlined-text-field label={t("packagekit.packageNameLabel")} disabled={packagekit.busy} autocomplete="off" spellcheck="false" value={packageQuery} oninput={(event: Event) => { packageQuery = (event.currentTarget as HTMLInputElement).value as typeof packageQuery; }}></md-outlined-text-field>
            <div class="actions" style="margin-top: var(--space-16);">
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-filled-tonal-button type="button" disabled={packagekit.busy || !packagekit.roles?.resolve || !packageQuery.trim()} onclick={() => void resolvePackage(packageQuery.trim())}>
                {t("packagekit.resolve")}
              </md-filled-tonal-button>
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-filled-tonal-button type="button" disabled={packagekit.busy || !packagekit.roles?.resolve || !packageQuery.trim()} onclick={() => void checkInstalledVersion(packageQuery.trim())}>
                {t("packagekit.installedVersion")}
              </md-filled-tonal-button>
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-filled-tonal-button type="button" disabled={packagekit.busy || !packagekit.roles?.installFiles} onclick={selectAndInstallPackageFiles}>
                {t("packagekit.installFiles")}
              </md-filled-tonal-button>
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-filled-tonal-button type="button" disabled={packagekit.busy || !packagekit.roles?.removePackages || !packageQuery.trim()} onclick={() => void removePackages([packageQuery.trim()])}>
                {t("packagekit.removePackages")}
              </md-filled-tonal-button>
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-filled-tonal-button type="button" disabled={packagekit.busy || !packagekit.roles?.updatePackages || !packageQuery.trim()} onclick={() => void updatePackages([packageQuery.trim()])}>
                {t("packagekit.updatePackages")}
              </md-filled-tonal-button>
            </div>
          {/if}
          {#if packagekit.status === "in-progress"}
            <p role="status" aria-live="polite" style="margin-top: var(--space-16);">{packagekit.operation}</p>
          {:else if packagekit.status === "success"}
            <p role="status" aria-live="polite" style="margin-top: var(--space-16); color: var(--accent);">{packagekit.message}</p>
          {:else if packagekit.status === "failed"}
            <p role="status" aria-live="polite" style="margin-top: var(--space-16); color: var(--state-warning);">{packagekit.message}</p>
          {:else if packagekit.status === "cancelled"}
            <p role="status" aria-live="polite" style="margin-top: var(--space-16);">{t("packagekit.cancelled")}</p>
          {:else if packagekit.status === "timed-out"}
            <p role="status" aria-live="polite" style="margin-top: var(--space-16); color: var(--state-warning);">{t("packagekit.timedOut")}</p>
          {:else if packagekit.status === "unsupported"}
            <p role="status" aria-live="polite" style="margin-top: var(--space-16); color: var(--state-warning);">{t("packagekit.useSystemPackageManager")}</p>
          {:else if packagekit.status === "opened"}
            <p role="status" aria-live="polite" style="margin-top: var(--space-16);">{packagekit.message}</p>
          {/if}
          {#if packagekit.packages.length > 0}
            <ul style="margin: var(--space-16) 0 0; padding: 0; list-style: none; display: grid; gap: var(--space-8);">
              {#each packagekit.packages as item (item.packageId)}
                <li style="font-size: var(--text-body);">
                  <strong>{item.name}</strong> {item.version} <span style="color: var(--muted);">({item.arch})</span>
                  {#if item.summary}<br /><span style="color: var(--muted);">{item.summary}</span>{/if}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </section>
      {/if}
      <div inert={!!pendingBackup}>
        <ProfilesSection />
      </div>

      <section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="backup-heading">
        <h2 id="backup-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">backup</span>{t("settingsPage.backups")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.backupDesc")}</p>
          <div class="actions">
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-filled-tonal-button disabled={!ready || busy} onclick={() => run(exportJson)}>{t("settingsPage.export")}</md-filled-tonal-button>
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-filled-tonal-button disabled={!ready || busy} onclick={() => run(importJson)}>{t("settingsPage.import")}</md-filled-tonal-button>
          </div>
          <md-outlined-text-field label={t("settingsPage.importFromSharedGist")} disabled={busy} value={sharedGist} oninput={(event: Event) => { sharedGist = (event.currentTarget as HTMLInputElement).value as typeof sharedGist; }}></md-outlined-text-field>
          <p>{t("settingsPage.importSharedDesc")}</p>
          <div class="actions"><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-outlined-button disabled={!ready || busy || !sharedGist.trim()} onclick={() => runGithub(importSharedGist)}>{t("settingsPage.previewGistImport")}</md-outlined-button></div>
        </div>
      </section>

{#if pendingBackup}
      <section class="settings-group backup-group review-panel" aria-labelledby="preview-heading">
        <h2 id="preview-heading" class="md-typescale-title-small">{t("settingsPage.reviewBackup")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.appsExported", { count: pendingBackup.sources.length, date: pendingBackup.exportedAt })}</p>
          {#if pendingBackup.sources.length}
            <ul>{#each pendingBackup.sources.slice(0, 8) as source}<li>{source.repo}</li>{/each}</ul>
            {#if pendingBackup.sources.length > 8}<p>{t("settingsPage.andMoreApps", { count: pendingBackup.sources.length - 8 })}</p>{/if}
          {/if}
          <md-outlined-select label={t("settingsPage.importBehavior")} value={importMode} disabled={busy} onchange={(event: Event) => { importMode = (event.currentTarget as HTMLInputElement).value as typeof importMode; }}>
              <md-select-option value="merge"><div slot="headline">{t("settingsPage.mergeOption")}</div></md-select-option>
              <md-select-option value="replace"><div slot="headline">{t("settingsPage.replaceOption")}</div></md-select-option>
            </md-outlined-select>
          {#if importMode === "replace"}<p class="warning">{t("settingsPage.replaceWarning")}</p>{/if}
          <!-- svelte-ignore a11y_label_has_associated_control -->
          <label class="check-field"><md-switch selected={applyPreferences} disabled={busy} onchange={(event: Event) => { applyPreferences = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }} aria-label={t("settingsPage.applyPreferences")}></md-switch>{t("settingsPage.applyPreferences")}</label>
          <p>{t("settingsPage.backupPrefs", { background: pendingBackup.settings.backgroundEnabled ? "on" : "off", startOnLogin: pendingBackup.settings.startOnLogin ? "on" : "off" })}</p>
          <p>{t("settingsPage.identifiersPreserved")}</p>
          <div class="actions">
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-filled-button disabled={busy} onclick={() => run(applyImport)}>{t("settingsPage.confirmImport")}</md-filled-button>
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-text-button disabled={busy} onclick={() => pendingBackup = null}>{t("settingsPage.cancel")}</md-text-button>
          </div>
        </div>
      </section>
    {/if}

<section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="github-heading">
        <h2 id="github-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">cloud</span>{t("settingsPage.githubBackups")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.githubDesc")}</p>
          {#if githubBusy}<p role="status" aria-live="polite">{connectionStatus || t("settingsPage.working")}</p>{/if}
          {#if login}
            <div class="account-row"><strong>{t("settingsPage.connectedAs", { login })}</strong><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-outlined-button disabled={busy} onclick={() => runGithub(disconnect)}>{t("settingsPage.disconnect")}</md-outlined-button></div>
            <p>{t("settingsPage.signInStored")}</p>
            {#if !backupsLoaded}
              <p>{t("settingsPage.loadBackupsDesc")}</p>
              <div class="actions"><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-filled-tonal-button disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.loadBackups")}</md-filled-tonal-button></div>
            {:else if !gists.length}
              <p>{t("settingsPage.createBackupDesc")}</p>
              {@render backupVisibility()}
              <div class="actions">
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-filled-tonal-button disabled={!ready || busy} onclick={() => runGithub(() => uploadGist(null))}>{t("settingsPage.createBackup")}</md-filled-tonal-button>
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-outlined-button disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.refresh")}</md-outlined-button>
              </div>
            {:else}
              {#if gists.length > 1}
                <md-outlined-select label={t("settingsPage.mainBackup")} value={selectedGist} disabled={busy} onchange={(event: Event) => selectMainBackup((event.currentTarget as HTMLInputElement).value)}>
                    <md-select-option value=""><div slot="headline">{t("settingsPage.chooseMainBackup")}</div></md-select-option>
                    {#each gists as gist}<md-select-option value={gist.id}><div slot="headline">{t("settingsPage.backupDescription", { description: gist.description || t("settingsPage.updainiumBackup"), date: new Date(gist.updated_at).toLocaleString(), id: gist.id.slice(0, 8), visibility: gist.public ? t("settingsPage.public") : t("settingsPage.secret") })}</div></md-select-option>{/each}
                  </md-outlined-select>
                <p>{t("settingsPage.backupChoiceRemembered")}</p>
              {/if}
              {#if mainBackup}
                <p><strong>{t("settingsPage.mainBackupUpdated", { visibility: mainBackup.public ? t("settingsPage.public") : t("settingsPage.secret") })}</strong><br />{t("settingsPage.lastUpdated", { date: new Date(mainBackup.updated_at).toLocaleString() })}</p>
                <p>{t("settingsPage.updatesReuseGist")}</p>
              {:else}
                <p>{t("settingsPage.selectGistToUpdate")}</p>
              {/if}
              <div class="actions">
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-filled-tonal-button disabled={!ready || busy || !mainBackup} onclick={() => runGithub(prepareUpdate)}>{t("settingsPage.updateBackup")}</md-filled-tonal-button>
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-outlined-button disabled={!ready || busy || !mainBackup} onclick={() => runGithub(prepareRestore)}>{t("settingsPage.restoreBackup")}</md-outlined-button>
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-outlined-button disabled={busy || !mainBackup} onclick={() => runGithub(() => openGist(selectedGist))}>{t("settingsPage.openGist")}</md-outlined-button>
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-outlined-button disabled={busy} onclick={() => runGithub(loadGists)}>{t("settingsPage.refresh")}</md-outlined-button>
              </div>
              {#if confirmUpload && mainBackup}
                <div class="upload-confirm">
                  <p>{t("settingsPage.latestBackupUpdated", { date: new Date(mainBackup.updated_at).toLocaleString() })}</p>
                  <p>{t("settingsPage.uploadCurrentAsRevision")}</p>
                  <div class="actions">
                    <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                    <md-filled-button disabled={busy} onclick={() => runGithub(() => uploadGist(selectedGist))}>{t("settingsPage.confirmUpdate")}</md-filled-button>
                    <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                    <md-text-button disabled={busy} onclick={() => confirmUpload = false}>{t("settingsPage.cancel")}</md-text-button>
                  </div>
                </div>
              {/if}
              {#if showRestore}
                <div class="upload-confirm">
                  <md-outlined-select label={t("settingsPage.versionToRestore")} value={selectedRevision} disabled={busy} onchange={(event: Event) => { selectedRevision = (event.currentTarget as HTMLInputElement).value as typeof selectedRevision; }}>
                      <md-select-option value=""><div slot="headline">{t("settingsPage.latestVersion")}</div></md-select-option>
                      {#each revisions.slice(1) as revision}<md-select-option value={revision.version}><div slot="headline">{t("settingsPage.revisionOption", { date: new Date(revision.committed_at).toLocaleString(), id: revision.version.slice(0, 8) })}</div></md-select-option>{/each}
                    </md-outlined-select>
                  <p>{t("settingsPage.chooseLatestOrOlder")}</p>
                  <div class="actions">
                    <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                    <md-filled-tonal-button disabled={busy} onclick={() => runGithub(downloadGist)}>{t("settingsPage.previewRestore")}</md-filled-tonal-button>
                    <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                    <md-text-button disabled={busy} onclick={() => showRestore = false}>{t("settingsPage.cancel")}</md-text-button>
                  </div>
                </div>
              {/if}
              <details class="additional-backup">
                <summary>{t("settingsPage.createSeparateBackup")}</summary>
                <p>{t("settingsPage.separateBackupDesc")}</p>
                {@render backupVisibility()}
                <div class="actions"><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-outlined-button disabled={!ready || busy} onclick={() => runGithub(() => uploadGist(null))}>{t("settingsPage.createSeparateBackupBtn")}</md-outlined-button></div>
              </details>
            {/if}
          {:else}
            <p>{t("settingsPage.createTokenDesc")}</p>
            <div class="actions">
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-outlined-button type="button" disabled={busy} onclick={() => runGithub(() => openUrl("https://github.com/settings/tokens/new?scopes=gist&description=Updainium"))}>{t("settingsPage.createGithubToken")}</md-outlined-button>
            </div>
            <form onsubmit={(event) => { event.preventDefault(); if (accessToken.trim()) void runGithub(connectToken); }}>
              <md-outlined-text-field label={t("settingsPage.githubTokenLabel")} type="password" disabled={busy} autocomplete="off" spellcheck="false" value={accessToken} oninput={(event: Event) => { accessToken = (event.currentTarget as HTMLInputElement).value as typeof accessToken; }}></md-outlined-text-field>
              <div class="actions"><md-filled-button type="submit" disabled={busy || !accessToken.trim()}>{githubBusy ? t("settingsPage.connecting") : t("settingsPage.connectToken")}</md-filled-button></div>
            </form>
          {/if}
        </div>
      </section>

<section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="api-token-heading">
        <h2 id="api-token-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">key</span>{t("settingsPage.apiToken")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.apiTokenDesc")}</p>
          {#if apiTokenSaved}
            <div class="account-row">
              <strong>{t("settingsPage.apiTokenSaved")}</strong>
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-outlined-button disabled={busy} onclick={clearApiToken}>{apiTokenBusy ? t("settingsPage.removing") : t("settingsPage.removeToken")}</md-outlined-button>
            </div>
            <p>{t("settingsPage.apiTokenStored")}</p>
          {:else}
            <p>{t("settingsPage.createTokenNoScopes")}</p>
            <div class="actions">
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-outlined-button type="button" disabled={busy} onclick={() => void openUrl("https://github.com/settings/tokens/new?description=Updainium")}>{t("settingsPage.createGithubTokenAlt")}</md-outlined-button>
            </div>
            <form onsubmit={(event) => { event.preventDefault(); if (apiToken.trim()) void saveApiToken(); }}>
              <md-outlined-text-field label={t("settingsPage.githubTokenLabel2")} type="password" disabled={busy} autocomplete="off" spellcheck="false" value={apiToken} oninput={(event: Event) => { apiToken = (event.currentTarget as HTMLInputElement).value as typeof apiToken; }}></md-outlined-text-field>
              <div class="actions"><md-filled-button type="submit" disabled={busy || !apiToken.trim()}>{apiTokenBusy ? t("settingsPage.verifying") : t("settingsPage.saveToken")}</md-filled-button></div>
            </form>
          {/if}
        </div>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="logging-heading" style="margin-top: var(--space-24);">
        <h2 id="logging-heading" class="md-typescale-title-medium"><span class="ms section-icon" aria-hidden="true">history</span>{t("settingsPage.loggingHeading")}</h2>
        <div class="group-body">
          <p>{t("settingsPage.loggingIntro")}</p>

          <div class="logging-section">
            <div class="logging-feature">
              <div class="feature-header">
                <md-switch selected={loggingEnabled} disabled={!ready || busy} onchange={(event: Event) => run(() => setLoggingEnabled((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.loggingPerAppTitle")}></md-switch>
                <div>
                  <div class="feature-title">{t("settingsPage.loggingPerAppTitle")}</div>
                  <div class="feature-secondary">{t("settingsPage.loggingPerAppSecondary")}</div>
                </div>
              </div>
              <div class="feature-desc">{t("settingsPage.loggingPerAppDesc")}</div>
            </div>
          </div>

          <div class="logging-section">
            <div class="logging-config-grid">
              <div class="config-item">
                <label class="config-label">{t("settingsPage.loggingMaxFileSize")}</label>
                <div class="config-input-group">
                  <input type="number" min="1" max="100" value={loggingMaxFileSizeMb} disabled={!ready || busy} onchange={(event: Event) => run(() => setLoggingMaxFileSizeMb(Number((event.currentTarget as HTMLInputElement).value)))} />
                  <span class="config-unit">{t("settingsPage.loggingMaxFileSizeUnit")}</span>
                </div>
                <div class="config-hint">{t("settingsPage.loggingMaxFileSizeHint")}</div>
              </div>
              <div class="config-item">
                <label class="config-label">{t("settingsPage.loggingMaxRotatedFiles")}</label>
                <div class="config-input-group">
                  <input type="number" min="1" max="20" value={loggingMaxRotatedFiles} disabled={!ready || busy} onchange={(event: Event) => run(() => setLoggingMaxRotatedFiles(Number((event.currentTarget as HTMLInputElement).value)))} />
                  <span class="config-unit">{t("settingsPage.loggingMaxRotatedFilesUnit")}</span>
                </div>
                <div class="config-hint">{t("settingsPage.loggingMaxRotatedFilesHint")}</div>
              </div>
            </div>
          </div>

          <div class="logging-section">
            <div class="logging-feature">
              <div class="feature-header">
                <md-switch selected={loggingAutoClearEnabled} disabled={!ready || busy} onchange={(event: Event) => run(() => setLoggingAutoClearEnabled((event.currentTarget as HTMLElement & { selected: boolean }).selected))} aria-label={t("settingsPage.loggingAutoClearTitle")}></md-switch>
                <div>
                  <div class="feature-title">{t("settingsPage.loggingAutoClearTitle")}</div>
                  <div class="feature-secondary">{t("settingsPage.loggingAutoClearSecondary")}</div>
                </div>
              </div>
              <div class="auto-clear-input">
                <input type="number" min="1" max="365" value={loggingAutoClearDays} disabled={!ready || busy || !loggingAutoClearEnabled} onchange={(event: Event) => run(() => setLoggingAutoClearDays(Number((event.currentTarget as HTMLInputElement).value)))} />
                <span>{t("settingsPage.loggingAutoClearDaysUnit")}</span>
              </div>
              <div class="feature-desc">{t("settingsPage.loggingAutoClearDesc")}</div>
            </div>
          </div>

          <div class="logging-section">
            <label class="config-label">{t("settingsPage.loggingVerbosityLabel")}</label>
            <div class="verbosity-options">
              <label class="verbosity-option">
                <input type="radio" name="log-verbosity" value="info" checked={loggingVerbosity === "info"} disabled={!ready || busy} onchange={() => run(() => setLoggingVerbosity("info"))} />
                <div class="verbosity-content">
                  <span class="verbosity-title">{t("settingsPage.loggingVerbosityInfoTitle")}</span>
                  <span class="verbosity-desc">{t("settingsPage.loggingVerbosityInfoDesc")}</span>
                </div>
              </label>
              <label class="verbosity-option">
                <input type="radio" name="log-verbosity" value="debug" checked={loggingVerbosity === "debug"} disabled={!ready || busy} onchange={() => run(() => setLoggingVerbosity("debug"))} />
                <div class="verbosity-content">
                  <span class="verbosity-title">{t("settingsPage.loggingVerbosityDebugTitle")}</span>
                  <span class="verbosity-desc">{t("settingsPage.loggingVerbosityDebugDesc")}</span>
                </div>
              </label>
              <label class="verbosity-option">
                <input type="radio" name="log-verbosity" value="trace" checked={loggingVerbosity === "trace"} disabled={!ready || busy} onchange={() => run(() => setLoggingVerbosity("trace"))} />
                <div class="verbosity-content">
                  <span class="verbosity-title">{t("settingsPage.loggingVerbosityTraceTitle")}</span>
                  <span class="verbosity-desc">{t("settingsPage.loggingVerbosityTraceDesc")}</span>
                </div>
              </label>
            </div>
          </div>

          <div class="logging-section">
            <md-outlined-select label={t("settingsPage.loggingTimezoneLabel")} value={loggingUtcOffsetMinutes === null ? "system" : String(loggingUtcOffsetMinutes)} disabled={!ready || busy} onchange={(event: Event) => { const value = (event.currentTarget as HTMLInputElement).value; run(() => setLoggingUtcOffsetMinutes(value === "system" ? null : Number(value))); }}>
              <md-select-option value="system"><div slot="headline">{t("settingsPage.loggingTimezoneSystem")}</div></md-select-option>
              {#each utcOffsetOptions as minutes (minutes)}
                <md-select-option value={String(minutes)}><div slot="headline">{formatUtcOffset(minutes)}</div></md-select-option>
              {/each}
            </md-outlined-select>
          </div>

          <div class="logging-section logs-viewer-section">
            <h3 class="logs-viewer-title">{t("settingsPage.loggingGlobalAuditLogTitle")}</h3>
            <p class="logs-viewer-desc">{t("settingsPage.loggingGlobalAuditLogDesc")}</p>
            <LogViewer appId={GLOBAL_LOG_ID} appName={t("settingsPage.loggingGlobalAuditLogAppName")} />
          </div>
        </div>
      </section>
      {/if}<!-- end showAdvancedSettings -->
      {#if busy}<p role="status" class="busy-status">{t("settingsPage.working")}</p>{/if}
  </section>
</main>

<dialog bind:this={githubDialog} class="github-progress" aria-labelledby="github-progress-title" oncancel={(event) => { event.preventDefault(); void cancelGithub(); }}>
  <h2 id="github-progress-title">{t("settingsPage.connectingToGithub")}</h2>
  <div class="group-body">
    <div class="progress-track" aria-hidden="true"><span></span></div>
    <p role="status" aria-live="polite">{connectionStatus || t("settingsPage.waitingForGithub")}</p>
    <div class="actions"><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-text-button disabled={cancellingGithub} onclick={cancelGithub}>{cancellingGithub ? t("settingsPage.cancelling") : t("settingsPage.cancel")}</md-text-button></div>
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
        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
        <md-text-button type="button" disabled={releaseNotesTranslationPending} onclick={cancelReleaseNotesTranslation}>{t("settingsPage.cancel")}</md-text-button>
        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
        <md-filled-tonal-button type="button" disabled={releaseNotesTranslationPending} onclick={confirmReleaseNotesTranslation}>
          {releaseNotesTranslationPending ? t("settingsPage.downloading") : t("settingsPage.downloadAndEnable")}
        </md-filled-tonal-button>
      </div>
    </div>
  </dialog>
{/if}

<style>
  :global(*) { box-sizing: border-box; }
  :global(body) { margin: 0; color: var(--text); background: var(--page); font-family: "Roboto", sans-serif; font-size: var(--text-body); -webkit-font-smoothing: antialiased; }
  .settings-page { min-height: 100vh; }
  .github-progress { width: min(440px, calc(100vw - 40px)); padding: 0; border: 1px solid var(--border); border-radius: 24px; color: var(--text); background: var(--surface-raised); box-shadow: 0 16px 64px #0004; }
  .github-progress::backdrop { background: #0006; }
  .progress-track { height: 4px; overflow: hidden; border-radius: 4px; background: var(--surface-muted); margin-top: var(--space-16); }
  .progress-track span { display: block; height: 100%; background: var(--accent); animation: github-progress 1.2s ease-in-out infinite alternate; }
  .progress-track span[style] { animation: none; transition: width 0.2s ease; }
  @keyframes github-progress { from { transform: translateX(-100%); } to { transform: translateX(250%); } }
  @media (prefers-reduced-motion: reduce) { .progress-track span { animation: none; width: 100%; } }
  .backup-group { margin-top: var(--space-24); }
  .group-body { padding: 0 var(--space-24) var(--space-24); }
  .group-body p { color: var(--muted); line-height: 1.5; }
  .group-body .installer-cache-summary { margin: var(--space-16) 0 0; color: var(--text); font-weight: 500; }
  .group-body .installer-cache-path { margin: var(--space-8) 0 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: var(--text-caption); overflow-wrap: anywhere; }
  .group-body ul { padding-left: var(--space-24); line-height: 1.5; overflow-wrap: anywhere; }
  .actions { display: flex; flex-wrap: wrap; gap: var(--space-8); margin-top: var(--space-16); }
  input:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
  .check-field { display: flex; align-items: center; gap: var(--space-8); margin: var(--space-24) 0 0; }
  .account-row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-16); margin-top: var(--space-16); }
  .additional-backup { margin-top: var(--space-24); }
  .additional-backup summary { cursor: pointer; color: var(--muted); }
  .upload-confirm { margin-top: var(--space-16); padding: var(--space-8) var(--space-16) var(--space-16); border: 1px solid var(--border); border-radius: 16px; overflow-wrap: anywhere; }
  .group-body .warning { color: var(--state-warning); }
  .busy-status { color: var(--muted); }
  .content { width: min(880px, 100%); margin: 0 auto; padding: 72px var(--space-48) var(--space-48); }
  .page-heading { display: flex; align-items: center; gap: var(--space-16); margin-bottom: var(--space-32); }
  .back-button { display: grid; width: 38px; height: 38px; flex: 0 0 auto; place-items: center; border-radius: 50%; color: var(--text); text-decoration: none; transition: background .16s ease, transform .16s ease; }
  .back-button:hover { background: var(--surface-muted); }
  .back-button:active { transform: translateX(-2px); }
  .back-button md-icon { font-size: 23px; }
  h1 { margin: 0; color: var(--text); font-size: var(--text-title); font-weight: 500; letter-spacing: -.8px; }
  .page-heading p { margin: var(--space-8) 0 0; color: var(--muted); font-size: var(--text-body); }
  .settings-group { max-width: 760px; overflow: hidden; border: 1px solid transparent; border-radius: 24px; background: var(--surface); }
  .settings-group { transition: opacity .2s ease; }
  .release-notes-translation-legend { margin: var(--space-16) 0 0; padding: 0; color: var(--muted, #56515d); font-size: var(--text-body); line-height: 1.5; }
  .release-notes-translation-dialog { width: min(480px, calc(100vw - 40px)); padding: 0; border: 1px solid var(--border); border-radius: 24px; color: var(--text); background: var(--surface-raised); box-shadow: 0 16px 64px #0004; }
  .release-notes-translation-dialog::backdrop { background: #0006; }
  .release-notes-translation-dialog h2 { margin: 0; padding: var(--space-24) var(--space-24) var(--space-16); color: var(--text); font-size: var(--text-headline); font-weight: 500; }
  .release-notes-translation-dialog .group-body { padding: 0 var(--space-24) var(--space-24); }
  .release-notes-translation-dialog .group-body p { color: var(--muted); line-height: 1.5; margin: 0 0 var(--space-16); }
  .settings-group.review-dimmed { opacity: .3; }
  .review-panel { border-color: var(--accent); box-shadow: 0 4px 24px color-mix(in srgb, var(--accent) 12%, transparent); scroll-margin-top: 24px; }
  @media (prefers-reduced-motion: reduce) {
    .settings-group { transition: none; }
  }
  h2 { margin: 0; padding: var(--space-24) var(--space-24) var(--space-16); color: var(--text); font-size: var(--text-headline); font-weight: 500; }
  .setting-row { display: flex; min-height: 86px; align-items: center; justify-content: space-between; gap: var(--space-24); padding: var(--space-16) var(--space-24); cursor: pointer; }
  .setting-row + .setting-row { border-top: 1px solid color-mix(in srgb, var(--border) 70%, transparent); }
  .interval-row { align-items: flex-start; }
  .interval-slot { flex: 0 0 320px; min-width: 220px; }

  .setting-copy { display: grid; gap: var(--space-8); }
  .setting-copy strong { color: var(--text); font-size: var(--text-body); font-weight: 500; }
  .setting-copy span { color: var(--muted); font-size: var(--text-body); line-height: 1.45; }
  @media (max-width: 760px) {
    .content { padding: var(--space-48) var(--space-24) var(--space-48); }
    .page-heading { margin-bottom: var(--space-24); }
    .back-button { width: 34px; height: 34px; }
    h1 { font-size: var(--text-title); }
    .settings-group { border-radius: 24px; }
    h2 { padding: var(--space-16) var(--space-24) var(--space-8); }
    .setting-row { min-height: 78px; gap: var(--space-16); padding: var(--space-16) var(--space-24); }
  }
  @media (max-width: 420px) {
    .content { padding: var(--space-32) var(--space-16); }
    .setting-row { align-items: flex-start; }
    .setting-copy span { max-width: 250px; }
  }

  .advanced-settings-toggle-row {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-8);
  }
  .advanced-settings-toggle-row .adv-toggle {
    width: 100%;
  }
  .adv-chevron {
    transition: transform .2s ease;
    flex: 0 0 auto;
    fill: currentColor;
  }
  .adv-chevron.expanded { transform: rotate(180deg); }
  .adv-settings-hint {
    margin: 0 2px;
    color: var(--subtle);
    font-size: var(--text-body);
    line-height: 1.5;
  }

  .section-icon { display: inline-flex; vertical-align: -5px; margin-right: var(--space-8); font-size: 22px; color: var(--accent); }
  .section-guide { margin: 0 0 var(--space-16); padding: 0 var(--space-24); color: var(--muted); font-size: var(--text-body); line-height: 1.5; }
  md-icon.adv-chevron { display: inline-block; transition: transform .2s ease; }
  md-icon.adv-chevron.expanded { transform: rotate(180deg); }
  .group-body :global(md-outlined-text-field), .group-body :global(md-outlined-select) { display: flex; margin: var(--space-16) 0; }
  .setting-label { display: flex; flex-direction: column; gap: var(--space-8); margin: var(--space-16) 0; color: var(--text); font-size: var(--text-body); }
  .setting-label input { padding: var(--space-8) var(--space-16); border: 1px solid var(--border); border-radius: 4px; background: var(--surface-muted); color: var(--text); font-size: var(--text-body); }
  .setting-label input:focus { outline: 2px solid var(--accent); outline-offset: 2px; }
  .radio-group { display: flex; flex-direction: column; gap: var(--space-16); margin-top: var(--space-16); }
  .radio-label { display: flex; align-items: center; gap: var(--space-8); cursor: pointer; color: var(--text); font-size: var(--text-body); }
  .radio-label input { cursor: pointer; }
  .radio-label span { user-select: none; }

  .logging-section { margin: var(--space-24) 0; padding: var(--space-16); background: var(--surface-muted); border-radius: 12px; }
  .logging-section:first-of-type { margin-top: 0; }
  .logs-viewer-section { margin-top: var(--space-24); padding: var(--space-24); }
  .logs-viewer-title { color: var(--text); font-weight: 500; font-size: var(--text-body); margin: 0 0 var(--space-8) 0; }
  .logs-viewer-desc { color: var(--muted); font-size: var(--text-body); margin: 0 0 var(--space-16) 0; }


  .logging-feature { display: flex; flex-direction: column; gap: var(--space-16); }
  .feature-header { display: flex; align-items: flex-start; gap: var(--space-16); }
  .feature-header md-switch { flex: 0 0 auto; }
  .feature-title { color: var(--text); font-weight: 500; font-size: var(--text-body); }
  .feature-secondary { color: var(--muted); font-size: var(--text-body); margin-top: 2px; }
  .feature-desc { color: var(--muted); font-size: var(--text-body); line-height: 1.4; }

  .auto-clear-input { display: flex; align-items: center; gap: var(--space-8); margin: var(--space-8) 0; }
  .auto-clear-input input { width: 60px; padding: var(--space-8) var(--space-8); border: 1px solid var(--border); border-radius: 4px; background: var(--surface); color: var(--text); font-size: var(--text-body); }
  .auto-clear-input span { color: var(--text); font-size: var(--text-body); }

  .logging-config-grid { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-16); }
  .config-item { display: flex; flex-direction: column; gap: var(--space-8); }
  .config-label { color: var(--text); font-weight: 500; font-size: var(--text-body); }
  .config-input-group { display: flex; align-items: center; gap: var(--space-8); }
  .config-input-group input { width: 100%; padding: var(--space-8) var(--space-16); border: 1px solid var(--border); border-radius: 4px; background: var(--surface); color: var(--text); font-size: var(--text-body); }
  .config-input-group input:focus { outline: 2px solid var(--accent); outline-offset: 2px; }
  .config-unit { color: var(--muted); font-size: var(--text-body); }
  .config-hint { color: var(--muted); font-size: var(--text-caption); line-height: 1.3; }

  .verbosity-options { display: flex; flex-direction: column; gap: var(--space-8); margin-top: var(--space-16); }
  .verbosity-option { display: flex; align-items: flex-start; gap: var(--space-16); padding: var(--space-16); cursor: pointer; border-radius: 8px; border: 1px solid transparent; transition: background-color 0.2s, border-color 0.2s; }
  .verbosity-option:hover { background: var(--surface); }
  .verbosity-option input { flex: 0 0 auto; margin-top: 3px; cursor: pointer; }
  .verbosity-content { display: flex; flex-direction: column; gap: 2px; }
  .verbosity-title { color: var(--text); font-weight: 500; font-size: var(--text-body); }
  .verbosity-desc { color: var(--muted); font-size: var(--text-caption); }

  @media (max-width: 600px) {
    .logging-config-grid { grid-template-columns: 1fr; }
    .auto-clear-input { flex-wrap: wrap; }
  }
</style>
