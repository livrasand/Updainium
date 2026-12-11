<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { marked } from "marked";
  import DOMPurify from "dompurify";
  import "github-markdown-css";
  import { assetMatchesArchitecture, assetMatchesPattern, formats, isValidAssetPattern, type AssetPatternMode, type Platform } from "#lib/assets";
  import { isAppImageAsset, isDebAsset, type TrackedSource } from "#lib/catalog";
import { translateReleaseNotes } from "#lib/releaseNotes";
  import { isIgnored, getUpdateChannel } from "#lib/updateChannels";
  import { pickRelease, selectReleaseAsset } from "#lib/releaseCheck";
  import { watchForInstalledVersion } from "#lib/installedDetection";
  import { isIntelOnly as isIntelOnlySource, isDiscontinued as isDiscontinuedSource, hasCheckFailure, isFavorite as isFavoriteSource, isRecent as isRecentSource } from "#lib/applicationFilters";
  import { registerCommand } from "#lib/commands";
  import { loadUserPlugins, resolveProvider } from "#lib/registry";
  import { t } from "#lib/i18n";
  import { getSettings, getSetting, loadSettings, setSetting, updateSettings } from "#lib/settings.svelte";
  import { showSnackbar } from "#lib/snackbar.svelte";
  import { createDownloadManager } from "#lib/downloadFlow";
  import { normalizeLaunchArguments, normalizeLaunchEnvironment } from "#lib/sourceValidation";
import { createUpdateAllManager, getEligibleUpdates } from "#lib/updateAll";
  import { availableUpdateSignature, isUpdateCheckDue, normalizeUpdateCheckInterval } from "#lib/updateSchedule";
  import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
  import Button from "@smui/button";
  import Card from "@smui/card";
  import Dialog, { Title as DialogTitle, Content as DialogContent, Actions as DialogActions } from "@smui/dialog";

  type Architecture = "auto" | "x86_64" | "aarch64" | "x86" | "arm";
  type DownloadPhase = "closing" | "downloading" | "verifying" | "opening";
  type DownloadProgressEvent = {
    downloadId: string;
    phase: DownloadPhase;
    received: number;
    total: number | null;
  };
  type DeepLinkAction = {
    kind: "open" | "add" | "app" | "apps" | "refresh";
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
  let showAddSection = $state(false);
  let selectedSourceId = $state<string | null>(null);
  let editingSourceId = $state<string | null>(null);
  let sourceUrl = $state("");
  let sourceAppIdentifier = $state("");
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
  let downloading = $state<string | null>(null);
  let updateAllInProgress = $state(false);
  let updateAllProgress = $state<any>(null);
  let verifying = $state<string | null>(null);
  let uninstalling = $state<string | null>(null);
  let downloadProgress = $state<DownloadProgressEvent | null>(null);
  let downloadPaused = $state(false);
  const openInstaller = (path: string) => invoke<void>("open_cached_installer", { path });
  const installAppImage = async (
    source: TrackedSource,
    downloaded: { path: string; sha256: string; verified: boolean },
  ): Promise<string> => {
    if (platform?.os !== "linux" || !isAppImageAsset(source)) return downloaded.path;
    if (hostCapabilities?.flatpak) return downloaded.path;
    return invoke<string>("install_appimage", { path: downloaded.path, sourceId: source.id });
  };
  const installDeb = async (
    source: TrackedSource,
    downloaded: { path: string; sha256: string; verified: boolean },
  ): Promise<boolean> => {
    if (platform?.os !== "linux" || hostCapabilities?.flatpak || !isDebAsset(source) || !getSettings().installDebWithCommand) return false;
    await invoke("install_deb_package", { path: downloaded.path });
    return true;
  };
  const downloadManager = createDownloadManager({
    invoke,
    openPath: openInstaller,
    installAppImage,
    installDeb,
    onProgress: (progress) => {
      downloadProgress = {
        downloadId: progress.downloadId,
        phase: progress.phase as DownloadProgressEvent["phase"],
        received: progress.received,
        total: progress.total ?? null,
      };
    },
    skipSelfCheck: true,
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
  let primaryView = $state<"all" | "ignored">("all");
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

  let appCategories = $state<Record<string, string[]>>({});
  let appPinned = $state<Set<string>>(new Set());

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

  onMount(async () => {
    try {
      await loadUserPlugins();
    } catch (error) {
      showSnackbar(t("errors.couldNotLoadPlugins", { error: messageOf(error) }), 6000, "error");
    }
    try {
      await loadSettings();
      sources = [...getSettings().sources];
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
        ...activeSources.map((source) => checkSource(source.id)),
        ...activeSources.map((source) => checkInstalled(source)),
      ]);
    }
  });

  function applyDeepLinkAction(action: DeepLinkAction): void {
    if (action.kind !== "add" || !action.payload) return;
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
      const interval = normalizeUpdateCheckInterval(getSetting("plugins.updateChecks.interval"));
      const lastCheckedAt = getSetting("plugins.updateChecks.lastCheckedAt") as number | undefined;
      if (isUpdateCheckDue(interval, lastCheckedAt, Date.now())) void runUpdateCheck({ notify: false });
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

  async function persistSources(): Promise<void> {
    try {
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
    if (!isAppImageAsset(source)) return null;
    return source.installedPath ?? null;
  }

  function isAppImageInstalled(source: TrackedSource): boolean {
    return Boolean(installedLaunchPath(source)) && isInstalled(source);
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

  async function prepareUpdateSession(
    source: TrackedSource,
  ): Promise<{ ok: true; session: ResumeSession | null } | { ok: false; message: string }> {
    const appName = appNameFor(source);
    const baseSession: ResumeSession = {
      wasRunning: false,
      targetVersion: source.version,
      savedAt: Date.now(),
    };
    if (!source.appIdentifier) return { ok: true, session: null };
    try {
      const state = await invoke<RunningAppStateEvent>("get_running_app_state", {
        appName,
        appIdentifier: source.appIdentifier,
      });
      if (state.isSelf) {
        showSnackbar(
          t("snackbar.updateSelfManual"),
          7000,
        );
        return { ok: true, session: null };
      }
      if (!state.running) return { ok: true, session: null };
      const exited = await invoke<boolean>("quit_running_app", {
        appName,
        appIdentifier: source.appIdentifier,
      });
      if (!exited) {
        return {
          ok: false,
          message: t("errors.couldNotUpdateSelf", { appName }),
        };
      }
      showSnackbar(t("snackbar.closedGracefully", { appName }), 4000);
      return {
        ok: true,
        session: {
          ...baseSession,
          wasRunning: true,
          launchPath: state.launchPath ?? undefined,
        },
      };
    } catch (error) {
      return {
        ok: false,
        message: t("errors.couldNotCheckAppRunning", { appName, error: messageOf(error) }),
      };
    }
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

  async function checkSource(id: string): Promise<void> {
    const source = sources.find((item) => item.id === id);
    if (!source || source.disabled === true || !platform || checking.includes(id)) return;
    checking = [...checking, id];
    try {
      const { provider, reference } = resolveProvider(source.url);
      const appIdentifier = await detectAppIdentifier(source);
      const installedFormat = await detectInstalledPackageFormat(appIdentifier);
      const repositoryApiUrl = provider.repoApiUrl(reference);
      let iconUrl = source.iconUrl;
      if (!iconUrl) {
        try {
          iconUrl =
            (await invoke<string | null>("fetch_repository_icon", {
              apiUrl: repositoryApiUrl,
            })) ?? undefined;
          if (iconUrl) {
            sources = sources.map((item) =>
              item.id === id ? { ...item, iconUrl } : item,
            );
          }
        } catch {
        }
      }
      const apiUrls = provider.releaseApiUrls(reference, getUpdateChannel(source));
      const payload = await invoke<unknown>("fetch_release_metadata", { apiUrls });
      const release = provider.normalize(pickRelease(payload, getUpdateChannel(source)));
      const assets = release.assets ?? [];
      const asset = selectReleaseAsset(source, assets, platform, installedFormat);
      if (!asset) {
        if (source.assetPattern) {
          throw new Error(t("errors.noAssetMatchesPattern", { pattern: source.assetPattern }));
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
              downloadPath: undefined,
              downloadedSha256: undefined,
              hashVerified: undefined,
            }
          : item,
      );
    } catch (error) {
      const detail = messageOf(error);
      sources = sources.map((item) =>
        item.id === id ? { ...item, checkedAt: new Date().toISOString(), error: detail } : item,
      );
      showSnackbar(t("errors.couldNotCheckRepo", { repo: source.repo, detail }), 6000, "error");
    } finally {
      checking = checking.filter((item) => item !== id);
    }
  }

  function editSource(source: TrackedSource): void {
    editingSourceId = source.id;
    sourceUrl = source.url;
    sourceAppIdentifier = source.appIdentifier ?? "";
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
        installedPath: currentSource?.url === repo.url ? currentSource.installedPath : undefined,
      };
      if (editingSourceId) {
        const previousSource = sources.find((item) => item.id === editingSourceId);
        source.iconUrl = previousSource?.url === repo.url ? previousSource.iconUrl : undefined;
        sources = sources.map((item) => (item.id === editingSourceId ? source : item));
        selectedSourceId = editingSourceId;
      } else {
        sources = [source, ...sources];
      }
      const sourceId = source.id;
      editingSourceId = null;
      sourceUrl = "";
      sourceAppIdentifier = "";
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
      const apiUrls = provider.releaseApiUrls(reference, editUpdateChannel);
      const payload = await invoke<unknown>("fetch_release_metadata", { apiUrls });
      const release = provider.normalize(pickRelease(payload, editUpdateChannel));
      const matches = (release.assets ?? [])
        .filter((asset) => {
          const name = asset.name.toLowerCase();
          if (extension && !name.endsWith(extension.toLowerCase())) return false;
          return (
            assetMatchesPattern(asset.name, pattern, sourceAssetPatternMode) &&
            assetMatchesArchitecture(asset.name, sourceArchitecture, platform)
          );
        })
        .map((asset) => asset.name);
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

  async function runUpdateCheck(options: { notify: boolean }): Promise<void> {
    if (scheduledCheckRunning || checking.length > 0 || anyOperationInFlight() || !sources.length) return;
    scheduledCheckRunning = true;
    try {
      const targets = sources.filter((source) => source.disabled !== true && !isIgnored(source));
      await Promise.all(targets.map((source) => refreshSource(source)));
      const updates = getEligibleUpdates(sources, installedVersions);
      const signature = availableUpdateSignature(updates);
      const previousSignature = getSetting("plugins.updateChecks.notifiedSignature");
      setTrayUpdateStatus(updates.length);
      if (updates.length > 0 && (options.notify || signature !== previousSignature)) {
        await notifyUpdatesAvailable(updates.length);
      }
      await setSetting("plugins.updateChecks.notifiedSignature", updates.length > 0 ? signature : "");
      await setSetting("plugins.updateChecks.lastCheckedAt", Date.now());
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
        openPath: openInstaller,
        installAppImage,
        installDeb,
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

  async function refreshSource(source: TrackedSource): Promise<void> {
    await Promise.all([checkSource(source.id), checkInstalled(source)]);
  }

  async function checkInstalled(source: TrackedSource): Promise<void> {
    installedCheckErrors = installedCheckErrors.filter((id) => id !== source.id);
    const appIdentifier = await detectAppIdentifier(source);
    if (!appIdentifier) {
      installedVersions[source.id] = undefined;
      return;
    }
    installedVersions[source.id] = undefined;
    try {
      const installedVersion = await invoke<string | null>("get_installed_app_version", {
        identifier: appIdentifier,
      });
      installedVersions[source.id] = installedVersion;
      if (installedVersion?.trim()) rememberInstalledVersion(source.id, installedVersion, "detected");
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
  ): void {
    const normalized = version.trim();
    if (!normalized) return;
    const current = sources.find((item) => item.id === sourceId);
    if (source === "detected" && current?.installedVersionSource === "manual") return;
    sources = sources.map((item) =>
      item.id === sourceId
        ? { ...item, lastKnownInstalledVersion: normalized, installedVersionSource: source }
        : item,
    );
    if (source === "manual") {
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
    rememberInstalledVersion(source.id, version, "manual");
    installedVersionEditorOpenFor = null;
  }

  function clearManualInstalledVersion(source: TrackedSource): void {
    sources = sources.map((item) =>
      item.id === source.id
        ? { ...item, lastKnownInstalledVersion: undefined, installedVersionSource: undefined }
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
    if (!source.appIdentifier) return isAppImageInstalled(source);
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
    if (!canUninstall(source) || (!source.appIdentifier && !appImageInstalled)) return;
    const appName = source.repo.split("/").at(-1) ?? source.repo;
    if (!(await requestConfirm(t("dialogs.uninstallConfirm", { appName }), { title: t("dialogs.uninstallApp"), actionLabel: t("actions.uninstall") }))) return;
    uninstalling = source.id;
    sources = sources.map((item) => (item.id === source.id ? { ...item, error: "" } : item));
    try {
      if (appImageInstalled) {
        const path = installedLaunchPath(source);
        if (path) await invoke("remove_installed_appimage", { path });
      } else {
        await invoke("uninstall_app", { identifier: source.appIdentifier });
      }
      deleteResumeSession(source.id);
      sources = sources.map((item) =>
        item.id === source.id
          ? appImageInstalled
            ? {
                ...item,
                lastKnownInstalledVersion: undefined,
                installedVersionSource: undefined,
                installedPath: undefined,
                downloadPath: undefined,
                downloadedSha256: undefined,
                hashVerified: undefined,
                verificationStatus: undefined,
              }
            : { ...item, lastKnownInstalledVersion: undefined, installedVersionSource: undefined }
          : item,
      );
      await persistSources();
      installedVersions[source.id] = undefined;
      await checkInstalled(source);
      showSnackbar(t("snackbar.appUninstalled", { appName }));
    } catch (error) {
      setSourceError(source.id, t("errors.couldNotUninstallApp", { error: messageOf(error) }));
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

  async function downloadAndOpen(source: TrackedSource): Promise<void> {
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
      const result = await downloadManager.downloadAndOpen(source);
      if (!result.ok && result.error !== t("download.cancelled")) {
        setSourceError(source.id, result.error ?? t("errors.downloadFailed"));
        return;
      }
      const installedPath = isAppImageAsset(source) ? result.source.downloadPath : undefined;
      sources = sources.map((item) =>
        item.id === source.id
          ? {
              ...item,
              downloadPath: result.source.downloadPath,
              installedPath: installedPath ?? item.installedPath,
              downloadedSha256: result.source.downloadedSha256,
              hashVerified: result.source.hashVerified,
              verificationStatus: result.source.verificationStatus,
            }
          : item,
      );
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
              }
            : item,
        );
        if (installedVersion) installedVersions[source.id] = installedVersion;
        await persistSources();
      } else {
        await checkInstalled(source);
        void watchForInstallCompletion(source);
      }
    } catch (error) {
      const message = messageOf(error);
      if (message !== t("download.cancelled")) {
        setSourceError(source.id, t("errors.downloadError", { error: message }));
      }
    } finally {
      downloading = null;
      downloadPaused = false;
      downloadProgress = null;
    }
  }

  async function watchForInstallCompletion(source: TrackedSource): Promise<void> {
    if (installedVersions[source.id]?.trim()) return;
    const result = await watchForInstalledVersion(source, {
      invoke,
      attempts: 240,
      intervalMs: 2500,
      isCancelled: () => !sources.some((item) => item.id === source.id),
    });
    if (!result.detected || !result.installedVersion) return;
    installedVersions[source.id] = result.installedVersion;
    if (result.identifier && result.identifier !== source.appIdentifier) {
      sources = sources.map((item) => (item.id === source.id ? { ...item, appIdentifier: result.identifier } : item));
    }
    rememberInstalledVersion(source.id, result.installedVersion, "detected");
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
    const { [source.id]: _removedCategories, ...nextCategories } = appCategories;
    appCategories = nextCategories;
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
      () => {}, // no real-time progress for delete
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
    closeFilterSheet();
  }

  const hasActiveFilters = $derived(
    Boolean(
      filter.trim() ||
        filterName ||
        filterAuthor ||
        filterAppId ||
        filterUpdatedOnly ||
        filterNotInstalledOnly ||
        filterSource ||
        filterCategory ||
        primaryView !== "all" ||
        filterIntelOnly ||
        filterDiscontinued ||
        filterCheckFailures ||
        filterFavorites ||
        filterRecent,
    ),
  );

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
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <rect x="4" y="4" width="6" height="6" rx="1.5"></rect>
        <rect x="14" y="4" width="6" height="6" rx="1.5"></rect>
        <rect x="4" y="14" width="6" height="6" rx="1.5"></rect>
        <rect x="14" y="14" width="6" height="6" rx="1.5"></rect>
      </svg>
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
      <div class="sync-indicator" class:checking={checking.length > 0} aria-live="polite" aria-atomic="true">
        <span class="sync-dot" aria-hidden="true"></span>
        <span class="sync-label">{syncLabel}</span>
        <button class="sync-button" type="button" aria-label={t("dialogs.checkForUpdates")} data-tooltip={t("dialogs.checkForUpdates")} disabled={!sources.length || checking.length > 0} onclick={refreshAll}>
          <svg height="16px" viewBox="0 -960 960 960" width="16px" fill="currentColor" aria-hidden="true" class:spinning={checking.length > 0}><path d="M204-318q-22-38-33-78t-11-82q0-134 93-228t227-94h7l-64-64 56-56 160 160-160 160-56-56 64-64h-7q-100 0-170 70.5T240-478q0 26 6 51t18 49l-60 60ZM481-40 321-200l160-160 56-56-64 64h7q100 0 170-70.5T720-482q0-26-6-51t-18-49l60-60q22 38 33 78t11 82q0 134-93 228t-227 94h-7l64 64-56 56Z"/></svg>
        </button>
      </div>
    </header>
    <section class="content">
      {#if showAddSection}
        <section class="add-section" aria-labelledby="add-title">
          <div class="add-heading">
            <button class="back-button" type="button" aria-label={t("dialogs.backToApps")} data-tooltip={t("dialogs.backToApps")} onclick={() => { showAddSection = false; editingSourceId = null; }}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M640-80 240-480l400-400 71 71-329 329 329 329-71 71Z"/></svg>
            </button>
            <div>
              <h1 id="add-title">{editingSourceId ? t("addApp.headingEdit") : t("addApp.headingAdd")}</h1>
              <p class="add-intro">{editingSourceId ? t("addApp.introEdit") : t("addApp.introAdd")}</p>
            </div>
          </div>
          <form class="add-form" onsubmit={saveSource}>
            <label class="add-field">
              <span class="visually-hidden">{t("addApp.sourceUrl")}</span>
              <input bind:value={sourceUrl} placeholder={t("addApp.sourceUrl")} type="url" required />
              <span class="field-symbol field-symbol-filled" aria-hidden="true">
                <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor"><path d="M440-440H200v-80h240v-240h80v240h240v80H520v240h-80v-240Z"/></svg>
              </span>
            </label>
            <div class:app-file-drag-over={appFileDragOver} class="identifier-field-row">
              <label class="add-field">
                <span class="visually-hidden">{t("addApp.appIdentifier")}</span>
                <input bind:value={sourceAppIdentifier} placeholder={t("addApp.appIdentifier")} type="text" />
                <span class="field-symbol" aria-hidden="true">
                  <svg viewBox="0 0 24 24"><path d="M12 3 4 7v5c0 5 3.4 8 8 9 4.6-1 8-4 8-9V7l-8-4Z"></path><path d="m9 12 2 2 4-4"></path></svg>
                </span>
              </label>
              <Button
                class="primary-button identify-button"
                variant="unelevated"
                type="button"
                onclick={identifyAppIdentifier}
                disabled={identifyingAppIdentifier || !sourceUrl.trim()}
              >
                {identifyingAppIdentifier ? t("actions.searching") : t("actions.identifyId")}
              </Button>
              <Button
                class="primary-button identify-button"
                variant="unelevated"
                type="button"
                onclick={chooseAppFile}
                disabled={identifyingAppIdentifier}
              >
                {t("actions.chooseApp")}
              </Button>
            </div>
            <p class="app-file-hint">{t("addApp.dragHint")}</p>
            <label class="add-field add-field-multiline">
              <span class="visually-hidden">{t("addApp.launchArguments")}</span>
              <input bind:value={sourceLaunchArguments} placeholder={t("addApp.launchArguments")} type="text" autocomplete="off" />
            </label>
            <label class="add-field add-field-multiline">
              <span class="visually-hidden">{t("addApp.launchEnvironment")}</span>
              <textarea bind:value={sourceLaunchEnvironment} placeholder={t("addApp.launchEnvironment")} rows="3"></textarea>
            </label>
            <p class="app-file-hint">{t("addApp.launchEnvironmentHint")}</p>
            <label class="add-field">
              <span class="visually-hidden">{t("addApp.extension")}</span>
              <input bind:value={sourceExtension} placeholder={t("addApp.extension")} type="text" />
              <span class="field-symbol" aria-hidden="true">
                <svg viewBox="0 0 24 24"><circle cx="10.8" cy="10.8" r="6.8"></circle><path d="m16 16 4.5 4.5"></path></svg>
              </span>
            </label>
            <label class="add-field">
              <span class="visually-hidden">{t("addApp.assetPattern")}</span>
              <input
                bind:value={sourceAssetPattern}
                placeholder={t("addApp.assetPattern")}
                type="text"
                oninput={() => {
                  patternPreviewAssets = null;
                  patternPreviewError = "";
                }}
              />
              <span class="field-symbol" aria-hidden="true">
                <svg viewBox="0 0 24 24"><circle cx="10.8" cy="10.8" r="6.8"></circle><path d="m16 16 4.5 4.5"></path></svg>
              </span>
            </label>
            <label class="add-field add-field-select">
              <span class="add-field-caption">{t("addApp.assetPatternMode")}</span>
              <select
                bind:value={sourceAssetPatternMode}
                onchange={() => {
                  patternPreviewAssets = null;
                  patternPreviewError = "";
                }}
              >
                <option value="regex">{t("addApp.assetPatternRegex")}</option>
                <option value="exact">{t("addApp.assetPatternExact")}</option>
              </select>
              <span class="field-symbol" aria-hidden="true"><svg viewBox="0 -960 960 960"><path d="M480-345 240-585l56-56 184 184 184-184 56 56-240 240Z"/></svg></span>
            </label>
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
                    <Button
                      class="primary-button pattern-preview-button"
                      variant="unelevated"
                      type="button"
                      onclick={previewAssetPattern}
                      disabled={patternPreviewLoading || !sourceUrl.trim()}
                    >
                      {#if patternPreviewLoading}
                        <span class="button-spinner" aria-hidden="true"></span>
                      {/if}
                      {patternPreviewLoading ? t("addApp.previewingAssets") : t("addApp.previewMatchingAssets")}
                    </Button>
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
            <label class="add-field add-field-select">
              <span class="add-field-caption">{t("addApp.architecture")}</span>
              <select bind:value={sourceArchitecture}>
                {#each architectures as architecture}
                  <option value={architecture.value}>{architecture.label}</option>
                {/each}
              </select>
              <span class="field-symbol" aria-hidden="true"><svg viewBox="0 -960 960 960"><path d="M480-345 240-585l56-56 184 184 184-184 56 56-240 240Z"/></svg></span>
            </label>
            {#if editingSourceId}
              <label class="add-field add-field-select">
                <span class="add-field-caption">{t("detail.updateChannel")}</span>
                <select bind:value={editUpdateChannel}>
                  <option value="stable">{t("addApp.channelStable")}</option>
                  <option value="pre-release">{t("addApp.channelPreRelease")}</option>
                </select>
                <span class="field-symbol" aria-hidden="true"><svg viewBox="0 -960 960 960"><path d="M480-345 240-585l56-56 184 184 184-184 56 56-240 240Z"/></svg></span>
              </label>
              <div class="add-field">
                <span class="visually-hidden">{t("detail.skippedVersion")}</span>
                <input bind:value={editSkippedVersion} placeholder={t("addApp.skippedVersion")} type="text" />
              </div>
              <div class="add-field">
                <span class="visually-hidden">{t("detail.ignoreForDays")}</span>
                <input bind:value={editIgnoreDays} placeholder={t("addApp.ignoreDays")} type="number" min="0" />
              </div>
              <label class="filter-toggle" style="margin-top:-16px;margin-left:30px;display:flex;align-items:center;gap:6px;">
                <input type="checkbox" bind:checked={editIgnoreIndefinitely} />
                <span>{t("addApp.ignoreIndefinitely")}</span>
              </label>
              <label class="filter-toggle" style="margin-top:-16px;margin-left:30px;display:flex;align-items:center;gap:6px;">
                <input type="checkbox" bind:checked={editDisabled} />
                <span>{t("addApp.disabled")}</span>
              </label>
            {/if}
            <div class="add-actions">
              <button class="back-link" type="button" onclick={() => { showAddSection = false; editingSourceId = null; }}>{t("actions.cancel")}</button>
              <Button class="primary-button" variant="unelevated" type="submit" disabled={adding}>
                {adding ? (editingSourceId ? t("actions.saving") : t("actions.adding")) : editingSourceId ? t("actions.saveChanges") : t("actions.addApplication")}
              </Button>
            </div>
          </form>
        </section>
      {:else if selectedSource}
        <section class="app-detail" aria-labelledby="detail-title">
          <div class="detail-identity">
            <button class="back-button" type="button" aria-label={t("dialogs.backToApps")} data-tooltip={t("dialogs.backToApps")} onclick={() => (selectedSourceId = null)}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M640-80 240-480l400-400 71 71-329 329 329 329-71 71Z"/></svg>
            </button>
            <div class="detail-avatar" aria-hidden="true">
              {selectedSource.repo.split("/").at(-1)?.slice(0, 1).toUpperCase() ?? "A"}
              {#if selectedSource.iconUrl}
                <img src={selectedSource.iconUrl} alt="" onerror={(event) => event.currentTarget.setAttribute("hidden", "")} />
              {/if}
            </div>
            <div class="detail-name">
              <h1 id="detail-title">{selectedSource.repo.split("/").at(-1)}</h1>
              <span>{t("library.byAuthor", { author: selectedSource.repo.split("/").slice(0, -1).join("/") })}</span>
            </div>
          </div>

          <section class="detail-card release-card" aria-label={t("detail.latestRelease")}>
            <div class="detail-release">
              <div class="detail-section-label">{t("detail.latestRelease")}</div>
              <h2>{selectedSource.version || t("cards.releaseNotChecked")}</h2>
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
            </div>
            <div class="installed-version-actions">
            {#if selectedSource.version && selectedSource.version !== t("cards.unversionedRelease") && !installedVersionIsCurrent(selectedSource)}
              <button class="mark-current-button" type="button" onclick={() => markUpToDate(selectedSource)}>
                {t("actions.markUpToDate")}
              </button>
            {/if}
              <button class="mark-current-button" type="button" onclick={() => openInstalledVersionEditor(selectedSource)}>
                {selectedSource.installedVersionSource === "manual" ? t("actions.editSavedVersion") : t("actions.setInstalledVersion")}
              </button>
              {#if selectedSource.installedVersionSource === "manual"}
                <button class="mark-current-button" type="button" onclick={() => clearManualInstalledVersion(selectedSource)}>{t("actions.clearSavedVersion")}</button>
              {/if}
            </div>
            {#if installedVersionEditorOpenFor === selectedSource.id}
              <div class="installed-version-editor">
                <label for="installed-version-input">{t("detail.installedVersion")}</label>
                <input id="installed-version-input" bind:value={installedVersionDraft} placeholder={t("detail.placeholderVersion")} />
                <div class="installed-version-editor-actions">
                  <button class="mark-current-button" type="button" onclick={() => saveManualInstalledVersion(selectedSource)} disabled={!installedVersionDraft.trim()}>{t("actions.saveVersion")}</button>
                  <button class="mark-current-button" type="button" onclick={() => (installedVersionEditorOpenFor = null)}>{t("actions.cancel")}</button>
                </div>
                <div class="installed-version-hint">{t("detail.setOlderVersionHint")}</div>
              </div>
            {/if}
            {#if (selectedSource.installedPath ?? selectedSource.downloadPath)}
              <button class="reopen-link" type="button" onclick={() => reopenDownloaded(selectedSource)}>{t("actions.reopenDownloaded")}</button>
            {/if}
          </section>
{#if selectedSource.version && selectedSource.version !== t("cards.unversionedRelease")}
            <section class="detail-card release-notes-card" aria-label={t("detail.releaseNotes")}>
              <div class="detail-section-label">{t("detail.releaseNotes")}</div>
              <div class="heading-actions" style="justify-content: space-between;">
                <h2>{t("detail.whatsNewIn", { version: selectedSource.version })}</h2>
                {#if releaseNotesTranslationEnabled}
                  <button class="icon-button release-translate-button" type="button" aria-label={translationIsShown ? t("detail.showOriginal") : t("detail.translateLocally")} data-tooltip={translationBusyKey === translationKey && translationProgress ? translationProgress : (translationIsShown ? t("detail.showOriginal") : t("detail.translateLocally"))} onclick={toggleLatestReleaseNotesTranslation} disabled={translationBusyKey !== null}>
                    {#if translationBusyKey === translationKey}
                      <svg class="spinning" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f" aria-hidden="true"><path d="M8.13,21.21Q6.3,20.43 4.94,19.06Q3.58,17.7 2.79,15.88T2,11.99T2.79,8.11T4.94,4.94T8.13,2.79T12,2q0.43,0 0.71,0.29T13,3q0,0.42-0.29,0.71T12,4Q8.68,4 6.34,6.34T4,12t2.34,5.66T12,20t5.66-2.34T20,12q0-0.43 0.29-0.71T21,11q0.43,0 0.71,0.29T22,12q0,2.05-0.79,3.88t-2.15,3.19t-3.17,2.15T12.01,22T8.13,21.21Z"/></svg>
                    {:else}
                      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f" aria-hidden="true"><path d="M11.9,22l4.55-12h2.1L23.1,22H21l-1.07-3.05H15.08L14,22H11.9ZM4,19L2.6,17.6l5.05-5.05q-0.88-0.88-1.59-2T4.75,8h2.1q0.5,0.97 1,1.7t1.2,1.45q0.82-0.82 1.71-2.31T12.1,6H1V4H8V2h2V4h7V6H14.1q-0.53,1.8-1.58,3.7t-2.07,2.9l2.4,2.45L12.1,17.1L9.05,13.98L4,19Zm11.7-1.8h3.6l-1.8-5.1l-1.8,5.1Z"/></svg>
                    {/if}
                  </button>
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
            <div class="verification-status" style={selectedSource.verificationStatus === "verified" || selectedSource.hashVerified === true ? "color: #1d9bf0;" : selectedSource.verificationStatus === "failed" || selectedSource.hashVerified === false ? "color: #e9254f;" : ""}>
              {t("cards.integrityStatus")}
              {#if selectedSource.verificationStatus === "verified" || selectedSource.hashVerified === true}
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="18px" width="18px" fill="currentColor" aria-hidden="true" style="vertical-align:middle;"><path d="M8.6,22.5L6.7,19.3L3.1,18.5l0.35-3.7L1,12L3.45,9.2L3.1,5.5L6.7,4.7L8.6,1.5L12,2.95L15.4,1.5l1.9,3.2l3.6,0.8L20.55,9.2L23,12l-2.45,2.8l0.35,3.7l-3.6,0.8l-1.9,3.2L12,21.05L8.6,22.5Zm0.85-2.55L12,18.85l2.6,1.1l1.4-2.4l2.75-0.65L18.5,14.1L20.35,12L18.5,9.85l0.25-2.8L16,6.45l-1.45-2.4L12,5.15L9.4,4.05L8,6.45L5.25,7.05L5.5,9.85L3.65,12L5.5,14.1L5.25,16.95L8,17.55l1.45,2.4ZM12,12Zm-1.05,3.55L16.6,9.9L15.2,8.45L10.95,12.7L8.8,10.6L7.4,12l3.55,3.55Z"/></svg>
              {:else if selectedSource.verificationStatus === "failed" || selectedSource.hashVerified === false}
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="18px" width="18px" fill="currentColor" aria-hidden="true" style="vertical-align:middle;"><path d="M14.65,11.85L16.6,9.9L15.2,8.45l-1.97,1.97l1.42,1.43Zm6.2,6.2l-2.2-2.2L18.5,14.1L20.35,12L18.5,9.85l0.25-2.8L16,6.45l-1.45-2.4L12,5.15L9.4,4.05L8.48,5.65L7,4.17L8.6,1.5L12,2.95L15.4,1.5l1.9,3.2l3.6,0.8L20.55,9.2L23,12l-2.45,2.8l0.3,3.25Zm-11.4,1.9L12,18.85l2.6,1.1l0.95-1.6l-3.7-3.7l-0.9,0.9L7.4,12l1.4-1.4l2.15,2.1l-0.53,0.53L5.35,8.15L5.5,9.85L3.65,12L5.5,14.1L5.25,16.95L8,17.55l1.45,2.4ZM8.6,22.5L6.7,19.3L3.1,18.5l0.35-3.7L1,12L3.45,9.2L3.15,5.95L1.4,4.2L2.8,2.8L21.2,21.2l-1.4,1.4L17,19.8l-1.6,2.7L12,21.05L8.6,22.5Zm4.63-12.08ZM9.6,12.4Z"/></svg>
              {:else if selectedSource.sha256}
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="18px" width="18px" fill="currentColor" aria-hidden="true" style="vertical-align:middle;"><path d="M8.06,13.06Q8.5,12.63 8.5,12T8.06,10.94T7,10.5T5.94,10.94T5.5,12t0.44,1.06T7,13.5t1.06-0.44Zm5,0Q13.5,12.63 13.5,12t-0.44-1.06T12,10.5t-1.06,0.44T10.5,12t0.44,1.06T12,13.5t1.06-0.44Zm5,0Q18.5,12.63 18.5,12t-0.44-1.06T17,10.5t-1.06,0.44T15.5,12t0.44,1.06T17,13.5t1.06-0.44ZM12,22q-2.07,0-3.9-0.79q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22Zm0-2q3.35,0 5.68-2.32T20,12T17.68,6.32T12,4T6.33,6.32T4,12t2.33,5.68T12,20Zm0-8Z"/></svg>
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
            <button class="mark-current-button" type="button" title={t("actions.verifyChecksum")} disabled={verifying !== null} style={verifying !== null ? "opacity:0.6;pointer-events:none;cursor:not-allowed;" : ""} onclick={() => verifySource(selectedSource)}>
              {verifying === selectedSource.id ? t("actions.verifying") : t("actions.verifyChecksum")}
            </button>
            {/if}
          </section>
          <section class="detail-card source-card" aria-label={t("detail.sourceDetails")}>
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
                      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="#1f1f1f" aria-hidden="true"><path d="M8,19V5l11,7L8,19Zm2-7Zm0,3.35L15.25,12L10,8.65v6.7Z"/></svg>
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
                      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="#1f1f1f" aria-hidden="true"><path d="M13,19V5h6V19H13ZM5,19V5h6V19H5Zm10-2h2V7H15V17ZM7,17H9V7H7V17ZM7,7V17V7Zm8,0V17V7Z"/></svg>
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
                    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="#b00020" aria-hidden="true"><path d="M8,8v8V8ZM6,18V6H18V18H6Zm2-2h8V8H8v8Z"/></svg>
                    {t("actions.cancel")}
                  </Button>
                </div>
              {:else if isInstalled(selectedSource) && !hasUpdate(selectedSource)}
                <Button class="detail-download" variant="text" type="button" onclick={() => void launchInstalledApp(selectedSource)} disabled={launchingApp === selectedSource.id || operationInFlight(selectedSource)}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" aria-hidden="true"><path d="M5,21q-0.83,0-1.41-0.59T3,19V5Q3,4.17 3.59,3.59T5,3h7V5H5V19H19V12h2v7q0,0.82-0.59,1.41T19,21H5Zm4.7-5.3L8.3,14.3L17.6,5H14V3h7v7H19V6.4L9.7,15.7Z"/></svg>
                  {t("actions.open")}
                </Button>
              {:else}
                <Button class="detail-download" variant="text" type="button" onclick={() => downloadAndOpen(selectedSource)} disabled={downloading !== null || uninstalling !== null}>
                  <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M480-320 280-520l56-58 104 104v-326h80v326l104-104 56 58-200 200ZM240-160q-33 0-56.5-23.5T160-240v-120h80v120h480v-120h80v120q0 33-23.5 56.5T720-160H240Z"/></svg>
                  {t("actions.downloadAsset")}
                </Button>
              {/if}
            {/if}
          </section>

          <div class="detail-actions">
            <button class="detail-icon-button" type="button" aria-label={t("dialogs.editAppAria", { name: selectedSource.repo })} data-tooltip={t("dialogs.editApp")} onclick={() => editSource(selectedSource)} disabled={checking.includes(selectedSource.id) || operationInFlight(selectedSource)}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" class="detail-icon-filled" aria-hidden="true"><path d="M200-200h57l391-391-57-57-391 391v57Zm-80 80v-170l528-527q12-11 26.5-17t30.5-6q16 0 31 6t26 18l55 56q12 11 17.5 26t5.5 30q0 16-5.5 30.5T817-647L290-120H120Zm640-584-56-56 56 56Zm-141 85-28-29 57 57-29-28Z"/></svg>
            </button>
            <button class="detail-icon-button" type="button" aria-label={t("cards.checkAgain")} data-tooltip={t("cards.checkAgain")} onclick={() => refreshSource(selectedSource)} disabled={checking.includes(selectedSource.id)}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" class="detail-icon-filled" class:spinning={checking.includes(selectedSource.id)} aria-hidden="true"><path d="M204-318q-22-38-33-78t-11-82q0-134 93-228t227-94h7l-64-64 56-56 160 160-160 160-56-56 64-64h-7q-100 0-170 70.5T240-478q0 26 6 51t18 49l-60 60ZM481-40 321-200l160-160 56 56-64 64h7q100 0 170-70.5T720-482q0-26-6-51t-18-49l60-60q22 38 33 78t11 82q0 134-93 228t-227 94h-7l64 64-56 56Z"/></svg>
            </button>
            {#if isInstalled(selectedSource)}
              <button class="detail-icon-button" type="button" aria-label={t("dialogs.openAppAria", { name: selectedSource.repo })} data-tooltip={t("dialogs.openApp")} onclick={() => void launchInstalledApp(selectedSource)} disabled={launchingApp === selectedSource.id || operationInFlight(selectedSource)}>
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" class="detail-icon-filled" aria-hidden="true"><path d="M5,21q-0.83,0-1.41-0.59T3,19V5Q3,4.17 3.59,3.59T5,3h7V5H5V19H19V12h2v7q0,0.82-0.59,1.41T19,21H5Zm4.7-5.3L8.3,14.3L17.6,5H14V3h7v7H19V6.4L9.7,15.7Z"/></svg>
              </button>
            {/if}
            <button class="detail-icon-button" type="button" aria-label={selectedSource.disabled === true ? t("detail.enableApp") : t("detail.disableApp")} data-tooltip={selectedSource.disabled === true ? t("detail.enableApp") : t("detail.disableApp")} onclick={() => setSourceDisabled(selectedSource, selectedSource.disabled !== true)}>
              {#if selectedSource.disabled === true}
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" class="detail-icon-filled" aria-hidden="true"><path d="M8,19V5l11,7L8,19Zm2-7Zm0,3.35L15.25,12L10,8.65v6.7Z"/></svg>
              {:else}
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" class="detail-icon-filled" aria-hidden="true"><path d="M8.1,21.21q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22q-2.07,0-3.9-0.79ZM12,20q1.35,0 2.6-0.44t2.3-1.26L5.7,7.1Q4.88,8.15 4.44,9.4T4,12q0,3.35 2.33,5.68T12,20Zm6.3-3.1q0.82-1.05 1.26-2.3T20,12q0-3.35-2.32-5.68T12,4Q10.65,4 9.4,4.44T7.1,5.7L18.3,16.9ZM12,12Z"/></svg>
              {/if}
            </button>
            <button class="detail-icon-button" type="button" aria-label={t("dialogs.removeAppAria", { name: selectedSource.repo })} data-tooltip={t("dialogs.removeApp")} onclick={async () => { if (await removeSource(selectedSource)) selectedSourceId = null; }}>
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" class="detail-icon-filled" aria-hidden="true"><path d="M280-120q-33 0-56.5-23.5T200-200v-520h-40v-80h200v-40h240v40h200v80h-40v520q0 33-23.5 56.5T680-120H280Zm400-600H280v520h400v-520ZM360-280h80v-360h-80v360Zm160 0h80v-360h-80v360ZM280-720v520-520Z"/></svg>
            </button>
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
        </section>
      {:else}
      <div class="page-heading">
        <div>
          <h1>{t("navigation.apps")}</h1>
        </div>
        <div class="heading-actions">
          {#if eligibleUpdateCount > 0 || updateAllInProgress}
            <Button class="primary-button" variant="unelevated" type="button" onclick={updateAllApps} disabled={updateAllInProgress || checking.length > 0 || !sources.length}>
              {updateAllInProgress ? t("updateAll.updatingAll") : t("updateAll.updateAllCount", { count: eligibleUpdateCount })}
            </Button>
          {/if}
          <Button
            class="icon-button refresh-button"
            variant="text"
            type="button"
aria-label={t("dialogs.checkForUpdates")}
            data-tooltip={t("dialogs.checkForUpdates")}
            onclick={refreshAll}
            disabled={!sources.length || checking.length > 0}
          >
            <svg class:spinning={checking.length > 0} xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M204-318q-22-38-33-78t-11-82q0-134 93-228t227-94h7l-64-64 56-56 160 160-160 160-56-56 64-64h-7q-100 0-170 70.5T240-478q0 26 6 51t18 49l-60 60ZM481-40 321-200l160-160 56 56-64 64h7q100 0 170-70.5T720-482q0-26-6-51t-18-49l60-60q22 38 33 78t11 82q0 134-93 228t-227 94h-7l64 64-56 56Z"/></svg>
          </Button>
          <a class="settings-button" href="/settings" aria-label={t("cards.settings")} data-tooltip={t("cards.settings")}>
            <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="m370-80-16-128q-13-5-24.5-12T307-235l-119 50L78-375l103-78q-1-7-1-13.5v-27q0-6.5 1-13.5L78-585l110-190 119 50q11-8 23-15t24-12l16-128h220l16 128q13 5 24.5 12t22.5 15l119-50 110 190-103 78q1 7 1 13.5v27q0 6.5-2 13.5l103 78-110 190-118-50q-11 8-23 15t-24 12L590-80H370Zm70-80h79l14-106q31-8 57.5-23.5T639-327l99 41 39-68-86-65q5-14 7-29.5t2-31.5q0-16-2-31.5t-7-29.5l86-65-39-68-99 42q-22-23-48.5-38.5T533-694l-13-106h-79l-14 106q-31 8-57.5 23.5T321-633l-99-41-39 68 86 64q-5 15-7 30t-2 32q0 16 2 31t7 30l-86 65 39 68 99-42q22 23 48.5 38.5T427-266l13 106Zm42-180q58 0 99-41t41-99q0-58-41-99t-99-41q-59 0-99.5 41T342-480q0 58 40.5 99t99.5 41Zm-2-140Z"/></svg>
          </a>
          <Button class="primary-button add-button" variant="unelevated" type="button" onclick={() => {
            if (selectionMode) {
              showActionsSheet = true;
            } else {
              editingSourceId = null;
              sourceAppIdentifier = "";
              sourceExtension = "";
              sourceArchitecture = "auto";
              sourceAssetPattern = "";
              sourceAssetPatternMode = "regex";
              patternPreviewAssets = null;
              patternPreviewError = "";
              sourceUrl = "";
              editUpdateChannel = "stable";
              editSkippedVersion = "";
              editIgnoredUntil = "";
              editIgnoreIndefinitely = false;
              editIgnoreDays = "";
              showAddSection = true;
            }
          }}>
            {#if selectionMode}
              <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" aria-hidden="true"><path d="M12,20q-0.82,0-1.41-0.59T10,18t0.59-1.41T12,16t1.41,0.59Q14,17.18 14,18t-0.59,1.41T12,20Zm0-6q-0.82,0-1.41-0.59T10,12t0.59-1.41T12,10t1.41,0.59Q14,11.18 14,12t-0.59,1.41T12,14Zm0-6q-0.82,0-1.41-0.59T10,6t0.59-1.41T12,4t1.41,0.59Q14,5.18 14,6T13.41,7.41T12,8Z"/></svg>
            {:else}
              <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M440-440H200v-80h240v-240h80v240h240v80H520v240h-80v-240Z"/></svg>
            {/if}
            {selectionMode ? t("cards.actions") : t("actions.add")}
          </Button>
        </div>
      </div>

      <div class="summary-row">
        <div class="summary-card">
          <span class="summary-icon purple">
            <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="4" y="4" width="6" height="6" rx="1.5"></rect><rect x="14" y="4" width="6" height="6" rx="1.5"></rect><rect x="4" y="14" width="6" height="6" rx="1.5"></rect><rect x="14" y="14" width="6" height="6" rx="1.5"></rect></svg>
          </span>
          <div><span class="summary-label">{t("library.inYourLibrary")}</span><strong>{sources.length}</strong></div>
        </div>
        <div class="summary-card">
          <span class="summary-icon green">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m5 12 4 4L19 6"></path></svg>
          </span>
          <div><span class="summary-label">{t("library.withReleaseDetected")}</span><strong>{sources.filter((source) => source.assetUrl).length}</strong></div>
        </div>
        <div class="summary-card platform-summary">
          <span class="summary-icon blue">
            <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="13" rx="2"></rect><path d="M8 21h8M12 17v4"></path></svg>
          </span>
          <div><span class="summary-label">{t("library.installersFor", { platform: platformName })}</span></div>
        </div>
      </div>

      <div class="list-heading">
        <div class="list-heading-title"><h2>{t("library.yourLibrary")}</h2><span class="list-count">{selectionMode ? t("library.selectedCount", { count: selectedAppIds.size }) : t("library.appCount", { count: visibleSources.length })}</span></div>
        <div class="search-and-controls">
          <div class="search-box">
            <label class="search-input">
              <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7"></circle><path d="m20 20-4-4"></path></svg>
              <input bind:value={filter} placeholder={t("library.search")} aria-label={t("library.search")} />
            </label>
            <div class="control-buttons">
              {#if selectedAppIds.size > 0}
                <Button class="icon-button" variant="text" type="button" aria-label={t("menus.clearSelection")} data-tooltip={t("menus.clearSelection")} onclick={clearSelection}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M19.78,22.6L14.18,17H7V9.82L1.4,4.22L2.8,2.8L21.2,21.2l-1.43,1.4ZM9,15h3.18L9,11.83V15Zm8-0.83l-2-2V9H11.83l-2-2H17v7.17ZM5,19v2q-0.83,0-1.41-0.59T3,19H5ZM3,17V15H5v2H3Zm0-4V11H5v2H3ZM3,9V7H5V9H3ZM7,21V19H9v2H7ZM7,5V3H9V5H7Zm4,16V19h2v2H11ZM11,5V3h2V5H11Zm4,16V19h2v2H15ZM15,5V3h2V5H15Zm4,12V15h2v2H19Zm0-4V11h2v2H19Zm0-4V7h2V9H19Zm0-4V3q0.83,0 1.41,0.59T21,5H19Z"/></svg>
                </Button>
              {:else}
                <Button class="icon-button" variant="text" type="button" aria-label={t("menus.selectAll")} data-tooltip={t("menus.selectAll")} onclick={selectAll}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M7,17V7H17V17H7Zm2-2h6V9H9v6ZM5,19v2q-0.83,0-1.41-0.59T3,19H5ZM3,17V15H5v2H3Zm0-4V11H5v2H3ZM3,9V7H5V9H3ZM5,5H3Q3,4.17 3.59,3.59T5,3V5ZM7,21V19H9v2H7ZM7,5V3H9V5H7Zm4,16V19h2v2H11ZM11,5V3h2V5H11Zm4,16V19h2v2H15ZM15,5V3h2V5H15Zm4,16V19h2q0,0.82-0.59,1.41T19,21Zm0-4V15h2v2H19Zm0-4V11h2v2H19Zm0-4V7h2V9H19Zm0-4V3q0.83,0 1.41,0.59T21,5H19Z"/></svg>
                </Button>
              {/if}
              <span class="control-count">{sources.length}</span>
              <div class="views-menu">
                <button type="button" class="icon-button" aria-label={t("menus.sort")} data-tooltip={t("menus.sort")} aria-expanded={showSortMenu} onclick={() => (showSortMenu = !showSortMenu)}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M3,18V16H9v2H3Zm0-5V11H15v2H3ZM3,8V6H21V8H3Z"/></svg>
                </button>
                {#if showSortMenu}
                  <button class="menu-overlay" type="button" aria-label={t("menus.closeSortMenu")} onclick={() => (showSortMenu = false)}></button>
                  <div class="views-menu-panel">
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.sortBy")}</span>
                      {#each sortOptions as option (option.value)}
                        <button type="button" class:active={sortBy === option.value} aria-pressed={sortBy === option.value} onclick={() => setSortBy(option.value)}>{option.label}</button>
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
                {/if}
              </div>
              <div class="views-menu">
                <button type="button" class="icon-button" aria-label={t("menus.viewsAndFilters")} data-tooltip={t("menus.viewsAndFilters")} onclick={() => (showViewsMenu = !showViewsMenu)}>
                  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f" aria-hidden="true"><path d="M10,18V16h4v2H10ZM6,13V11H18v2H6ZM3,8V6H21V8H3Z"/></svg>
                </button>
                {#if showViewsMenu}
                  <button class="menu-overlay" type="button" aria-label={t("menus.closeViewsMenu")} onclick={() => (showViewsMenu = false)}></button>
                  <div class="views-menu-panel">
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.views")}</span>
                      <div class="segmented" role="group" aria-label={t("menus.viewsLabel")}>
                        <button type="button" class:active={primaryView === "all"} aria-pressed={primaryView === "all"} onclick={() => { setPrimaryView("all"); }}>{t("menus.all", { count: sources.length })}</button>
                        <button type="button" class:active={primaryView === "ignored"} aria-pressed={primaryView === "ignored"} onclick={() => { setPrimaryView("ignored"); }}>{t("menus.ignored", { count: sources.filter((s) => isIgnored(s)).length })}</button>
                      </div>
                    </div>
                    <div class="menu-section">
                      <span class="menu-section-title">{t("menus.filters")}</span>
                      <label><input type="checkbox" bind:checked={filterIntelOnly} /><span class="filter-name">{t("menus.intelOnly")}</span><span class="filter-count">{sources.filter((s) => isIntelOnlySource(s)).length}</span></label>
                      <label><input type="checkbox" bind:checked={filterDiscontinued} /><span class="filter-name">{t("menus.discontinued")}</span><span class="filter-count">{sources.filter((s) => isDiscontinuedSource(s)).length}</span></label>
                      <label><input type="checkbox" bind:checked={filterCheckFailures} /><span class="filter-name">{t("menus.checkFailures")}</span><span class="filter-count">{sources.filter((s) => hasCheckFailure(s)).length}</span></label>
                      <label><input type="checkbox" bind:checked={filterFavorites} /><span class="filter-name">{t("menus.favorites")}</span><span class="filter-count">{favoriteIds.size}</span></label>
                      <label><input type="checkbox" bind:checked={filterRecent} /><span class="filter-name">{t("menus.recent")}</span><span class="filter-count">{sources.filter((s) => isRecentSource(s, { now: new Date() })).length}</span></label>
                    </div>
                  </div>
                {/if}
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
          <p>{t("library.emptyState")}</p>
        </div>
      {:else if !visibleSources.length}
        <div class="empty-filter">{t("library.emptyFilter", { filter })}</div>
      {:else}
        <div class="app-list">
          {#each visibleSources as source (source.id)}
            {@const sourceError = source.error}
            {@const isSelectedSource = selectionMode && isSelected(source.id)}
            <Card variant="outlined" role="button" tabindex={0} aria-label={selectionMode ? t("library.toggleSelectionFor", { name: source.repo.split("/").at(-1) }) : t("library.openDetailsFor", { name: source.repo.split("/").at(-1) })} class={`app-card${isSelectedSource ? " app-card--selected" : ""}${isPinned(source.id) ? " app-card--pinned" : ""}${source.disabled === true ? " app-card--disabled" : ""}`} onclick={() => selectionMode ? toggleSelection(source.id) : (selectedSourceId = source.id)} onkeydown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); if (selectionMode) toggleSelection(source.id); else selectedSourceId = source.id; } }}>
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
                        onclick={(event) => event.stopPropagation()}
                        aria-label={t("errors.showUpdateErrorFor", { name: appNameFor(source), error: sourceError })}
                        aria-describedby={`source-error-${source.id}`}
                        aria-haspopup="dialog"
                      ></button>
                      <span class="avatar-error-tooltip" id={`source-error-${source.id}`} role="dialog" aria-label={t("errors.updateCheckError", { error: sourceError })}>
                        <strong>{t("errors.updateCheckError", { error: sourceError })}</strong>
                        <span class="avatar-error-message">{sourceError}</span>
                        <button class="avatar-error-copy" type="button" onclick={(event) => { event.stopPropagation(); copySourceError(sourceError); }}>{t("actions.copy")}</button>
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
                      {#if hasUpdate(source)}<span class="update-badge">{t("library.updateAvailable")}</span>{/if}
                      {#if source.disabled === true}
                        <span class="update-badge" style="background:#9e9e9e;">{t("library.disabled")}</span>
                      {:else}
                        {#if source.ignoreIndefinitely || source.ignoredUntil}<span class="update-badge" style="background:#9e9e9e;">{t("library.ignored")}</span>{/if}
                        {#if source.skippedVersion}<span class="update-badge" style="background:#ff9800;">{t("library.skippedVersion", { version: source.skippedVersion })}</span>{/if}
                      {/if}
                      {#if appCategories[source.id]?.length}
                        <span class="category-badges">
                          {#each appCategories[source.id] as cat}
                            <span class="category-badge">{cat}</span>
                          {/each}
                        </span>
                      {/if}
                    </span>
                    <span class="repo-link">{t("library.byAuthor", { author: source.repo.split("/").slice(0, -1).join("/") })}</span>
                  </span>
                  <span class="release-summary">
                    {#if source.version}<span class="release-version">{source.version}</span>{/if}
                    <span class="release-date" title={t("library.releaseDate")}>{releaseDateLabel(source.releaseDate)}</span>
                  </span>
                </div>
                {#if isInstalled(source)}
                  <button
                    class="app-launch-button"
                    type="button"
                    aria-label={t("dialogs.openAppAria", { name: appNameFor(source) })}
                    data-tooltip={t("dialogs.openApp")}
                    disabled={launchingApp === source.id || operationInFlight(source)}
                    onclick={(event) => {
                      event.stopPropagation();
                      void launchInstalledApp(source);
                    }}
                    onkeydown={(event) => event.stopPropagation()}
                  >
                    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" aria-hidden="true"><path d="M5,21q-0.83,0-1.41-0.59T3,19V5Q3,4.17 3.59,3.59T5,3h7V5H5V19H19V12h2v7q0,0.82-0.59,1.41T19,21H5Zm4.7-5.3L8.3,14.3L17.6,5H14V3h7v7H19V6.4L9.7,15.7Z"/></svg>
                  </button>
                {/if}
              </article>
            </Card>
          {/each}
        </div>
      {/if}
      {/if}
    </section>
  </main>

  {#if showFilterSheet}
    <button class="bottom-sheet-overlay" onclick={closeFilterSheet} aria-label={t("dialogs.closeFilterSheet")}></button>
    <section class="bottom-sheet filter-sheet" aria-labelledby="filter-title">
      <div class="sheet-header">
        <h2 id="filter-title">{t("dialogs.filterApps")}</h2>
        <button class="close-button" type="button" onclick={closeFilterSheet} aria-label={t("dialogs.closeFilter")} data-tooltip={t("actions.close")}>
          <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="m256-200-56-56 224-224-224-224 56-56 224 224 224-224 56 56-224 224 224 224-56 56-224-224-224 224Z"/></svg>
        </button>
      </div>
      <div class="sheet-content">
        <div class="filter-section">
          <h3>{t("filters.searchBy")}</h3>
          <label class="filter-field">
            <span class="filter-label">{t("filters.appName")}</span>
            <input bind:value={filterName} placeholder={t("filters.byName")} type="text" />
          </label>
          <label class="filter-field">
            <span class="filter-label">{t("filters.author")}</span>
            <input bind:value={filterAuthor} placeholder={t("filters.byAuthor")} type="text" />
          </label>
          <label class="filter-field">
            <span class="filter-label">{t("filters.appId")}</span>
            <input bind:value={filterAppId} placeholder={t("filters.byAppId")} type="text" />
          </label>
        </div>
        <div class="filter-section">
          <h3>{t("filters.status")}</h3>
          <label class="filter-toggle">
            <input type="checkbox" bind:value={filterUpdatedOnly} />
            <span>{t("filters.updatedApps")}</span>
          </label>
          <label class="filter-toggle">
            <input type="checkbox" bind:value={filterNotInstalledOnly} />
            <span>{t("filters.notInstalled")}</span>
          </label>
        </div>
        <div class="filter-section">
          <h3>{t("filters.filterBySource")}</h3>
          <label class="filter-field">
            <span class="filter-label">{t("filters.source")}</span>
            <select bind:value={filterSource}>
              <option value="">{t("filters.allSources")}</option>
              {#each allSources as src}
                <option value={src}>{src}</option>
              {/each}
            </select>
          </label>
        </div>
        <div class="filter-section">
          <h3>{t("filters.categoryTag")}</h3>
          <label class="filter-field">
            <span class="filter-label">{t("filters.category")}</span>
            <select bind:value={filterCategory}>
              <option value="">{t("filters.allCategories")}</option>
              {#each allCategories as cat}
                <option value={cat}>{cat}</option>
              {/each}
            </select>
          </label>
          <div class="category-chips">
            {#each allCategories as cat}
              <button class="category-chip" class:active={filterCategory === cat} type="button" onclick={() => { filterCategory = filterCategory === cat ? "" : cat; }}>
                {cat}
              </button>
            {/each}
          </div>
        </div>
      </div>
      <div class="sheet-actions">
        <button class="secondary-button" type="button" onclick={clearFilters}>{t("actions.cancel")}</button>
        <Button class="primary-button" variant="unelevated" type="button" onclick={applyFilters}>{t("dialogs.continue")}</Button>
      </div>
    </section>
  {/if}

{#if showActionsSheet && selectionMode && selectedAppIds.size > 0}
    <button class="bottom-sheet-overlay" onclick={() => { showActionsSheet = false; }} aria-label={t("dialogs.closeActionsSheet")}></button>
    <section class="bottom-sheet actions-sheet" aria-labelledby="actions-title">
      <div class="sheet-header">
        <h2 id="actions-title">{t("dialogs.actionsTitle", { count: selectedAppIds.size })}</h2>
        <button class="close-button" type="button" onclick={() => { showActionsSheet = false; }} aria-label={t("dialogs.closeActions")} data-tooltip={t("actions.close")}>
          <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="m256-200-56-56 224-224-224-224 56-56 224 224 224-224 56 56-224 224 224 224-56 56-224-224-224 224Z"/></svg>
        </button>
      </div>
      <div class="sheet-content">
        <div class="action-list">
          <button class="action-item destructive" type="button" onclick={batchDelete}>
            <svg xmlns="http://www.w3.org/2000/svg" height="20px" viewBox="0 -960 960 960" width="20px" fill="currentColor" aria-hidden="true"><path d="M280-120q-33 0-56.5-23.5T200-200v-520h-40v-80h200v-40h240v40h200v80h-40v520q0 33-23.5 56.5T680-120H280Zm400-600H280v520h400v-520ZM360-280h80v-360h-80v360Zm160 0h80v-360h-80v360ZM280-720v520-520Z"/></svg>
            <span>{t("cards.delete")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchCheckRelease}>
            <svg xmlns="http://www.w3.org/2000/svg" height="20px" viewBox="0 -960 960 960" width="20px" fill="currentColor" aria-hidden="true"><path d="M204-318q-22-38-33-78t-11-82q0-134 93-228t227-94h7l-64-64 56-56 160 160-160 160-56-56 64-64h-7q-100 0-170 70.5T240-478q0 26 6 51t18 49l-60 60ZM481-40 321-200l160-160 56 56-64 64h7q100 0 170-70.5T720-482q0-26-6-51t-18-49l60-60q22 38 33 78t11 82q0 134-93 228t-227 94h-7l64 64-56 56Z"/></svg>
            <span>{t("cards.recheckRelease")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchInstallOrUpdate}>
            <svg xmlns="http://www.w3.org/2000/svg" height="20px" viewBox="0 -960 960 960" width="20px" fill="currentColor" aria-hidden="true"><path d="M480-320 280-520l56-58 104 104v-326h80v326l104-104 56 58-200 200ZM240-160q-33 0-56.5-23.5T160-240v-120h80v120h480v-120h80v120q0 33-23.5 56.5T720-160H240Z"/></svg>
            <span>{t("cards.installOrUpdate")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchPin}>
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M16,12l2,2v2H13v6l-1,1l-1-1V16H6V14l2-2V5H7V3H17V5H16v7ZM8.85,14h6.3L14,12.85V5H10v7.85L8.85,14ZM12,14Z"/></svg>
            <span>{t("cards.pinToTop")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchUnpin}>
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M17,3V5H16v8.17l-2-2V5H10V7.18L7.83,5L7,4.17V3H17ZM12,23l-1-1V16H6V14l2-2V10.85L1.4,4.2L2.8,2.8L21.2,21.2l-1.45,1.4L13.15,16H13v6l-1,1ZM8.85,14h2.3l-1.1-1.1L10,12.85L8.85,14ZM12,9.17ZM10.05,12.9Z"/></svg>
            <span>{t("cards.unpin")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchFavorite}>
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M11,11.48ZM11,21L7.83,18.15q-1.8-1.63-3.09-2.9t-2.12-2.4T1.39,10.68Q1,9.63 1,8.48Q1,6.13 2.58,4.56T6.5,3Q7.8,3 8.98,3.55T11,5.1q0.85-1 2.03-1.55T15.5,3q2.03,0 3.4,1.14T20.78,7q0,0-0.34,0T19.71,7T18.99,7T18.65,7Q18.2,6 17.33,5.5T15.5,5q-1.27,0-2.2,0.69T11.58,7.5H10.43Q9.65,6.38 8.66,5.69Q7.68,5 6.5,5Q5.08,5 4.04,5.99Q3,6.97 3,8.48Q3,9.3 3.35,10.15T4.6,12.11q0.9,1.11 2.45,2.6T11,18.3q0.65-0.57 1.53-1.32t1.4-1.32t1.4-1.25q0,0 0.22,0.22q0.22,0.23 0.49,0.49t0.49,0.49t0.23,0.22q-0.55,0.5-1.4,1.24t-1.5,1.31L11,21Zm7-4V14H15V12h3V9h2v3h3v2H20v3H18Z"/></svg>
            <span>{t("cards.markFavorite")}</span>
          </button>
          <button class="action-item" type="button" onclick={batchUnfavorite}>
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="20px" width="20px" fill="currentColor" aria-hidden="true"><path d="M11,11.48ZM11,21L7.83,18.15q-1.8-1.63-3.09-2.9t-2.12-2.4T1.39,10.68Q1,9.63 1,8.48Q1,6.13 2.58,4.56T6.5,3Q7.8,3 8.98,3.55T11,5.1q0.85-1 2.03-1.55T15.5,3q2.1,0 3.83,1.47t1.72,4q0,0.35-0.05,0.74T20.85,10q0,0-0.34,0t-0.73,0t-0.73,0q-0.34,0-0.34,0q0.13-0.45 0.2-0.85T19,8.4q0-1.88-1.25-2.64T15.5,5q-1.27,0-2.2,0.69T11.58,7.5H10.43Q9.65,6.38 8.66,5.69Q7.68,5 6.5,5Q5.08,5 4.04,5.99Q3,6.97 3,8.48Q3,6.97 3,8.48Q3,9.3 3.35,10.15T4.6,12.11q0.9,1.11 2.45,2.6T11,18.3q0.65-0.57 1.53-1.32t1.4-1.32t1.4-1.25q0,0 0.22,0.22q0.22,0.23 0.49,0.49t0.49,0.49t0.23,0.22q-0.55,0.5-1.4,1.24t-1.5,1.31L11,21Zm4-7V12h8v2H15Z"/></svg>
            <span>{t("cards.removeFavorite")}</span>
          </button>
        </div>
      </div>
    </section>
  {/if}

  <Dialog bind:open={removeConfirmOpen} onSMUIDialogClosed={() => resolveConfirm(false)} aria-labelledby="remove-confirm-title" aria-describedby="remove-confirm-content">
    <DialogTitle id="remove-confirm-title">{t("dialogs.removeConfirmTitle", { name: removeConfirmTitle })}</DialogTitle>
    <DialogContent id="remove-confirm-content">{t("dialogs.removeConfirmMessage", { name: removeConfirmMessage })}</DialogContent>
    <DialogActions>
      <Button onclick={() => resolveConfirm(false)} variant="unelevated">{t("actions.cancel")}</Button>
      <Button onclick={() => resolveConfirm(true)} variant="unelevated" class="destructive-button">{t(removeConfirmActionLabel)}</Button>
    </DialogActions>
  </Dialog>

</div>

<style>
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
  :global(*) { box-sizing: border-box; }
  :global(body) {
    margin: 0;
    color: #20212a;
    background: #f8f8fb;
    font-family: "Roboto", "Segoe UI", sans-serif;
    font-size: 14px;
    -webkit-font-smoothing: antialiased;
  }
  :global(button), :global(input) { font: inherit; }
  :global(button) { color: inherit; }
  .app-shell { min-height: 100vh; }
  .sidebar {
    position: fixed; inset: 0 auto 0 0; z-index: 2; display: flex; width: 244px; flex-direction: column;
    padding: 29px 16px 19px; background: #fff; border-right: 1px solid #ececf2;
  }
  .brand { display: flex; align-items: center; gap: 11px; padding: 0 11px; color: #252332; text-decoration: none; font-size: 20px; font-weight: 760; letter-spacing: -1px; }
  .brand-logo { display: block; width: 27px; height: 27px; flex: 0 0 auto; border-radius: 8px; }
  .sidebar-label { margin: 49px 11px 12px; color: #9695a3; font-size: 10px; font-weight: 700; letter-spacing: 1.1px; text-transform: uppercase; }
  .nav-item { display: flex; width: 100%; align-items: center; gap: 12px; padding: 11px 12px; border: 0; border-radius: 8px; background: transparent; color: #6b6a78; text-align: left; cursor: default; }
  .nav-item.active { color: #6148d5; background: #f2efff; font-weight: 650; }
  .nav-item svg, .summary-icon svg, .search-box svg, :global(.icon-button svg), :global(.primary-button svg) { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
  .nav-count { margin-left: auto; color: #888692; font-size: 12px; }
  .sidebar-bottom { margin-top: auto; }
  .system-card { display: flex; align-items: center; gap: 10px; padding: 12px 11px; border: 1px solid #eeedf3; border-radius: 9px; }
  .system-dot { width: 8px; height: 8px; flex: 0 0 auto; border-radius: 50%; background: #50bb88; box-shadow: 0 0 0 3px #e4f6ed; }
  .system-card div { display: grid; gap: 4px; min-width: 0; }
  .system-label { color: #92919d; font-size: 11px; }
  .system-card strong { overflow: hidden; color: #42414f; font-size: 11px; font-weight: 650; text-overflow: ellipsis; white-space: nowrap; }
  .sidebar-version { display: block; padding: 17px 11px 0; color: #b0afba; font-size: 9px; font-weight: 650; letter-spacing: 1px; }
  .main-content { min-height: 100vh; margin-left: 244px; }
  .topbar { position: sticky; top: 0; z-index: 1; display: flex; height: 65px; align-items: center; justify-content: space-between; padding: 0 48px; border-bottom: 1px solid #ececf2; background: rgb(255 255 255 / 88%); backdrop-filter: blur(12px); }
  .sync-indicator { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-radius: 20px; background: #f8f7fb; border: 1px solid #e9e7f1; font-size: 12px; color: #6b6a78; font-weight: 500; white-space: nowrap; }
  .sync-indicator.checking { background: #f0e7ff; border-color: #d8c7ff; color: #6148d5; }
  .sync-dot { width: 8px; height: 8px; flex: 0 0 auto; border-radius: 50%; background: #9E9E9E; box-shadow: 0 0 0 3px color-mix(in srgb, #9E9E9E 25%, transparent); }
  .sync-indicator.checking .sync-dot { background: #2196F3; animation: sync-pulse 2s ease-in-out infinite; box-shadow: 0 0 0 3px color-mix(in srgb, #2196F3 30%, transparent); }
  .sync-label { font-size: 12px; font-weight: 500; }
  .sync-button { display: grid; width: 40px; height: 40px; place-items: center; border: 0; border-radius: 50%; background: transparent; color: #6b6a78; cursor: pointer; transition: background .16s ease, color .16s ease; }
  .sync-button:hover { background: #f2efff; color: #6148d5; }
  .sync-button:disabled { opacity: .5; cursor: wait; }
  .sync-button svg { width: 21px; height: 21px; fill: currentColor; stroke: none; }
  @keyframes sync-pulse { 0%, 100% { opacity: 1; } 50% { opacity: .4; } }
  .content { width: min(1120px, 100%); margin: 0 auto; padding: 39px 48px 54px; }
  .page-heading { display: flex; align-items: center; justify-content: space-between; gap: 24px; }
  .heading-actions { display: flex; align-items: center; gap: 8px; }
  .settings-button { display: grid; width: 40px; height: 40px; place-items: center; border: 0; border-radius: 50%; background: transparent; color: var(--accent); transition: color .16s ease; }
  .settings-button:hover { color: var(--accent-strong, var(--accent)); }
  .settings-button:focus-visible { outline: 3px solid color-mix(in srgb, var(--accent) 35%, transparent); outline-offset: 2px; }
  .settings-button svg { width: 21px; height: 21px; fill: currentColor; }
  h1 { margin: 0; color: #272633; font-size: 29px; font-weight: 720; letter-spacing: -1.15px; }
  :global(.mdc-button) { position: relative; display: inline-flex; align-items: center; justify-content: center; box-sizing: border-box; gap: 8px; vertical-align: middle; cursor: pointer; }
  :global(.primary-button) { min-height: 39px; padding: 0 15px; border: 1px solid #674fdb; border-radius: 7px; background: #7058e4; box-shadow: 0 2px 4px rgb(81 60 172 / 13%); color: #fff; font-size: 12px; font-weight: 650; transition: background .15s, transform .15s; }
  :global(.primary-button:hover) { background: #6048d2; }
  :global(.primary-button:active) { transform: translateY(1px); }
  :global(.primary-button svg) { width: 16px; height: 16px; }
  :global(.primary-button:disabled) { opacity: .64; cursor: wait; }
  :global(.mdc-dialog),
  :global(.mdc-dialog__scrim) {
    position: fixed;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  :global(.mdc-dialog) {
    display: none;
    z-index: 200;
  }
  :global(.mdc-dialog--open),
  :global(.mdc-dialog--opening),
  :global(.mdc-dialog--closing) { display: flex; }
  :global(.mdc-dialog__scrim) {
    background: rgba(0, 0, 0, 0.32);
    opacity: 0;
    z-index: -1;
    transition: opacity 150ms linear;
  }
  :global(.mdc-dialog--opening .mdc-dialog__scrim),
  :global(.mdc-dialog--open .mdc-dialog__scrim) { opacity: 1; }
  :global(.mdc-dialog__container) {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100%;
    opacity: 0;
    pointer-events: none;
    z-index: 200;
    transition: opacity 75ms linear, transform 150ms 0ms cubic-bezier(0, 0, 0.2, 1);
  }
  :global(.mdc-dialog--opening .mdc-dialog__container),
  :global(.mdc-dialog--open .mdc-dialog__container) { opacity: 1; pointer-events: auto; }
  :global(.mdc-dialog__surface) {
    position: relative;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    min-width: 280px;
    max-width: 560px;
    max-height: calc(100% - 32px);
    padding: 0;
    border-radius: 12px;
    background: var(--surface-raised, #fffaff);
    overflow-y: auto;
    pointer-events: none;
    outline: 0;
    transform: scale(0.96);
    box-shadow: 0 24px 38px 3px rgba(0, 0, 0, 0.14), 0 11px 15px -7px rgba(0, 0, 0, 0.2), 0 9px 46px 8px rgba(0, 0, 0, 0.12);
    transition: transform 150ms 0ms cubic-bezier(0, 0, 0.2, 1);
  }
  :global(.mdc-dialog--opening .mdc-dialog__surface),
  :global(.mdc-dialog--open .mdc-dialog__surface) { transform: none; pointer-events: auto; }
  @media (max-width: 592px) {
    :global(.mdc-dialog__surface) { max-width: calc(100vw - 32px); }
  }
  :global(.mdc-dialog__title) {
    margin: 0;
    padding: 24px 24px 0;
    color: var(--text, #24212a);
    font-size: 18px;
    font-weight: 600;
    letter-spacing: 0.0125em;
  }
  :global(.mdc-dialog__content) {
    padding: 16px 24px 24px;
    color: var(--muted, #56515d);
    font-size: 14px;
    line-height: 1.5;
    overflow: auto;
  }
  :global(.mdc-dialog__actions) {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 12px;
    padding: 16px 24px 20px;
    border-top: 1px solid var(--border, #e9e0ec);
  }
  :global(.mdc-dialog__button) {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    height: 36px;
    min-width: 80px;
    padding: 0 18px;
    border: 0;
    border-radius: 10px;
    background: transparent;
    color: var(--text, #24212a);
    font: inherit;
    font-size: 13px;
    font-weight: 500;
    letter-spacing: normal;
    text-transform: none;
    cursor: pointer;
    transition: background 0.16s ease, color 0.16s ease, transform 0.1s ease;
  }
  :global(.mdc-dialog__button):hover {
    background: var(--surface-muted, #eee7f0);
  }
  :global(.mdc-dialog__button):active {
    transform: scale(0.98);
  }
  :global(.mdc-dialog__button):focus-visible {
    outline: 2px solid var(--accent, #705394);
    outline-offset: 2px;
  }
  :global(.mdc-dialog__button.destructive-button),
  :global(.destructive-button) {
    color: var(--accent-strong, #b00020);
    font-weight: 600;
  }
  :global(.mdc-dialog__button.destructive-button):hover,
  :global(.destructive-button):hover {
    background: color-mix(in srgb, var(--accent-strong, #b00020) 8%, transparent);
    color: var(--accent-strong, #b00020);
  }
  :global(.mdc-dialog__button.destructive-button):focus-visible,
  :global(.destructive-button):focus-visible {
    outline: 2px solid var(--accent-strong, #b00020);
    outline-offset: 2px;
  }
  .summary-row { display: grid; grid-template-columns: 1fr 1fr 1.25fr; gap: 13px; margin-top: 30px; }
  .summary-card { display: flex; min-height: 81px; align-items: center; gap: 12px; padding: 14px 15px; border: 1px solid #eeedf3; border-radius: 9px; background: #fff; }
  .summary-icon { display: grid; width: 36px; height: 36px; flex: 0 0 auto; place-items: center; border-radius: 9px; }
  .summary-icon svg { width: 17px; height: 17px; }
  .summary-icon.purple { background: #f1edff; color: #765fe0; }
  .summary-icon.green { background: #e9f8f0; color: #38a975; }
  .summary-icon.blue { background: #eaf3ff; color: #5288d8; }
  .summary-card div { display: grid; gap: 6px; min-width: 0; }
  .summary-label { color: #898894; font-size: 11px; }
  .summary-card strong { overflow: hidden; color: #33323e; font-size: 17px; font-weight: 690; letter-spacing: -.35px; text-overflow: ellipsis; white-space: nowrap; }
  .list-heading { position: relative; display: flex; align-items: center; justify-content: space-between; gap: 18px; margin: 38px 0 13px; flex-wrap: wrap; }
  .views-menu { position: relative; display: inline-flex; align-items: center; vertical-align: middle; }
  .views-menu .icon-button { display: inline-flex; align-items: center; justify-content: center; height: 28px; min-width: 28px; width: 28px; padding: 0; margin: 0; }
  .views-menu .icon-button svg { width: 20px; height: 20px; fill: #1f1f1f; stroke: none; }
  .views-menu .menu-overlay { position: fixed; inset: 0; background: transparent; border: 0; z-index: 20; }
  .views-menu-panel { position: absolute; right: 0; top: calc(100% + 8px); z-index: 21; min-width: 260px; padding: 16px; border: none; border-radius: 16px; background: color-mix(in srgb, var(--accent, #705394) 95%, var(--surface, #fff)); box-shadow: 0 12px 32px rgba(0,0,0,.18); display: flex; flex-direction: column; gap: 12px; }
  .menu-section { display: flex; flex-direction: column; gap: 8px; }
  .menu-section:not(:last-child) { padding-bottom: 8px; border-bottom: 1px solid rgba(255,255,255,.2); }
  .menu-section-title { font-size: 11px; font-weight: 700; color: rgba(255,255,255,.8); text-transform: uppercase; letter-spacing: .8px; }
  .views-menu-panel .segmented { display: flex; gap: 4px; padding: 4px; border-radius: 999px; background: rgba(0,0,0,.16); }
  .views-menu-panel .segmented button { flex: 1 1 0; padding: 8px 12px; border-radius: 999px; text-align: center; font-size: 13px; font-weight: 500; color: rgba(255,255,255,.85); }
  .views-menu-panel .segmented button:hover { background: rgba(255,255,255,.12); color: #fff; }
  .views-menu-panel .segmented button.active { background: #fff; color: var(--accent, #705394); font-weight: 600; box-shadow: 0 1px 3px rgba(0,0,0,.15); }
  .views-menu-panel .segmented button.active:hover { background: #fff; }
  .views-menu-panel button { text-align: left; border: 0; background: transparent; padding: 10px 12px; border-radius: 8px; cursor: pointer; font-size: 14px; color: rgba(255,255,255,.85); transition: all .2s ease; }
  .views-menu-panel button:hover { background: rgba(255,255,255,.12); color: #fff; }
  .views-menu-panel button.active { background: rgba(255,255,255,.25); color: #fff; font-weight: 500; }
  .views-menu-panel label { display: flex; align-items: center; gap: 12px; width: 100%; box-sizing: border-box; padding: 8px 12px; font-size: 14px; text-align: left; white-space: nowrap; cursor: pointer; color: rgba(255,255,255,.9); border-radius: 8px; transition: background .2s ease; }
  .views-menu-panel label:hover { background: rgba(255,255,255,.12); }
  .views-menu-panel label input { flex: 0 0 auto; margin: 0; width: 16px; height: 16px; cursor: pointer; accent-color: #fff; }
  .filter-name { flex: 1 1 auto; }
  .filter-count { flex: 0 0 auto; font-size: 12px; opacity: .7; }
  .list-heading > div { display: flex; align-items: baseline; gap: 10px; }
  h2 { margin: 0; color: #302f3b; font-size: 15px; font-weight: 690; letter-spacing: -.2px; }
  .list-count { color: #a09faa; font-size: 11px; }
  .linear-progress {
    position: absolute;
    right: 0;
    bottom: -9px;
    left: 0;
    height: 4px;
    overflow: hidden;
    border-radius: 4px;
    background: var(--surface-muted);
  }
  .linear-progress-bar { position: absolute; top: 0; width: 100%; height: 100%; transform-origin: top left; }
  .linear-progress-bar > span { display: block; width: 100%; height: 100%; border-radius: 4px; background: var(--accent, #705394); }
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
  .operation-progress { display: grid; gap: 7px; margin-top: 14px; }
  .operation-progress-row { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }
  .operation-progress-label { color: var(--text, #24212a); font-size: 13px; font-weight: 560; }
  .operation-progress-percent { color: var(--accent-strong, #60427f); font-size: 13px; font-weight: 650; font-variant-numeric: tabular-nums; }
  .operation-progress-track { position: relative; height: 6px; overflow: hidden; border-radius: 4px; background: var(--surface-muted, #eee7f0); }
  .operation-progress-fill { display: block; height: 100%; border-radius: inherit; background: var(--accent, #705394); transition: width .18s ease; }
  .operation-progress-detail { color: var(--muted, #56515d); font-size: 12px; }
  .search-box { display: flex; width: min(460px, 100%); height: 34px; align-items: center; justify-content: space-between; gap: 8px; padding: 0 6px 0 10px; border: 1px solid #e9e8ef; border-radius: 6px; background: #fff; color: #a1a0ad; }
  .search-input { display: flex; min-width: 0; flex: 1 1 auto; align-items: center; gap: 8px; }
  .search-box svg { width: 15px; height: 15px; flex: 0 0 auto; }
  .search-box input { width: 100%; min-width: 0; border: 0; outline: none; background: transparent; color: #454451; font-size: 11px; }
  .search-box input::placeholder { color: #aaa9b4; }
  .app-list { display: grid; gap: 10px; }
  :global(.app-card) { display: flex; min-height: 116px; flex-direction: column; border: 1px solid #eeedf3; border-radius: 9px; background: #fff; transition: border-color .15s, box-shadow .15s; cursor: pointer; }
  :global(.app-card.app-card--pinned) { background: color-mix(in srgb, var(--accent, #705394) 12%, var(--surface, #f7f0f8)); border-color: color-mix(in srgb, var(--accent, #705394) 35%, var(--border, #e9e0ec)); }
  :global(.app-card.app-card--disabled) { opacity: .6; }
  :global(.app-card:hover) { border-color: #e0dcf5; box-shadow: 0 4px 15px rgb(38 28 87 / 4%); }
  .app-card-content { display: flex; min-height: inherit; align-items: center; gap: 15px; padding: 17px 16px; }
  .app-open-button { display: flex; min-width: 0; flex: 1; align-items: center; gap: 15px; padding: 0; border: 0; background: transparent; color: inherit; text-align: left; cursor: pointer; }
  .app-open-button:focus-visible { outline: 2px solid var(--accent, #705394); outline-offset: 4px; border-radius: 8px; }
  .app-launch-button { display: grid; width: 40px; height: 40px; flex: 0 0 auto; place-items: center; padding: 0; border: 1px solid transparent; border-radius: 50%; background: transparent; color: var(--muted, #56515d); cursor: pointer; transition: background .16s ease, color .16s ease, transform .16s ease; }
  .app-launch-button:hover:not(:disabled) { background: var(--surface-muted, #eee7f0); color: var(--accent, #705394); }
  .app-launch-button:active:not(:disabled) { transform: scale(.96); }
  .app-launch-button:focus-visible { outline: 2px solid var(--accent, #705394); outline-offset: 2px; }
  .app-launch-button:disabled { opacity: .5; cursor: wait; }
  .app-launch-button svg { width: 20px; height: 20px; fill: currentColor; }
  .avatar-status { position: relative; flex: 0 0 auto; }
  .avatar-open-button { display: block; padding: 0; border: 0; border-radius: 50%; background: transparent; cursor: pointer; }
  .avatar-open-button:focus-visible { outline: 2px solid var(--accent, #705394); outline-offset: 4px; }
  .app-avatar { position: relative; display: grid; width: 43px; height: 43px; flex: 0 0 auto; place-items: center; border: 1px solid #e5e1fb; border-radius: 21px; background: linear-gradient(145deg, #f5f2ff, #e9e4ff); color: #725bd8; font-size: 19px; font-weight: 700; }
  .app-avatar.has-icon { border: 0; border-radius: 21px; background: transparent; }
  .app-avatar img { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: 21px; object-fit: contain; }
  .detail-avatar img { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: inherit; object-fit: cover; }
  .app-details { min-width: 0; flex: 1; }
  .app-title-row { display: flex; align-items: center; gap: 9px; }
  .update-badge { display: inline-flex; align-items: center; padding: 4px 8px; border-radius: 999px; background: color-mix(in srgb, var(--accent, #705394) 15%, transparent); color: var(--accent-strong, #60427f); font-size: 10px; font-weight: 650; line-height: 1.2; white-space: nowrap; }
  .app-name { overflow: hidden; margin: 0; color: #34333f; font-size: 14px; font-weight: 680; text-overflow: ellipsis; white-space: nowrap; }
  .app-name { display: block; }
  .repo-link { display: inline-block; max-width: 100%; overflow: hidden; margin-top: 4px; color: #8c8a98; font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
  .avatar-error-badge { position: absolute; top: -3px; right: -3px; width: 11px; height: 11px; flex: 0 0 auto; border-radius: 50%; border: 2px solid #fff; box-sizing: border-box; }
  .avatar-error-tooltip-anchor { position: absolute; z-index: 1; top: -3px; right: -3px; width: 11px; height: 11px; }
  .avatar-error-tooltip-anchor:hover, .avatar-error-tooltip-anchor:focus-within { z-index: 5; }
  .avatar-error-tooltip-anchor .avatar-error-badge { padding: 0; cursor: pointer; }
  .avatar-error-badge.checking { background: #2196F3; border-color: #64B5F6; box-shadow: 0 0 0 2px color-mix(in srgb, #2196F3 25%, transparent); }
  .avatar-error-badge.error { background: #FF5722; border-color: #FF8A65; box-shadow: 0 0 0 2px color-mix(in srgb, #FF5722 25%, transparent); }
  .avatar-error-badge.uptodate { background: #4CAF50; border-color: #81C784; box-shadow: 0 0 0 2px color-mix(in srgb, #4CAF50 25%, transparent); }
  .avatar-error-badge:not(.checking):not(.error):not(.uptodate) { background: #9E9E9E; border-color: #BDBDBD; }
  .avatar-error-tooltip { position: absolute; top: -10px; left: calc(100% + 10px); display: none; width: min(320px, calc(100vw - 88px)); padding: 16px; border: 1px solid var(--border, #e9e0ec); border-radius: 16px; background: var(--surface-raised, #fffaff); box-shadow: 0 4px 12px rgb(0 0 0 / 22%); color: var(--text, #24212a); }
  .avatar-error-tooltip::before { position: absolute; top: 0; right: 100%; width: 10px; height: 100%; content: ""; }
  .avatar-error-tooltip-anchor:hover .avatar-error-tooltip, .avatar-error-tooltip-anchor:focus-within .avatar-error-tooltip { display: grid; gap: 10px; }
  .avatar-error-tooltip strong { font-size: 14px; font-weight: 600; }
  .avatar-error-message { max-height: 180px; overflow: auto; color: var(--muted, #56515d); font-size: 14px; line-height: 1.45; white-space: pre-wrap; overflow-wrap: anywhere; }
  .avatar-error-copy { justify-self: start; padding: 4px 0; border: 0; background: transparent; color: var(--accent-strong, #60427f); font: inherit; font-weight: 600; cursor: pointer; }
  .avatar-error-copy:focus-visible { outline: 2px solid var(--accent, #705394); outline-offset: 3px; border-radius: 2px; }
  .reopen-link { margin-top: 5px; padding: 0; border: 0; background: none; color: #6951da; font-size: 11px; cursor: pointer; text-decoration: underline; }
  :global(.icon-button) { display: grid; width: 34px; height: 34px; min-width: 0; flex: 0 0 auto; place-items: center; padding: 0; border: 1px solid transparent; border-radius: 7px; background: transparent; color: #858391; cursor: pointer; }
  :global(.icon-button:hover) { border-color: #e9e7f1; background: #f8f7fb; color: #6650d1; }
  :global(.icon-button:disabled) { opacity: .45; cursor: wait; }
  :global(.icon-button svg) { width: 16px; height: 16px; }
  :global(.refresh-button svg) { width: 21px; height: 21px; fill: currentColor; stroke: none; }
  .spinning { animation: spin .8s linear infinite; }
  .icon-button.release-translate-button svg { fill: currentColor; stroke: none; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .button-spinner { width: 12px; height: 12px; border: 2px solid rgb(255 255 255 / 40%); border-top-color: #fff; border-radius: 50%; animation: spin .8s linear infinite; }
  :global(.icon-button.refresh-button) { display: flex; width: 40px; height: 40px; min-width: 0; align-items: center; justify-content: center; gap: 0; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--accent); font-size: 12px; white-space: nowrap; transition: color .16s ease; }
  :global(.icon-button.refresh-button:hover) { background: transparent; color: var(--accent-strong, var(--accent)); }
  :global(.icon-button.refresh-button:disabled) { opacity: .55; }
  .empty-state { display: flex; min-height: 358px; flex-direction: column; align-items: center; justify-content: center; padding: 35px; border: 1px dashed #e5e3ed; border-radius: 10px; background: #fff; text-align: center; }
  .empty-state > p { max-width: 410px; margin: 9px 0 19px; color: #8c8a97; font-size: 12px; line-height: 1.65; }
  .empty-filter { padding: 43px 16px; border: 1px solid #eeedf3; border-radius: 8px; background: #fff; color: #8c8a97; text-align: center; font-size: 12px; }
  .add-section { width: min(760px, 100%); margin: 0 auto; animation: section-enter .2s ease-out both; }
  .add-heading { display: flex; align-items: center; gap: 15px; margin-bottom: 26px; }
  .add-heading h1 { font-size: 32px; font-weight: 450; letter-spacing: -.6px; }
  .back-button { display: grid; width: 38px; height: 38px; flex: 0 0 auto; place-items: center; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--text, #24212a); cursor: pointer; transition: background .16s ease, transform .16s ease; }
  .back-button:hover { background: var(--surface-muted, #eee7f0); }
  .back-button:active { transform: translateX(-2px); }
  .back-button svg { width: 23px; height: 23px; fill: currentColor; stroke: none; }
  .add-intro { margin: 9px 0 0; color: var(--muted, #56515d); font-size: 14px; }
  .add-form { display: grid; gap: 14px; }
  .identifier-field-row { display: flex; align-items: center; gap: 12px; }
  .identifier-field-row .add-field { min-width: 0; flex: 1; }
  :global(.identify-button) { flex: 0 0 auto; }
  .identifier-field-row.app-file-drag-over { outline: 2px solid var(--accent, #705394); outline-offset: 4px; }
  .app-file-hint { margin: -8px 30px 0; color: var(--muted, #56515d); font-size: 12px; }
  .pattern-preview-panel { display: flex; flex-direction: column; gap: 16px; padding: 22px 38px; border-radius: 32px; background: var(--surface-muted, #eee7f0); }
  .pattern-preview-head { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
  .pattern-preview-copy { min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .pattern-preview-subtitle { color: var(--text, #24212a); font-size: 18px; }
  :global(.primary-button.pattern-preview-button) { flex: 0 0 auto; min-height: 40px; padding: 0 24px; border-radius: 20px; font-size: 14px; font-weight: 500; letter-spacing: 0.1px; white-space: nowrap; }
  .pattern-preview-message { margin: 0; padding: 12px 16px; border-radius: 12px; background: var(--surface-muted, #eee7f0); color: var(--muted, #56515d); font-size: 12px; line-height: 16px; letter-spacing: 0.4px; }
  .pattern-preview-message-error { color: #b3261e; background: color-mix(in srgb, #b3261e 8%, var(--surface-raised, #fffaff)); }
  .pattern-preview-list { display: flex; flex-direction: column; margin: 0; padding: 0; list-style: none; border: 1px solid var(--border, #e9e0ec); border-radius: 16px; background: var(--surface-raised, #fffaff); overflow: hidden; }
  .pattern-preview-item { display: flex; min-width: 0; align-items: center; min-height: 48px; padding: 12px 16px; }
  .pattern-preview-item + .pattern-preview-item { border-top: 1px solid var(--border, #e9e0ec); }
  .pattern-preview-name { min-width: 0; overflow-wrap: anywhere; color: var(--text, #24212a); font-family: "Roboto Mono", monospace; font-size: 13px; line-height: 20px; letter-spacing: 0.25px; }
  .add-field { display: flex; min-height: 76px; align-items: center; gap: 14px; padding: 0 22px 0 26px; border: 1px solid transparent; border-radius: 26px; background: var(--surface-muted, #eee7f0); color: var(--muted, #56515d); transition: border-color .18s ease, background .18s ease, box-shadow .18s ease; }
  .add-field:focus-within { border-color: color-mix(in srgb, var(--accent, #705394) 34%, transparent); background: var(--surface-raised, #fffaff); box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent, #705394) 9%, transparent); }
  .add-field input { width: 100%; min-width: 0; border: 0; outline: 0; background: transparent; color: var(--text, #24212a); font-size: 17px; }
  .add-field input::placeholder { color: var(--muted, #56515d); opacity: .82; }
  .add-field textarea { width: 100%; min-width: 0; min-height: 72px; padding: 10px 0; border: 0; outline: 0; resize: vertical; background: transparent; color: var(--text, #24212a); font: inherit; font-size: 15px; line-height: 1.45; }
  .add-field textarea::placeholder { color: var(--muted, #56515d); opacity: .82; }
  .add-field-multiline { align-items: center; padding-top: 14px; padding-bottom: 14px; }
  .add-field select { width: 100%; min-width: 0; border: 0; outline: 0; background: transparent; color: var(--text, #24212a); font-size: 17px; appearance: none; -webkit-appearance: none; }
  .add-field.add-field-select { position: relative; flex-direction: column; align-items: stretch; justify-content: center; gap: 2px; padding-top: 12px; padding-bottom: 12px; padding-right: 60px; }
  .add-field.add-field-select .field-symbol { position: absolute; top: 50%; right: 18px; width: 30px; height: 30px; transform: translateY(-50%); pointer-events: none; }
  .add-field-caption { font-size: 12px; line-height: 1.2; color: var(--muted, #56515d); }
  .add-field-select select { cursor: pointer; }
  .field-symbol { display: grid; width: 30px; height: 30px; flex: 0 0 auto; place-items: center; color: var(--muted, #56515d); opacity: .8; }
  .field-symbol svg { width: 23px; height: 23px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .field-symbol-filled svg { fill: currentColor; stroke: none; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0, 0, 0, 0); white-space: nowrap; clip-path: inset(50%); }
  .add-actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 7px; }
  .back-link { padding: 10px 14px; border: 0; border-radius: 20px; background: transparent; color: var(--muted, #56515d); cursor: pointer; transition: background .16s ease; }
  .back-link:hover { background: var(--surface-muted, #eee7f0); }
  .app-detail { width: 100%; animation: section-enter .2s ease-out both; }
  .detail-identity { display: flex; min-height: 118px; align-items: center; gap: 17px; padding: 20px 23px; border-radius: 23px; background: var(--surface, #f7f0f8); }
  .detail-avatar { position: relative; display: grid; width: 68px; height: 68px; flex: 0 0 auto; place-items: center; border-radius: 21px; color: var(--accent, #705394); font-size: 27px; }
  .detail-name { min-width: 0; }
  .detail-name h1 { overflow: hidden; margin: 0 0 5px; color: var(--text, #24212a); font-size: 24px; font-weight: 450; letter-spacing: -.35px; text-overflow: ellipsis; white-space: nowrap; }
  .detail-name span { color: var(--muted, #56515d); font-size: 14px; }
  .detail-card { overflow: hidden; margin-top: 17px; border-radius: 22px; background: var(--surface, #f7f0f8); color: var(--text, #24212a); }
  .release-card { padding: 23px 24px; }
  .release-notes-card { padding: 21px 24px; }
  .release-notes-card h2 { margin: 0; color: var(--text, #24212a); font-size: 17px; font-weight: 500; }
  .release-notes-content { max-height: 360px; margin-top: 12px; overflow: auto; overflow-wrap: anywhere; }
  .release-notes-content.markdown-body {
    min-width: 0;
    max-width: none;
    padding: 0;
    font-family: inherit;
    font-size: 13px;
    line-height: 1.6;
    --fgColor-default: var(--text, #24212a);
    --fgColor-muted: var(--muted, #56515d);
    --fgColor-accent: var(--accent-strong, #60427f);
    --borderColor-default: var(--border, #e9e0ec);
    --borderColor-muted: var(--border, #e9e0ec);
    --bgColor-default: transparent;
    --bgColor-muted: var(--surface-raised, #fffaff);
    --bgColor-neutral-muted: var(--surface-muted, #eee7f0);
  }
  .release-notes-content :global(img) { border-radius: 9px; }
  .release-notes-empty { margin: 12px 0 0; color: var(--subtle, #817b87); font-size: 13px; }
  .detail-section-label { margin-bottom: 8px; color: var(--subtle, #817b87); font-size: 12px; }
  .detail-release h2 { margin: 0; color: var(--text, #24212a); font-size: 20px; font-weight: 500; }
  .detail-asset { margin-top: 7px; color: var(--muted, #56515d); font-size: 14px; overflow-wrap: anywhere; }
  .release-published { margin-top: 7px; color: var(--subtle, #817b87); font-size: 12px; }
  .installed-version { display: flex; flex-wrap: wrap; align-items: baseline; gap: 7px; margin-top: 17px; color: var(--text, #24212a); font-size: 13px; }
  .installed-version .detail-section-label { flex-basis: 100%; margin: 0; }
  .installed-version-actions, .installed-version-editor-actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .installed-version-actions { margin-top: 12px; }
  .installed-version-editor { display: grid; gap: 8px; margin-top: 13px; }
  .installed-version-editor label { color: var(--muted, #56515d); font-size: 12px; }
  .installed-version-editor input { width: min(100%, 300px); padding: 9px 11px; border: 1px solid var(--border, #e9e0ec); border-radius: 12px; background: var(--surface-raised, #fffaff); color: var(--text, #24212a); font: inherit; }
  .installed-version strong { font-weight: 550; }
  .version-source { color: var(--subtle, #817b87); font-size: 11px; }
  .mark-current-button { margin-top: 13px; padding: 7px 12px; border: 1px solid var(--border, #e9e0ec); border-radius: 16px; background: var(--surface-raised, #fffaff); color: var(--accent-strong, #60427f); font-size: 12px; cursor: pointer; }
  .mark-current-button:hover { background: var(--surface-muted, #eee7f0); }
  .installed-version-hint { margin-top: 6px; color: var(--subtle, #817b87); font-size: 11px; }
  .release-card .reopen-link { margin-top: 7px; }
  .hash-card { padding: 20px 24px; }
  .hash-label { margin-top: 10px; color: var(--muted, #56515d); font-size: 12px; }
  .hash-value { display: block; margin-top: 4px; color: var(--text, #24212a); font-family: "Roboto Mono", monospace; font-size: 12px; overflow-wrap: anywhere; user-select: all; }
  .hash-status { margin-top: 12px; color: var(--muted, #56515d); font-size: 12px; line-height: 1.5; }
  .hash-status.hash-failed { color: #b84b48; }
  .source-card { padding: 19px 24px; }
  .detail-repository { display: block; overflow-wrap: anywhere; color: var(--text, #24212a); font-size: 15px; font-style: italic; text-decoration: underline; text-underline-offset: 3px; }
  .detail-extension { margin-top: 9px; color: var(--muted, #56515d); font-size: 14px; }
  :global(.detail-download) { display: flex; width: calc(100% + 48px); min-height: 58px; margin: 19px -24px -19px; align-items: center; justify-content: center; gap: 10px; border: 0; border-top: 1px solid color-mix(in srgb, var(--border, #e9e0ec) 60%, transparent); border-radius: 0; background: color-mix(in srgb, var(--surface) 72%, var(--surface-raised)); color: var(--accent-strong, #60427f); font-size: 15px; transition: background .16s ease; }
  :global(.detail-download:hover) { background: var(--surface-muted, #eee7f0); }
  :global(.detail-download svg) { width: 19px; height: 19px; fill: currentColor; stroke: none; }
  :global(.detail-download:disabled) { opacity: .65; cursor: wait; }
  .download-controls { display: flex; gap: 10px; margin: 16px -24px -19px; padding: 0 24px; }
  .download-controls :global(.detail-download) { flex: 1; width: auto; margin: 0; border-radius: 0; border: 0; border-top: 0; background: transparent; color: var(--muted, #56515d); font-size: 13px; padding: 8px 12px; }
  .download-controls :global(.detail-download):hover { background: var(--surface-muted, #eee7f0); color: var(--accent, #705394); }
  .download-controls :global(.detail-download svg) { width: 16px; height: 16px; }
  .download-controls :global(.detail-download:disabled) { opacity: .5; cursor: not-allowed; }
  .detail-actions { display: flex; gap: 10px; margin-top: 18px; padding: 20px 22px; border-radius: 22px; background: var(--surface, #f7f0f8); }
  .detail-install-button { min-width: 104px; margin-left: auto; padding: 0 22px; border: 0; border-radius: 22px; background: #e9dcff; color: #4e3973; font-size: 15px; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; gap: 8px; }
  .detail-install-button:hover:not(:disabled) { background: #ddcaff; }
  .detail-install-button:disabled { opacity: .48; cursor: not-allowed; }
  .detail-install-button.destructive { background: #fbdcdc; color: #8a2b2b; }
  .detail-install-button.destructive:hover:not(:disabled) { background: #f6c9c9; }
  .detail-install-button .button-spinner { border-color: rgb(78 57 115 / 30%); border-top-color: #4e3973; }
  .detail-icon-button { display: grid; width: 44px; height: 44px; place-items: center; border: 1px solid var(--border, #e9e0ec); border-radius: 50%; background: var(--surface-raised, #fffaff); color: var(--muted, #56515d); cursor: pointer; transition: background .16s ease, color .16s ease, transform .16s ease; }
  .detail-icon-button:hover { background: var(--surface-muted, #eee7f0); color: var(--accent, #705394); }
  .detail-icon-button:active { transform: scale(.96); }
  .detail-icon-button:disabled { opacity: .5; cursor: wait; }
  .detail-icon-button svg { width: 19px; height: 19px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .detail-icon-button svg.detail-icon-filled { fill: currentColor; stroke: none; }
  @keyframes section-enter { from { opacity: 0; transform: translateY(7px); } to { opacity: 1; transform: translateY(0); } }
  @media (prefers-reduced-motion: reduce) {
    .add-section, .app-detail { animation: none; }
    .back-button, .add-field, .back-link, .detail-icon-button, :global(.detail-download) { transition: none; }
    .operation-progress-fill { transition: none; }
    .linear-progress-bar, .linear-progress-bar > span { animation: none; }
    .linear-progress-bar.primary { left: 0; }
    .linear-progress-bar.primary > span { transform: none; }
    .linear-progress-bar.secondary { display: none; }
  }
  @media (max-width: 1020px) {
    .sidebar { width: 210px; }
    .main-content { margin-left: 210px; }
    .content { padding-right: 30px; padding-left: 30px; }
    .topbar { padding-right: 30px; padding-left: 30px; }
    .summary-row { grid-template-columns: 1fr 1fr; }
    .platform-summary { grid-column: 1 / -1; }
  }
  @media (max-width: 740px) {
    .sidebar { position: static; width: auto; height: auto; padding: 15px 18px; border-right: 0; border-bottom: 1px solid #ececf2; }
    .brand { font-size: 18px; }
    .sidebar-label, .nav-item, .sidebar-bottom { display: none; }
    .main-content { margin-left: 0; }
    .topbar { height: 49px; padding: 0 19px; }
    .content { padding: 27px 18px 40px; }
    .page-heading { align-items: flex-start; }
    .page-heading :global(.primary-button) { width: 39px; min-width: 39px; overflow: hidden; padding: 0 11px; font-size: 0; }
    .page-heading :global(.primary-button svg) { flex: 0 0 auto; }
    h1 { font-size: 25px; }
    .summary-row { gap: 8px; margin-top: 22px; }
    .summary-card { min-height: 69px; gap: 8px; padding: 10px; }
    .summary-icon { width: 31px; height: 31px; }
    .summary-label { font-size: 9px; }
    .summary-card strong { font-size: 15px; }
    .list-heading { align-items: flex-start; flex-direction: column; margin-top: 29px; }
    .search-box { width: 100%; }
    .app-card-content { align-items: flex-start; gap: 10px; padding: 13px 11px; }
    .app-open-button { gap: 10px; }
    .app-launch-button { width: 34px; height: 34px; }
    .app-launch-button svg { width: 18px; height: 18px; }
    .app-avatar { width: 36px; height: 36px; border-radius: 21px; font-size: 16px; }
    .app-title-row { flex-wrap: wrap; gap: 5px; }
    .app-name { font-size: 12px; }
  }
  @media (max-width: 420px) {
    .content { padding-right: 13px; padding-left: 13px; }
    .topbar { padding-right: 13px; padding-left: 13px; }
    .summary-row { grid-template-columns: 1fr; }
    .platform-summary { grid-column: auto; }
    .summary-card { min-height: 58px; }
    .empty-state { min-height: 320px; padding: 24px 17px; }
  }
  @media (min-width: 741px) {
    :global(:root) {
      --page: #fff8ff;
      --surface: #f7f0f8;
      --surface-raised: #fffaff;
      --surface-muted: #eee7f0;
      --text: #24212a;
      --muted: #56515d;
      --subtle: #817b87;
      --border: #e9e0ec;
      --accent: #705394;
      --accent-strong: #60427f;
    }
    :global(body) {
      color: var(--text);
      background: var(--page);
      font-family: "Roboto", "Segoe UI", sans-serif;
    }
    .sidebar { background: var(--page); border-color: var(--border); }
    .brand { color: var(--text); }
    .sidebar-label, .system-label, .summary-label, .list-count, .repo-link { color: var(--subtle); }
    .nav-item { color: var(--muted); }
    .nav-item.active { color: var(--accent); background: var(--surface-muted); }
    .system-card { border-color: var(--border); background: var(--surface); }
    .system-card strong, h1, h2, .summary-card strong,
    .app-name { color: var(--text); }
    .main-content { background: var(--page); }
    .topbar { border-color: var(--border); background: color-mix(in srgb, var(--page) 88%, transparent); }
    .content { width: min(1240px, 100%); padding: 45px 52px 60px; }
    h1 { font-size: 36px; font-weight: 500; letter-spacing: -.8px; }
    .summary-card, .empty-filter, .empty-state {
      border-color: var(--border);
      background: var(--surface-raised);
    }
    .summary-card { min-height: 88px; border-radius: 18px; }
    .summary-icon.purple { background: var(--surface-muted); color: var(--accent); }
    .list-heading { margin-top: 36px; }
    h2 { font-size: 20px; font-weight: 500; }
    .search-box {
      width: min(470px, 52vw);
      height: 46px;
      gap: 11px;
      padding: 0 17px;
      border: 0;
      border-radius: 24px;
      background: var(--surface-muted);
      color: var(--muted);
    }
    .search-box input { color: var(--text); font-size: 14px; }
    .search-box input::placeholder { color: var(--subtle); }
    .app-list { gap: 12px; }
    :global(.app-card) {
      overflow: hidden;
      border: 1px solid transparent;
      border-radius: 22px;
      background: var(--surface);
      box-shadow: none;
      color: var(--text);
      transition: border-color .15s, background .15s;
    }
    :global(.app-card:hover) {
      border-color: var(--border);
      background: var(--surface-raised);
      box-shadow: none;
    }
    .app-card-content {
      display: flex;
      min-height: 112px;
      align-items: center;
      gap: 18px;
      padding: 20px 22px;
    }
    .app-avatar {
      width: 58px;
      height: 58px;
      border: 0;
      border-radius: 50%;
      background: var(--surface-muted);
      color: var(--accent);
      font-size: 23px;
      font-weight: 500;
    }
    .app-name { font-size: 20px; font-weight: 400; }
    .repo-link { margin-top: 5px; font-size: 13px; }
    :global(.primary-button) {
      min-width: 0;
      border: 0;
      border-radius: 22px;
      background: #e9dcff;
      box-shadow: none;
      color: #4e3973;
      font-size: 13px;
      font-weight: 500;
      text-transform: none;
      transition: background .15s, transform .15s;
    }
    :global(.primary-button:hover) {
      background: #ddcaff;
    }
    :global(.primary-button:active) {
      transform: translateY(1px);
    }
    :global(.primary-button svg) {
      width: 18px;
      height: 18px;
    }
    :global(.icon-button) { color: var(--muted); }
    :global(.icon-button:hover) {
      border-color: transparent;
      background: var(--surface-muted);
      color: var(--accent);
    }
    .empty-state { min-height: 390px; border-style: solid; border-radius: 22px; }
    .empty-filter { border-radius: 20px; color: var(--muted); }
    .empty-state > p { color: var(--muted); font-size: 14px; }
  }
  @media (min-width: 741px) and (prefers-color-scheme: dark) {
    :global(:root) {
      --page: #151217;
      --surface: #201d23;
      --surface-raised: #252128;
      --surface-muted: #302b34;
      --text: #f0eaf3;
      --muted: #c4bbc9;
      --subtle: #a29aa8;
      --border: #39333d;
      --accent: #d2b7ff;
      --accent-strong: #c5a6fb;
    }
    .summary-icon.green { background: #22392d; color: #91d7ad; }
    .summary-icon.blue { background: #222f40; color: #9bc2ff; }
    :global(.primary-button) {
      background: #503d70;
      color: #f2e9ff;
    }
    :global(.primary-button:hover) { background: #624b88; }
    .add-field:focus-within { border-color: var(--accent); box-shadow: 0 0 0 4px rgb(210 183 255 / 10%); }
  }
  :global(:root) {
    --page: #fff8ff;
    --surface: #f7f0f8;
    --surface-raised: #fffaff;
    --surface-muted: #eee7f0;
    --text: #24212a;
    --muted: #56515d;
    --subtle: #817b87;
    --border: #e9e0ec;
    --accent: #705394;
  }
  :global(body) {
    color: var(--text);
    background: var(--page);
    font-family: "Roboto", "Segoe UI", sans-serif;
  }
  .sidebar, .topbar, .summary-row { display: none; }
  .main-content { margin: 0; }
  .content { width: min(940px, 100%); padding: 42px 34px 110px; }
  .page-heading { align-items: center; }
  h1 { color: var(--text); font-size: 34px; font-weight: 400; letter-spacing: -.5px; }
  .list-heading { margin: 22px 0 30px; }
  .list-heading > .list-heading-title { display: none; }
  .search-box {
    width: 100%;
    height: 58px;
    gap: 16px;
    padding: 0 23px;
    border: 0;
    border-radius: 32px;
    background: var(--surface-muted);
    color: var(--muted);
  }
  .search-box svg { width: 21px; height: 21px; }
  .search-box input { color: var(--text); font-size: 17px; }
  .search-box input::placeholder { color: var(--muted); }
  .app-list { gap: 12px; }
  :global(.app-card) {
    min-height: 108px;
    overflow: visible;
    border: 1px solid transparent;
    border-radius: 24px;
    background: var(--surface);
    box-shadow: none;
    color: var(--text);
  }
  :global(.app-card:hover) { border-color: var(--border); background: var(--surface-raised); box-shadow: none; }
  .app-card-content { min-height: 108px; gap: 18px; padding: 18px 24px; }
  .app-open-button { gap: 18px; }
  .app-avatar {
    width: 60px;
    height: 60px;
    border: 0;
    border-radius: 50%;
    background: var(--surface-raised);
    color: var(--accent);
    font-size: 24px;
    font-weight: 500;
  }
  .app-details { flex: 1; }
  .app-name { color: var(--text); font-size: 21px; font-weight: 400; }
  .repo-link { margin-top: 5px; color: var(--muted); font-size: 15px; }
  .release-summary { display: grid; min-width: 120px; gap: 5px; justify-items: end; color: var(--muted); }
  .release-version { font-size: 15px; }
  .release-date { font-size: 14px; font-style: italic; text-decoration: underline; text-underline-offset: 2px; }
  .add-heading h1 { color: var(--text); }
  .add-field { border-radius: 32px; }
  .add-field input { font-size: 18px; }
  .add-field textarea { font-size: 16px; }
  .detail-card, .detail-actions { background: var(--surface); }
  .detail-card { border-radius: 25px; }
  .detail-section-label, .detail-name span { color: var(--muted); }
  :global(.detail-download) { background: var(--surface-raised); color: var(--accent); }
  .detail-icon-button { border-color: color-mix(in srgb, var(--border) 75%, transparent); background: var(--surface-raised); }
  :global(.primary-button.add-button) {
    position: fixed;
    right: max(34px, calc((100vw - 940px) / 2 + 34px));
    bottom: 34px;
    z-index: 3;
    min-height: 64px;
    padding: 0 26px;
    border: 0;
    border-radius: 30px;
    background: #e9dcff;
    box-shadow: 0 5px 12px rgb(35 25 48 / 20%);
    color: #503c71;
    font-size: 17px;
    font-weight: 400;
  }
  :global(.primary-button.add-button:hover) { background: #dfcefb; }
  :global(.primary-button.add-button svg) { width: 25px; height: 25px; fill: currentColor; stroke: none; }
  .empty-state { min-height: 150px; justify-content: center; border: 0; border-radius: 24px; background: var(--surface); }
  .empty-state > p { margin: 0; color: var(--muted); font-size: 15px; }
  .empty-filter { border: 0; border-radius: 24px; background: var(--surface); color: var(--muted); }
  @media (prefers-color-scheme: dark) {
    :global(:root) {
      --page: #151217;
      --surface: #201d23;
      --surface-raised: #252128;
      --surface-muted: #302b34;
      --text: #f0eaf3;
      --muted: #c4bbc9;
      --subtle: #a29aa8;
      --border: #39333d;
      --accent: #d2b7ff;
    }
    .detail-install-button { background: #503d70; color: #f2e9ff; }
    .detail-install-button:hover:not(:disabled) { background: #624b88; }
    .detail-install-button.destructive { background: #6e3232; color: #ffdede; }
    .detail-install-button.destructive:hover:not(:disabled) { background: #824040; }
    .detail-install-button .button-spinner { border-color: rgb(242 233 255 / 30%); border-top-color: #f2e9ff; }
    :global(.primary-button.add-button) { background: #503d70; color: #f2e9ff; }
    :global(.primary-button.add-button:hover) { background: #624b88; }
  }
  @media (max-width: 600px) {
    .content { padding: 25px 18px 105px; }
    .page-heading { align-items: center; }
    h1 { font-size: 30px; }
    .search-box { height: 54px; }
    .app-card-content { min-height: 96px; gap: 12px; padding: 15px 16px; }
    .app-open-button { gap: 12px; }
    .app-launch-button { width: 36px; height: 36px; }
    .app-avatar { width: 50px; height: 50px; }
    .app-name { font-size: 18px; }
    .repo-link { font-size: 13px; }
    .release-summary { min-width: 72px; }
    .release-version { font-size: 13px; }
    .release-date { font-size: 12px; }
    :global(.primary-button.add-button) { right: 20px; bottom: 20px; min-height: 58px; padding: 0 22px; }
    .add-heading { gap: 9px; margin-bottom: 23px; }
    .add-heading h1 { font-size: 29px; }
    .add-intro { margin: 7px 0 0; font-size: 13px; }
    .add-form { gap: 12px; }
    .add-field { min-height: 76px; padding: 0 17px 0 22px; border-radius: 28px; }
    .add-field input { font-size: 16px; }
    .add-field textarea { font-size: 14px; }
    .pattern-preview-panel { padding: 15px 16px; border-radius: 20px; }
    .pattern-preview-head { align-items: stretch; flex-direction: column; gap: 12px; }
    :global(.primary-button.pattern-preview-button) { width: 100%; }
    .identifier-field-row { flex-wrap: wrap; }
    .identifier-field-row .add-field { flex-basis: 100%; }
    .add-actions { margin-top: 8px; }
    .detail-identity { min-height: 112px; gap: 12px; padding: 17px 14px; }
    .detail-identity .back-button { width: 30px; height: 36px; }
    .detail-avatar { width: 58px; height: 58px; border-radius: 18px; font-size: 23px; }
    .detail-name h1 { font-size: 21px; }
    .detail-name span { font-size: 13px; }
    .detail-card { margin-top: 14px; border-radius: 22px; }
    .release-card { padding: 21px 19px; }
    .detail-release h2 { font-size: 18px; }
    .detail-asset, .detail-extension { font-size: 13px; }
    .source-card { padding: 19px 19px 0; }
    .detail-repository { font-size: 14px; }
    :global(.detail-download) { width: calc(100% + 38px); min-height: 58px; margin-right: -19px; margin-left: -19px; font-size: 14px; }
    .detail-actions { gap: 8px; margin-top: 14px; padding: 17px 12px; border-radius: 22px; }
    .detail-install-button { min-width: 82px; padding: 0 12px; font-size: 13px; }
  }

  .search-and-controls {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: 1;
    justify-content: flex-end;
  }
  .control-buttons {
    display: flex;
    flex: 0 0 auto;
    align-items: center;
    gap: 4px;
    transform: none;
  }
  .search-box :global(.icon-button),
  .search-box :global(.actions-button) {
    height: 28px;
    margin: 0;
    align-self: center;
  }
  .search-box :global(.icon-button) {
    min-width: 28px;
    width: 28px;
    padding: 0;
  }
  .search-box :global(.actions-button) {
    min-width: 0;
    padding: 0 10px;
    font-size: 11px;
  }
  .control-buttons :global(.mdc-button.icon-button),
  .views-menu .icon-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    min-width: 28px;
    height: 28px;
    margin: 0;
    padding: 0;
  }
  .control-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 16px;
    height: 28px;
    margin: 0;
    color: var(--muted, #6b6a78);
    font-size: 12px;
    line-height: 1;
  }
  .control-buttons :global(.icon-button svg) {
    width: 20px;
    height: 20px;
    fill: currentColor;
    stroke: none;
  }
  :global(.app-card--selected) {
    border-color: var(--accent, #705394);
    background: color-mix(in srgb, var(--accent, #705394) 5%, transparent);
  }
  .category-badges {
    display: flex;
    gap: 4px;
    margin-left: 8px;
    flex-wrap: wrap;
  }
  .category-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 6px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent, #705394) 15%, transparent);
    color: var(--accent-strong, #60427f);
    font-size: 9px;
    font-weight: 600;
    line-height: 1.2;
    white-space: nowrap;
  }

  .bottom-sheet-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.3);
    z-index: 100;
    animation: fade-in 0.2s ease-out;
    border: none;
    padding: 0;
    margin: 0;
    cursor: pointer;
  }
  .bottom-sheet {
    position: fixed;
    bottom: 0;
    left: 0;
    right: 0;
    z-index: 101;
    background: var(--surface-raised, #fffaff);
    border-radius: 24px 24px 0 0;
    box-shadow: 0 -4px 20px rgba(0, 0, 0, 0.15);
    animation: slide-up 0.3s ease-out;
    max-height: 85vh;
    display: flex;
    flex-direction: column;
  }
  .filter-sheet {
    width: 100%;
    max-width: 480px;
    margin: 0 auto;
  }
  .actions-sheet {
    width: 100%;
    max-width: 480px;
    margin: 0 auto;
  }
  .sheet-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 20px 24px;
    border-bottom: 1px solid var(--border, #e9e0ec);
  }
  .sheet-header h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    color: var(--text, #24212a);
  }
  .close-button {
    display: grid;
    width: 40px;
    height: 40px;
    place-items: center;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--muted, #56515d);
    cursor: pointer;
    transition: background 0.16s ease, color 0.16s ease;
  }
  .close-button:hover {
    background: var(--surface-muted, #eee7f0);
    color: var(--accent, #705394);
  }
  .sheet-content {
    padding: 20px 24px;
    overflow-y: auto;
    flex: 1;
  }
  .filter-section {
    margin-bottom: 24px;
  }
  .filter-section:last-child {
    margin-bottom: 0;
  }
  .filter-section h3 {
    margin: 0 0 12px;
    font-size: 13px;
    font-weight: 600;
    color: var(--subtle, #817b87);
    text-transform: uppercase;
    letter-spacing: 0.5px;
  }
  .filter-field {
    display: grid;
    gap: 6px;
    margin-bottom: 12px;
  }
  .filter-field:last-child {
    margin-bottom: 0;
  }
  .filter-label {
    font-size: 12px;
    color: var(--muted, #56515d);
  }
  .filter-field input,
  .filter-field select {
    padding: 10px 12px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 10px;
    background: var(--surface, #f7f0f8);
    color: var(--text, #24212a);
    font: inherit;
    font-size: 14px;
  }
  .filter-field input:focus,
  .filter-field select:focus {
    outline: none;
    border-color: var(--accent, #705394);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent, #705394) 20%, transparent);
  }
  .filter-toggle {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 0;
    cursor: pointer;
  }
  .filter-toggle input[type="checkbox"] {
    width: 20px;
    height: 20px;
    accent-color: var(--accent, #705394);
    flex-shrink: 0;
  }
  .filter-toggle span {
    font-size: 14px;
    color: var(--text, #24212a);
  }
  .category-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .category-chip {
    padding: 6px 12px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 999px;
    background: var(--surface, #f7f0f8);
    color: var(--muted, #56515d);
    font-size: 12px;
    cursor: pointer;
    transition: all 0.16s ease;
  }
  .category-chip:hover {
    border-color: var(--accent, #705394);
    color: var(--accent-strong, #60427f);
  }
  .category-chip.active {
    background: var(--accent, #705394);
    border-color: var(--accent, #705394);
    color: white;
  }
  .sheet-actions {
    display: flex;
    justify-content: flex-end;
    gap: 12px;
    padding: 16px 24px;
    border-top: 1px solid var(--border, #e9e0ec);
    background: var(--surface, #f7f0f8);
    border-radius: 0 0 24px 24px;
  }
  .secondary-button {
    padding: 10px 20px;
    border: 1px solid var(--border, #e9e0ec);
    border-radius: 10px;
    background: var(--surface-raised, #fffaff);
    color: var(--text, #24212a);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: all 0.16s ease;
  }
  .secondary-button:hover {
    background: var(--surface-muted, #eee7f0);
    border-color: var(--accent, #705394);
  }
  .action-list {
    display: grid;
    gap: 4px;
  }
  .action-item {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 14px 16px;
    border: 0;
    border-radius: 10px;
    background: transparent;
    color: var(--text, #24212a);
    font-size: 14px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: background 0.16s ease;
  }
  .action-item:hover {
    background: var(--surface-muted, #eee7f0);
  }
  .action-item.destructive {
    color: #b84b48;
  }
  .action-item.destructive:hover {
    background: color-mix(in srgb, #b84b48 10%, transparent);
  }
  .action-item svg {
    flex: 0 0 auto;
    color: var(--muted, #56515d);
  }
  .action-item.destructive svg {
    color: #b84b48;
  }

  @keyframes fade-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  @keyframes slide-up {
    from { transform: translateY(100%); opacity: 0; }
    to { transform: translateY(0); opacity: 1; }
  }
</style>
