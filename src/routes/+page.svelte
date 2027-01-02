<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getVersion } from "@tauri-apps/api/app";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Button from "@smui/button";
  import { marked } from "marked";
  import DOMPurify from "dompurify";
  import "github-markdown-css";
  import { formats, isValidAssetPattern, matchingPatternAssets, type AssetPatternMode, type Platform } from "#lib/assets";
  import { isAppImageAsset, isDebAsset, isPortableSource, isRpmAsset, type TrackedSource, type InstalledVersionDetectionMetadata } from "#lib/catalog";
  import { PackageManagerBadge, UpdateSourcesCard, UpdateMethodSelector, ProfileSelector, LogViewer } from "../lib/components/index.js";
  import { allPackageManagers, detector, executor, UpdatePreferencesManager, UpdateMethodStorage, type DetectionResult, type PackageManagerName } from "../lib/packageManagers/index.js";
import { translateReleaseNotes } from "#lib/releaseNotes";
  import { isIgnored, getUpdateChannel } from "#lib/updateChannels";
  import { findReleaseWithAsset, iconCacheDurationMs, orderedReleases, pickRelease, selectReleaseAsset, shouldRefreshSourceIcon } from "#lib/releaseCheck";
  import { clearInstalledVersionCache, detectInstalledVersion, watchForInstalledVersion } from "#lib/installedDetection";
  import { isIntelOnly as isIntelOnlySource, isDiscontinued as isDiscontinuedSource, hasCheckFailure, isFavorite as isFavoriteSource, isRecent as isRecentSource } from "#lib/applicationFilters";
  import { registerIpcHandler, startIpcBridge, type IpcResponse } from "#lib/ipc";
  import { registerCommand } from "#lib/commands";
  import { loadUserPlugins, resolveProvider } from "#lib/registry";
  import { t } from "#lib/i18n";
  import { getSettings, getSetting, loadSettings, setSetting, updateSettings } from "#lib/settings.svelte";
  import { applyLoggingConfig, getLogVerbosity, isLoggingEnabled, LogReader, type LogEntry } from "#lib/logging/index.ts";
  import { getActiveProfile, getTagColors, updateProfileApps, updateTagColors } from "#lib/profiles/storage";
  import { profileManager } from "#lib/profiles/manager";
  import { getTagColor, pickRandomTagColor, TAG_PALETTE } from "#lib/tags";
  import type { ProfileSettings } from "#lib/profiles/types";
  import { registerProfileCliHandlers } from "#lib/profiles/cliHandlers";
  import { showSnackbar } from "#lib/snackbar.svelte";
  import { createDownloadManager } from "#lib/downloadFlow";
  import { normalizeLaunchArguments, normalizeLaunchEnvironment } from "#lib/sourceValidation";
import { createUpdateAllManager, getEligibleUpdates } from "#lib/updateAll";
  import { availableUpdateSignature, isUpdateCheckDue, normalizeUpdateCheckInterval } from "#lib/updateSchedule";
  import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";

  type Architecture = "auto" | "x86_64" | "aarch64" | "x86" | "arm";
  type DownloadPhase = "closing" | "downloading" | "verifying" | "opening";
  type DownloadProgressEvent = {
    downloadId: string;
    phase: DownloadPhase;
    received: number;
    total: number | null;
  };
  type DeepLinkAction = {
    kind: "open" | "add" | "app" | "apps" | "refresh" | "search" | "check" | "review";
    payload: string | null;
  };
  type RunningAppStateEvent = {
    running: boolean;
    launchPath?: string | null;
    isSelf: boolean;
  };
  type HostCapabilities = {
    flatpak: boolean;
    tray: boolean;
    autostart: boolean;
    packages: boolean;
  };
  type ResumeSession = {
    wasRunning: boolean;
    targetVersion: string;
    launchPath?: string;
    savedAt: number;
  };

  const resumeStorageKey = "updainium.resume.v1";
  const architectures: { value: Architecture; label: string }[] = [
    { value: "auto", label: t("addApp.architectureAuto") },
    { value: "x86_64", label: t("addApp.architectureX86_64") },
    { value: "aarch64", label: t("addApp.architectureAarch64") },
    { value: "x86", label: t("addApp.architectureX86") },
    { value: "arm", label: t("addApp.architectureArm") },
  ];
  const osLabels: Record<string, string> = {
    windows: t("os.windows"),
    macos: t("os.macos"),
    linux: t("os.linux"),
  };

  let sources = $state<TrackedSource[]>([]);
  let platform = $state<Platform | null>(null);
  let hostCapabilities = $state<HostCapabilities | null>(null);
  let ready = $state(false);
  let filter = $state("");
  let pendingCheckIdentifier: string | null | undefined = undefined;
  let showAddSection = $state(false);
  let selectedSourceId = $state<string | null>(null);
  let profileRefreshKey = $state(0);
  let activeProfileSettings = $state<ProfileSettings>({});
  let editingSourceId = $state<string | null>(null);
  let sourceUrl = $state("");
  let sourceAppIdentifier = $state("");
  let sourceInstallMode = $state<"auto" | "standard" | "portable">("auto");
  let sourceInstallDirectory = $state("");
  let sourceLaunchArguments = $state("");
  let sourceLaunchEnvironment = $state("");
  let sourceExtension = $state("");
  let sourceArchitecture = $state<Architecture>("auto");
  let sourceAssetPattern = $state("");
  let sourceAssetPatternMode = $state<AssetPatternMode>("regex");
  let patternPreviewAssets = $state<string[] | null>(null);
  let patternPreviewError = $state("");
  let patternPreviewLoading = $state(false);
  let editUpdateChannel = $state<"stable" | "pre-release">("stable");
  let editSkippedVersion = $state("");
  let editIgnoredUntil = $state("");
  let editIgnoreDays = $state("");
  let editIgnoreIndefinitely = $state(false);
  let editDisabled = $state(false);
  let adding = $state(false);
  let identifyingAppIdentifier = $state(false);
  let appFileDragOver = $state(false);
  let checking = $state<string[]>([]);
  const iconRefreshInProgress = new Set<string>();
  let downloading = $state<string | null>(null);
  let updateAllInProgress = $state(false);
  let detectedManagers = $state<DetectionResult[]>([]);
  let isDetectingManagers = $state(false);
  let selectedUpdateMethod = $state<PackageManagerName | "source">("source");
  let updateAllProgress = $state<any>(null);
  let verifying = $state<string | null>(null);
  let uninstalling = $state<string | null>(null);
  let downloadProgress = $state<DownloadProgressEvent | null>(null);
  let downloadPaused = $state(false);
  const openInstaller = (path: string, directory?: string) =>
    invoke<void>("open_cached_installer", { path, directory: directory ?? null });
  const openInstallerAfterDownload = (path: string, source?: TrackedSource) =>
    getSetting("plugins.autoLaunchAfterDownload") === false
      ? Promise.resolve()
      : openInstaller(path, source?.installMode === "standard" ? source.installDirectory : undefined);
  const installAppImage = async (
    source: TrackedSource,
    downloaded: { path: string; sha256: string; verified: boolean },
  ): Promise<string> => {
    if (platform?.os !== "linux" || !isAppImageAsset(source)) return downloaded.path;
    if (hostCapabilities?.flatpak) return downloaded.path;
    return invoke<string>("install_appimage", { path: downloaded.path, sourceId: source.id });
  };
  const installPackage = async (
    source: TrackedSource,
    downloaded: { path: string; sha256: string; verified: boolean },
  ): Promise<boolean> => {
    if (platform?.os !== "linux") return false;
    if (hostCapabilities?.flatpak) {
      if (!isDebAsset(source) && !isRpmAsset(source)) return false;
      const roles = await invoke<{ installFiles?: boolean } | null>("packagekit_roles").catch(
        () => null,
      );
      if (!roles?.installFiles) return false;
      const result = await invoke<{ success: boolean; error?: string | null }>(
        "packagekit_install_files",
        { files: [downloaded.path] },
      );
      if (!result.success) {
        throw new Error(
          t("errors.packageKitInstallFailed", {
            package: source.assetName || source.repo,
            error: result.error || t("packagekit.failed"),
          }),
        );
      }
      return true;
    }
    if (!isDebAsset(source) || !(activeProfileSettings.installDebWithCommand ?? getSettings().installDebWithCommand)) return false;
    await invoke("install_deb_package", { path: downloaded.path });
    return true;
  };
  const defaultPortableDirectory = async (): Promise<string> => {
    const configured = activeProfileSettings.portableDir?.trim() || getSetting("plugins.portableDirectory");
    if (typeof configured === "string" && configured.trim()) return configured.trim();
    return invoke<string>("portable_default_directory");
  };
  const installPortable = async (
    source: TrackedSource,
    downloaded: { path: string; sha256: string; verified: boolean },
  ): Promise<Partial<TrackedSource> | false> => {
    if (source.installMode !== "portable") return false;
    const customDirectory = source.installDirectory?.trim();
    const directory = customDirectory
      ? customDirectory
      : `${(await defaultPortableDirectory()).replace(/[\\/]+$/, "")}/${appNameFor(source).replace(/[^a-zA-Z0-9._-]/g, "_")}`;
    const appName = appNameFor(source);
    if (!(await requestConfirm(t("dialogs.portableInstallConfirm", { appName, directory }), {
      title: t("dialogs.portableInstallTitle"),
      actionLabel: t("actions.install"),
    }))) {
      throw new Error(t("download.cancelled"));
    }
    const result = await invoke<{ directory: string; installedPath: string | null; version: string }>(
      "install_portable_app",
      {
        path: downloaded.path,
        directory,
        sourceId: source.id,
        version: source.version || source.lastKnownInstalledVersion || "",
        assetName: source.assetName,
        appName: appNameFor(source),
      },
    );
    return {
      installMode: "portable",
      installDirectory: result.directory,
      installedPath: result.installedPath ?? undefined,
    };
  };
  const downloadManager = createDownloadManager({
    invoke,
    openPath: openInstallerAfterDownload,
    installAppImage,
    installPackage,
    installPortable,
    onProgress: (progress) => {
      downloadProgress = {
        downloadId: progress.downloadId,
        phase: progress.phase as DownloadProgressEvent["phase"],
        received: progress.received,
        total: progress.total ?? null,
      };
    },
    saveResumeSession: (source, session) => saveResumeSession(source, session as ResumeSession),
    deleteResumeSession,
  });
  let installedVersions = $state<Record<string, string | null | undefined>>({});
  const eligibleUpdateCount = $derived(getEligibleUpdates(sources, installedVersions).length);
  let installedCheckErrors = $state<string[]>([]);
  let installedVersionEditorOpenFor = $state<string | null>(null);
  let installedVersionDraft = $state("");
  let resumeSessions = $state<Record<string, ResumeSession | undefined>>({});
  let resumeLaunching = $state(false);
  let launchingApp = $state<string | null>(null);
  let scheduledCheckRunning = false;

  let showFilterSheet = $state(false);
  let filterName = $state("");
  let filterAuthor = $state("");
  let filterAppId = $state("");
  let filterUpdatedOnly = $state(false);
  let filterNotInstalledOnly = $state(false);
  let filterSource = $state("");
  let filterCategory = $state("");
  let filterInstallMode = $state<"all" | "standard" | "portable">("all");
  let primaryView = $state<"all" | "ignored">("all");
  let showAdvancedAddOptions = $state(false);
  let showViewsMenu = $state(false);
  let showSortMenu = $state(false);
  let filterIntelOnly = $state(false);
  let filterDiscontinued = $state(false);
  let filterCheckFailures = $state(false);
  let filterFavorites = $state(false);
  let filterRecent = $state(false);
  let favoriteIds = $state<Set<string>>(new Set());
  let sortBy: "name" | "author" | "lastUpdated" | "updateStatus" | "pinned" = $state("name");
  let sortDirection: "asc" | "desc" = $state("asc");
  let selectionMode = $state(false);
  let selectedAppIds = $state<Set<string>>(new Set());
  let showActionsSheet = $state(false);

  let removeConfirmOpen = $state(false);
  let removeConfirmTitle = $state(t("dialogs.confirm"));
  let removeConfirmMessage = $state("");
  let removeConfirmActionLabel = $state(t("actions.remove"));
  let removeConfirmResolver = $state<((value: boolean) => void) | null>(null);
  function requestConfirm(message: string, options?: { title?: string; actionLabel?: string }): Promise<boolean> {
    removeConfirmTitle = options?.title ?? t("dialogs.confirm");
    removeConfirmMessage = message;
    removeConfirmActionLabel = options?.actionLabel ?? t("actions.remove");
    return new Promise<boolean>((resolve) => {
      removeConfirmResolver = resolve;
      removeConfirmOpen = true;
    });
  }

  function resolveConfirm(result: boolean): void {
    removeConfirmOpen = false;
    removeConfirmResolver?.(result);
    removeConfirmResolver = null;
  }

  const appCategories = $derived(Object.fromEntries(sources.map((source) => [source.id, source.tags ?? []])) as Record<string, string[]>);
  let tagColors = $state<Record<string, string>>({});
  let tagSheetOpen = $state(false);
  let tagName = $state("");
  let tagColor = $state(TAG_PALETTE[0]);
  let tagError = $state("");
  let tagColorInput: HTMLInputElement | undefined = $state();
  let appPinned = $state<Set<string>>(new Set());

  const hasActiveFilters = $derived(
    Boolean(
      filter.trim() ||
        primaryView !== "all" ||
        filterIntelOnly ||
        filterDiscontinued ||
        filterCheckFailures ||
        filterFavorites ||
        filterRecent ||
        filterName ||
        filterAuthor ||
        filterAppId ||
        filterUpdatedOnly ||
        filterNotInstalledOnly ||
        filterSource ||
        filterCategory ||
        filterInstallMode !== "all",
    ),
  );

  function resetAllFilters(): void {
    filter = "";
    filterName = "";
    filterAuthor = "";
    filterAppId = "";
    filterUpdatedOnly = false;
    filterNotInstalledOnly = false;
    filterSource = "";
    filterCategory = "";
    filterInstallMode = "all";
    filterIntelOnly = false;
    filterDiscontinued = false;
    filterCheckFailures = false;
    filterFavorites = false;
    filterRecent = false;
    if (primaryView !== "all") void setPrimaryView("all");
  }

  function calmDialog(node: HTMLElement & { getOpenAnimation?: () => unknown; getCloseAnimation?: () => unknown }): void {
    node.getOpenAnimation = () => ({
      scrim: [[[{ opacity: 0 }, { opacity: 0.32 }], { duration: 200, easing: "linear" }]],
      container: [
        [[[{ opacity: 0 }, { opacity: 1 }], { duration: 150, easing: "linear", pseudoElement: "::before" }]],
        [[[{ transform: "translateY(-8px)" }, { transform: "translateY(0)" }], { duration: 200, easing: "cubic-bezier(.05,.7,.1,1)" }]],
      ],
    });
    node.getCloseAnimation = () => ({
      scrim: [[[{ opacity: 0.32 }, { opacity: 0 }], { duration: 120, easing: "linear" }]],
      container: [
        [[[{ opacity: 1 }, { opacity: 0 }], { duration: 120, easing: "linear", pseudoElement: "::before" }]],
        [[[{ transform: "translateY(0)" }, { transform: "translateY(-8px)" }], { duration: 120, easing: "cubic-bezier(.3,0,.8,.15)" }]],
      ],
    });
  }

  function openAddAppForm(): void {
    editingSourceId = null;
    sourceAppIdentifier = "";
    sourceInstallMode = "auto";
    sourceInstallDirectory = "";
    sourceExtension = activeProfileSettings.preferredAssetExtension ?? "";
    sourceArchitecture = "auto";
    sourceAssetPattern = "";
    sourceAssetPatternMode = "regex";
    patternPreviewAssets = null;
    patternPreviewError = "";
    sourceUrl = "";
    sourceLaunchArguments = "";
    sourceLaunchEnvironment = "";
    editUpdateChannel = activeProfileSettings.updateChannel ?? "stable";
    editSkippedVersion = "";
    editIgnoredUntil = "";
    editIgnoreIndefinitely = false;
    editIgnoreDays = "";
    editDisabled = false;
    showAdvancedAddOptions = false;
    showAddSection = true;
  }

  const visibleSources = $derived(
    sources
      .filter((source) => {
        if (filter.trim() && !source.repo.toLowerCase().includes(filter.trim().toLowerCase())) {
          return false;
        }
        if (filterName && !source.repo.toLowerCase().includes(filterName.toLowerCase())) {
          return false;
        }
        const author = source.repo.split("/").slice(0, -1).join("/");
        if (filterAuthor && !author.toLowerCase().includes(filterAuthor.toLowerCase())) {
          return false;
        }
        if (filterAppId && source.appIdentifier && !source.appIdentifier.toLowerCase().includes(filterAppId.toLowerCase())) {
          return false;
        }
        if (filterUpdatedOnly && !hasUpdate(source)) {
          return false;
        }
        if (filterNotInstalledOnly && isInstalled(source)) {
          return false;
        }
        if (filterSource && !source.url.toLowerCase().includes(filterSource.toLowerCase())) {
          return false;
        }
        if (filterCategory && (!appCategories[source.id] || !appCategories[source.id].includes(filterCategory))) {
          return false;
        }
        if (filterInstallMode === "portable" && !isPortableSource(source)) return false;
        if (filterInstallMode === "standard" && isPortableSource(source)) return false;
        const ignored = isIgnored(source);
        if (primaryView === "ignored" && !ignored) return false;
        if (primaryView === "all") {
        }
        if (filterIntelOnly && !isIntelOnlySource(source)) return false;
        if (filterDiscontinued && !isDiscontinuedSource(source)) return false;
        if (filterCheckFailures && !hasCheckFailure(source)) return false;
        if (filterFavorites && !isFavoriteSource(source, favoriteIds)) return false;
        if (filterRecent && !isRecentSource(source, { now: new Date() })) return false;
        return true;
      })
      .sort((a, b) => {
        const aPinned = appPinned.has(a.id);
        const bPinned = appPinned.has(b.id);
        if (aPinned && !bPinned) return -1;
        if (!aPinned && bPinned) return 1;

        const aHasUpdate = hasUpdate(a);
        const bHasUpdate = hasUpdate(b);
        if (sortBy === "updateStatus") {
          if (aHasUpdate && !bHasUpdate) return sortDirection === "asc" ? -1 : 1;
          if (!aHasUpdate && bHasUpdate) return sortDirection === "asc" ? 1 : -1;
        }

        if (sortBy === "lastUpdated") {
          const aDate = a.releaseDate ? new Date(a.releaseDate).getTime() : 0;
          const bDate = b.releaseDate ? new Date(b.releaseDate).getTime() : 0;
          if (aDate !== bDate) return sortDirection === "asc" ? aDate - bDate : bDate - aDate;
        }

        if (sortBy === "name") {
          const aName = a.repo.split("/").at(-1) ?? a.repo;
          const bName = b.repo.split("/").at(-1) ?? b.repo;
          return sortDirection === "asc" ? aName.localeCompare(bName) : bName.localeCompare(aName);
        }

        if (sortBy === "author") {
          const aAuthor = a.repo.split("/").slice(0, -1).join("/");
          const bAuthor = b.repo.split("/").slice(0, -1).join("/");
          if (aAuthor !== bAuthor) return sortDirection === "asc" ? aAuthor.localeCompare(bAuthor) : bAuthor.localeCompare(aAuthor);
        }

        return a.repo.localeCompare(b.repo);
      }),
  );
  const selectedSource = $derived(sources.find((source) => source.id === selectedSourceId));
  let lastLogEntry = $state<LogEntry | null>(null);

  async function refreshLastLogEntry(appId: string): Promise<void> {
    const reader = await LogReader.create();
    const [latest] = await reader.readAppLogs(appId, 1);
    if (selectedSourceId === appId) lastLogEntry = latest ?? null;
  }

  $effect(() => {
    const appId = selectedSourceId;
    lastLogEntry = null;
    if (appId) void refreshLastLogEntry(appId).catch((error) => console.error("Could not read app log:", error));
  });

  function formatSha256(value: string): string {
    return value.toUpperCase().replace(/(..)/g, "$1:").replace(/:$/, "");
  }

  let translatedNotes = $state<Record<string, string>>({});
  let translatedNotesShown = $state<string | null>(null);
  let translationBusyKey = $state<string | null>(null);
  let translationProgress = $state<string | null>(null);
  let translationError = $state<{ key: string; message: string } | null>(null);
  const releaseNotesTranslationEnabled = true;

  const translationKey = $derived(selectedSource ? `${selectedSource.id}@${selectedSource.version ?? ""}` : "");
  const translationIsShown = $derived(translatedNotesShown !== null && translatedNotesShown === translationKey);

  async function toggleLatestReleaseNotesTranslation(): Promise<void> {
    const source = selectedSource;
    const key = translationKey;
    if (!source || !key) return;
    if (translationIsShown) {
      translatedNotesShown = null;
      return;
    }
    if (translatedNotes[key]) {
      translatedNotesShown = key;
      return;
    }
    const notes = source.releaseNotes?.trim();
    if (!notes) return;
    const target = navigator.language.split("-")[0] || "es";
    if (target === "en") {
      translationError = { key, message: t("errors.nothingToTranslate") };
      return;
    }
    translationError = null;
    translationBusyKey = key;
    translationProgress = t("snackbar.translating");
    try {
      const result = await translateReleaseNotes(notes, target, source.id, source.version ?? "", "en", (status) => {
        translationProgress = status;
      });
      if (result.error) {
        translationError = { key, message: t("errors.translationFailed", { error: result.error }) };
        return;
      }
      translatedNotes = { ...translatedNotes, [key]: result.translated };
      translatedNotesShown = key;
    } catch (e) {
      console.error("Translation failed:", e);
      translationError = { key, message: t("errors.translationFailedGeneric") };
    } finally {
      translationBusyKey = null;
      translationProgress = null;
    }
  }

  function renderReleaseMarkdown(notes: string): string {
    const html = marked.parse(notes, { async: false }) as string;
    const repoPath = selectedSource?.repo?.replace(/^github\.com\//i, "") ?? "";
    const tag = selectedSource?.version;
    const base =
      repoPath && tag
        ? `https://raw.githubusercontent.com/${repoPath}/${encodeURIComponent(tag).replace(/%2F/g, "/")}/`
        : null;
    const rewritten = base
      ? html.replace(/src=(["'])\.\/([^"']+)\1/g, (_match, quote, path) => `src=${quote}${base}${path}${quote}`)
      : html.replace(/<img\b[^>]*src=(["'])\.\/[^"']*\1[^>]*>/gi, "");
    return DOMPurify.sanitize(rewritten);
  }

  const renderedReleaseNotes = $derived.by(() => {
    if (translationIsShown && translatedNotes[translationKey]) {
      return renderReleaseMarkdown(translatedNotes[translationKey]);
    }
    const notes = selectedSource?.releaseNotes;
    if (!notes?.trim()) return "";
    return renderReleaseMarkdown(notes);
  });

  function releaseNoteLinkOpener(node: HTMLElement): { destroy(): void } {
    function handleClick(event: MouseEvent): void {
      const anchor = event.target instanceof Element ? event.target.closest("a") : null;
      if (!anchor) return;
      event.preventDefault();
      event.stopPropagation();
      const href = anchor.getAttribute("href") ?? "";
      if (/^https?:\/\//i.test(href)) {
        openUrl(href).catch(() => {});
      }
    }
    node.addEventListener("click", handleClick, true);
    return { destroy() { node.removeEventListener("click", handleClick, true); } };
  }
  const platformName = $derived(
    platform
      ? `${t(`os.${platform.os}`)} · ${platform.arch}`
      : t("status.detectingSystem"),
  );
  const downloadPercent = $derived.by(() => {
    if (!downloadProgress) return null;
    if (downloadProgress.phase !== "downloading") return 100;
    if (downloadProgress.total && downloadProgress.total > 0) {
      return Math.min(100, Math.round((downloadProgress.received / downloadProgress.total) * 100));
    }
    return null;
  });
const downloadStatusLabel = $derived(
    downloadProgress?.phase === "closing"
      ? t("detail.downloadStatusClosing")
      : downloadProgress?.phase === "verifying"
        ? t("detail.downloadStatusVerifying")
        : downloadProgress?.phase === "opening"
          ? t("detail.downloadStatusOpening")
          : downloadPercent !== null
            ? t("detail.downloadStatusDownloading")
            : t("detail.downloadStatusDownloadingIndefinite"),
  );
  const downloadDetailLabel = $derived.by(() => {
    if (!downloadProgress) return "";
    if (downloadProgress.phase === "verifying") {
      return t("detail.downloadDetailVerifying");
    }
    if (downloadProgress.phase === "opening") {
      return t("detail.downloadDetailOpening");
    }
    if (downloadProgress.phase === "closing") {
      return t("detail.downloadDetailClosing");
    }
    const received = formatBytes(downloadProgress.received);
    return downloadProgress.total && downloadProgress.total > 0
      ? t("detail.downloadDetailProgress", { received, total: formatBytes(downloadProgress.total) })
      : t("detail.downloadDetailProgressUnknown", { received });
  });

  function formatRelativeTime(value?: string): string {
    if (!value) return t("status.neverChecked");
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return t("status.dateUnavailable");
    const now = Date.now();
    const diffMs = now - date.getTime();
    const diffSec = Math.floor(diffMs / 1000);
    if (diffSec < 60) return t("status.justNow");
    const diffMin = Math.floor(diffSec / 60);
    if (diffMin < 60) return t("status.minutesAgo", { minutes: diffMin });
    const diffHour = Math.floor(diffMin / 60);
    if (diffHour < 24) return t("status.hoursAgo", { hours: diffHour });
    const diffDay = Math.floor(diffHour / 24);
    return t("status.daysAgo", { days: diffDay });
  }

  const lastSyncAt = $derived(
    sources.reduce((latest, source) => {
      const time = source.checkedAt ? new Date(source.checkedAt).getTime() : 0;
      return time > latest ? time : latest;
    }, 0 as number),
  );

  const syncLabel = $derived.by(() => {
    if (checking.length > 0) return t("status.checkingApps", { count: checking.length });
    if (lastSyncAt) return t("status.lastChecked", { time: formatRelativeTime(new Date(lastSyncAt).toISOString()) });
    return t("status.neverChecked");
  });

  $effect(() => {
    if (!ready) return;
    try {
      localStorage.setItem(resumeStorageKey, JSON.stringify(resumeSessions));
    } catch (error) {
      showSnackbar(t("errors.couldNotSaveResume", { error: messageOf(error) }), 6000, "error");
    }
  });

  async function detectPackageManagers() {
    if (!selectedSource) {
      detectedManagers = [];
      return;
    }

    isDetectingManagers = true;
    try {
      const packageName = selectedSource.repo.split("/").pop() || "";
      const settings = getSettings();
      const enabledManagers = allPackageManagers.filter((manager) => !settings.disabledPackageManagers.includes(manager));
      const results = await detector.detect(packageName, enabledManagers);
      detectedManagers = results;

      const stored = UpdateMethodStorage.loadPreferredMethod(selectedSource.id);
      if (stored && (stored === "source" || results.some((result) => result.packageManager === stored))) {
        selectedUpdateMethod = stored;
      } else if (settings.packageManagerDefault === "package-manager" && results.length > 0) {
        selectedUpdateMethod = results[0].packageManager;
      } else {
        selectedUpdateMethod = "source";
      }
    } catch (error) {
      console.error("Package manager detection failed:", error);
      detectedManagers = [];
    } finally {
      isDetectingManagers = false;
    }
  }

  function handleUpdateMethodChange(method: PackageManagerName | "source") {
    selectedUpdateMethod = method;
    if (selectedSource) {
      UpdateMethodStorage.savePreferredMethod(selectedSource.id, method);
    }
  }

  $effect(() => {
    if (selectedSourceId) {
      detectPackageManagers();
    } else {
      detectedManagers = [];
    }
  });

  onMount(async () => {
    try {
      await loadUserPlugins();
    } catch (error) {
      showSnackbar(t("errors.couldNotLoadPlugins", { error: messageOf(error) }), 6000, "error");
    }
    try {
      await loadSettings();
      void applyLoggingConfig().catch((error) => console.error("Could not apply logging settings:", error));
      const osName = platform?.os;
      if (osName === "macos" || osName === "linux" || osName === "windows") {
        await profileManager.applyOsProfileOnFirstRun(osName);
      }
      await loadActiveProfileSources();
      if (pendingCheckIdentifier !== undefined) {
        const identifier = pendingCheckIdentifier;
        pendingCheckIdentifier = undefined;
        applyDeepLinkAction({ kind: "check", payload: identifier });
      }
      const savedSort = getSetting("plugins.sort") as { sortBy?: string; sortDirection?: string } | undefined;
      if (savedSort?.sortBy && ["name", "author", "lastUpdated", "updateStatus", "pinned"].includes(savedSort.sortBy)) {
        sortBy = savedSort.sortBy as typeof sortBy;
      }
      if (savedSort?.sortDirection === "asc" || savedSort?.sortDirection === "desc") {
        sortDirection = savedSort.sortDirection as "asc" | "desc";
      }
      const savedPinned = getSetting("plugins.pinned");
      if (Array.isArray(savedPinned)) {
        appPinned = new Set(savedPinned.filter((id): id is string => typeof id === "string"));
      }
      const savedView = getSetting("plugins.applicationView");
      if (savedView === "all" || savedView === "ignored") {
        primaryView = savedView;
      }
      const savedFavorites = getSetting("plugins.favorites");
      if (Array.isArray(savedFavorites)) {
        favoriteIds = new Set(savedFavorites.filter((id): id is string => typeof id === "string"));
      }
      resumeSessions = parseResumeSessions(localStorage.getItem(resumeStorageKey));
    } catch (error) {
      showSnackbar(t("errors.couldNotLoadCatalog", { error: messageOf(error) }), 6000, "error");
    }

    try {
      platform = await invoke<Platform>("get_platform");
    } catch (error) {
      showSnackbar(t("errors.couldNotDetectSystem", { error: messageOf(error) }), 6000, "error");
    }
    hostCapabilities = await invoke<HostCapabilities>("get_host_capabilities").catch(() => null);
    ready = true;
    if (platform) {
      const activeSources = sources.filter((source) => source.disabled !== true);
      await Promise.all([
        ...activeSources.map((source) => checkSource(source.id, "automatic")),
        ...activeSources.map((source) => checkInstalled(source)),
      ]);
    }
  });

  function applyDeepLinkAction(action: DeepLinkAction): void {
    switch (action.kind) {
      case "add": {
        if (!action.payload) return;
        editingSourceId = null;
        sourceAppIdentifier = "";
        sourceExtension = "";
        sourceArchitecture = "auto";
        sourceAssetPattern = "";
        sourceAssetPatternMode = "regex";
        patternPreviewAssets = null;
        patternPreviewError = "";
        sourceUrl = action.payload;
        showAddSection = true;
        break;
      }
      case "search": {
        filter = action.payload ?? "";
        break;
      }
      case "review": {
        filter = "";
        filterUpdatedOnly = true;
        break;
      }
      case "check": {
        if (sources.length === 0 && pendingCheckIdentifier === undefined) {
          pendingCheckIdentifier = action.payload;
          return;
        }
        const identifier = action.payload;
        const targets = identifier
          ? sources.filter((source) => source.id === identifier || source.url === identifier)
          : sources.filter((source) => source.disabled !== true && !isIgnored(source));
        if (identifier && targets.length === 0) return;
        void Promise.all(targets.map((source) => refreshSource(source)));
        break;
      }
      default:
        break;
    }
  }

  async function consumeDeepLinkActions(): Promise<void> {
    try {
      const actions = await invoke<DeepLinkAction[]>("take_pending_deep_links");
      for (const action of actions) applyDeepLinkAction(action);
    } catch (error) {
      showSnackbar(t("errors.couldNotReadOpenedLink", { error: messageOf(error) }), 6000, "error");
    }
  }

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void consumeDeepLinkActions();
    void listen("deep-link://action", () => void consumeDeepLinkActions()).then((stopListening) => {
      if (disposed) stopListening();
      else unlisten = stopListening;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  onMount(() => {
    registerIpcHandler("status", handleIpcStatus);
    registerIpcHandler("check", handleIpcCheck);
    registerIpcHandler("cache_clear", handleIpcCacheClear);
    registerProfileCliHandlers(handleProfileSwitch);
    startIpcBridge();
  });

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (!showAddSection) return;
        if (event.payload.type === "over" || event.payload.type === "enter") {
          appFileDragOver = true;
        } else if (event.payload.type === "leave") {
          appFileDragOver = false;
        } else if (event.payload.type === "drop") {
          appFileDragOver = false;
          const path = event.payload.paths[0];
          if (path) void identifyAppFromPath(path);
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
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen("download-progress", (event) => {
      const progress = event.payload as DownloadProgressEvent;
      if (progress.downloadId !== downloading) return;
      downloadProgress = progress;
    }).then((stopListening) => {
      if (disposed) stopListening();
      else unlisten = stopListening;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  });



  onMount(() => {
    const timer = setInterval(() => {
      if (!ready) return;
      void refreshSourceIcons();
      const interval = normalizeUpdateCheckInterval(activeProfileSettings.updateCheckInterval ?? getSetting("plugins.updateChecks.interval"));
      const lastCheckedAt = activeProfileSettings.lastCheckedAt;
      if (isUpdateCheckDue(interval, lastCheckedAt, Date.now())) void runUpdateCheck({ notify: false, origin: "automatic" });
    }, 60_000);
    return () => clearInterval(timer);
  });

  onMount(() => {
    let disposed = false;
    const unlisteners: (() => void)[] = [];
    const register = (promise: Promise<() => void>): void => {
      void promise.then((stopListening) => {
        if (disposed) stopListening();
        else unlisteners.push(stopListening);
      });
    };
    register(
      listen("tray-show-updates", () => {
        showAddSection = false;
        selectedSourceId = null;
        filterUpdatedOnly = true;
      }),
    );
    register(listen("tray-check-updates", () => void runUpdateCheck({ notify: true })));
    void invoke<boolean>("take_check_updates_request")
      .then((requested) => {
        if (requested) void runUpdateCheck({ notify: true });
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisteners.forEach((stopListening) => stopListening());
    };
  });

  onMount(() => {
    const disposers = [
      registerCommand({
        id: "app.add",
        title: t("tray.addApp"),
        category: t("tray.categoryApp"),
        keywords: ["new", "repository"],
        run: () => {
          editingSourceId = null;
          sourceAppIdentifier = "";
          sourceInstallMode = "auto";
          sourceInstallDirectory = "";
          sourceExtension = "";
          sourceArchitecture = "auto";
          sourceAssetPattern = "";
          sourceAssetPatternMode = "regex";
          patternPreviewAssets = null;
          patternPreviewError = "";
          sourceUrl = "";
          showAddSection = true;
        },
      }),
      registerCommand({
        id: "app.checkAll",
        title: t("tray.checkAllUpdates"),
        category: t("tray.categoryApp"),
        keywords: ["refresh", "sync"],
        run: () => refreshAll(),
      }),
      registerCommand({
        id: "settings.open",
        title: t("tray.openSettings"),
        category: t("tray.categorySettings"),
        keywords: ["preferences"],
        run: () => goto("/settings"),
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });

  $effect(() => {
    const source = selectedSource;
    if (!source) return;
    const disposers = [
      registerCommand({
        id: "source.check",
        title: t("tray.checkUpdates", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["refresh", "release"],
        run: () => checkSource(source.id),
      }),
      registerCommand({
        id: "source.checkInstalled",
        title: t("tray.checkInstalledVersion", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["installed", "version"],
        run: () => checkInstalled(source),
      }),
      registerCommand({
        id: "source.primary",
        title: t("tray.primaryAction", { action: installActionLabel(source), repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["install", "update", "uninstall"],
        when: () => canInstallOrUpdate(source) || canUninstall(source),
        run: () => runPrimaryAction(source),
      }),
      registerCommand({
        id: "source.openDownloaded",
        title: t("tray.openDownloadedInstaller", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["open", "installer"],
        when: () => Boolean(source.installedPath ?? source.downloadPath),
        run: () => reopenDownloaded(source),
      }),
      registerCommand({
        id: "source.edit",
        title: t("tray.editApp", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["configure", "extension"],
        run: () => editSource(source),
      }),
      registerCommand({
        id: "source.remove",
        title: t("tray.removeFromLibrary", { repo: source.repo }),
        category: t("tray.categorySource"),
        keywords: ["delete"],
        run: async () => {
          await removeSource(source);
        },
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });

  function messageOf(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
  }

  async function loadActiveProfileSources(): Promise<void> {
    const profile = await getActiveProfile();
    sources = [...profile.apps];
    activeProfileSettings = profile.settings;
    tagColors = await getTagColors();
    if (profile.settings.startOnLogin !== undefined) {
      await invoke("host_set_autostart", { enabled: profile.settings.startOnLogin }).catch((error) => showSnackbar(messageOf(error), 6000, "error"));
    }
  }

  async function saveActiveProfileSettings(patch: Partial<ProfileSettings>): Promise<void> {
    const profile = await getActiveProfile();
    activeProfileSettings = { ...activeProfileSettings, ...patch };
    await profileManager.updateProfileSettings(profile.id, patch);
  }

  async function handleProfileSwitch(): Promise<void> {
    selectedSourceId = null;
    editingSourceId = null;
    selectionMode = false;
    selectedAppIds = new Set();
    profileRefreshKey += 1;
    await loadActiveProfileSources();
    await updateSettings((current) => ({ ...current, sources: [...sources] }));
  }

  function openTagSheet(): void {
    tagName = "";
    tagColor = TAG_PALETTE[0];
    tagError = "";
    tagSheetOpen = true;
  }

  async function handleTagConfirm(): Promise<void> {
    const name = tagName.trim();
    if (!name) {
      tagError = t("tags.nameEmpty");
      return;
    }
    const source = selectedSource;
    tagSheetOpen = false;
    if (!source) return;
    if (!tagColors[name]) {
      tagColors = { ...tagColors, [name]: tagColor };
      try {
        await updateTagColors(tagColors);
      } catch (error) {
        showSnackbar(t("errors.couldNotSaveCatalog", { error: messageOf(error) }), 6000, "error");
      }
    }
    if (source.tags?.includes(name)) return;
    sources = sources.map((item) => (item.id === source.id ? { ...item, tags: [...(item.tags ?? []), name] } : item));
    await persistSources();
  }

  async function removeTagFromSource(tag: string): Promise<void> {
    const source = selectedSource;
    if (!source) return;
    sources = sources.map((item) => (item.id === source.id ? { ...item, tags: (item.tags ?? []).filter((value) => value !== tag) } : item));
    await persistSources();
  }

  async function persistSources(): Promise<void> {
    try {
      const profile = await getActiveProfile();
      await updateProfileApps(profile.id, [...sources]);
      await updateSettings((current) => ({ ...current, sources: [...sources] }));
    } catch (error) {
      showSnackbar(t("errors.couldNotSaveCatalog", { error: messageOf(error) }), 6000, "error");
    }
  }

  function setSourceError(sourceId: string, error: string): void {
    sources = sources.map((item) => (item.id === sourceId ? { ...item, error } : item));
    showSnackbar(error, 6000, "error");
  }

  function appNameFor(source: TrackedSource): string {
    return source.repo.split("/").at(-1) ?? source.repo;
  }

  function installedLaunchPath(source: TrackedSource): string | null {
    if (!isAppImageAsset(source) && !isPortableSource(source)) return null;
    return source.installedPath ?? null;
  }

  function isAppImageInstalled(source: TrackedSource): boolean {
    return isAppImageAsset(source) && Boolean(installedLaunchPath(source)) && isInstalled(source);
  }

  function isPortableInstalled(source: TrackedSource): boolean {
    return Boolean(source.installDirectory) && isInstalled(source);
  }

  function parseResumeSessions(saved: string | null): Record<string, ResumeSession | undefined> {
    if (!saved) return {};
    let parsed: unknown;
    try {
      parsed = JSON.parse(saved);
    } catch {
      return {};
    }
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const result: Record<string, ResumeSession | undefined> = {};
    for (const [id, value] of Object.entries(parsed as Record<string, unknown>)) {
      const session = value as Partial<ResumeSession> | null | undefined;
      if (
        typeof session === "object" &&
        session !== null &&
        typeof session.wasRunning === "boolean" &&
        typeof session.targetVersion === "string" &&
        typeof session.savedAt === "number" &&
        (typeof session.launchPath === "string" || session.launchPath === undefined)
      ) {
        result[id] = {
          wasRunning: session.wasRunning,
          targetVersion: session.targetVersion,
          launchPath: session.launchPath,
          savedAt: session.savedAt,
        };
      }
    }
    return result;
  }

  function saveResumeSession(source: TrackedSource, session: ResumeSession): void {
    resumeSessions = { ...resumeSessions, [source.id]: session };
  }

  function deleteResumeSession(sourceId: string): void {
    if (resumeSessions[sourceId] === undefined) return;
    delete resumeSessions[sourceId];
    resumeSessions = { ...resumeSessions };
  }

  async function maybeResumeApp(source: TrackedSource): Promise<void> {
    const session = resumeSessions[source.id];
    if (!session?.wasRunning || !source.appIdentifier || resumeLaunching) return;
    if (downloading === source.id || uninstalling === source.id) return;
    const installedVersion = installedVersions[source.id];
    if (!installedVersion?.trim() || hasUpdate(source)) return;
    resumeLaunching = true;
    try {
      const launched = await invoke<boolean>("open_installed_app", {
        appName: appNameFor(source),
        appIdentifier: source.appIdentifier,
        launchPath: installedLaunchPath(source) ?? session.launchPath ?? null,
        launchArguments: source.launchArguments ?? null,
        launchEnvironment: source.launchEnvironment ?? null,
      });
      deleteResumeSession(source.id);
      if (launched) showSnackbar(t("snackbar.appReopened", { appName: appNameFor(source) }), 6000);
    } catch (error) {
      deleteResumeSession(source.id);
      const detail = t("snackbar.couldNotReopen", { appName: appNameFor(source), error: messageOf(error) });
      setSourceError(source.id, detail);
    } finally {
      resumeLaunching = false;
    }
  }

  async function launchInstalledApp(source: TrackedSource): Promise<void> {
    if (!isInstalled(source) || launchingApp === source.id || operationInFlight(source)) return;
    launchingApp = source.id;
    try {
      const launched = await invoke<boolean>("open_installed_app", {
        appName: appNameFor(source),
        appIdentifier: source.appIdentifier ?? null,
        launchPath: installedLaunchPath(source),
        launchArguments: source.launchArguments ?? null,
        launchEnvironment: source.launchEnvironment ?? null,
      });
      if (launched) {
        showSnackbar(t("snackbar.appLaunched", { appName: appNameFor(source) }), 4000);
      } else {
        showSnackbar(t("snackbar.appAlreadyRunning", { appName: appNameFor(source) }), 4000);
      }
    } catch (error) {
      showSnackbar(t("errors.couldNotOpenApp", { appName: appNameFor(source), error: messageOf(error) }), 6000, "error");
    } finally {
      launchingApp = null;
    }
  }

  function formatBytes(value: number): string {
    if (value >= 1024 ** 3) return `${(value / 1024 ** 3).toFixed(1)} GB`;
    if (value >= 1024 ** 2) return `${(value / 1024 ** 2).toFixed(1)} MB`;
    if (value >= 1024) return `${(value / 1024).toFixed(1)} kB`;
    return `${value} B`;
  }

  async function detectAppIdentifier(source: TrackedSource): Promise<string | undefined> {
    if (source.appIdentifier) return source.appIdentifier;
    if (isPortableSource(source) && source.installDirectory) return source.installDirectory;
    try {
      const appName = resolveProvider(source.url).reference.repositoryPath.split("/").at(-1) ?? "";
      const identifier = await invoke<string | null>("identify_installed_app_identifier", {
        appName,
      });
      if (!identifier) return undefined;
      sources = sources.map((item) =>
        item.id === source.id ? { ...item, appIdentifier: identifier } : item,
      );
      await persistSources();
      return identifier;
    } catch {
      return undefined;
    }
  }

  async function detectInstalledPackageFormat(identifier: string | undefined): Promise<string | null> {
    if (!identifier || platform?.os !== "linux") return null;
    try {
      return (await invoke<string | null>("get_installed_package_format", { identifier })) ?? null;
    } catch {
      return null;
    }
  }

  function iconCacheTtlMs(): number {
    return iconCacheDurationMs(getSetting("plugins.iconCache.seconds"));
  }

  async function fetchSourceIcon(
    source: TrackedSource,
  ): Promise<Pick<TrackedSource, "iconUrl" | "iconCheckedAt">> {
    const current = { iconUrl: source.iconUrl, iconCheckedAt: source.iconCheckedAt };
    if (iconRefreshInProgress.has(source.id)) return current;
    iconRefreshInProgress.add(source.id);
    try {
      const { provider, reference } = resolveProvider(source.url);
      try {
        const iconUrl = await invoke<string | null>("fetch_repository_icon", {
          apiUrl: provider.repoApiUrl(reference),
        });
        return {
          iconUrl: iconUrl || source.iconUrl,
          iconCheckedAt: new Date().toISOString(),
        };
      } catch {
        return current;
      }
    } catch {
      return current;
    } finally {
      iconRefreshInProgress.delete(source.id);
    }
  }

  async function refreshSourceIcons(): Promise<void> {
    const now = Date.now();
    const targets = sources.filter(
      (source) =>
        source.disabled !== true &&
        shouldRefreshSourceIcon(source, now, iconCacheTtlMs()),
    );
    if (targets.length === 0) return;
    const updates = new Map<
      string,
      Pick<TrackedSource, "iconUrl" | "iconCheckedAt">
    >();
    await Promise.all(
      targets.map(async (source) => {
        updates.set(source.id, await fetchSourceIcon(source));
      }),
    );
    let changed = false;
    sources = sources.map((item) => {
      const update = updates.get(item.id);
      if (!update) return item;
      if (
        update.iconUrl === item.iconUrl &&
        update.iconCheckedAt === item.iconCheckedAt
      ) {
        return item;
      }
      changed = true;
      return { ...item, ...update };
    });
    if (changed) await persistSources();
  }

  async function checkSource(id: string, origin: "user" | "automatic" = "user"): Promise<void> {
    const source = sources.find((item) => item.id === id);
    if (!source || source.disabled === true || !platform || checking.includes(id)) return;
    checking = [...checking, id];
    try {
      const { provider, reference } = resolveProvider(source.url);
      const appIdentifier = await detectAppIdentifier(source);
      const installedFormat = await detectInstalledPackageFormat(appIdentifier);
      const iconUpdate = shouldRefreshSourceIcon(source, Date.now(), iconCacheTtlMs())
        ? await fetchSourceIcon(source)
        : { iconUrl: source.iconUrl, iconCheckedAt: source.iconCheckedAt };
      const iconUrl = iconUpdate.iconUrl;
      const iconCheckedAt = iconUpdate.iconCheckedAt;
      if (iconUrl !== source.iconUrl || iconCheckedAt !== source.iconCheckedAt) {
        sources = sources.map((item) =>
          item.id === id ? { ...item, ...iconUpdate } : item,
        );
      }
      const channel = getUpdateChannel(source);
      const apiUrls = provider.releasesApiUrls?.(reference) ?? provider.releaseApiUrls(reference, channel);
      const payload = await invoke<unknown>("fetch_release_metadata", { apiUrls });
      let release = provider.normalize(pickRelease(payload, channel));
      let assets = release.assets ?? [];
      let asset = selectReleaseAsset(source, assets, platform, installedFormat);
      if (!asset) {
        const fallback = findReleaseWithAsset(
          source,
          payload,
          channel,
          platform,
          provider.normalize,
          installedFormat,
        );
        if (fallback) {
          release = fallback.release;
          assets = fallback.release.assets ?? [];
          asset = fallback.asset;
        }
      }
      if (!asset) {
        if (source.assetPattern) {
          const offered = assets
            .slice(0, 5)
            .map((item) => item.name)
            .join(", ");
          const offeredLabel = offered
            ? ` ${t("errors.releaseOffersAssets", { assets: offered })}`
            : "";
          throw new Error(
            t("errors.noAssetMatchesPattern", { pattern: source.assetPattern }) + offeredLabel,
          );
        }
        if (source.assetExtension) {
          const architecture = source.assetArchitecture ?? "auto";
          const architectureLabel =
            architectures.find((option) => option.value === architecture)?.label ??
            "this device";
          const availableExtensions = [
            ...new Set(
              (release.assets ?? [])
                .map((item) => (item.name.match(/\.[^./]+$/)?.[0] ?? "").toLowerCase())
                .filter(Boolean),
            ),
          ].sort();
          const availableLabel = availableExtensions.length
            ? t("errors.releaseOffers", { extensions: availableExtensions.join(", ") })
            : "";
          const osKey = platform?.os ?? "";
          const nativeFormat = formats[osKey]?.find((format) =>
            availableExtensions.includes(format),
          );
          const platformHint =
            osKey && nativeFormat && nativeFormat !== source.assetExtension.toLowerCase()
              ? t("errors.platformHint", { os: osLabels[osKey] ?? osKey, nativeFormat })
              : "";
          throw new Error(
            t("errors.noAssetForExtension", { extension: source.assetExtension, architecture: architectureLabel, availableLabel, platformHint }),
          );
        }
        const supported = formats[platform.os]?.join(", ") ?? t("errors.noKnownFormats");
        throw new Error(
          t("errors.noAssetMatchedAutomatically", { os: platform.os, arch: platform.arch, supported }),
        );
      }
      sources = sources.map((item) =>
        item.id === id
          ? {
              ...item,
              version: release.tag_name || release.name || t("cards.unversionedRelease"),
              releaseDate: release.published_at ?? undefined,
              releaseNotes: release.body ?? undefined,
              assetName: asset.name,
              assetUrl: asset.browser_download_url,
              sha256: asset.sha256 ?? undefined,
              checkedAt: new Date().toISOString(),
              error: "",
              iconUrl: iconUrl ?? item.iconUrl,
              iconCheckedAt: iconCheckedAt ?? item.iconCheckedAt,
              downloadPath: undefined,
              downloadedSha256: undefined,
              hashVerified: undefined,
            }
          : item,
      );
      recordAppLog(source, "check", "success", {
        origin,
        installedVersion: installedVersions[id] ?? undefined,
        availableVersion: release.tag_name || release.name || undefined,
      });
    } catch (error) {
      const detail = messageOf(error);
      sources = sources.map((item) =>
        item.id === id ? { ...item, checkedAt: new Date().toISOString(), error: detail } : item,
      );
      recordAppLog(source, "check", "failure", { origin, errorMessage: detail });
      showSnackbar(t("errors.couldNotCheckRepo", { repo: source.repo, detail }), 6000, "error");
    } finally {
      checking = checking.filter((item) => item !== id);
    }
  }

  function editSource(source: TrackedSource): void {
    editingSourceId = source.id;
    sourceUrl = source.url;
    sourceAppIdentifier = source.appIdentifier ?? "";
    sourceInstallMode = source.installMode ?? "auto";
    sourceInstallDirectory = source.installDirectory ?? "";
    sourceLaunchArguments = source.launchArguments ?? "";
    sourceLaunchEnvironment = source.launchEnvironment ?? "";
    sourceExtension = source.assetExtension ?? "";
    sourceArchitecture = source.assetArchitecture ?? "auto";
    sourceAssetPattern = source.assetPattern ?? "";
    sourceAssetPatternMode = source.assetPatternMode ?? "regex";
    patternPreviewAssets = null;
    patternPreviewError = "";
    editUpdateChannel = source.updateChannel ?? "stable";
    editSkippedVersion = source.skippedVersion ?? "";
    editIgnoredUntil = source.ignoredUntil ?? "";
    if (source.ignoredUntil) {
      const ms = new Date(source.ignoredUntil).getTime() - Date.now();
      editIgnoreDays = ms > 0 ? String(Math.ceil(ms / (24 * 60 * 60 * 1000))) : "";
    } else {
      editIgnoreDays = "";
    }
    editIgnoreIndefinitely = source.ignoreIndefinitely ?? false;
    editDisabled = source.disabled ?? false;
    showAdvancedAddOptions = Boolean(
      source.appIdentifier ||
        source.installMode ||
        source.installDirectory ||
        source.launchArguments ||
        source.launchEnvironment ||
        source.assetExtension ||
        (source.assetArchitecture && source.assetArchitecture !== "auto") ||
        source.assetPattern ||
        (source.updateChannel && source.updateChannel !== "stable") ||
        source.skippedVersion ||
        source.ignoredUntil ||
        source.ignoreIndefinitely ||
        source.disabled,
    );
    showAddSection = true;
  }

  async function identifyAppIdentifier(): Promise<void> {
    identifyingAppIdentifier = true;
    try {
      const repo = resolveProvider(sourceUrl.trim()).reference;
      const appName = repo.repositoryPath.split("/").at(-1) ?? "";
      const identifier = await invoke<string | null>("identify_installed_app_identifier", {
        appName,
      });
      if (!identifier) {
        throw new Error(t("errors.noUniqueAppMatched"));
      }
      sourceAppIdentifier = identifier;
    } catch (error) {
      showSnackbar(t("errors.couldNotIdentifyAppId", { error: messageOf(error) }), 6000, "error");
    } finally {
      identifyingAppIdentifier = false;
    }
  }

  async function chooseAppFile(): Promise<void> {
    try {
      const path = await openFileDialog({
        multiple: false,
        directory: platform?.os === "macos",
        title: t("addApp.selectInstalledApp"),
      });
      if (typeof path === "string") await identifyAppFromPath(path);
    } catch (error) {
      showSnackbar(t("errors.couldNotSelectAppFile", { error: messageOf(error) }), 6000, "error");
    }
  }

  async function chooseInstallDirectory(): Promise<void> {
    try {
      const path = await openFileDialog({
        multiple: false,
        directory: true,
        title: t("addApp.installDirectory"),
      });
      if (typeof path === "string") sourceInstallDirectory = path;
    } catch (error) {
      showSnackbar(t("errors.couldNotSelectAppFile", { error: messageOf(error) }), 6000, "error");
    }
  }

  async function identifyAppFromPath(path: string): Promise<void> {
    identifyingAppIdentifier = true;
    try {
      sourceAppIdentifier = await invoke<string>("identify_app_identifier_from_path", { path });
    } catch (error) {
      showSnackbar(t("errors.couldNotIdentifyAppId", { error: messageOf(error) }), 6000, "error");
    } finally {
      identifyingAppIdentifier = false;
    }
  }

  async function saveSource(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    adding = true;
    try {
      const currentSource = sources.find((source) => source.id === editingSourceId);
      const repo = resolveProvider(sourceUrl.trim()).reference;
      const appIdentifier = sourceAppIdentifier.trim();
      const extensionInput = sourceExtension.trim();
      const extension = extensionInput
        ? extensionInput.startsWith(".")
          ? extensionInput
          : `.${extensionInput}`
        : "";
      if (
        extension &&
        !/^\.[a-z0-9]+(?:\.[a-z0-9]+)*$/i.test(extension)
      ) {
        throw new Error(t("errors.invalidExtension"));
      }
      const assetPattern = sourceAssetPattern.trim();
      if (assetPattern && !isValidAssetPattern(assetPattern, sourceAssetPatternMode)) {
        throw new Error(t("errors.invalidAssetPattern"));
      }
      const launchArguments = normalizeLaunchArguments(sourceLaunchArguments);
      let launchEnvironment: string | undefined;
      try {
        launchEnvironment = normalizeLaunchEnvironment(sourceLaunchEnvironment);
      } catch {
        throw new Error(t("errors.invalidLaunchEnvironment"));
      }
      if (
        sources.some(
          (source) =>
            source.id !== editingSourceId && source.url.toLowerCase() === repo.url.toLowerCase(),
        )
      ) {
        throw new Error(t("errors.repoAlreadyInCatalog"));
      }
      const source: TrackedSource = {
        id: editingSourceId ?? crypto.randomUUID(),
        repo: repo.repo,
        url: repo.url,
        appIdentifier: appIdentifier || undefined,
        installMode: sourceInstallMode === "auto" ? undefined : sourceInstallMode,
        installDirectory: sourceInstallDirectory.trim() || undefined,
        launchArguments,
        launchEnvironment,
        assetExtension: extension || undefined,
        assetArchitecture: sourceArchitecture,
        assetPattern: assetPattern || undefined,
        assetPatternMode: assetPattern ? sourceAssetPatternMode : undefined,
        updateChannel: editUpdateChannel,
        skippedVersion: editSkippedVersion.trim() || undefined,
        ignoredUntil: editIgnoreIndefinitely ? undefined : Number(editIgnoreDays) > 0 ? new Date(Date.now() + Number(editIgnoreDays) * 24 * 60 * 60 * 1000).toISOString() : undefined,
        ignoreIndefinitely: editIgnoreIndefinitely || undefined,
        disabled: editingSourceId && editDisabled ? true : undefined,
        version: "",
        assetName: "",
        assetUrl: "",
        checkedAt: "",
        error: "",
        lastKnownInstalledVersion: currentSource?.url === repo.url ? currentSource.lastKnownInstalledVersion : undefined,
        installedVersionSource: currentSource?.url === repo.url ? currentSource.installedVersionSource : undefined,
        installedVersionDetection: currentSource?.url === repo.url ? currentSource.installedVersionDetection : undefined,
        installedVersionDetectedAt: currentSource?.url === repo.url ? currentSource.installedVersionDetectedAt : undefined,
        installedPath: currentSource?.url === repo.url ? currentSource.installedPath : undefined,
      };
      if (editingSourceId) {
        const previousSource = sources.find((item) => item.id === editingSourceId);
        source.iconUrl = previousSource?.url === repo.url ? previousSource.iconUrl : undefined;
        source.iconCheckedAt = previousSource?.url === repo.url ? previousSource.iconCheckedAt : undefined;
        sources = sources.map((item) => (item.id === editingSourceId ? source : item));
        selectedSourceId = editingSourceId;
      } else {
        sources = [source, ...sources];
      }
      const sourceId = source.id;
      editingSourceId = null;
      sourceUrl = "";
      sourceAppIdentifier = "";
      sourceInstallMode = "auto";
      sourceInstallDirectory = "";
      sourceLaunchArguments = "";
      sourceLaunchEnvironment = "";
      sourceExtension = "";
      sourceArchitecture = "auto";
      sourceAssetPattern = "";
      sourceAssetPatternMode = "regex";
      patternPreviewAssets = null;
      patternPreviewError = "";
      showAddSection = false;
      await persistSources();
      await Promise.all([checkSource(sourceId), checkInstalled(source)]);
    } catch (error) {
      showSnackbar(messageOf(error), 6000, "error");
    } finally {
      adding = false;
    }
  }

  async function previewAssetPattern(): Promise<void> {
    patternPreviewAssets = null;
    patternPreviewError = "";
    const pattern = sourceAssetPattern.trim();
    if (!pattern) return;
    if (!isValidAssetPattern(pattern, sourceAssetPatternMode)) {
      patternPreviewError = t("errors.invalidAssetPattern");
      return;
    }
    const extensionInput = sourceExtension.trim();
    const extension = extensionInput
      ? extensionInput.startsWith(".")
        ? extensionInput
        : `.${extensionInput}`
      : "";
    patternPreviewLoading = true;
    try {
      const { provider, reference } = resolveProvider(sourceUrl.trim());
      const apiUrls = provider.releasesApiUrls?.(reference) ?? provider.releaseApiUrls(reference, editUpdateChannel);
      const payload = await invoke<unknown>("fetch_release_metadata", { apiUrls });
      let matches: string[] = [];
      for (const candidate of orderedReleases(payload, editUpdateChannel)) {
        const release = provider.normalize(candidate);
        matches = matchingPatternAssets(
          release.assets ?? [],
          pattern,
          sourceAssetPatternMode,
          sourceArchitecture,
          platform,
          extension || undefined,
        ).map((asset) => asset.name);
        if (matches.length) break;
      }
      patternPreviewAssets = matches;
      if (!matches.length) {
        patternPreviewError = t("errors.noAssetMatchesPattern", { pattern });
      }
    } catch (error) {
      patternPreviewError = t("errors.couldNotPreviewAssets", { error: messageOf(error) });
    } finally {
      patternPreviewLoading = false;
    }
  }

  async function refreshAll(): Promise<void> {
    const activeSources = sources.filter((source) => source.disabled !== true);
    await Promise.all([
      ...activeSources.map((source) => checkSource(source.id)),
      ...activeSources.map((source) => checkInstalled(source)),
    ]);
    const updatesAvailable = activeSources.some((source) => hasUpdate(source));
    setTrayUpdateStatus(getEligibleUpdates(sources, installedVersions).length);
    showSnackbar(updatesAvailable ? t("snackbar.updatesAvailable") : t("snackbar.allUpToDate"));
  }

  function setTrayUpdateStatus(count: number): void {
    invoke("set_tray_update_status", { count }).catch((error) => {
      showSnackbar(t("errors.couldNotUpdateTrayStatus", { error: messageOf(error) }), 6000, "error");
    });
  }

  async function notifyUpdatesAvailable(count: number): Promise<void> {
    const notificationsEnabled = activeProfileSettings.notificationsEnabled ?? getSetting("plugins.notifications.enabled") ?? true;
    if (notificationsEnabled === false) return;
    try {
      const granted = (await isPermissionGranted()) || (await requestPermission()) === "granted";
      if (!granted) return;
      sendNotification({
        title: t("snackbar.updatesAvailable"),
        body: t("snackbar.notificationBody", { count }),
      });
    } catch (error) {
      showSnackbar(t("errors.couldNotSendNotification", { error: messageOf(error) }), 6000, "error");
    }
  }

  async function runUpdateCheck(options: { notify: boolean; origin?: "user" | "automatic" }): Promise<void> {
    if (scheduledCheckRunning || checking.length > 0 || anyOperationInFlight() || !sources.length) return;
    scheduledCheckRunning = true;
    try {
      const targets = sources.filter((source) => source.disabled !== true && !isIgnored(source));
      await Promise.all(targets.map((source) => refreshSource(source, options.origin)));
      const updates = getEligibleUpdates(sources, installedVersions);
      const signature = availableUpdateSignature(updates);
      const previousSignature = activeProfileSettings.notifiedSignature;
      setTrayUpdateStatus(updates.length);
      if (updates.length > 0 && (options.notify || signature !== previousSignature)) {
        await notifyUpdatesAvailable(updates.length);
      }
      await saveActiveProfileSettings({ notifiedSignature: updates.length > 0 ? signature : "", lastCheckedAt: Date.now() });
    } catch (error) {
      showSnackbar(t("errors.couldNotCompleteUpdateCheck", { error: messageOf(error) }), 6000, "error");
    } finally {
      scheduledCheckRunning = false;
    }
  }

  async function updateAllApps(): Promise<void> {
    if (updateAllInProgress || anyOperationInFlight()) return;
    updateAllInProgress = true;
    downloading = "__update_all__";
    updateAllProgress = null;
    try {
      const manager = createUpdateAllManager({
        invoke,
        openPath: openInstallerAfterDownload,
        installAppImage,
        installPackage,
        installPortable,
        installedVersions,
        saveResumeSession: (source, session) => saveResumeSession(source, session as ResumeSession),
        deleteResumeSession,
        confirmMajor: async (majors: any[]) => {
          const list = majors.map((item) => t("dialogs.majorUpdateItem", { appName: item.appName, from: item.from, to: item.to })).join("\\n");
          return requestConfirm(t("dialogs.majorUpdatesConfirm", { list }), {
            title: t("dialogs.majorUpdatesTitle"),
            actionLabel: t("dialogs.majorUpdatesAction"),
          });
        },
        onProgress: (progress: any) => {
          updateAllProgress = progress;
        },
      });
      const result = await manager.run(sources);
      clearInstalledVersionCache();
      for (const item of result.results) {
        if (!item.ok || !isAppImageAsset(item.source) || !item.source.downloadPath) continue;
        const installedPath = item.source.downloadPath;
        const installedVersion = item.source.version?.trim();
        sources = sources.map((source) =>
          source.id === item.source.id
            ? {
                ...source,
                downloadPath: installedPath,
                installedPath,
                lastKnownInstalledVersion: installedVersion || source.lastKnownInstalledVersion,
                installedVersionSource: installedVersion ? "detected" : source.installedVersionSource,
                installedVersionDetection: installedVersion
                  ? undefined
                  : source.installedVersionDetection,
                installedVersionDetectedAt: installedVersion
                  ? new Date().toISOString()
                  : source.installedVersionDetectedAt,
              }
            : source,
        );
        if (installedVersion) installedVersions[item.source.id] = installedVersion;
      }
      await persistSources();
      showSnackbar(result.summary, 8000, result.failed > 0 ? "error" : "info");
    } catch (error) {
      showSnackbar(t("errors.couldNotUpdateAllApps", { error: messageOf(error) }), 6000, "error");
    } finally {
      updateAllInProgress = false;
      downloading = null;
      updateAllProgress = null;
    }
  }

  async function copySourceError(error: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(error);
      showSnackbar(t("snackbar.errorCopied"));
    } catch (copyError) {
      showSnackbar(t("errors.couldNotCopyError", { error: messageOf(copyError) }), 6000, "error");
    }
  }

  async function refreshSource(source: TrackedSource, origin: "user" | "automatic" = "user"): Promise<void> {
    await Promise.all([checkSource(source.id, origin), checkInstalled(source)]);
  }

  function installedDetectionOptions(packageManagers: PackageManagerName[]) {
    const cacheSeconds = Number(getSetting("plugins.versionDetection.cacheSeconds") ?? 3600);
    const timeoutMs = Number(getSetting("plugins.versionDetection.timeoutMs") ?? 5000);
    return {
      invoke,
      packageManagers,
      timeoutMs: Number.isFinite(timeoutMs) ? Math.max(1, timeoutMs) : 5000,
      cacheTtlMs: Number.isFinite(cacheSeconds) ? Math.max(0, cacheSeconds) * 1000 : 3600000,
      debug: () => getSetting("plugins.versionDetection.debug") === true,
    };
  }

  async function checkInstalled(source: TrackedSource): Promise<void> {
    installedCheckErrors = installedCheckErrors.filter((id) => id !== source.id);
    const appIdentifier = await detectAppIdentifier(source);
    const packageManagers = allPackageManagers.filter(
      (manager) => !getSettings().disabledPackageManagers.includes(manager),
    );
    if (!appIdentifier && packageManagers.length === 0) {
      installedVersions[source.id] = undefined;
      return;
    }
    installedVersions[source.id] = undefined;
    try {
      const detection = await detectInstalledVersion(
        { ...source, appIdentifier },
        installedDetectionOptions(packageManagers),
      );
      const installedVersion = detection?.version ?? null;
      installedVersions[source.id] = installedVersion;
      if (installedVersion?.trim()) {
        rememberInstalledVersion(source.id, installedVersion, "detected", detection);
      }
      await maybeResumeApp(source);
    } catch (error) {
      installedCheckErrors = [...installedCheckErrors, source.id];
      showSnackbar(t("errors.couldNotCheckInstalled", { repo: source.repo, error: messageOf(error) }), 6000, "error");
    }
  }

  function rememberInstalledVersion(
    sourceId: string,
    version: string,
    source: "detected" | "manual",
    detection?: InstalledVersionDetectionMetadata | null,
  ): void {
    const normalized = version.trim();
    if (!normalized) return;
    const current = sources.find((item) => item.id === sourceId);
    if (source === "detected" && current?.installedVersionSource === "manual") return;
    sources = sources.map((item) =>
      item.id === sourceId
        ? {
            ...item,
            lastKnownInstalledVersion: normalized,
            installedVersionSource: source,
            installedVersionDetection:
              source === "detected" && detection
                ? { source: detection.source, confidence: detection.confidence }
                : undefined,
            installedVersionDetectedAt:
              source === "detected"
                ? detection?.detectedAt ?? item.installedVersionDetectedAt
                : undefined,
          }
        : item,
    );
    if (source === "manual" || detection) {
      persistSources();
    }
  }

  function installedVersionForComparison(source: TrackedSource): string | null {
    const detected = installedVersions[source.id];
    if (source.installedVersionSource === "manual" && source.lastKnownInstalledVersion) {
      return source.lastKnownInstalledVersion;
    }
    if (typeof detected === "string" && detected.trim()) return detected;
    if (detected === null && source.installedVersionSource !== "manual") return null;
    return source.lastKnownInstalledVersion ?? null;
  }

  function openInstalledVersionEditor(source: TrackedSource): void {
    installedVersionEditorOpenFor = source.id;
    installedVersionDraft = installedVersionForComparison(source) ?? "";
  }

  function saveManualInstalledVersion(source: TrackedSource): void {
    const version = installedVersionDraft.trim();
    if (!version) return;
    clearInstalledVersionCache();
    rememberInstalledVersion(source.id, version, "manual");
    installedVersionEditorOpenFor = null;
  }

  function clearManualInstalledVersion(source: TrackedSource): void {
    clearInstalledVersionCache();
    sources = sources.map((item) =>
      item.id === source.id
        ? {
            ...item,
            lastKnownInstalledVersion: undefined,
            installedVersionSource: undefined,
            installedVersionDetection: undefined,
            installedVersionDetectedAt: undefined,
          }
        : item,
    );
    installedVersionEditorOpenFor = null;
    persistSources();
  }

  function setUpdateChannel(source: TrackedSource, channel: "stable" | "pre-release"): void {
    sources = sources.map((item) => (item.id === source.id ? { ...item, updateChannel: channel } : item));
    persistSources();
  }

  function skipThisVersion(source: TrackedSource): void {
    if (!source.version) return;
    sources = sources.map((item) => (item.id === source.id ? { ...item, skippedVersion: source.version } : item));
    persistSources();
    showSnackbar(t("snackbar.versionSkipped", { version: source.version, appName: appNameFor(source) }));
  }

  function reconsiderSkippedVersion(source: TrackedSource): void {
    sources = sources.map((item) => (item.id === source.id ? { ...item, skippedVersion: undefined } : item));
    persistSources();
  }

  function ignoreAppTemporarily(source: TrackedSource, days: number): void {
    const until = new Date(Date.now() + days * 24 * 60 * 60 * 1000).toISOString();
    sources = sources.map((item) =>
      item.id === source.id ? { ...item, ignoredUntil: until, ignoreIndefinitely: false } : item,
    );
    persistSources();
    showSnackbar(t("snackbar.appIgnoredUntil", { appName: appNameFor(source), date: new Date(until).toLocaleDateString() }));
  }

  function ignoreAppIndefinitely(source: TrackedSource): void {
    sources = sources.map((item) =>
      item.id === source.id ? { ...item, ignoreIndefinitely: true, ignoredUntil: undefined } : item,
    );
    persistSources();
    showSnackbar(t("snackbar.appIgnoredIndefinitely", { appName: appNameFor(source) }));
  }

  function restoreIgnoredApp(source: TrackedSource): void {
    sources = sources.map((item) =>
      item.id === source.id ? { ...item, ignoredUntil: undefined, ignoreIndefinitely: false } : item,
    );
    persistSources();
    showSnackbar(t("snackbar.notificationsRestored", { appName: appNameFor(source) }));
  }

  function setSourceDisabled(source: TrackedSource, disabled: boolean): void {
    sources = sources.map((item) =>
      item.id === source.id ? { ...item, disabled: disabled || undefined } : item,
    );
    void persistSources();
    setTrayUpdateStatus(getEligibleUpdates(sources, installedVersions).length);
    showSnackbar(
      disabled
        ? t("snackbar.appDisabled", { appName: appNameFor(source) })
        : t("snackbar.appEnabled", { appName: appNameFor(source) }),
    );
    if (!disabled) void Promise.all([checkSource(source.id), checkInstalled(source)]);
  }

  function installedVersionIsCurrent(source: TrackedSource): boolean {
    const installed = installedVersionForComparison(source);
    if (!installed || !source.version) return false;
    const installedParts = installed.match(/\d+/g)?.map(Number);
    const latestParts = source.version.match(/\d+/g)?.map(Number);
    return Boolean(
      installedParts?.length && latestParts?.length &&
      Array.from({ length: Math.max(installedParts.length, latestParts.length) }, (_, index) =>
        (installedParts[index] ?? 0) === (latestParts[index] ?? 0),
      ).every(Boolean),
    );
  }

  function markUpToDate(source: TrackedSource): void {
    if (!source.version || source.version === t("cards.unversionedRelease")) return;
    rememberInstalledVersion(source.id, source.version, "manual");
    persistSources();
  }

  function isInstalled(source: TrackedSource): boolean {
    return Boolean(installedVersionForComparison(source));
  }

  function operationInFlight(source: TrackedSource): boolean {
    return downloading === source.id || uninstalling === source.id;
  }

  function anyOperationInFlight(): boolean {
    return downloading !== null || uninstalling !== null;
  }

  function installActionLabel(source: TrackedSource): string {
    if (uninstalling === source.id) return t("installAction.uninstalling");
    if (downloading === source.id) return hasUpdate(source) ? t("installAction.updating") : t("installAction.installing");
    if (installedCheckErrors.includes(source.id)) {
      if (hasUpdate(source)) return t("actions.update");
      return isInstalled(source) ? t("actions.uninstall") : t("actions.install");
    }
    if (installedVersions[source.id] === undefined) {
      if (isInstalled(source)) return hasUpdate(source) ? t("actions.update") : t("actions.uninstall");
      return source.appIdentifier ? t("installAction.checking") : t("actions.install");
    }
    if (isInstalled(source)) return hasUpdate(source) ? t("actions.update") : t("actions.uninstall");
    return t("actions.install");
  }

  function canInstallOrUpdate(source: TrackedSource): boolean {
    if (!source.assetUrl || checking.includes(source.id) || anyOperationInFlight()) return false;
    if (source.verificationStatus === "failed" || source.hashVerified === false) return false;
    if (
      source.appIdentifier && installedVersions[source.id] === undefined &&
      !source.lastKnownInstalledVersion && !installedCheckErrors.includes(source.id)
    ) return false;
    return !(isInstalled(source) && !hasUpdate(source));
  }

  function canUninstall(source: TrackedSource): boolean {
    if (checking.includes(source.id) || anyOperationInFlight()) return false;
    if (!source.appIdentifier) return isAppImageInstalled(source) || isPortableInstalled(source);
    if (installedCheckErrors.includes(source.id)) return isInstalled(source);
    if (installedVersions[source.id] === undefined) {
      return Boolean(source.lastKnownInstalledVersion);
    }
    return isInstalled(source);
  }

  async function runPrimaryAction(source: TrackedSource): Promise<void> {
    if (isInstalled(source) && !hasUpdate(source)) {
      await uninstallApp(source);
    } else {
      await downloadAndOpen(source);
    }
  }

  async function verifySource(source: TrackedSource): Promise<void> {
    if (!source.assetUrl || verifying === source.id) return;
    verifying = source.id;
    sources = sources.map((item) => (item.id === source.id ? { ...item, error: "" } : item));
    try {
      const localPath = source.installedPath ?? source.downloadPath;
      if (localPath) {
        const actual = await invoke<string>("hash_file", { path: localPath });
        const verified = Boolean(source.sha256) && actual.toLowerCase() === source.sha256?.toLowerCase();
        sources = sources.map((item) =>
          item.id === source.id
            ? {
                ...item,
                downloadedSha256: actual,
                hashVerified: verified,
                verificationStatus: verified ? "verified" : source.sha256 ? "failed" : "unavailable",
              }
            : item,
        );
        await persistSources();
        showSnackbar(verified ? t("snackbar.checksumVerified") : t("snackbar.checksumVerificationFailed"), 6000, verified ? "info" : "error");
      } else {
        const downloaded = await invoke<{ path: string; sha256: string; verified: boolean }>("download_release_asset", {
          url: source.assetUrl,
          fileName: source.assetName,
          expectedSha256: source.sha256 ?? null,
          downloadId: source.id,
          sourceId: source.id,
          previousPath: source.downloadPath ?? null,
        });
        sources = sources.map((item) =>
          item.id === source.id
            ? {
                ...item,
                downloadPath: downloaded.path,
                downloadedSha256: downloaded.sha256,
                hashVerified: downloaded.verified,
                verificationStatus: downloaded.verified ? "verified" : source.sha256 ? "failed" : "unavailable",
              }
            : item,
        );
        await persistSources();
        showSnackbar(downloaded.verified ? t("snackbar.checksumVerified") : t("snackbar.checksumVerificationFailed"), 6000, downloaded.verified ? "info" : "error");
      }
    } catch (error) {
      setSourceError(source.id, t("errors.couldNotVerifyApp", { error: messageOf(error) }));
    } finally {
      verifying = null;
    }
  }

  async function uninstallApp(source: TrackedSource): Promise<void> {
    const appImageInstalled = isAppImageInstalled(source);
    const portableInstalled = isPortableInstalled(source);
    if (!canUninstall(source) || (!source.appIdentifier && !appImageInstalled && !portableInstalled)) return;
    const appName = source.repo.split("/").at(-1) ?? source.repo;
    if (!(await requestConfirm(t("dialogs.uninstallConfirm", { appName }), { title: t("dialogs.uninstallApp"), actionLabel: t("actions.uninstall") }))) return;
    uninstalling = source.id;
    sources = sources.map((item) => (item.id === source.id ? { ...item, error: "" } : item));
    try {
      if (appImageInstalled) {
        const path = installedLaunchPath(source);
        if (path) await invoke("remove_installed_appimage", { path });
      } else if (portableInstalled && source.installDirectory) {
        await invoke("uninstall_portable_app", { directory: source.installDirectory });
      } else {
        await invoke("uninstall_app", { identifier: source.appIdentifier });
      }
      deleteResumeSession(source.id);
      sources = sources.map((item) =>
        item.id === source.id
          ? appImageInstalled || portableInstalled
            ? {
                ...item,
                lastKnownInstalledVersion: undefined,
                installedVersionSource: undefined,
                installedVersionDetection: undefined,
                installedVersionDetectedAt: undefined,
                installedPath: undefined,
                installDirectory: portableInstalled ? undefined : item.installDirectory,
                downloadPath: undefined,
                downloadedSha256: undefined,
                hashVerified: undefined,
                verificationStatus: undefined,
              }
            : {
                ...item,
                lastKnownInstalledVersion: undefined,
                installedVersionSource: undefined,
                installedVersionDetection: undefined,
                installedVersionDetectedAt: undefined,
              }
          : item,
      );
      await persistSources();
      installedVersions[source.id] = undefined;
      await checkInstalled(source);
      showSnackbar(t("snackbar.appUninstalled", { appName }));
      recordAppLog(source, "uninstall", "success");
    } catch (error) {
      setSourceError(source.id, t("errors.couldNotUninstallApp", { error: messageOf(error) }));
      recordAppLog(source, "uninstall", "failure", { errorMessage: messageOf(error) });
    } finally {
      uninstalling = null;
    }
  }

  function hasUpdate(source: TrackedSource): boolean {
    if (source.disabled === true) return false;
    const installedVersion = installedVersionForComparison(source);
    if (!installedVersion || !source.version) return false;
    const installedParts = installedVersion.match(/\d+/g)?.map(Number);
    const latestParts = source.version.match(/\d+/g)?.map(Number);
    if (!installedParts?.length || !latestParts?.length) return false;
    for (let index = 0; index < Math.max(installedParts.length, latestParts.length); index += 1) {
      const installedPart = installedParts[index] ?? 0;
      const latestPart = latestParts[index] ?? 0;
      if (latestPart !== installedPart) return latestPart > installedPart;
    }
    return false;
  }

  function toContractApp(source: TrackedSource) {
    return {
      id: source.id,
      repo: source.repo,
      url: source.url,
      provider: contractProviderFor(source.url),
      latestVersion: source.version?.trim() || null,
      installedVersion: installedVersionForComparison(source),
      installedVersionSource: source.installedVersionSource ?? null,
      installedVersionDetectionSource: source.installedVersionDetection?.source ?? null,
      installedVersionDetectionConfidence: source.installedVersionDetection?.confidence ?? null,
      installedVersionDetectedAt: source.installedVersionDetectedAt ?? null,
      updateAvailable: hasUpdate(source),
      updateChannel: source.updateChannel ?? "stable",
      releaseDate: source.releaseDate ?? null,
      checkedAt: source.checkedAt ?? null,
      checkFailed: hasCheckFailure(source),
      disabled: source.disabled === true,
      favorite: isFavoriteSource(source),
      discontinued: isDiscontinuedSource(source),
      assetName: source.assetName || null,
    };
  }

  function contractProviderFor(url: string): string {
    let hostname = "";
    try {
      hostname = new URL(url).hostname.toLowerCase();
    } catch {
      return "gitea";
    }
    if (hostname === "github.com" || hostname.endsWith(".github.com")) return "github";
    if (hostname.includes("gitlab")) return "gitlab";
    return "gitea";
  }

  function toContractDetection(source: TrackedSource) {
    return {
      id: source.id,
      repo: source.repo,
      source:
        source.installedVersionSource === "manual"
          ? "manual"
          : source.installedVersionDetection?.source ?? null,
      confidence: source.installedVersionDetection?.confidence ?? null,
      detectedAt: source.installedVersionDetectedAt ?? null,
    };
  }

  async function handleIpcStatus(): Promise<unknown> {
    return {
      instance: true,
      appVersion: await getVersion(),
      contractVersion: "1.0",
      catalogSize: sources.length,
      pendingUpdates: sources.filter((source) => hasUpdate(source)).length,
      distribution: "installed",
      detections: sources
        .filter(
          (source) =>
            source.installedVersionSource === "manual" ||
            source.installedVersionDetection ||
            source.installedVersionDetectedAt,
        )
        .map(toContractDetection),
    };
  }

  async function handleIpcCacheClear(): Promise<unknown> {
    clearInstalledVersionCache();
    return { cleared: true };
  }

  async function handleIpcCheck(args: Record<string, unknown> | null): Promise<unknown> {
    const identifier = typeof args?.id === "string" ? args.id : null;
    let targets: TrackedSource[];
    if (identifier) {
      const found = sources.find((source) => source.id === identifier);
      if (!found) {
        const failure: Partial<IpcResponse> = {
          code: "APP_NOT_FOUND",
          message: `No tracked application matches '${identifier}'.`,
        };
        throw failure;
      }
      targets = [found];
    } else {
      targets = sources.filter((source) => source.disabled !== true && !isIgnored(source));
    }
    await Promise.all(targets.map((source) => refreshSource(source)));
    const apps = targets
      .map((source) => sources.find((item) => item.id === source.id) ?? source)
      .map(toContractApp);
    return { apps, page: 1, pageSize: 100, total: apps.length, hasMore: false };
  }

  function recordAppLog(
    source: TrackedSource,
    operation: "check" | "download" | "install" | "update" | "uninstall",
    result: "success" | "failure",
    details: {
      origin?: "user" | "automatic";
      installedVersion?: string;
      availableVersion?: string;
      updateMethod?: string;
      errorMessage?: string;
      downloadSize?: number;
      downloadDuration?: number;
      checksumValid?: boolean;
    } = {},
  ): void {
    if (!isLoggingEnabled()) return;
    const detailed = getLogVerbosity() !== "info";
    void invoke("log_app_event", {
      event: {
        operation,
        source: details.origin ?? "user",
        appId: source.id,
        appName: source.repo.split("/").at(-1) ?? source.repo,
        result,
        installedVersion: detailed ? details.installedVersion : undefined,
        availableVersion: detailed ? details.availableVersion : undefined,
        updateMethod: detailed ? details.updateMethod : undefined,
        errorMessage: details.errorMessage,
        downloadSize: detailed ? details.downloadSize : undefined,
        downloadDuration: detailed ? details.downloadDuration : undefined,
        checksumValid: detailed ? details.checksumValid : undefined,
      },
    }).then(() => refreshLastLogEntry(source.id)).catch((error) => console.error("Could not write app log:", error));
  }

  async function updateWithPackageManager(source: TrackedSource, manager: PackageManagerName): Promise<void> {
    if (downloading || uninstalling) return;
    const appName = source.repo.split("/").pop() || source.repo;
    const [found] = await detector.detect(appName, [manager]);
    if (!found) {
      setSourceError(source.id, t("packageManager.notDetected", { manager }));
      return;
    }
    if (!(await requestConfirm(t("packageManager.confirm", { appName, manager }), { actionLabel: t("actions.update") }))) return;

    downloading = source.id;
    try {
      await executor.update(manager, appName);
      clearInstalledVersionCache();
      const [installed] = await detector.detect(appName, [manager]);
      const version = installed?.version ?? null;
      if (version) installedVersions[source.id] = version;
      const updated = UpdatePreferencesManager.recordUpdateAttempt(
        {
          ...source,
          error: "",
          lastKnownInstalledVersion: version ?? source.lastKnownInstalledVersion,
          installedVersionSource: version ? "detected" : source.installedVersionSource,
          installedVersionDetection: version
            ? { source: manager, confidence: "high" }
            : source.installedVersionDetection,
          installedVersionDetectedAt: version
            ? new Date().toISOString()
            : source.installedVersionDetectedAt,
        },
        manager,
        true,
      );
      sources = sources.map((item) => (item.id === source.id ? updated : item));
      await persistSources();
      showSnackbar(t("packageManager.updated", { appName, manager }));
      recordAppLog(source, "update", "success", { installedVersion: version ?? undefined, availableVersion: source.version, updateMethod: manager });
    } catch (error) {
      const message = messageOf(error);
      sources = sources.map((item) =>
        item.id === source.id ? UpdatePreferencesManager.recordUpdateAttempt(item, manager, false) : item,
      );
      await persistSources();
      setSourceError(source.id, t("packageManager.failed", { appName, manager, error: message }));
      recordAppLog(source, "update", "failure", { availableVersion: source.version, updateMethod: manager, errorMessage: message });
    } finally {
      downloading = null;
    }
  }

  async function downloadAndOpen(source: TrackedSource): Promise<void> {
    const preferredMethod = UpdateMethodStorage.loadPreferredMethod(source.id);
    if (preferredMethod && preferredMethod !== "source") {
      await updateWithPackageManager(source, preferredMethod);
      return;
    }
    if (!source.assetUrl || downloading || uninstalling) return;
    downloading = source.id;
    downloadPaused = false;
    downloadProgress = null;
    sources = sources.map((item) =>
      item.id === source.id
        ? { ...item, error: "", downloadPath: undefined, downloadedSha256: undefined, hashVerified: undefined }
        : item,
    );
    try {
      const startedAt = performance.now();
      const result = await downloadManager.downloadAndOpen(source);
      if (result.ok || result.failedStage === "install") {
        recordAppLog(source, "download", "success", {
          availableVersion: source.version,
          downloadSize: result.downloadedBytes,
          downloadDuration: (performance.now() - startedAt) / 1000,
          checksumValid: source.sha256 ? result.source.hashVerified === true : undefined,
        });
      }
      if (!result.ok && result.error !== t("download.cancelled")) {
        setSourceError(source.id, result.error ?? t("errors.downloadFailed"));
        recordAppLog(source, result.failedStage === "install" ? "install" : "download", "failure", { availableVersion: source.version, errorMessage: result.error ?? undefined });
        return;
      }
      if (result.ok) {
        recordAppLog(source, "install", "success", { availableVersion: source.version });
      }
      clearInstalledVersionCache();
      const installedPath = isAppImageAsset(source) ? result.source.downloadPath : undefined;
      const updatedSource: TrackedSource = {
        ...source,
        installMode: result.source.installMode,
        installDirectory: result.source.installDirectory,
        installedPath: installedPath ?? result.source.installedPath ?? source.installedPath,
        downloadPath: result.source.downloadPath,
        downloadedSha256: result.source.downloadedSha256,
        hashVerified: result.source.hashVerified,
        verificationStatus: result.source.verificationStatus,
      };
      sources = sources.map((item) => (item.id === source.id ? updatedSource : item));
      await persistSources();
      if (installedPath) {
        const installedVersion = source.version?.trim();
        sources = sources.map((item) =>
          item.id === source.id
            ? {
                ...item,
                installedPath,
                lastKnownInstalledVersion: installedVersion || item.lastKnownInstalledVersion,
                installedVersionSource: installedVersion ? "detected" : item.installedVersionSource,
                installedVersionDetection: installedVersion
                  ? { source: "portable", confidence: "high" }
                  : item.installedVersionDetection,
                installedVersionDetectedAt: installedVersion
                  ? new Date().toISOString()
                  : item.installedVersionDetectedAt,
              }
            : item,
        );
        if (installedVersion) installedVersions[source.id] = installedVersion;
        await persistSources();
      } else {
        await checkInstalled(updatedSource);
        void watchForInstallCompletion(updatedSource);
      }
    } catch (error) {
      const message = messageOf(error);
      if (message !== t("download.cancelled")) {
        setSourceError(source.id, t("errors.downloadError", { error: message }));
        recordAppLog(source, "download", "failure", { availableVersion: source.version, errorMessage: message });
      }
    } finally {
      downloading = null;
      downloadPaused = false;
      downloadProgress = null;
    }
  }

  async function watchForInstallCompletion(source: TrackedSource): Promise<void> {
    if (installedVersions[source.id]?.trim()) return;
    clearInstalledVersionCache();
    const packageManagers = allPackageManagers.filter(
      (manager) => !getSettings().disabledPackageManagers.includes(manager),
    );
    const result = await watchForInstalledVersion(source, {
      ...installedDetectionOptions(packageManagers),
      cacheTtlMs: 0,
      attempts: 240,
      intervalMs: 2500,
      isCancelled: () => !sources.some((item) => item.id === source.id),
    });
    if (!result.detected || !result.installedVersion) return;
    installedVersions[source.id] = result.installedVersion;
    if (result.identifier && result.identifier !== source.appIdentifier) {
      sources = sources.map((item) => (item.id === source.id ? { ...item, appIdentifier: result.identifier } : item));
    }
    const detection = result.source.installedVersionDetection
      ? {
          ...result.source.installedVersionDetection,
          detectedAt: result.source.installedVersionDetectedAt,
        }
      : null;
    rememberInstalledVersion(source.id, result.installedVersion, "detected", detection);
    await persistSources();
  }

  async function pauseDownload(source: TrackedSource): Promise<void> {
    await downloadManager.pause(source.id);
    downloadPaused = true;
  }

  async function resumeDownload(source: TrackedSource): Promise<void> {
    await downloadManager.resume(source.id);
    downloadPaused = false;
  }

  async function cancelDownload(source: TrackedSource): Promise<void> {
    await downloadManager.cancel(source.id);
    downloadPaused = false;
    downloading = null;
    downloadProgress = null;
    sources = sources.map((item) =>
      item.id === source.id
        ? { ...item, downloadPath: undefined, downloadedSha256: undefined, hashVerified: undefined }
        : item,
    );
  }

  async function reopenDownloaded(source: TrackedSource): Promise<void> {
    if (isPortableSource(source) && source.installedPath) {
      await launchInstalledApp(source);
      return;
    }
    const path = source.installedPath ?? source.downloadPath;
    if (!path) return;
    try {
      await openInstaller(path);
      sources = sources.map((item) => (item.id === source.id ? { ...item, error: "" } : item));
      await persistSources();
    } catch (error) {
      setSourceError(source.id, t("errors.couldNotOpenInstaller", { error: messageOf(error) }));
    }
  }

  async function removeSource(source: TrackedSource): Promise<boolean> {
    if (!(await requestConfirm(t("dialogs.removeConfirm", { repo: source.repo })))) return false;
    deleteResumeSession(source.id);
    sources = sources.filter((item) => item.id !== source.id);
    const nextSelection = new Set(selectedAppIds);
    nextSelection.delete(source.id);
    selectedAppIds = nextSelection;
    selectionMode = nextSelection.size > 0;
    const wasPinned = appPinned.has(source.id);
    const nextPinned = new Set(appPinned);
    nextPinned.delete(source.id);
    appPinned = nextPinned;
    if (wasPinned) savePinned();
    if (selectedSourceId === source.id) selectedSourceId = null;
    await persistSources();
    return true;
  }

  function releaseDateLabel(value?: string): string {
    if (!value) return t("status.dateUnavailable");
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return t("status.dateUnavailable");
    return new Intl.DateTimeFormat("en", { dateStyle: "medium" }).format(date);
  }

  function sourceStatusLabel(source: TrackedSource): string {
    if (source.disabled === true) return t("sourceStatus.disabled");
    if (checking.includes(source.id)) return t("sourceStatus.checking");
    if (source.error) return t("sourceStatus.errorChecking", { error: source.error });
    if (source.version && isInstalled(source) && !hasUpdate(source)) return t("sourceStatus.upToDate");
    if (source.version && hasUpdate(source)) return t("sourceStatus.updateAvailable");
    if (source.version) return t("sourceStatus.notInstalled");
    return t("sourceStatus.pending");
  }

  function toggleSelection(sourceId: string): void {
    const newSelection = new Set(selectedAppIds);
    if (newSelection.has(sourceId)) {
      newSelection.delete(sourceId);
    } else {
      newSelection.add(sourceId);
    }
    selectedAppIds = newSelection;
    selectionMode = newSelection.size > 0;
  }

  function selectAll(): void {
    selectedAppIds = new Set(visibleSources.map((s) => s.id));
    selectionMode = true;
  }

  function clearSelection(): void {
    selectedAppIds = new Set();
    selectionMode = false;
  }

  function isSelected(sourceId: string): boolean {
    return selectedAppIds.has(sourceId);
  }

  function savePinned(): void {
    if (!ready) return;
    void setSetting("plugins.pinned", [...appPinned]).catch((error) => {
      showSnackbar(t("snackbar.savePinnedError", { error: messageOf(error) }), 6000, "error");
    });
  }

  function saveFavorites(): void {
    if (!ready) return;
    void setSetting("plugins.favorites", [...favoriteIds]).catch((error) => {
      showSnackbar(t("snackbar.saveFavoritesError", { error: messageOf(error) }), 6000, "error");
    });
  }

  function setPrimaryView(view: "all" | "ignored"): void {
    primaryView = view;
    if (ready) {
      void setSetting("plugins.applicationView", view).catch((error) => {
        showSnackbar(t("errors.couldNotSaveViewPreference", { error: messageOf(error) }), 6000, "error");
      });
    }
  }

  function toggleFavorite(sourceId: string): void {
    const next = new Set(favoriteIds);
    if (next.has(sourceId)) next.delete(sourceId);
    else next.add(sourceId);
    favoriteIds = next;
    saveFavorites();
  }

  function isFavorite(sourceId: string): boolean {
    return favoriteIds.has(sourceId);
  }

  function togglePin(sourceId: string): void {
    const newPinned = new Set(appPinned);
    if (newPinned.has(sourceId)) {
      newPinned.delete(sourceId);
    } else {
      newPinned.add(sourceId);
    }
    appPinned = newPinned;
    savePinned();
  }

  function isPinned(sourceId: string): boolean {
    return appPinned.has(sourceId);
  }

  function hasCategory(sourceId: string, category: string): boolean {
    return appCategories[sourceId]?.includes(category) ?? false;
  }

  type BatchOperationResult = {
    sourceId: string;
    ok: boolean;
    error?: string;
    skipped?: boolean;
    skipReason?: string;
  };

  type BatchOperationSummary = {
    total: number;
    completed: number;
    failed: number;
    skipped: number;
    results: BatchOperationResult[];
    summary: string;
  };

  async function runBatchOperation(
    name: string,
    ids: Set<string>,
    operation: (id: string) => Promise<BatchOperationResult>,
    onProgress?: (progress: { completed: number; total: number; status: "completed" | "failed" | "skipped" }) => void,
  ): Promise<BatchOperationSummary> {
    const results: BatchOperationResult[] = [];
    let completed = 0;
    let failed = 0;
    let skipped = 0;

    const idArray = Array.from(ids);
    for (let i = 0; i < idArray.length; i++) {
      const id = idArray[i];
      let result: BatchOperationResult;
      try {
        result = await operation(id);
      } catch (error: unknown) {
        result = {
          sourceId: id,
          ok: false,
          error: error instanceof Error ? error.message : String(error),
          skipped: false,
        };
      }
      results.push(result);
      if (result.skipped) {
        skipped++;
      } else if (!result.ok) {
        failed++;
      } else {
        completed++;
      }
      onProgress?.({
        completed: i + 1,
        total: idArray.length,
        status: result.skipped ? "skipped" : result.ok ? "completed" : "failed",
      });
    }

    const totalFailed = results.filter((r) => !r.ok && !r.skipped).length;
    const totalSkipped = results.filter((r) => r.skipped).length;
    const totalCompleted = results.filter((r) => r.ok && !r.skipped).length;

    const itemWord = idArray.length === 1 ? t("batch.app") : t("batch.apps");
    const summary = t("batch.summary", { completed: totalCompleted, failed: totalFailed, skipped: totalSkipped, total: idArray.length, itemWord });

    return {
      total: idArray.length,
      completed: totalCompleted,
      failed: totalFailed,
      skipped: totalSkipped,
      results,
      summary,
    };
  }

  async function batchDelete(): Promise<void> {
    if (selectedAppIds.size === 0) return;
    if (!(await requestConfirm(t("dialogs.batchDeleteConfirm", { count: selectedAppIds.size })))) return;

    const summary = await runBatchOperation(
      "delete",
      selectedAppIds,
      async (id: string): Promise<BatchOperationResult> => {
        const source = sources.find((s) => s.id === id);
        if (!source) {
          return { sourceId: id, ok: false, skipped: true, skipReason: t("batch.skipReason.notFound") };
        }
        try {
          await removeSource(source);
          return { sourceId: id, ok: true };
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          };
        }
      },
      () => {},
    );

    showSnackbar(summary.summary, 6000, summary.failed > 0 ? "error" : "info");
    clearSelection();
    showActionsSheet = false;
  }

  async function batchCheckRelease(): Promise<void> {
    if (selectedAppIds.size === 0) return;

    const summary = await runBatchOperation(
      "check for updates",
      selectedAppIds,
      async (id: string): Promise<BatchOperationResult> => {
        const source = sources.find((s) => s.id === id);
        if (!source) {
          return { sourceId: id, ok: false, skipped: true, skipReason: t("batch.skipReason.notFound") };
        }
        if (source.disabled === true) {
          return { sourceId: id, ok: false, skipped: true, skipReason: t("batch.skipReason.disabled") };
        }
        try {
          await checkSource(id);
          return { sourceId: id, ok: true };
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
            skipped: true,
            skipReason: error instanceof Error ? error.message : String(error),
          };
        }
      },
      (progress) => showSnackbar(
        t("batch.progress", { completed: progress.completed, total: progress.total, status: progress.status }),
        3000,
        progress.status === t("batch.failed") ? "error" : "info",
      ),
    );

    showSnackbar(summary.summary, 6000, "info");
    clearSelection();
    showActionsSheet = false;
  }

  async function batchInstallOrUpdate(): Promise<void> {
    if (selectedAppIds.size === 0) return;

    const summary = await runBatchOperation(
      "install or update",
      selectedAppIds,
      async (id: string): Promise<BatchOperationResult> => {
        const source = sources.find((s) => s.id === id);
        if (!source) {
          return { sourceId: id, ok: false, skipped: true, skipReason: t("batch.skipReason.notFound") };
        }
        if (!canInstallOrUpdate(source)) {
          return {
            sourceId: id,
            ok: false,
            skipped: true,
            skipReason: t("batch.skipReason.notInstallable"),
          };
        }
        try {
          await runPrimaryAction(source);
          return { sourceId: id, ok: true };
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          };
        }
      },
      (progress) => showSnackbar(
        t("batch.progress", { completed: progress.completed, total: progress.total, status: progress.status }),
        3000,
        progress.status === t("batch.failed") ? "error" : "info",
      ),
    );

    showSnackbar(summary.summary, 6000, "info");
    clearSelection();
    showActionsSheet = false;
  }

  async function batchPin(): Promise<void> {
    if (selectedAppIds.size === 0) return;

    const summary = await runBatchOperation(
      "pin",
      selectedAppIds,
      async (id: string): Promise<BatchOperationResult> => {
        if (appPinned.has(id)) {
          return { sourceId: id, ok: true, skipped: true, skipReason: t("batch.skipReason.alreadyPinned") };
        }
        try {
          togglePin(id);
          savePinned();
          return { sourceId: id, ok: true };
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          };
        }
      },
      (progress) => showSnackbar(
        t("batch.progress", { completed: progress.completed, total: progress.total, status: progress.status }),
        3000,
        progress.status === t("batch.failed") ? "error" : "info",
      ),
    );

    showSnackbar(summary.summary, 6000, "info");
    clearSelection();
    showActionsSheet = false;
  }

  async function batchUnpin(): Promise<void> {
    if (selectedAppIds.size === 0) return;

    const summary = await runBatchOperation(
      "unpin",
      selectedAppIds,
      async (id: string): Promise<BatchOperationResult> => {
        if (!appPinned.has(id)) {
          return { sourceId: id, ok: true, skipped: true, skipReason: t("batch.skipReason.notPinned") };
        }
        try {
          togglePin(id);
          savePinned();
          return { sourceId: id, ok: true };
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          };
        }
      },
      (progress) => showSnackbar(
        t("batch.progress", { completed: progress.completed, total: progress.total, status: progress.status }),
        3000,
        progress.status === t("batch.failed") ? "error" : "info",
      ),
    );

    showSnackbar(summary.summary, 6000, "info");
    clearSelection();
    showActionsSheet = false;
  }

  async function batchFavorite(): Promise<void> {
    if (selectedAppIds.size === 0) return;

    const summary = await runBatchOperation(
      "favorite",
      selectedAppIds,
      async (id: string): Promise<BatchOperationResult> => {
        const next = new Set(favoriteIds);
        if (next.has(id)) {
          return { sourceId: id, ok: true, skipped: true, skipReason: t("batch.skipReason.alreadyFavorited") };
        }
        next.add(id);
        favoriteIds = next;
        try {
          saveFavorites();
          return { sourceId: id, ok: true };
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          };
        }
      },
      (progress) => showSnackbar(
        t("batch.progress", { completed: progress.completed, total: progress.total, status: progress.status }),
        3000,
        progress.status === t("batch.failed") ? "error" : "info",
      ),
    );

    showSnackbar(summary.summary, 6000, "info");
    clearSelection();
    showActionsSheet = false;
  }

  async function batchUnfavorite(): Promise<void> {
    if (selectedAppIds.size === 0) return;

    const summary = await runBatchOperation(
      "unfavorite",
      selectedAppIds,
      async (id: string): Promise<BatchOperationResult> => {
        const next = new Set(favoriteIds);
        if (!next.has(id)) {
          return { sourceId: id, ok: true, skipped: true, skipReason: t("batch.skipReason.notFavorited") };
        }
        next.delete(id);
        favoriteIds = next;
        try {
          saveFavorites();
          return { sourceId: id, ok: true };
        } catch (error: unknown) {
          return {
            sourceId: id,
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          };
        }
      },
      (progress) => showSnackbar(
        t("batch.progress", { completed: progress.completed, total: progress.total, status: progress.status }),
        3000,
        progress.status === t("batch.failed") ? "error" : "info",
      ),
    );

    showSnackbar(summary.summary, 6000, "info");
    clearSelection();
    showActionsSheet = false;
  }

  function openFilterSheet(): void {
    showFilterSheet = true;
  }

  function closeFilterSheet(): void {
    showFilterSheet = false;
  }

  function applyFilters(): void {
    closeFilterSheet();
  }

  function clearFilters(): void {
    filterName = "";
    filterAuthor = "";
    filterAppId = "";
    filterUpdatedOnly = false;
    filterNotInstalledOnly = false;
    filterSource = "";
    filterCategory = "";
    filterInstallMode = "all";
    closeFilterSheet();
  }

  function persistSort(): void {
    if (!ready) return;
    void setSetting("plugins.sort", { sortBy, sortDirection }).catch((error) => {
      showSnackbar(t("errors.couldNotSaveSortPreferences", { error: messageOf(error) }), 6000, "error");
    });
  }

  function setSortBy(newSortBy: typeof sortBy): void {
    sortBy = newSortBy;
    persistSort();
  }

  function setSortDirection(newDirection: typeof sortDirection): void {
    sortDirection = newDirection;
    persistSort();
  }

  const sortOptions: { value: "name" | "author" | "lastUpdated" | "updateStatus" | "pinned"; label: string }[] = [
    { value: "name", label: t("menus.sortByName") },
    { value: "author", label: t("menus.sortByAuthor") },
    { value: "lastUpdated", label: t("menus.sortByLastUpdated") },
    { value: "updateStatus", label: t("menus.sortByUpdateStatus") },
    { value: "pinned", label: t("menus.sortByPinned") },
  ];


  const allCategories = $derived(
    [...new Set(Object.values(appCategories).flat())].sort(),
  );

  const allSources = $derived(
    [...new Set(sources.map((s) => s.url))].sort(),
  );

</script>

<svelte:head>
  <title>{t("app.name")} \u2014 {t("app.description")}</title>
  <meta
    name="description"
    content={t("app.metaDescription")}
  />
</svelte:head>

<div class="app-shell">
  <aside class="sidebar">
    <a class="brand" href="/" aria-label={t("app.name") + ", home"}>
      <img class="brand-logo" src={import.meta.env.VITE_RELEASE_CHANNEL === "canary" ? "/logo-canary.svg" : import.meta.env.VITE_RELEASE_CHANNEL === "beta" ? "/logo-beta.svg" : "/logo.svg"} alt="" />
      <span>updainium</span>
    </a>
    <div class="sidebar-label">{t("sidebar.library")}</div>
    <button class="nav-item active" type="button">
      <span class="ms" aria-hidden="true">apps</span>
      <span>{t("navigation.apps")}</span>
      <span class="nav-count">{sources.length}</span>
    </button>
    <div class="sidebar-bottom">
      <div class="system-card">
        <span class="system-dot"></span>
        <div><span class="system-label">{t("sidebar.thisDevice")}</span><strong>{platformName}</strong></div>
      </div>
      <span class="sidebar-version">{t("sidebar.updainiumDesktop")}</span>
    </div>
  </aside>

  <main class="main-content">
    <header class="topbar" aria-label={t("status.syncStatus")}>
      <ProfileSelector onswitch={handleProfileSwitch} refreshKey={profileRefreshKey} />
      <div class="sync-indicator" class:checking={checking.length > 0} aria-live="polite" aria-atomic="true">
        <span class="sync-dot" aria-hidden="true"></span>
        <span class="sync-label">{syncLabel}</span>
        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
        <md-icon-button type="button" aria-label={t("dialogs.checkForUpdates")} data-tooltip={t("dialogs.checkForUpdates")} disabled={!sources.length || checking.length > 0} onclick={refreshAll}><md-icon class:spinning={checking.length > 0}>sync</md-icon></md-icon-button>
      </div>
    </header>
    <section class="content">
      {#if showAddSection}
        <section class="add-section" aria-labelledby="add-title">
          <div class="add-heading">
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-icon-button type="button" aria-label={t("dialogs.backToApps")} data-tooltip={t("dialogs.backToApps")} onclick={() => { showAddSection = false; editingSourceId = null; }}><md-icon>arrow_back</md-icon></md-icon-button>
            <div>
              <h1 id="add-title" class="md-typescale-headline-medium">{editingSourceId ? t("addApp.headingEdit") : t("addApp.headingAdd")}</h1>
              <p class="add-intro">{editingSourceId ? t("addApp.introEdit") : t("addApp.introAdd")}</p>
              <p class="guide-hint"><span class="ms" aria-hidden="true">info</span>{t("guide.sourceUrl")}</p>
            </div>
          </div>
          <form class="add-form" onsubmit={saveSource}>
            <!-- Primary field: always visible -->
            <md-outlined-text-field label={t("addApp.sourceUrl")} type="url" required value={sourceUrl} oninput={(event: Event) => { sourceUrl = (event.currentTarget as HTMLInputElement).value as typeof sourceUrl; }} class="pill-field"></md-outlined-text-field>

            <!-- Advanced options toggle -->
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-outlined-button
              class="adv-toggle"
              type="button"
              trailing-icon
              aria-expanded={showAdvancedAddOptions}
              onclick={() => (showAdvancedAddOptions = !showAdvancedAddOptions)}
            >
              {t("addApp.advancedOptions")}
              <md-icon slot="icon" class="adv-chevron" class:expanded={showAdvancedAddOptions}>expand_more</md-icon>
            </md-outlined-button>

            {#if showAdvancedAddOptions}
              <div class="advanced-fields">
                <!-- App identifier with helpers -->
                <div class:app-file-drag-over={appFileDragOver} class="identifier-field-row">
                  <md-outlined-text-field label={t("addApp.appIdentifier")} type="text" value={sourceAppIdentifier} oninput={(event: Event) => { sourceAppIdentifier = (event.currentTarget as HTMLInputElement).value as typeof sourceAppIdentifier; }}></md-outlined-text-field>
                  <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                  <md-filled-tonal-button
                    class="identify-button"
                    type="button"
                    onclick={identifyAppIdentifier}
                    disabled={identifyingAppIdentifier || !sourceUrl.trim()}
                  >
                    {identifyingAppIdentifier ? t("actions.searching") : t("actions.identifyId")}
                  </md-filled-tonal-button>
                  <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                  <md-filled-tonal-button
                    class="identify-button"
                    type="button"
                    onclick={chooseAppFile}
                    disabled={identifyingAppIdentifier}
                  >
                    {t("actions.chooseApp")}
                  </md-filled-tonal-button>
                </div>
                <p class="app-file-hint">{t("addApp.dragHint")}</p>
                <md-outlined-select label={t("addApp.installMode")}
                    value={sourceInstallMode}
                    onchange={(event: Event) => { sourceInstallMode = (event.currentTarget as HTMLInputElement).value as typeof sourceInstallMode; }}
                  >
                    <md-select-option value="auto"><div slot="headline">{t("addApp.installModeAuto")}</div></md-select-option>
                    <md-select-option value="standard"><div slot="headline">{t("addApp.installModeStandard")}</div></md-select-option>
                    <md-select-option value="portable"><div slot="headline">{t("addApp.installModePortable")}</div></md-select-option>
                  </md-outlined-select>
                <div class="identifier-field-row">
                  <md-outlined-text-field label={t("addApp.installDirectory")} type="text" value={sourceInstallDirectory} oninput={(event: Event) => { sourceInstallDirectory = (event.currentTarget as HTMLInputElement).value as typeof sourceInstallDirectory; }}></md-outlined-text-field>
                  <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                  <md-filled-tonal-button
                    class="identify-button"
                    type="button"
                    onclick={chooseInstallDirectory}
                  >
                    {t("addApp.chooseInstallDirectory")}
                  </md-filled-tonal-button>
                </div>
                <p class="app-file-hint">{t("addApp.installDirectoryHint")}</p>
                <md-outlined-text-field label={t("addApp.launchArguments")} type="text" autocomplete="off" value={sourceLaunchArguments} oninput={(event: Event) => { sourceLaunchArguments = (event.currentTarget as HTMLInputElement).value as typeof sourceLaunchArguments; }}></md-outlined-text-field>
                <md-outlined-text-field label={t("addApp.launchEnvironment")} type="textarea" rows="3" value={sourceLaunchEnvironment} oninput={(event: Event) => { sourceLaunchEnvironment = (event.currentTarget as HTMLInputElement).value as typeof sourceLaunchEnvironment; }}></md-outlined-text-field>
                <p class="app-file-hint">{t("addApp.launchEnvironmentHint")}</p>
                <md-outlined-text-field label={t("addApp.extension")} type="text" value={sourceExtension} oninput={(event: Event) => { sourceExtension = (event.currentTarget as HTMLInputElement).value as typeof sourceExtension; }}></md-outlined-text-field>
                <md-outlined-text-field label={t("addApp.assetPattern")} type="text" value={sourceAssetPattern} oninput={(event: Event) => { sourceAssetPattern = (event.currentTarget as HTMLInputElement).value as typeof sourceAssetPattern;
                      patternPreviewAssets = null;
                      patternPreviewError = "";
                    }}></md-outlined-text-field>
                <md-outlined-select label={t("addApp.assetPatternMode")}
                    value={sourceAssetPatternMode}
                    onchange={(event: Event) => { sourceAssetPatternMode = (event.currentTarget as HTMLInputElement).value as typeof sourceAssetPatternMode;
                      patternPreviewAssets = null;
                      patternPreviewError = "";
                    }}
                  >
                    <md-select-option value="regex"><div slot="headline">{t("addApp.assetPatternRegex")}</div></md-select-option>
                    <md-select-option value="exact"><div slot="headline">{t("addApp.assetPatternExact")}</div></md-select-option>
                  </md-outlined-select>
                <p class="app-file-hint">{t("addApp.assetPatternHint")}</p>
                {#if sourceAssetPattern.trim()}
                  <section class="pattern-preview-panel" aria-label={t("addApp.patternPreviewEmpty")}>
                    <div class="pattern-preview-head">
                      <div class="pattern-preview-copy">
                        <div class="pattern-preview-subtitle">
                          {patternPreviewAssets
                            ? t("addApp.patternMatchCount", { count: patternPreviewAssets.length })
                            : t("addApp.patternPreviewEmpty")}
                        </div>
                      </div>
                      {#if isValidAssetPattern(sourceAssetPattern.trim(), sourceAssetPatternMode)}
                        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                        <md-filled-tonal-button
                          class="pattern-preview-button"
                          type="button"
                          onclick={previewAssetPattern}
                          disabled={patternPreviewLoading || !sourceUrl.trim()}
                        >
                          {#if patternPreviewLoading}
                            <span class="button-spinner" aria-hidden="true"></span>
                          {/if}
                          {patternPreviewLoading ? t("addApp.previewingAssets") : t("addApp.previewMatchingAssets")}
                        </md-filled-tonal-button>
                      {/if}
                    </div>
                    {#if !isValidAssetPattern(sourceAssetPattern.trim(), sourceAssetPatternMode)}
                      <p class="pattern-preview-message pattern-preview-message-error">{t("errors.invalidAssetPattern")}</p>
                    {:else if patternPreviewError}
                      <p class="pattern-preview-message pattern-preview-message-error">{patternPreviewError}</p>
                    {:else if patternPreviewAssets}
                      <ul class="pattern-preview-list">
                        {#each patternPreviewAssets as name}
                          <li class="pattern-preview-item">
                            <span class="pattern-preview-name">{name}</span>
                          </li>
                        {/each}
                      </ul>
                    {/if}
                  </section>
                {/if}
                <md-outlined-select label={t("addApp.architecture")} value={sourceArchitecture} onchange={(event: Event) => { sourceArchitecture = (event.currentTarget as HTMLInputElement).value as typeof sourceArchitecture; }}>
                    {#each architectures as architecture}
                      <md-select-option value={architecture.value}><div slot="headline">{architecture.label}</div></md-select-option>
                    {/each}
                  </md-outlined-select>
                {#if editingSourceId}
                  <md-outlined-select label={t("detail.updateChannel")} value={editUpdateChannel} onchange={(event: Event) => { editUpdateChannel = (event.currentTarget as HTMLInputElement).value as typeof editUpdateChannel; }}>
                      <md-select-option value="stable"><div slot="headline">{t("addApp.channelStable")}</div></md-select-option>
                      <md-select-option value="pre-release"><div slot="headline">{t("addApp.channelPreRelease")}</div></md-select-option>
                    </md-outlined-select>
                  <md-outlined-text-field label={t("detail.skippedVersion")} type="text" value={editSkippedVersion} oninput={(event: Event) => { editSkippedVersion = (event.currentTarget as HTMLInputElement).value as typeof editSkippedVersion; }}></md-outlined-text-field>
                  <md-outlined-text-field label={t("detail.ignoreForDays")} type="number" min="0" value={editIgnoreDays} oninput={(event: Event) => { editIgnoreDays = (event.currentTarget as HTMLInputElement).value as typeof editIgnoreDays; }}></md-outlined-text-field>
                  <!-- svelte-ignore a11y_label_has_associated_control -->
                  <label class="filter-toggle adv-checkbox">
                    <md-switch selected={editIgnoreIndefinitely} aria-label={t("addApp.ignoreIndefinitely")} onchange={(event: Event) => { editIgnoreIndefinitely = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch>
                    <span>{t("addApp.ignoreIndefinitely")}</span>
                  </label>
                  <!-- svelte-ignore a11y_label_has_associated_control -->
                  <label class="filter-toggle adv-checkbox">
                    <md-switch selected={editDisabled} aria-label={t("addApp.disabled")} onchange={(event: Event) => { editDisabled = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch>
                    <span>{t("addApp.disabled")}</span>
                  </label>
                {/if}
              </div>
            {/if}

            <div class="add-actions">
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-text-button type="button" onclick={() => { showAddSection = false; editingSourceId = null; }}>{t("actions.cancel")}</md-text-button>
              <md-filled-button type="submit" disabled={adding}>
                {adding ? (editingSourceId ? t("actions.saving") : t("actions.adding")) : editingSourceId ? t("actions.saveChanges") : t("actions.addApplication")}
              </md-filled-button>
            </div>
          </form>
        </section>
      {:else if selectedSource}
        <section class="app-detail" aria-labelledby="detail-title">
          <div class="detail-identity">
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-icon-button type="button" aria-label={t("dialogs.backToApps")} data-tooltip={t("dialogs.backToApps")} onclick={() => (selectedSourceId = null)}><md-icon>arrow_back</md-icon></md-icon-button>
            <div class="detail-avatar" class:has-icon={Boolean(selectedSource.iconUrl)} aria-hidden="true">
              {selectedSource.repo.split("/").at(-1)?.slice(0, 1).toUpperCase() ?? "A"}
              {#if selectedSource.iconUrl}
                <img src={selectedSource.iconUrl} alt="" onerror={(event) => event.currentTarget.setAttribute("hidden", "")} />
              {/if}
            </div>
            <div class="detail-name">
              <h1 id="detail-title" class="md-typescale-title-large">{selectedSource.repo.split("/").at(-1)}</h1>
              <span>{t("library.byAuthor", { author: selectedSource.repo.split("/").slice(0, -1).join("/") })}</span>
            </div>
          </div>

          <section class="detail-card release-card" aria-label={t("detail.latestRelease")}>
            <div class="detail-release">
              <div class="detail-section-label">{t("detail.latestRelease")}</div>
              <h2 class="md-typescale-title-medium">{selectedSource.version || t("cards.releaseNotChecked")}</h2>
              <div class="detail-asset">{selectedSource.assetName || (selectedSource.assetExtension ? t("cards.lookingForAsset", { extension: selectedSource.assetExtension }) : t("cards.lookingForAssetGeneric"))}</div>
              <div class="release-published">{t("cards.releaseDateLabel", { date: releaseDateLabel(selectedSource.releaseDate) })}</div>
            </div>
            <div class="installed-version">
              <span class="detail-section-label">{t("detail.installedVersion")}</span>
              {#if selectedSource.installedVersionSource === "manual" && selectedSource.lastKnownInstalledVersion}
                <strong>{selectedSource.lastKnownInstalledVersion}</strong><span class="version-source">{t("cards.manuallySet")}</span>
              {:else if typeof installedVersions[selectedSource.id] === "string" && installedVersions[selectedSource.id]?.trim()}
                <strong>{installedVersions[selectedSource.id]}</strong><span class="version-source">{t("cards.detectedOnDevice")}</span>
              {:else if installedVersionForComparison(selectedSource)}
                <strong>{installedVersionForComparison(selectedSource)}</strong><span class="version-source">{t("cards.lastKnown")}</span>
              {:else if installedVersions[selectedSource.id] === null}
                <strong>{t("cards.notDetected")}</strong>
              {:else}
                <strong>{t("cards.unknown")}</strong>
              {/if}
              {#if selectedSource.installedVersionDetection}
                <span class="version-source">{t("detail.detectionSource", { source: selectedSource.installedVersionDetection.source, confidence: selectedSource.installedVersionDetection.confidence })}</span>
              {/if}
              {#if selectedSource.installedVersionDetectedAt}
                <span class="version-source">{t("detail.detectedAt", { date: releaseDateLabel(selectedSource.installedVersionDetectedAt) })}</span>
              {/if}
            </div>
            <div class="installed-version-actions">
            {#if selectedSource.version && selectedSource.version !== t("cards.unversionedRelease") && !installedVersionIsCurrent(selectedSource)}
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-text-button type="button" onclick={() => markUpToDate(selectedSource)}>
                <md-icon slot="icon">check</md-icon>
                {t("actions.markUpToDate")}
              </md-text-button>
            {/if}
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-text-button type="button" onclick={() => openInstalledVersionEditor(selectedSource)}>
                {selectedSource.installedVersionSource === "manual" ? t("actions.editSavedVersion") : t("actions.setInstalledVersion")}
              </md-text-button>
              {#if selectedSource.installedVersionSource === "manual"}
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-text-button class="quiet" type="button" onclick={() => clearManualInstalledVersion(selectedSource)}>{t("actions.clearSavedVersion")}</md-text-button>
              {/if}
            </div>
            {#if installedVersionEditorOpenFor === selectedSource.id}
              <div class="installed-version-editor">
                <md-outlined-text-field label={t("detail.installedVersion")} id="installed-version-input" value={installedVersionDraft} oninput={(event: Event) => { installedVersionDraft = (event.currentTarget as HTMLInputElement).value as typeof installedVersionDraft; }}></md-outlined-text-field>
                <div class="installed-version-editor-actions">
                  <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                  <md-text-button type="button" onclick={() => saveManualInstalledVersion(selectedSource)} disabled={!installedVersionDraft.trim()}>{t("actions.saveVersion")}</md-text-button>
                  <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                  <md-text-button type="button" onclick={() => (installedVersionEditorOpenFor = null)}>{t("actions.cancel")}</md-text-button>
                </div>
                <div class="installed-version-hint">{t("detail.setOlderVersionHint")}</div>
              </div>
            {/if}
            {#if (selectedSource.installedPath ?? selectedSource.downloadPath)}
              <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
              <md-text-button class="reopen-downloaded" type="button" onclick={() => reopenDownloaded(selectedSource)}><md-icon slot="icon">folder_open</md-icon>{t("actions.reopenDownloaded")}</md-text-button>
            {/if}
          </section>
          <UpdateSourcesCard
            detectedManagers={detectedManagers}
            sourceUrl={selectedSource.url}
            sourceVersion={selectedSource.version}
            selectedMethod={selectedUpdateMethod}
            onMethodChange={handleUpdateMethodChange}
            isDetecting={isDetectingManagers}
          />
{#if selectedSource.version && selectedSource.version !== t("cards.unversionedRelease")}
            <section class="detail-card release-notes-card" aria-label={t("detail.releaseNotes")}>
              <div class="detail-section-label">{t("detail.releaseNotes")}</div>
              <div class="heading-actions" style="justify-content: space-between;">
                <h2>{t("detail.whatsNewIn", { version: selectedSource.version })}</h2>
                {#if releaseNotesTranslationEnabled}
                  <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                  <md-icon-button class="release-translate-button" type="button" aria-label={translationIsShown ? t("detail.showOriginal") : t("detail.translateLocally")} data-tooltip={translationBusyKey === translationKey && translationProgress ? translationProgress : (translationIsShown ? t("detail.showOriginal") : t("detail.translateLocally"))} onclick={toggleLatestReleaseNotesTranslation} disabled={translationBusyKey !== null}>{#if translationBusyKey === translationKey}<md-icon class="spinning">progress_activity</md-icon>{:else}<md-icon>translate</md-icon>{/if}</md-icon-button>
                {/if}
              </div>
              {#if translationError && translationError.key === translationKey}
                <p class="translation-error">{translationError.message}</p>
              {/if}
              {#if selectedSource.releaseNotes?.trim()}
                <div class="release-notes-content markdown-body" use:releaseNoteLinkOpener>{@html renderedReleaseNotes}</div>
              {:else}
                <p class="release-notes-empty">{t("cards.noReleaseNotes")}</p>
              {/if}
            </section>
          {/if}
          <section class="detail-card hash-card" aria-label={t("detail.hashCertificate")}>
            <div class="detail-section-label">{t("detail.hashCertificate")}</div>
            {#if selectedSource.sha256}
              <div class="hash-label">{t("cards.publishedBySource")}</div>
              <code class="hash-value">{formatSha256(selectedSource.sha256)}</code>
            {/if}
            {#if selectedSource.downloadedSha256}
              <div class="hash-label">{t("cards.downloadedFile")}</div>
              <code class="hash-value">{formatSha256(selectedSource.downloadedSha256)}</code>
            {/if}
            <div class:hash-failed={selectedSource.hashVerified === false && Boolean(selectedSource.sha256)} class="hash-status">
              {#if selectedSource.hashVerified === true}
                {t("cards.verifiedAgainstSource")}
              {:else if selectedSource.hashVerified === false && selectedSource.sha256}
                {t("cards.verificationFailed")}
              {:else if selectedSource.downloadedSha256}
                {t("cards.calculatedLocally")}
              {:else if selectedSource.sha256}
                {t("cards.pendingVerification")}
              {:else}
                {t("cards.noChecksumAvailable")}
              {/if}
            </div>
            <div class="verification-status" style={selectedSource.verificationStatus === "verified" || selectedSource.hashVerified === true ? "color: var(--md-sys-color-primary);" : selectedSource.verificationStatus === "failed" || selectedSource.hashVerified === false ? "color: var(--status-error);" : ""}>
              {t("cards.integrityStatus")}
              {#if selectedSource.verificationStatus === "verified" || selectedSource.hashVerified === true}
                <md-icon aria-hidden="true">verified</md-icon>
              {:else if selectedSource.verificationStatus === "failed" || selectedSource.hashVerified === false}
                <md-icon aria-hidden="true">gpp_bad</md-icon>
              {:else if selectedSource.sha256}
                <md-icon aria-hidden="true">gpp_maybe</md-icon>
              {/if}
              <strong>
                {selectedSource.verificationStatus === "verified" || selectedSource.hashVerified === true
                  ? t("cards.verified")
                  : selectedSource.verificationStatus === "failed" || selectedSource.hashVerified === false
                    ? t("cards.verificationFailedStatus")
                    : selectedSource.sha256
                      ? t("cards.pendingVerificationStatus")
                      : t("cards.noChecksumAvailableStatus")}
              </strong>
            </div>
            {#if isInstalled(selectedSource)}
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-outlined-button type="button" title={t("actions.verifyChecksum")} disabled={verifying !== null} style={verifying !== null ? "opacity:0.6;pointer-events:none;cursor:not-allowed;margin-top: var(--space-16);" : "margin-top: var(--space-16);"} onclick={() => verifySource(selectedSource)}>
              <md-icon slot="icon">verified_user</md-icon>
              {verifying === selectedSource.id ? t("actions.verifying") : t("actions.verifyChecksum")}
            </md-outlined-button>
            {/if}
          </section>
          <section class="detail-card source-card" aria-label={t("detail.sourceDetails")}>
            <div class="detail-section-label">{t("detail.sourceDetails")}</div>
            <a class="detail-repository" href={selectedSource.url} target="_blank" rel="noreferrer">{selectedSource.url}</a>
            <div class="detail-extension">{t("cards.requestedFileType", { extension: selectedSource.assetExtension || t("cards.automaticPlatformMatch") })}</div>
            {#if selectedSource.assetPattern}
              <div class="detail-extension">{t("cards.assetPattern", { pattern: selectedSource.assetPattern })}</div>
            {/if}
            {#if selectedSource.assetExtension || selectedSource.assetPattern}
              <div class="detail-extension">{t("cards.architecture", { architecture: architectures.find((architecture) => architecture.value === (selectedSource.assetArchitecture ?? "auto"))?.label ?? t("addApp.architectureAuto") })}</div>
            {/if}
            {#if selectedSource.assetUrl}
              {#if downloading === selectedSource.id}
                <div class="operation-progress">
                  <div class="operation-progress-row">
                    <span class="operation-progress-label" role="status" aria-live="polite">{downloadStatusLabel}</span>
                    {#if downloadPercent !== null}
                      <span class="operation-progress-percent">{downloadPercent}%</span>
                    {/if}
                  </div>
                  <div
                    class="operation-progress-track"
                    role="progressbar"
                    aria-label={downloadStatusLabel}
                    aria-valuemin="0"
                    aria-valuemax="100"
                    aria-valuenow={downloadPercent ?? undefined}
                  >
                    {#if downloadPercent !== null}
                      <span class="operation-progress-fill" style={`width: ${downloadPercent}%`}></span>
                    {:else}
                      <span class="linear-progress-bar primary"><span></span></span>
                      <span class="linear-progress-bar secondary"><span></span></span>
                    {/if}
                  </div>
                  {#if downloadDetailLabel}
                    <div class="operation-progress-detail">{downloadDetailLabel}</div>
                  {/if}
                </div>
              {/if}
              {#if downloading === selectedSource.id}
                <div class="download-controls">
                  {#if downloadPaused}
                    <Button
                      class="detail-download"
                      variant="text"
                      type="button"
                      onclick={() => resumeDownload(selectedSource)}
                      disabled={uninstalling !== null}
                    >
                      <md-icon aria-hidden="true">play_arrow</md-icon>
                      {t("actions.resume")}
                    </Button>
                  {:else}
                    <Button
                      class="detail-download"
                      variant="text"
                      type="button"
                      onclick={() => pauseDownload(selectedSource)}
                      disabled={uninstalling !== null}
                    >
                      <md-icon aria-hidden="true">pause</md-icon>
                      {t("actions.pause")}
                    </Button>
                  {/if}
                  <Button
                    class="detail-download"
                    variant="text"
                    type="button"
                    onclick={() => cancelDownload(selectedSource)}
                    disabled={uninstalling !== null}
                  >
                    <md-icon aria-hidden="true">stop</md-icon>
                    {t("actions.cancel")}
                  </Button>
                </div>
              {:else}
                <UpdateMethodSelector
                  detectedManagers={detectedManagers}
                  sourceUrl={selectedSource.url}
                  sourceVersion={selectedSource.version}
                  selectedMethod={selectedUpdateMethod}
                  onMethodChange={handleUpdateMethodChange}
                />
                <Button class="detail-download" variant="text" type="button" onclick={() => downloadAndOpen(selectedSource)} disabled={downloading !== null || uninstalling !== null}>
                  <md-icon aria-hidden="true">download</md-icon>
                  {t("actions.downloadAsset")}
                </Button>
              {/if}
            {/if}
          </section>

          <div class="detail-actions">
            <div class="detail-action"><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-icon-button type="button" aria-label={t("dialogs.editAppAria", { name: selectedSource.repo })} data-tooltip={t("dialogs.editApp")} onclick={() => editSource(selectedSource)} disabled={checking.includes(selectedSource.id) || operationInFlight(selectedSource)}><md-icon>edit</md-icon></md-icon-button></div>
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-icon-button class="refresh-button" type="button" aria-label={t("cards.checkAgain")} data-tooltip={t("cards.checkAgain")} onclick={() => refreshSource(selectedSource)} disabled={checking.includes(selectedSource.id)}><md-icon class:spinning={checking.includes(selectedSource.id)}>sync</md-icon></md-icon-button>
            {#if isInstalled(selectedSource)}
              <div class="detail-action"><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-icon-button type="button" aria-label={t("dialogs.openAppAria", { name: selectedSource.repo })} data-tooltip={t("dialogs.openApp")} onclick={() => void launchInstalledApp(selectedSource)} disabled={launchingApp === selectedSource.id || operationInFlight(selectedSource)}><md-icon>open_in_new</md-icon></md-icon-button></div>
            {/if}
            <div class="detail-action"><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-icon-button type="button" aria-label={selectedSource.disabled === true ? t("detail.enableApp") : t("detail.disableApp")} data-tooltip={selectedSource.disabled === true ? t("detail.enableApp") : t("detail.disableApp")} onclick={() => setSourceDisabled(selectedSource, selectedSource.disabled !== true)}><md-icon>{selectedSource.disabled === true ? "check_circle" : "block"}</md-icon></md-icon-button></div>
            <div class="detail-action"><!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions --><md-icon-button class="destructive-icon" type="button" aria-label={t("dialogs.removeAppAria", { name: selectedSource.repo })} data-tooltip={t("dialogs.removeApp")} onclick={async () => { if (await removeSource(selectedSource)) selectedSourceId = null; }}><md-icon>delete</md-icon></md-icon-button></div>
            <button
              class="detail-install-button"
              class:destructive={isInstalled(selectedSource) && !hasUpdate(selectedSource)}
              type="button"
              onclick={() => runPrimaryAction(selectedSource)}
              disabled={!canInstallOrUpdate(selectedSource) && !canUninstall(selectedSource)}
            >
              {#if uninstalling === selectedSource.id}<span class="button-spinner"></span>{/if}
              {installActionLabel(selectedSource)}
            </button>
          </div>
          <section class="tags-card" aria-label={t("tags.title")}>
            <div class="category-badges">
              {#each selectedSource.tags ?? [] as tag}
                <span class="category-badge" style="--tag-color: {getTagColor(tag, tagColors)};">
                  {tag}
                  <button class="tag-remove" type="button" aria-label={t("tags.remove")} onclick={() => removeTagFromSource(tag)}>
                    <md-icon aria-hidden="true">remove</md-icon>
                  </button>
                </span>
              {/each}
              <button class="category-chip tags-add" type="button" onclick={openTagSheet}><md-icon>add</md-icon>{t("tags.add")}</button>
            </div>
          </section>

          <section class="detail-card logs-card" aria-label={t("logging.auditLog")}>
            <div class="logs-header">
              <h3 class="logs-title">{t("logging.auditLog")}</h3>
              <span class="logs-subtitle">{t("logging.auditLogSubtitle")}</span>
              <span class="logs-subtitle">
                {#if lastLogEntry}
                  {t("logging.lastEntry", { operation: lastLogEntry.operation, result: lastLogEntry.result, date: new Date(lastLogEntry.timestamp).toLocaleString() })}
                {:else}
                  {t("logging.noActivity")}
                {/if}
              </span>
            </div>
            <LogViewer appId={selectedSource.id} appName={selectedSource.repo.split("/").at(-1) ?? selectedSource.repo} />
          </section>
        </section>
      {:else}
      <div class="page-heading">
        <div>
          <h1 class="md-typescale-display-small">{t("navigation.apps")}</h1>
        </div>
        <div class="heading-actions">
          {#if eligibleUpdateCount > 0 || updateAllInProgress}
            <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
            <md-filled-tonal-button type="button" onclick={updateAllApps} disabled={updateAllInProgress || checking.length > 0 || !sources.length}>
              {updateAllInProgress ? t("updateAll.updatingAll") : t("updateAll.updateAllCount", { count: eligibleUpdateCount })}
            </md-filled-tonal-button>
          {/if}
          <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
          <md-icon-button class="refresh-button"

            type="button"
            aria-label={t("dialogs.checkForUpdates")}
            data-tooltip={t("dialogs.checkForUpdates")}
            onclick={refreshAll}
            disabled={!sources.length || checking.length > 0}
          ><md-icon class:spinning={checking.length > 0}>sync</md-icon></md-icon-button>
          <md-icon-button href="/settings" aria-label={t("cards.settings")} data-tooltip={t("cards.settings")}><md-icon>settings</md-icon></md-icon-button>
          <ProfileSelector compact onswitch={handleProfileSwitch} refreshKey={profileRefreshKey} />
          <md-icon-button href="/about" aria-label="About" data-tooltip="About"><md-icon aria-hidden="true">info</md-icon></md-icon-button>
          <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
          <md-fab class="add-button" variant="primary" label={selectionMode ? t("cards.actions") : t("actions.add")} onclick={() => {
            if (selectionMode) {
              showActionsSheet = true;
            } else {
              openAddAppForm();
            }
          }}>
            <md-icon slot="icon">{selectionMode ? "more_horiz" : "add"}</md-icon>
          </md-fab>
        </div>
      </div>

      <div class="summary-row">
        <div class="summary-card">
          <span class="summary-icon purple">
            <md-icon aria-hidden="true">apps</md-icon>
          </span>
          <div><span class="summary-label">{t("library.inYourLibrary")}</span><strong>{sources.length}</strong></div>
        </div>
        <div class="summary-card">
          <span class="summary-icon green">
            <md-icon aria-hidden="true">check</md-icon>
          </span>
          <div><span class="summary-label">{t("library.withReleaseDetected")}</span><strong>{sources.filter((source) => source.assetUrl).length}</strong></div>
        </div>
        <div class="summary-card platform-summary">
          <span class="summary-icon blue">
            <md-icon aria-hidden="true">computer</md-icon>
          </span>
          <div><span class="summary-label">{t("library.installersFor", { platform: platformName })}</span></div>
        </div>
      </div>

      <div class="list-heading">
        <div class="list-heading-title"><h2 class="md-typescale-title-medium">{t("library.yourLibrary")}</h2><span class="list-count">{selectionMode ? t("library.selectedCount", { count: selectedAppIds.size }) : t("library.appCount", { count: visibleSources.length })}</span></div>
        <div class="search-and-controls">
          <div class="search-box glass">
            <label class="search-input">
              <span class="ms" aria-hidden="true">search</span>
              <input bind:value={filter} placeholder={t("library.search")} aria-label={t("library.search")} />
            </label>
            <div class="control-buttons">
              {#if selectedAppIds.size > 0}
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-icon-button type="button" aria-label={t("menus.clearSelection")} data-tooltip={t("menus.clearSelection")} onclick={clearSelection}><md-icon>deselect</md-icon></md-icon-button>
              {:else}
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-icon-button type="button" aria-label={t("menus.selectAll")} data-tooltip={t("menus.selectAll")} onclick={selectAll}><md-icon>select_all</md-icon></md-icon-button>
              {/if}
              <span class="control-count">{sources.length}</span>
              <div class="views-menu">
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-icon-button id="sort-anchor" type="button" aria-label={t("menus.sort")} data-tooltip={t("menus.sort")} aria-expanded={showSortMenu} onclick={() => (showSortMenu = !showSortMenu)}><md-icon>sort</md-icon></md-icon-button>
                <md-dialog id="sort-dialog" class="views-menu-panel" use:calmDialog open={showSortMenu} onclose={() => (showSortMenu = false)} onclosed={() => (showSortMenu = false)}>
                  <div slot="headline">{t("menus.sort")}</div>
                  <div slot="content" class="views-dialog-body">
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.sortBy")}</span>
                      {#each sortOptions as option (option.value)}
                        <button type="button" class="sort-option" class:active={sortBy === option.value} aria-pressed={sortBy === option.value} onclick={() => setSortBy(option.value)}>{option.label}</button>
                      {/each}
                    </div>
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.order")}</span>
                      <div class="segmented" role="group" aria-label={t("menus.sortOrder")}>
                        <button type="button" class:active={sortDirection === "asc"} aria-pressed={sortDirection === "asc"} onclick={() => setSortDirection("asc")}>{t("menus.ascending")}</button>
                        <button type="button" class:active={sortDirection === "desc"} aria-pressed={sortDirection === "desc"} onclick={() => setSortDirection("desc")}>{t("menus.descending")}</button>
                      </div>
                    </div>
                  </div>
                  <div slot="actions">
                    <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                    <md-filled-button type="button" onclick={() => (showSortMenu = false)}>{t("menus.done")}</md-filled-button>
                  </div>
                </md-dialog>
              </div>
              <div class="views-menu">
                <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                <md-icon-button id="views-anchor" type="button" aria-label={t("menus.viewsAndFilters")} data-tooltip={t("menus.viewsAndFilters")} aria-expanded={showViewsMenu} onclick={() => (showViewsMenu = !showViewsMenu)}><md-icon>tune</md-icon></md-icon-button>
                <md-dialog id="views-dialog" class="views-menu-panel" use:calmDialog open={showViewsMenu} onclose={() => (showViewsMenu = false)} onclosed={() => (showViewsMenu = false)}>
                  <div slot="headline">{t("menus.viewsAndFilters")}</div>
                  <div slot="content" class="views-dialog-body">
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.views")}</span>
                      <div class="segmented" role="group" aria-label={t("menus.viewsLabel")}>
                        <button type="button" class:active={primaryView === "all"} aria-pressed={primaryView === "all"} onclick={() => { setPrimaryView("all"); }}>{t("menus.all", { count: sources.length })}</button>
                        <button type="button" class:active={primaryView === "ignored"} aria-pressed={primaryView === "ignored"} onclick={() => { setPrimaryView("ignored"); }}>{t("menus.ignored", { count: sources.filter((s) => isIgnored(s)).length })}</button>
                      </div>
                    </div>
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.filters")}</span>
                      <!-- svelte-ignore a11y_label_has_associated_control -->
                      <label><md-switch selected={filterIntelOnly} aria-label={t("menus.intelOnly")} onchange={(event: Event) => { filterIntelOnly = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch><span class="filter-name">{t("menus.intelOnly")}</span><span class="filter-count">{sources.filter((s) => isIntelOnlySource(s)).length}</span></label>
                      <!-- svelte-ignore a11y_label_has_associated_control -->
                      <label><md-switch selected={filterDiscontinued} aria-label={t("menus.discontinued")} onchange={(event: Event) => { filterDiscontinued = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch><span class="filter-name">{t("menus.discontinued")}</span><span class="filter-count">{sources.filter((s) => isDiscontinuedSource(s)).length}</span></label>
                      <!-- svelte-ignore a11y_label_has_associated_control -->
                      <label><md-switch selected={filterCheckFailures} aria-label={t("menus.checkFailures")} onchange={(event: Event) => { filterCheckFailures = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch><span class="filter-name">{t("menus.checkFailures")}</span><span class="filter-count">{sources.filter((s) => hasCheckFailure(s)).length}</span></label>
                      <!-- svelte-ignore a11y_label_has_associated_control -->
                      <label><md-switch selected={filterFavorites} aria-label={t("menus.favorites")} onchange={(event: Event) => { filterFavorites = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch><span class="filter-name">{t("menus.favorites")}</span><span class="filter-count">{favoriteIds.size}</span></label>
                      <!-- svelte-ignore a11y_label_has_associated_control -->
                      <label><md-switch selected={filterRecent} aria-label={t("menus.recent")} onchange={(event: Event) => { filterRecent = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch><span class="filter-name">{t("menus.recent")}</span><span class="filter-count">{sources.filter((s) => isRecentSource(s, { now: new Date() })).length}</span></label>
                      <div class="menu-section">
                        <span class="menu-section-title">{t("filters.installMode")}</span>
                        <div class="segmented" role="group" aria-label={t("filters.installMode")}>
                          <button type="button" class:active={filterInstallMode === "all"} aria-pressed={filterInstallMode === "all"} onclick={() => { filterInstallMode = "all"; }}>{t("filters.allModes")}</button>
                          <button type="button" class:active={filterInstallMode === "standard"} aria-pressed={filterInstallMode === "standard"} onclick={() => { filterInstallMode = "standard"; }}>{t("filters.standard")}</button>
                          <button type="button" class:active={filterInstallMode === "portable"} aria-pressed={filterInstallMode === "portable"} onclick={() => { filterInstallMode = "portable"; }}>{t("filters.portable")}</button>
                        </div>
                      </div>
                    </div>
                  </div>
                  <div slot="actions">
                    <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                    <md-text-button type="button" onclick={() => resetAllFilters()}>{t("menus.resetFilters")}</md-text-button>
                    <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                    <md-filled-button type="button" onclick={() => (showViewsMenu = false)}>{t("menus.done")}</md-filled-button>
                  </div>
                </md-dialog>
              </div>
            </div>
          </div>
          {#if checking.length > 0}
            <span class="linear-progress" role="progressbar" aria-label={t("status.checking")}>
              <span class="linear-progress-bar primary"><span></span></span>
              <span class="linear-progress-bar secondary"><span></span></span>
            </span>
          {/if}
        </div>
      </div>

      {#if !sources.length}
        <div class="empty-state">
          <div class="empty-state-icon" aria-hidden="true">
            <md-icon aria-hidden="true">apps</md-icon>
          </div>
          <h3 class="empty-state-title">{t("library.emptyStateTitle")}</h3>
          <p>{t("library.emptyState")}</p>
          <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
          <md-filled-button onclick={openAddAppForm}>
            <md-icon slot="icon">add_link</md-icon>
            {t("library.addFirstApp")}
          </md-filled-button>
        </div>
      {:else if !visibleSources.length}
        <div class="empty-filter">{filter.trim()
          ? t("library.emptyFilter", { filter: filter.trim() })
          : primaryView === "ignored"
            ? t("library.emptyIgnored")
            : t("library.emptyFiltered")}</div>
      {:else}
        <div class="app-list">
          {#each visibleSources as source (source.id)}
            {@const sourceError = source.error}
            {@const isSelectedSource = selectionMode && isSelected(source.id)}
            <div role="button" tabindex={0} aria-label={selectionMode ? t("library.toggleSelectionFor", { name: source.repo.split("/").at(-1) }) : t("library.openDetailsFor", { name: source.repo.split("/").at(-1) })} class={`app-card${isSelectedSource ? " app-card--selected" : ""}${isPinned(source.id) ? " app-card--pinned" : ""}${source.disabled === true ? " app-card--disabled" : ""}`} onclick={() => selectionMode ? toggleSelection(source.id) : (selectedSourceId = source.id)} onkeydown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); if (selectionMode) toggleSelection(source.id); else selectedSourceId = source.id; } }}>
              <article class="app-card-content">
                <div class="avatar-status">
                  <span class="avatar-open-button" aria-hidden="true">
                    <span class="app-avatar" class:has-icon={Boolean(source.iconUrl)}>
                      {source.repo.split("/").at(-1)?.slice(0, 1).toUpperCase() ?? "G"}
                      {#if source.iconUrl}
                        <img src={source.iconUrl} alt="" onerror={(event) => event.currentTarget.setAttribute("hidden", "")} />
                      {/if}
                    </span>
                  </span>
                  {#if sourceError && source.disabled !== true}
                    <span class="avatar-error-tooltip-anchor">
                      <button
                        class="avatar-error-badge error"
                        type="button"
                        onclick={(event: Event) => event.stopPropagation()}
                        aria-label={t("errors.showUpdateErrorFor", { name: appNameFor(source), error: sourceError })}
                        aria-describedby={`source-error-${source.id}`}
                        aria-haspopup="dialog"
                      ></button>
                      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                      <span class="avatar-error-tooltip" id={`source-error-${source.id}`} role="dialog" tabindex="-1" aria-label={t("errors.updateCheckError", { error: sourceError })} onclick={(event: Event) => event.stopPropagation()} onkeydown={(event: KeyboardEvent) => event.stopPropagation()}>
                        <strong>{t("errors.updateCheckError", { error: sourceError })}</strong>
                        <span class="avatar-error-message">{sourceError}</span>
                        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
                        <md-text-button type="button" onclick={(event: Event) => { event.stopPropagation(); copySourceError(sourceError); }}>{t("actions.copy")}</md-text-button>
                      </span>
                    </span>
                  {:else}
                    <span class="avatar-error-badge" class:checking={source.disabled !== true && checking.includes(source.id)} class:uptodate={source.disabled !== true && !checking.includes(source.id) && source.version && isInstalled(source)} title={sourceStatusLabel(source)} aria-hidden="true"></span>
                  {/if}
                </div>
                <div class="app-open-button" aria-hidden="true">
                  <span class="app-details">
                    <span class="app-title-row">
                      <span class="app-name">{source.repo.split("/").at(-1)}</span>
                      {#if source.disabled === true}
                        <span class="update-badge" style="background:var(--status-neutral);">{t("library.disabled")}</span>
                      {:else}
                        {#if source.ignoreIndefinitely || source.ignoredUntil}<span class="update-badge" style="background:var(--status-neutral);">{t("library.ignored")}</span>{/if}
                        {#if source.skippedVersion}<span class="update-badge" style="background:var(--md-sys-color-tertiary);color:var(--md-sys-color-on-tertiary);">{t("library.skippedVersion", { version: source.skippedVersion })}</span>{/if}
                      {/if}
                    </span>
                    <span class="repo-link">{t("library.byAuthor", { author: source.repo.split("/").slice(0, -1).join("/") })}</span>
                  </span>
                  {#if hasUpdate(source)}<md-icon-button class="update-button" type="button" aria-label={t("library.updateAvailable")} data-tooltip={t("library.updateAvailable")} style="margin:0;padding:0" onclick={() => runPrimaryAction(source)}><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f"><path d="M12,16L7,11L8.4,9.55l2.6,2.6V4h2v8.15l2.6-2.6L17,11l-5,5ZM6,20q-0.82,0-1.41-0.59T4,18V15H6v3H18V15h2v3q0,0.82-0.59,1.41T18,20H6Z"/></svg></md-icon-button>{/if}
                  <span class="release-summary">
                    {#if source.version}<span class="release-version">{source.version}</span>{/if}
                    <span class="release-date" title={t("library.releaseDate")}>{releaseDateLabel(source.releaseDate)}</span>
                  </span>
                </div>
                {#if isInstalled(source)}
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <md-icon-button

                    type="button"
                    aria-label={t("dialogs.openAppAria", { name: appNameFor(source) })}
                    data-tooltip={t("dialogs.openApp")}
                    disabled={launchingApp === source.id || operationInFlight(source)}
                    onclick={(event: Event) => {
                      event.stopPropagation();
                      void launchInstalledApp(source);
                    }}
                    onkeydown={(event: Event) => event.stopPropagation()}
                  ><md-icon>open_in_new</md-icon></md-icon-button>
                {/if}
              </article>
            </div>
          {/each}
        </div>
      {/if}
      {/if}
    </section>
  </main>

  {#if showFilterSheet}
    <button class="bottom-sheet-overlay" onclick={closeFilterSheet} aria-label={t("dialogs.closeFilterSheet")}></button>
    <section class="bottom-sheet glass filter-sheet" aria-labelledby="filter-title">
      <div class="sheet-header">
        <h2 id="filter-title">{t("dialogs.filterApps")}</h2>
        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
        <md-icon-button type="button" onclick={closeFilterSheet} aria-label={t("dialogs.closeFilter")} data-tooltip={t("actions.close")}><md-icon>close</md-icon></md-icon-button>
      </div>
      <div class="sheet-content">
        <div class="filter-section">
          <h3>{t("filters.searchBy")}</h3>
          <md-outlined-text-field label={t("filters.appName")} type="text" value={filterName} oninput={(event: Event) => { filterName = (event.currentTarget as HTMLInputElement).value as typeof filterName; }}></md-outlined-text-field>
          <md-outlined-text-field label={t("filters.author")} type="text" value={filterAuthor} oninput={(event: Event) => { filterAuthor = (event.currentTarget as HTMLInputElement).value as typeof filterAuthor; }}></md-outlined-text-field>
          <md-outlined-text-field label={t("filters.appId")} type="text" value={filterAppId} oninput={(event: Event) => { filterAppId = (event.currentTarget as HTMLInputElement).value as typeof filterAppId; }}></md-outlined-text-field>
        </div>
        <div class="filter-section">
          <h3>{t("filters.status")}</h3>
          <!-- svelte-ignore a11y_label_has_associated_control -->
          <label class="filter-toggle">
            <md-switch selected={filterUpdatedOnly} aria-label={t("filters.updatedApps")} onchange={(event: Event) => { filterUpdatedOnly = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch>
            <span>{t("filters.updatedApps")}</span>
          </label>
          <!-- svelte-ignore a11y_label_has_associated_control -->
          <label class="filter-toggle">
            <md-switch selected={filterNotInstalledOnly} aria-label={t("filters.notInstalled")} onchange={(event: Event) => { filterNotInstalledOnly = (event.currentTarget as HTMLElement & { selected: boolean }).selected; }}></md-switch>
            <span>{t("filters.notInstalled")}</span>
          </label>
        </div>
        <div class="filter-section">
          <h3>{t("filters.filterBySource")}</h3>
          <md-outlined-select label={t("filters.source")} value={filterSource} onchange={(event: Event) => { filterSource = (event.currentTarget as HTMLInputElement).value as typeof filterSource; }}>
              <md-select-option value=""><div slot="headline">{t("filters.allSources")}</div></md-select-option>
              {#each allSources as src}
                <md-select-option value={src}><div slot="headline">{src}</div></md-select-option>
              {/each}
            </md-outlined-select>
        </div>
        <div class="filter-section">
          <h3>{t("filters.installMode")}</h3>
          <md-outlined-select label={t("filters.installMode")} value={filterInstallMode} onchange={(event: Event) => { filterInstallMode = (event.currentTarget as HTMLInputElement).value as typeof filterInstallMode; }}>
              <md-select-option value="all"><div slot="headline">{t("filters.allModes")}</div></md-select-option>
              <md-select-option value="standard"><div slot="headline">{t("filters.standard")}</div></md-select-option>
              <md-select-option value="portable"><div slot="headline">{t("filters.portable")}</div></md-select-option>
            </md-outlined-select>
        </div>
        <div class="filter-section">
          <h3>{t("filters.categoryTag")}</h3>
          <md-outlined-select label={t("filters.category")} value={filterCategory} onchange={(event: Event) => { filterCategory = (event.currentTarget as HTMLInputElement).value as typeof filterCategory; }}>
              <md-select-option value=""><div slot="headline">{t("filters.allCategories")}</div></md-select-option>
              {#each allCategories as cat}
                <md-select-option value={cat}><div slot="headline">{cat}</div></md-select-option>
              {/each}
            </md-outlined-select>
          <div class="category-chips">
            {#each allCategories as cat}
              <button class="category-chip" class:active={filterCategory === cat} style="--tag-color: {getTagColor(cat, tagColors)};" type="button" onclick={() => { filterCategory = filterCategory === cat ? "" : cat; }}>
                {cat}
              </button>
            {/each}
          </div>
        </div>
      </div>
      <div class="sheet-actions">
        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
        <md-text-button type="button" onclick={clearFilters}>{t("actions.cancel")}</md-text-button>
        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
        <md-filled-button type="button" onclick={applyFilters}>{t("dialogs.continue")}</md-filled-button>
      </div>
    </section>
  {/if}

{#if showActionsSheet && selectionMode && selectedAppIds.size > 0}
    <button class="bottom-sheet-overlay" onclick={() => { showActionsSheet = false; }} aria-label={t("dialogs.closeActionsSheet")}></button>
    <section class="bottom-sheet glass actions-sheet" aria-labelledby="actions-title">
      <div class="sheet-header">
        <h2 id="actions-title">{t("dialogs.actionsTitle", { count: selectedAppIds.size })}</h2>
        <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
        <md-icon-button type="button" onclick={() => { showActionsSheet = false; }} aria-label={t("dialogs.closeActions")} data-tooltip={t("actions.close")}><md-icon>close</md-icon></md-icon-button>
      </div>
      <div class="sheet-content">
        <div class="action-list">
          <button class="action-item destructive" type="button" onclick={batchDelete}>
            <md-icon aria-hidden="true">delete</md-icon>
            <span>{t("cards.delete")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchCheckRelease}>
            <md-icon aria-hidden="true">sync</md-icon>
            <span>{t("cards.recheckRelease")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchInstallOrUpdate}>
            <md-icon aria-hidden="true">download</md-icon>
            <span>{t("cards.installOrUpdate")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchPin}>
            <md-icon aria-hidden="true">push_pin</md-icon>
            <span>{t("cards.pinToTop")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchUnpin}>
            <md-icon aria-hidden="true">keep_off</md-icon>
            <span>{t("cards.unpin")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchFavorite}>
            <md-icon aria-hidden="true">heart_plus</md-icon>
            <span>{t("cards.markFavorite")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchUnfavorite}>
            <md-icon aria-hidden="true">heart_minus</md-icon>
            <span>{t("cards.removeFavorite")}</span>
          </button>
        </div>
      </div>
    </section>
  {/if}

  {#if tagSheetOpen}
    <button class="bottom-sheet-overlay" onclick={() => (tagSheetOpen = false)} aria-label={t("actions.close")}></button>
    <section class="bottom-sheet glass tags-sheet" aria-labelledby="tags-title">
      <div class="sheet-header">
        <h2 id="tags-title">{t("tags.title")}</h2>
        <md-icon-button type="button" onclick={() => (tagSheetOpen = false)} aria-label={t("actions.close")} data-tooltip={t("actions.close")}><md-icon>close</md-icon></md-icon-button>
      </div>
      <div class="sheet-content tags-form">
        <md-outlined-text-field label={t("tags.nameLabel")} value={tagName} oninput={(e: Event) => (tagName = (e.target as HTMLInputElement).value)} onkeydown={(e: KeyboardEvent) => { if (e.key === "Enter") handleTagConfirm(); }}></md-outlined-text-field>
        <div class="tags-color-header">
          <span class="tags-color-label">{t("tags.colorLabel")}</span>
          <div class="tags-color-tools">
            <md-icon-button type="button" aria-label={t("tags.randomColor")} data-tooltip={t("tags.randomColor")} onclick={() => (tagColor = pickRandomTagColor())}><md-icon>casino</md-icon></md-icon-button>
            <md-icon-button type="button" aria-label={t("tags.pickColor")} data-tooltip={t("tags.pickColor")} onclick={() => tagColorInput?.click()}><md-icon>colorize</md-icon></md-icon-button>
            <input bind:this={tagColorInput} type="color" class="tags-hidden-color" value={tagColor} oninput={(e: Event) => (tagColor = (e.target as HTMLInputElement).value)} />
          </div>
        </div>
        <div class="tags-swatches">
          {#each TAG_PALETTE as color (color)}
            <button type="button" class="tags-swatch" class:selected={tagColor === color} style="background-color: {color};" aria-label={color} onclick={() => (tagColor = color)}></button>
          {/each}
        </div>
        {#if tagError}
          <div class="tags-error">{tagError}</div>
        {/if}
        <div class="tags-actions">
          <md-outlined-button type="button" onclick={() => (tagSheetOpen = false)}>{t("dialogs.cancel")}</md-outlined-button>
          <md-filled-button type="button" onclick={handleTagConfirm}>{t("dialogs.continue")}</md-filled-button>
        </div>
      </div>
    </section>
  {/if}

  <md-dialog
    id="remove-confirm"
    type="alert"
    use:calmDialog
    open={removeConfirmOpen}
    oncancel={(event: Event) => { event.preventDefault(); resolveConfirm(false); }}
    onclosed={() => { if (removeConfirmOpen) resolveConfirm(false); }}
  >
    <div slot="headline">{t("dialogs.removeConfirmTitle", { name: removeConfirmTitle })}</div>
    <div slot="content">{t("dialogs.removeConfirmMessage", { name: removeConfirmMessage })}</div>
    <div slot="actions">
      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
      <md-text-button type="button" onclick={() => resolveConfirm(false)}>{t("actions.cancel")}</md-text-button>
      <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
      <md-filled-button type="button" class="destructive-md-button" onclick={() => resolveConfirm(true)}>{t(removeConfirmActionLabel)}</md-filled-button>
    </div>
  </md-dialog>

</div>

<style>
  :global(*) { box-sizing: border-box; }
  :global(body) {
    margin: 0;
    color: var(--md-sys-color-on-surface);
    background: var(--md-sys-color-surface);
    font-family: "Roboto", sans-serif;
    font-size: var(--text-body);
    -webkit-font-smoothing: antialiased;
  }
  :global(button), :global(input) { font: inherit; }
  :global(button) { color: inherit; }
  :global(:focus-visible) { outline: 3px solid var(--md-sys-color-secondary); outline-offset: 2px; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @keyframes fade-in { from { opacity: 0; } to { opacity: 1; } }
  @keyframes slide-up { from { transform: translateY(100%); } to { transform: translateY(0); } }
  @keyframes section-enter { from { opacity: 0; transform: translateY(6px); } to { opacity: 1; transform: translateY(0); } }
  @keyframes sync-pulse { 0%, 100% { opacity: 1; } 50% { opacity: .4; } }

  .app-shell { min-height: 100vh; }
  h1, h2, h3 { margin: 0; }
  h1 { color: var(--md-sys-color-on-surface); font-weight: 400; letter-spacing: 0; }
  h2 { color: var(--md-sys-color-on-surface); }

  .sidebar {
    position: fixed; inset: 0 auto 0 0; z-index: 2; display: flex; width: 244px; flex-direction: column;
    padding: var(--space-24) var(--space-16) var(--space-16); background: var(--md-sys-color-surface-container-low);
  }
  .brand { display: flex; align-items: center; gap: var(--space-8); padding: 0 var(--space-16); color: var(--md-sys-color-on-surface); text-decoration: none; font-size: var(--text-headline); font-weight: 500; letter-spacing: 0; }
  .brand-logo { display: block; width: 27px; height: 27px; flex: 0 0 auto; border-radius: 8px; }
  .sidebar-label { margin: var(--space-32) var(--space-16) var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); font-weight: 500; letter-spacing: 0; }
  .nav-item {
    display: flex; width: 100%; height: 56px; align-items: center; gap: var(--space-16); padding: 0 var(--space-16);
    border: 0; border-radius: 999px; background: transparent; color: var(--md-sys-color-on-surface-variant);
    font-size: var(--text-body); font-weight: 500; text-align: left; cursor: default;
  }
  .nav-item.active { background: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container); }
  .nav-item > .ms { font-size: 24px; }
  .nav-item.active > .ms { font-variation-settings: "FILL" 1; }
  .nav-count { margin-left: auto; font-size: var(--text-caption); font-weight: 500; }
  .sidebar-bottom { margin-top: auto; }
  .system-card { display: flex; align-items: center; gap: var(--space-8); padding: var(--space-16) var(--space-16); border-radius: 16px; background: var(--md-sys-color-surface-container); }
  .system-dot { width: 8px; height: 8px; flex: 0 0 auto; border-radius: 50%; background: var(--status-success); }
  .system-card div { display: grid; gap: var(--space-8); min-width: 0; }
  .system-label { color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); }
  .system-card strong { overflow: hidden; color: var(--md-sys-color-on-surface); font-size: var(--text-body); font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
  .sidebar-version { display: block; padding: var(--space-16) var(--space-16) 0; color: var(--md-sys-color-outline); font-size: var(--text-caption); font-weight: 500; letter-spacing: 0; }

  .main-content { min-height: 100vh; margin-left: 244px; background: var(--md-sys-color-surface); }
  .topbar {
    position: sticky; top: 0; z-index: 1; display: flex; height: 64px; align-items: center; justify-content: flex-end;
    padding: 0 var(--space-48); background: var(--md-sys-color-surface);
  }
  .sync-indicator {
    display: flex; align-items: center; gap: var(--space-8); padding: var(--space-8) var(--space-16); border: 1px solid var(--md-sys-color-outline-variant);
    border-radius: 999px; background: transparent; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); font-weight: 500; white-space: nowrap;
  }
  .sync-indicator.checking { border-color: transparent; background: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container); }
  .sync-dot { width: 8px; height: 8px; flex: 0 0 auto; border-radius: 50%; background: var(--status-neutral); }
  .sync-indicator.checking .sync-dot { background: var(--status-info); animation: sync-pulse 2s ease-in-out infinite; }
  .sync-label { font-size: var(--text-caption); font-weight: 500; }

  .content { width: min(1120px, 100%); margin: 0 auto; padding: var(--space-32) var(--space-48) 64px; }
  .page-heading { display: flex; align-items: center; justify-content: space-between; gap: var(--space-24); }
  .heading-actions { display: flex; align-items: center; gap: var(--space-8); }
  h1 { font-size: var(--text-title); font-weight: 400; }
  .destructive-icon { --md-icon-button-icon-color: var(--md-sys-color-error); }
  .update-button { border-radius: 50%; }
  .update-button:hover { --md-icon-button-icon-color: var(--md-sys-color-primary); }
  .update-button:hover md-icon { color: var(--md-sys-color-primary); }
  :global(.destructive-md-button) {
    --md-filled-button-container-color: var(--md-sys-color-error);
    --md-filled-button-label-text-color: var(--md-sys-color-on-error);
    --md-filled-button-hover-container-color: var(--md-sys-color-error);
    --md-filled-button-hover-label-text-color: var(--md-sys-color-on-error);
  }

  .summary-row { display: grid; grid-template-columns: 1fr 1fr 1.25fr; gap: var(--space-16); margin-top: var(--space-24); }
  .summary-card { display: flex; min-height: 84px; align-items: center; gap: var(--space-16); padding: var(--space-16) var(--space-16); border-radius: 16px; background: var(--md-sys-color-surface-container-high); }
  .summary-icon { display: grid; width: 40px; height: 40px; flex: 0 0 auto; place-items: center; border-radius: 12px; }
  .summary-icon md-icon { font-size: 20px; }
  .summary-icon.purple { background: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container); }
  .summary-icon.green { background: color-mix(in srgb, var(--status-success) 20%, var(--md-sys-color-surface-container-high)); color: var(--status-success); }
  .summary-icon.blue { background: var(--md-sys-color-tertiary-container); color: var(--md-sys-color-on-tertiary-container); }
  .summary-card div { display: grid; gap: var(--space-8); min-width: 0; }
  .summary-label { color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); }
  .summary-card strong { overflow: hidden; color: var(--md-sys-color-on-surface); font-size: var(--text-headline); font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }

  .list-heading { position: relative; display: flex; align-items: center; justify-content: space-between; gap: var(--space-16); margin: var(--space-32) 0 var(--space-16); flex-wrap: wrap; }
  .list-heading > div { display: flex; align-items: baseline; gap: var(--space-8); }
  h2 { font-size: var(--text-headline); font-weight: 500; }
  .list-count { color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); }
  .search-and-controls { display: flex; flex: 1; align-items: center; justify-content: flex-end; gap: var(--space-16); }
  .search-box {
    display: flex; width: min(460px, 100%); height: 56px; align-items: center; justify-content: space-between; gap: var(--space-8);
    padding: 0 var(--space-8) 0 var(--space-16); border-radius: 28px; color: var(--md-sys-color-on-surface-variant);
  }
  .search-input { display: flex; min-width: 0; flex: 1 1 auto; align-items: center; gap: var(--space-16); }
  .search-input > .ms { font-size: 22px; color: var(--md-sys-color-on-surface-variant); }
  .search-box input { width: 100%; min-width: 0; border: 0; outline: none; background: transparent; color: var(--md-sys-color-on-surface); font-size: var(--text-headline); }
  .search-box input::placeholder { color: var(--md-sys-color-on-surface-variant); opacity: 1; }
  .control-buttons { display: flex; flex: 0 0 auto; align-items: center; gap: 0; }
  .control-count { min-width: 20px; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); text-align: center; }
  .views-menu { position: relative; display: inline-flex; align-items: center; }
  .list-heading > .list-heading-title { display: none; }

  .linear-progress { position: absolute; right: 0; bottom: -10px; left: 0; height: 4px; overflow: hidden; border-radius: 999px; background: var(--md-sys-color-surface-container-highest); }
  .linear-progress-bar { position: absolute; top: 0; width: 100%; height: 100%; transform-origin: top left; }
  .linear-progress-bar > span { display: block; width: 100%; height: 100%; border-radius: 999px; background: var(--md-sys-color-primary); }
  .linear-progress-bar.primary { left: -145.166611%; animation: linear-progress-primary-translate 2s infinite linear; }
  .linear-progress-bar.primary > span { animation: linear-progress-primary-scale 2s infinite linear; }
  .linear-progress-bar.secondary { left: -54.888891%; animation: linear-progress-secondary-translate 2s infinite linear; }
  .linear-progress-bar.secondary > span { animation: linear-progress-secondary-scale 2s infinite linear; }
  @keyframes linear-progress-primary-translate {
    0% { transform: translateX(0); }
    20% { animation-timing-function: cubic-bezier(.5, 0, .701732, .495819); transform: translateX(0); }
    59.15% { animation-timing-function: cubic-bezier(.302435, .381352, .55, .956352); transform: translateX(83.67142%); }
    100% { transform: translateX(200.611057%); }
  }
  @keyframes linear-progress-primary-scale {
    0% { transform: scaleX(.08); }
    36.65% { animation-timing-function: cubic-bezier(.334731, .12482, .785844, 1); transform: scaleX(.08); }
    69.15% { animation-timing-function: cubic-bezier(.06, .11, .6, 1); transform: scaleX(.661479); }
    100% { transform: scaleX(.08); }
  }
  @keyframes linear-progress-secondary-translate {
    0% { animation-timing-function: cubic-bezier(.15, 0, .515058, .409685); transform: translateX(0); }
    25% { animation-timing-function: cubic-bezier(.31033, .284058, .8, .733712); transform: translateX(37.651913%); }
    48.35% { animation-timing-function: cubic-bezier(.4, .627035, .6, .902026); transform: translateX(84.386165%); }
    100% { transform: translateX(160.277782%); }
  }
  @keyframes linear-progress-secondary-scale {
    0% { animation-timing-function: cubic-bezier(.205028, .057051, .57661, .453971); transform: scaleX(.08); }
    19.15% { animation-timing-function: cubic-bezier(.152313, .196432, .648374, 1.004315); transform: scaleX(.457104); }
    44.15% { animation-timing-function: cubic-bezier(.257759, -.003163, .211762, 1.38179); transform: scaleX(.72796); }
    100% { transform: scaleX(.08); }
  }
  .operation-progress { display: grid; gap: var(--space-8); margin-top: var(--space-16); }
  .operation-progress-row { display: flex; align-items: baseline; justify-content: space-between; gap: var(--space-16); }
  .operation-progress-label { color: var(--md-sys-color-on-surface); font-size: var(--text-body); font-weight: 500; }
  .operation-progress-percent { color: var(--md-sys-color-primary); font-size: var(--text-body); font-weight: 500; font-variant-numeric: tabular-nums; }
  .operation-progress-track { position: relative; height: 4px; overflow: hidden; border-radius: 999px; background: var(--md-sys-color-surface-container-highest); }
  .operation-progress-fill { display: block; height: 100%; border-radius: inherit; background: var(--md-sys-color-primary); transition: width .2s cubic-bezier(.2, 0, 0, 1); }
  .operation-progress-detail { color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); }

  .app-list { display: grid; gap: var(--space-8); }
  :global(.app-card) {
    display: flex; min-height: 108px; flex-direction: column; border-radius: 24px;
    background: var(--md-sys-color-surface-container-low); color: var(--md-sys-color-on-surface); cursor: pointer;
    transition: background-color .2s cubic-bezier(.2, 0, 0, 1);
  }
  :global(.app-card:hover) { background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, var(--md-sys-color-surface-container-low)); }
  :global(.app-card.app-card--pinned) { background: color-mix(in srgb, var(--md-sys-color-secondary-container) 50%, var(--md-sys-color-surface-container-low)); }
  :global(.app-card.app-card--pinned:hover) { background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, color-mix(in srgb, var(--md-sys-color-secondary-container) 50%, var(--md-sys-color-surface-container-low))); }
  :global(.app-card.app-card--selected) { background: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container); }
  :global(.app-card.app-card--selected) .app-name,
  :global(.app-card.app-card--selected) .repo-link { color: inherit; }
  :global(.app-card.app-card--disabled) { opacity: .6; }
  .app-card-content { display: flex; min-height: inherit; align-items: center; gap: var(--space-16); padding: var(--space-16) var(--space-24); }
  .app-open-button { display: flex; min-width: 0; flex: 1; align-items: center; gap: var(--space-16); padding: 0; border: 0; background: transparent; color: inherit; text-align: left; cursor: pointer; }
  .app-open-button:focus-visible { outline: none; }
  .avatar-status { position: relative; flex: 0 0 auto; }
  .avatar-open-button { display: block; padding: 0; border: 0; border-radius: 16px; background: transparent; cursor: pointer; }
  .avatar-open-button:focus-visible { outline: 3px solid var(--md-sys-color-secondary); outline-offset: 3px; }
  .app-avatar { position: relative; display: grid; width: 52px; height: 52px; flex: 0 0 auto; place-items: center; border-radius: 16px; background: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container); font-size: var(--text-headline); font-weight: 500; }
  .app-avatar.has-icon { background: var(--md-sys-color-surface-container-highest); color: transparent; }
  .app-avatar img { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: 16px; object-fit: contain; }
  .detail-avatar img { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: inherit; object-fit: cover; }
  .detail-avatar.has-icon { background: var(--md-sys-color-surface-container-highest); color: transparent; }
  .app-details { min-width: 0; flex: 1; }
  .app-title-row { display: flex; align-items: center; gap: var(--space-8); flex-wrap: wrap; }
  .app-name { display: block; overflow: hidden; margin: 0; color: var(--md-sys-color-on-surface); font-size: var(--text-headline); font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
  .repo-link { display: inline-block; max-width: 100%; overflow: hidden; margin-top: var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); text-overflow: ellipsis; white-space: nowrap; }
  .update-badge { display: inline-flex; align-items: center; height: 22px; padding: 0 var(--space-8); border-radius: 999px; background: var(--md-sys-color-primary); color: var(--md-sys-color-on-primary); font-size: var(--text-caption); font-weight: 500; line-height: 1; white-space: nowrap; }
  .category-badges { display: flex; flex-wrap: wrap; gap: var(--space-8); margin-left: var(--space-8); }
  .category-badge { display: inline-flex; height: 32px; align-items: center; padding: 0 var(--space-16); border-radius: 8px; border: 1px solid var(--tag-color); background: color-mix(in srgb, var(--tag-color) 16%, transparent); color: var(--md-sys-color-on-surface); font-size: var(--text-body); font-weight: 500; white-space: nowrap; }
  .avatar-error-badge { position: absolute; top: -3px; right: -3px; width: 12px; height: 12px; flex: 0 0 auto; border: 2px solid var(--md-sys-color-surface-container-low); border-radius: 50%; box-sizing: border-box; }
  :global(.app-card.app-card--selected) .avatar-error-badge { border-color: var(--md-sys-color-primary-container); }
  .avatar-error-tooltip-anchor { position: absolute; z-index: 1; top: -3px; right: -3px; width: 12px; height: 12px; }
  .avatar-error-tooltip-anchor:hover, .avatar-error-tooltip-anchor:focus-within { z-index: 5; }
  .avatar-error-tooltip-anchor .avatar-error-badge { padding: 0; cursor: pointer; }
  .avatar-error-badge.checking { background: var(--status-info); }
  .avatar-error-badge.error { background: var(--status-error); }
  .avatar-error-badge.uptodate { background: var(--status-success); }
  .avatar-error-badge:not(.checking):not(.error):not(.uptodate) { background: var(--status-neutral); }
  .avatar-error-tooltip { position: absolute; top: -10px; left: calc(100% + 12px); display: none; width: min(320px, calc(100vw - 88px)); padding: var(--space-16); user-select: text; cursor: text; border-radius: 16px; background: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface); box-shadow: 0 1px 3px color-mix(in srgb, var(--md-sys-color-shadow) 30%, transparent), 0 4px 8px 3px color-mix(in srgb, var(--md-sys-color-shadow) 15%, transparent); }
  .avatar-error-tooltip::before { position: absolute; top: 0; right: 100%; width: 12px; height: 100%; content: ""; }
  .avatar-error-tooltip-anchor:hover .avatar-error-tooltip, .avatar-error-tooltip-anchor:focus-within .avatar-error-tooltip { display: grid; gap: var(--space-8); }
  .avatar-error-tooltip strong { font-size: var(--text-body); font-weight: 500; }
  .avatar-error-message { max-height: 180px; overflow: auto; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); line-height: 1.45; white-space: pre-wrap; overflow-wrap: anywhere; }
  .release-summary { display: grid; gap: var(--space-8); justify-items: end; color: var(--md-sys-color-on-surface-variant); }
  .release-version { color: var(--md-sys-color-on-surface); font-size: var(--text-body); font-weight: 500; }
  .release-date { font-size: var(--text-caption); font-style: italic; text-decoration: underline; text-underline-offset: 2px; }

  :global(.icon-button) { display: grid; width: 40px; height: 40px; min-width: 0; flex: 0 0 auto; place-items: center; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--md-sys-color-on-surface-variant); cursor: pointer; transition: background-color .2s cubic-bezier(.2, 0, 0, 1); }
  :global(.icon-button:hover) { background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent); color: var(--md-sys-color-on-surface); }
  :global(.icon-button:disabled) { opacity: .38; cursor: wait; }
  :global(.icon-button md-icon) { font-size: 18px; }
  :global(.refresh-button md-icon) { font-size: 21px; }
  :global(.icon-button.refresh-button) { color: var(--md-sys-color-primary); }
  .spinning { animation: spin .8s linear infinite; }
  .button-spinner { display: inline-block; width: 14px; height: 14px; border: 2px solid color-mix(in srgb, currentColor 30%, transparent); border-top-color: currentColor; border-radius: 50%; animation: spin .8s linear infinite; }

  .empty-state { display: flex; min-height: 340px; flex-direction: column; align-items: center; justify-content: center; padding: var(--space-32); border-radius: 28px; background: var(--md-sys-color-surface-container-low); text-align: center; }
  .empty-state > p { max-width: 420px; margin: var(--space-8) 0 var(--space-24); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); line-height: 1.5; }
  .empty-state-icon { width: 88px; height: 88px; margin-bottom: var(--space-8); color: var(--md-sys-color-primary); }
  .empty-state-title { margin: 0 0 var(--space-8); color: var(--md-sys-color-on-surface); font-size: var(--text-headline); font-weight: 400; }
  .empty-filter { padding: var(--space-48) var(--space-16); border-radius: 16px; background: var(--md-sys-color-surface-container-low); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); text-align: center; }

  .add-section { width: min(760px, 100%); margin: 0 auto; animation: section-enter .25s cubic-bezier(.2, 0, 0, 1) both; }
  .add-heading { display: flex; align-items: center; gap: var(--space-16); margin-bottom: var(--space-24); }
  .add-intro { margin: var(--space-8) 0 0; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); }
  .guide-hint { display: flex; align-items: flex-start; gap: var(--space-8); margin: var(--space-8) 0 0; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); line-height: 20px; }
  .guide-hint .ms { font-size: 16px; color: var(--md-sys-color-primary); }
  .add-form { display: grid; width: 100%; min-width: 0; gap: var(--space-16); }
  .add-form > :global(md-outlined-text-field), .add-form > :global(md-outlined-select),
  .advanced-fields > :global(md-outlined-text-field), .advanced-fields > :global(md-outlined-select) { display: flex; width: 100%; min-width: 0; max-width: 100%; box-sizing: border-box; }
  .add-form > .adv-toggle { justify-self: stretch; width: 100%; }
  .identifier-field-row { display: flex; align-items: center; gap: var(--space-16); min-width: 0; }
  .identifier-field-row :global(md-outlined-text-field) { flex: 1; width: auto; min-width: 0; }
  :global(.identify-button) { flex: 0 0 auto; }
  .identifier-field-row.app-file-drag-over { outline: 3px solid var(--md-sys-color-secondary); outline-offset: 4px; border-radius: 16px; }
  .app-file-hint { margin: -4px var(--space-16) 0; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); line-height: 16px; }
  .advanced-fields { display: grid; min-width: 0; gap: var(--space-16); padding: var(--space-24); border-radius: 28px; background: var(--md-sys-color-surface-container-low); animation: section-enter .2s cubic-bezier(.2, 0, 0, 1) both; }
  .advanced-fields :global(md-outlined-text-field), .advanced-fields :global(md-outlined-select) { min-width: 0; }
  .adv-checkbox { margin: 0; padding: var(--space-8) var(--space-8); }
  md-icon.adv-chevron { display: inline-block; transition: transform .2s cubic-bezier(.2, 0, 0, 1); }
  md-icon.adv-chevron.expanded { transform: rotate(180deg); }
  .pattern-preview-panel { display: flex; flex-direction: column; gap: var(--space-16); padding: var(--space-16); border-radius: 24px; background: var(--md-sys-color-surface-container-low); }
  .pattern-preview-head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-16); }
  .pattern-preview-copy { min-width: 0; display: flex; flex-direction: column; gap: var(--space-8); }
  .pattern-preview-subtitle { color: var(--md-sys-color-on-surface); font-size: var(--text-headline); }
  :global(md-filled-tonal-button.pattern-preview-button) { flex: 0 0 auto; white-space: nowrap; }
  .pattern-preview-message { margin: 0; padding: var(--space-16) var(--space-16); border-radius: 12px; background: var(--md-sys-color-surface-container-highest); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); line-height: 16px; }
  .pattern-preview-message-error { background: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container); }
  .pattern-preview-list { display: flex; flex-direction: column; margin: 0; padding: 0; overflow: hidden; border-radius: 16px; background: var(--md-sys-color-surface-container-high); list-style: none; }
  .pattern-preview-item { display: flex; min-width: 0; min-height: 48px; align-items: center; padding: var(--space-16) var(--space-16); }
  .pattern-preview-item + .pattern-preview-item { border-top: 1px solid var(--md-sys-color-outline-variant); }
  .pattern-preview-name { min-width: 0; overflow-wrap: anywhere; color: var(--md-sys-color-on-surface); font-family: "Roboto Mono", monospace; font-size: var(--text-body); line-height: 20px; }
  .installed-version-editor { display: grid; gap: var(--space-8); margin-top: var(--space-16); }
  .installed-version-editor :global(md-outlined-text-field) { max-width: 300px; }
  .installed-version-editor-actions, .installed-version-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 2px; }
  .installed-version-actions { margin-top: var(--space-8); margin-left: -12px; }
  .installed-version-actions :global(md-text-button) { --md-text-button-label-text-size: 13px; --md-text-button-label-text-color: var(--md-sys-color-on-surface-variant); --md-text-button-hover-label-text-color: var(--md-sys-color-on-surface); --md-text-button-icon-size: 16px; }
  .installed-version-actions :global(md-text-button.quiet) { --md-text-button-label-text-color: var(--md-sys-color-outline); --md-text-button-hover-label-text-color: var(--md-sys-color-on-surface-variant); }
  .installed-version-hint { margin-top: var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); }
  .add-actions { display: flex; align-items: center; justify-content: flex-end; gap: var(--space-8); margin-top: var(--space-8); }

  .app-detail { width: 100%; animation: section-enter .25s cubic-bezier(.2, 0, 0, 1) both; }
  .detail-identity { display: flex; min-height: 112px; align-items: center; gap: var(--space-16); padding: var(--space-24) var(--space-24); border-radius: 28px; background: var(--md-sys-color-surface-container-low); }
  .detail-avatar { position: relative; display: grid; width: 64px; height: 64px; flex: 0 0 auto; place-items: center; border-radius: 16px; background: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container); font-size: var(--text-title); font-weight: 500; }
  .detail-name { min-width: 0; }
  .detail-name h1 { overflow: hidden; margin: 0 0 var(--space-8); color: var(--md-sys-color-on-surface); font-size: var(--text-headline); font-weight: 400; text-overflow: ellipsis; white-space: nowrap; }
  .detail-name span { color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); }
  .detail-card { overflow: hidden; margin-top: var(--space-16); border-radius: 24px; background: var(--md-sys-color-surface-container-low); color: var(--md-sys-color-on-surface); }
  .release-card { padding: var(--space-24) var(--space-24); }
  .release-notes-card { padding: var(--space-24) var(--space-24); }
  .release-notes-card h2 { color: var(--md-sys-color-on-surface); font-size: var(--text-headline); font-weight: 500; }
  .release-notes-content { max-height: 360px; margin-top: var(--space-16); overflow: auto; overflow-wrap: anywhere; }
  .release-notes-content.markdown-body {
    min-width: 0; max-width: none; padding: 0; font-family: inherit; font-size: var(--text-body); line-height: 1.5;
    --fgColor-default: var(--md-sys-color-on-surface);
    --fgColor-muted: var(--md-sys-color-on-surface-variant);
    --fgColor-accent: var(--md-sys-color-primary);
    --borderColor-default: var(--md-sys-color-outline-variant);
    --borderColor-muted: var(--md-sys-color-outline-variant);
    --bgColor-default: transparent;
    --bgColor-muted: var(--md-sys-color-surface-container-high);
    --bgColor-neutral-muted: var(--md-sys-color-surface-container-highest);
  }
  .release-notes-content :global(img) { border-radius: 12px; }
  .release-notes-empty { margin: var(--space-16) 0 0; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); }
  .detail-section-label { margin-bottom: var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); font-weight: 500; }
  .detail-release h2 { color: var(--md-sys-color-on-surface); font-size: var(--text-headline); font-weight: 400; }
  .detail-asset { margin-top: var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); overflow-wrap: anywhere; }
  .release-published { margin-top: var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); }
  .installed-version { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--space-8); margin-top: var(--space-16); color: var(--md-sys-color-on-surface); font-size: var(--text-body); }
  .installed-version .detail-section-label { margin: 0; }
  .installed-version strong { font-weight: 500; }
  .version-source { color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); }
  .hash-card { padding: var(--space-24) var(--space-24); }
  .hash-label { margin-top: var(--space-16); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); }
  .hash-value { display: block; margin-top: var(--space-8); color: var(--md-sys-color-on-surface); font-family: "Roboto Mono", monospace; font-size: var(--text-caption); overflow-wrap: anywhere; user-select: all; }
  .hash-status { margin-top: var(--space-16); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); line-height: 1.5; }
  .hash-status.hash-failed { color: var(--status-error); }
  .verification-status { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-8); margin-top: var(--space-16); font-size: var(--text-caption); line-height: 1.5; }
  .verification-status-icon { flex-shrink: 0; }
  .verification-status strong { font-weight: 500; }
  .source-card { padding: var(--space-24) var(--space-24); }
  .logs-card { padding: var(--space-24) var(--space-24); }
  .logs-header { display: flex; flex-direction: column; gap: var(--space-8); margin-bottom: var(--space-16); }
  .logs-title { color: var(--text); font-weight: 500; font-size: var(--text-headline); margin: 0; }
  .logs-subtitle { color: var(--muted); font-size: var(--text-body); }
  .detail-repository { display: block; overflow-wrap: anywhere; color: var(--md-sys-color-on-surface); font-size: var(--text-body); font-style: italic; text-decoration: underline; text-underline-offset: 3px; }
  .detail-extension { margin-top: var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); }
  .download-controls { display: flex; gap: var(--space-8); margin: var(--space-16) -24px -19px; padding: 0 var(--space-24); }
  .download-controls :global(.detail-download) { flex: 1; width: auto; margin: 0; border-radius: 0; border: 0; border-top: 0; background: transparent; color: var(--muted, #56515d); font-size: var(--text-body); padding: var(--space-8) var(--space-16); }
  .download-controls :global(.detail-download):hover { background: var(--surface-muted, #eee7f0); color: var(--accent, #705394); }
  .download-controls :global(.detail-download md-icon) { font-size: 16px; }
  .download-controls :global(.detail-download:disabled) { opacity: .5; cursor: not-allowed; }
  .reopen-downloaded { --md-text-button-label-text-size: 13px; --md-text-button-label-text-color: var(--md-sys-color-on-surface-variant); --md-text-button-hover-label-text-color: var(--md-sys-color-on-surface); --md-text-button-icon-size: 16px; margin-top: var(--space-8); margin-left: -12px; }
  .detail-actions { display: flex; align-items: center; gap: var(--space-8); margin-top: var(--space-16); padding: var(--space-16) var(--space-16); border-radius: 28px; background: var(--md-sys-color-surface-container-low); }
  .detail-action { display: grid; justify-items: center; }
  .detail-install-button { min-width: 104px; height: 44px; margin-left: auto; padding: 0 var(--space-24); border: 0; border-radius: 22px; background: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container); font-size: var(--text-body); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; gap: var(--space-8); }
  .detail-install-button:hover:not(:disabled) { background: color-mix(in srgb, var(--md-sys-color-primary-container) 88%, var(--md-sys-color-on-primary-container)); }
  .detail-install-button:disabled { opacity: .48; cursor: not-allowed; }
  .detail-install-button.destructive { background: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container); }
  .detail-install-button.destructive:hover:not(:disabled) { background: color-mix(in srgb, var(--md-sys-color-error-container) 88%, var(--md-sys-color-on-error-container)); }
    
  .bottom-sheet-overlay { position: fixed; inset: 0; z-index: 100; margin: 0; padding: 0; border: 0; background: color-mix(in srgb, var(--md-sys-color-scrim) 32%, transparent); animation: fade-in .2s ease-out; cursor: pointer; }
  .bottom-sheet {
    position: fixed; right: 0; bottom: 0; left: 0; z-index: 101; display: flex; max-height: 85vh; flex-direction: column;
    border-radius: 28px 28px 0 0; color: var(--md-sys-color-on-surface);
    animation: slide-up .3s cubic-bezier(.2, 0, 0, 1);
  }
  .bottom-sheet::before { align-self: center; width: 32px; height: 4px; margin-top: var(--space-16); border-radius: 999px; background: var(--md-sys-color-on-surface-variant); opacity: .4; content: ""; }
  .filter-sheet, .actions-sheet { width: 100%; max-width: 560px; margin: 0 auto; }
  .sheet-header { display: flex; align-items: center; justify-content: space-between; padding: var(--space-8) var(--space-16) var(--space-8) var(--space-24); }
  .sheet-header h2 { font-size: var(--text-headline); font-weight: 400; color: var(--md-sys-color-on-surface); }
  .sheet-content { flex: 1; overflow-y: auto; padding: var(--space-8) var(--space-24) var(--space-16); }
  .sheet-actions { display: flex; justify-content: flex-end; gap: var(--space-8); padding: var(--space-16) var(--space-24) var(--space-24); }
  .filter-section { margin-bottom: var(--space-24); }
  .filter-section:last-child { margin-bottom: 0; }
  .filter-section h3 { margin: 0 0 var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); font-weight: 500; }
  .filter-section :global(md-outlined-text-field), .filter-section :global(md-outlined-select) { margin-bottom: var(--space-16); }
  .filter-section :global(md-outlined-text-field:last-child) { margin-bottom: 0; }
  .filter-toggle { display: flex; min-height: 48px; align-items: center; gap: var(--space-16); cursor: pointer; }
  .filter-toggle span { color: var(--md-sys-color-on-surface); font-size: var(--text-body); }
  .category-chips { display: flex; flex-wrap: wrap; gap: var(--space-8); }
  .category-chip { height: 32px; padding: 0 var(--space-16); border: 1px solid var(--md-sys-color-outline); border-radius: 8px; background: transparent; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-body); cursor: pointer; transition: background-color .2s cubic-bezier(.2, 0, 0, 1); }
  .category-chip:hover { background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent); color: var(--md-sys-color-on-surface); }
  .category-chip.active { border-color: transparent; background: var(--tag-color); color: #fff; }
  .tag-remove { display: inline-flex; align-items: center; justify-content: center; margin-left: var(--space-8); padding: 0; border: 0; background: none; color: inherit; cursor: pointer; }
  .tag-remove md-icon { font-size: 16px; }
  .tags-add { display: inline-flex; align-items: center; gap: var(--space-8); }
  .tags-add md-icon { font-size: 18px; }
  .tags-card { display: flex; flex-direction: column; padding: var(--space-8) var(--space-16); }
  .tags-form { display: flex; flex-direction: column; gap: var(--space-16); }
  .tags-form md-outlined-text-field { width: 100%; }
  .tags-color-header { display: flex; align-items: center; justify-content: space-between; }
  .tags-color-label { font-size: var(--text-body); font-weight: 500; color: var(--md-sys-color-on-surface); }
  .tags-color-tools { display: flex; align-items: center; }
  .tags-hidden-color { position: absolute; width: 0; height: 0; opacity: 0; pointer-events: none; }
  .tags-swatches { display: flex; flex-wrap: wrap; gap: var(--space-8); }
  .tags-swatch { width: 28px; height: 28px; border-radius: 50%; border: 2px solid transparent; padding: 0; cursor: pointer; }
  .tags-swatch.selected { border-color: var(--md-sys-color-on-surface); }
  .tags-error { padding: var(--space-16); background-color: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container); border-radius: 8px; font-size: var(--text-body); }
  .tags-actions { display: flex; gap: var(--space-16); justify-content: flex-end; margin-top: var(--space-8); }
  .action-list { display: grid; gap: var(--space-8); }
  .action-item { display: flex; width: 100%; min-height: 56px; align-items: center; gap: var(--space-16); padding: 0 var(--space-16); border: 0; border-radius: 16px; background: transparent; color: var(--md-sys-color-on-surface); font-size: var(--text-body); text-align: left; cursor: pointer; transition: background-color .2s cubic-bezier(.2, 0, 0, 1); }
  .action-item:hover { background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent); }
  .action-item.destructive { color: var(--md-sys-color-error); }
  .action-item md-icon { flex: 0 0 auto; font-size: 24px; color: var(--md-sys-color-on-surface-variant); }
  .action-item.destructive md-icon { color: var(--md-sys-color-error); }

  .views-dialog-body { display: flex; min-width: min(340px, 80vw); flex-direction: column; gap: var(--space-16); }
  .views-dialog-body .menu-section { display: flex; flex-direction: column; gap: 2px; }
  .views-dialog-body .menu-section + .menu-section { padding-top: var(--space-16); border-top: 1px solid var(--md-sys-color-outline-variant); }
  .views-dialog-body .menu-section-title { padding: 0 var(--space-16) var(--space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); font-weight: 500; letter-spacing: 0; }
  .views-dialog-body .segmented { display: flex; margin: 0 var(--space-16) var(--space-8); overflow: hidden; border: 1px solid var(--md-sys-color-outline); border-radius: 999px; }
  .views-dialog-body .segmented button { flex: 1 1 0; height: 40px; padding: 0 var(--space-16); border: 0; border-right: 1px solid var(--md-sys-color-outline); background: transparent; color: var(--md-sys-color-on-surface); font-size: var(--text-body); font-weight: 500; cursor: pointer; transition: background-color .2s cubic-bezier(.2, 0, 0, 1); }
  .views-dialog-body .segmented button:last-child { border-right: 0; }
  .views-dialog-body .segmented button:hover { background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent); }
  .views-dialog-body .segmented button.active { background: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container); }
  .views-dialog-body label { display: flex; min-height: 48px; align-items: center; gap: var(--space-16); padding: 0 var(--space-16); border-radius: 16px; color: var(--md-sys-color-on-surface); font-size: var(--text-body); cursor: pointer; transition: background-color .2s cubic-bezier(.2, 0, 0, 1); }
  .views-dialog-body .sort-option { display: flex; width: 100%; min-height: 48px; align-items: center; padding: 0 var(--space-16); border: 0; border-radius: 16px; background: transparent; color: var(--md-sys-color-on-surface); font-size: var(--text-body); text-align: left; cursor: pointer; transition: background-color .2s cubic-bezier(.2, 0, 0, 1); }
  .views-dialog-body .sort-option:hover { background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent); }
  .views-dialog-body .sort-option.active { background: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container); }
  .views-dialog-body .sort-option:focus, .views-dialog-body .segmented button:focus { outline: none; }
  .views-dialog-body label:hover { background: color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent); }
  .filter-name { flex: 1 1 auto; }
  .filter-count { flex: 0 0 auto; min-width: 24px; color: var(--md-sys-color-on-surface-variant); font-size: var(--text-caption); text-align: right; }

  .add-button { position: fixed; right: max(34px, calc((100vw - 940px) / 2 + 34px)); bottom: 34px; z-index: 3; }
  @media (max-width: 640px) { .add-button { right: 20px; bottom: 20px; } }
  .identifier-field-row :global(md-outlined-text-field) { flex: 1; width: auto; min-width: 0; }
  .filter-section :global(md-outlined-text-field), .filter-section :global(md-outlined-select) { margin-bottom: var(--space-16); }
  .main-content, .add-section, .add-form, .advanced-fields, .identifier-field-row { min-width: 0; }
  .add-form { width: 100%; }

  @media (prefers-reduced-motion: reduce) {
    .add-section, .app-detail, .advanced-fields, .bottom-sheet, .bottom-sheet-overlay { animation: none; }
    .linear-progress-bar, .linear-progress-bar > span { animation: none; }
    .linear-progress-bar.primary { left: 0; }
    .linear-progress-bar.secondary { display: none; }
    .operation-progress-fill, :global(.app-card), :global(.icon-button), .category-chip, .action-item, .views-dialog-body .segmented button { transition: none; }
  }

  @media (min-width: 741px) {
    .content { width: min(1240px, 100%); padding: var(--space-48) var(--space-48) var(--space-48); }
    h1 { font-size: var(--text-title); }
    .summary-card { min-height: 88px; }
    .list-heading { margin-top: var(--space-48); }
    .search-box { width: min(470px, 52vw); }
  }
  @media (max-width: 1020px) {
    .sidebar { width: 210px; }
    .main-content { margin-left: 210px; }
    .content { padding-right: var(--space-32); padding-left: var(--space-32); }
    .topbar { padding-right: var(--space-32); padding-left: var(--space-32); }
    .summary-row { grid-template-columns: 1fr 1fr; }
    .platform-summary { grid-column: 1 / -1; }
  }
  @media (max-width: 740px) {
    .sidebar { position: static; width: auto; height: auto; flex-direction: row; align-items: center; padding: var(--space-16) var(--space-16); background: var(--md-sys-color-surface); }
    .brand { padding: 0; font-size: var(--text-headline); }
    .sidebar-label, .nav-item, .sidebar-bottom { display: none; }
    .main-content { margin-left: 0; }
    .topbar { height: 52px; padding: 0 var(--space-16); }
    .content { padding: var(--space-24) var(--space-16) var(--space-48); }
    .page-heading { align-items: center; }
    h1 { font-size: var(--text-title); }
    .summary-row { gap: var(--space-8); margin-top: var(--space-24); }
    .summary-card { min-height: 68px; gap: var(--space-8); padding: var(--space-8); }
    .summary-icon { width: 34px; height: 34px; }
    .summary-label { font-size: var(--text-caption); }
    .summary-card strong { font-size: var(--text-body); }
    .list-heading { align-items: stretch; flex-direction: column; margin-top: var(--space-32); }
    .search-box { width: 100%; }
    .app-card-content { align-items: flex-start; gap: var(--space-16); padding: var(--space-16) var(--space-16); }
    .app-open-button { gap: var(--space-16); }
    .app-avatar { width: 42px; height: 42px; border-radius: 12px; font-size: var(--text-headline); }
    .app-title-row { gap: var(--space-8); }
    .app-name { font-size: var(--text-body); }
  }
  @media (max-width: 420px) {
    .content { padding-right: var(--space-16); padding-left: var(--space-16); }
    .topbar { padding-right: var(--space-16); padding-left: var(--space-16); }
    .summary-row { grid-template-columns: 1fr; }
    .platform-summary { grid-column: auto; }
    .summary-card { min-height: 60px; }
    .empty-state { min-height: 300px; padding: var(--space-24) var(--space-16); }
  }
  @media (max-width: 600px) {
    .content { padding: var(--space-24) var(--space-16) 96px; }
    .add-heading { gap: var(--space-8); margin-bottom: var(--space-24); }
    .add-form { gap: var(--space-8); }
    .identifier-field-row { flex-wrap: wrap; }
    .identifier-field-row :global(md-outlined-text-field) { flex: 1 1 100%; }
    .pattern-preview-head { align-items: stretch; flex-direction: column; gap: var(--space-16); }
    :global(md-filled-tonal-button.pattern-preview-button) { width: 100%; }
    .detail-identity { min-height: 96px; gap: var(--space-16); padding: var(--space-16); }
    .detail-avatar { width: 52px; height: 52px; border-radius: 14px; font-size: var(--text-headline); }
    .detail-name h1 { font-size: var(--text-headline); }
    .detail-card { margin-top: var(--space-8); }
    .release-card, .release-notes-card, .hash-card, .source-card { padding: var(--space-16); }
    .detail-actions { gap: var(--space-8); padding: var(--space-8); }
    .detail-install-button { min-width: 0; padding: 0 var(--space-16); }
  }
  .sidebar, .topbar, .summary-row { display: none; }
  .main-content { margin: 0; }
  .content { width: min(940px, 100%); padding: var(--space-48) var(--space-32) 110px; }
  h1 { font-size: var(--text-title); font-weight: 400; letter-spacing: -.5px; }
  .list-heading { margin: var(--space-24) 0 var(--space-32); }
  .search-box { width: 100%; height: 58px; border-radius: 28px; }
  .search-box input { font-size: var(--text-headline); }
  :global(.app-card) { min-height: 108px; border-radius: 24px; background: var(--md-sys-color-surface-container); }
  :global(.app-card:not(.app-card--selected):hover) { background: var(--md-sys-color-surface-container-high); }
  .app-avatar { width: 60px; height: 60px; font-size: var(--text-headline); }
  .app-name { font-size: var(--text-headline); font-weight: 400; }
  .repo-link { font-size: var(--text-body); }
  :global(.detail-download) { display: flex; width: calc(100% + 48px); min-height: 58px; margin: var(--space-16) -24px -19px; align-items: center; justify-content: center; gap: var(--space-8); border: 0; border-top: 1px solid color-mix(in srgb, var(--border, #e9e0ec) 60%, transparent); border-radius: 0; background: color-mix(in srgb, var(--surface) 72%, var(--surface-raised)); color: var(--accent-strong, #60427f); font-size: var(--text-body); cursor: pointer; transition: background .16s ease; }
  :global(.detail-download:hover) { background: var(--surface-muted, #eee7f0); }
  :global(.detail-download md-icon) { font-size: 19px; }
  :global(.detail-download:disabled) { opacity: .65; cursor: wait; }
  @media (min-width: 741px) {
    :global(.detail-download) { background: var(--surface-raised); color: var(--accent); }
  }
  @media (max-width: 600px) {
    :global(.detail-download) { width: calc(100% + 38px); min-height: 58px; margin-right: -19px; margin-left: -19px; font-size: var(--text-body); }
  }
</style>
