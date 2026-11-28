<script lang="ts">
  import { onMount, tick } from "svelte";
  import { beforeNavigate, goto } from "$app/navigation";
  import { enable, disable, isEnabled } from "@tauri-apps/plugin-autostart";
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { createBackup, parseBackup, parseGistId, restoreSources, type Backup } from "#lib/backup";
  import { registerCommand } from "#lib/commands";
  import { cacheGists, clearCachedGists, readCachedGists, chooseMainBackup, type Gist, type GistRevision } from "#lib/gists";
  import { getSetting, getSettings, loadSettings, setSetting, updateSettings, type Settings } from "#lib/settings.svelte";
  import { normalizeUpdateCheckInterval, updateCheckIntervals, type UpdateCheckInterval } from "#lib/updateSchedule";
  import { showSnackbar } from "#lib/snackbar.svelte";
  import { clearReleaseNotesTranslationCache, preloadTranslationModel } from "#lib/releaseNotes";

  let backgroundEnabled = $state(false);
  let startOnLogin = $state(false);
  let updateCheckInterval = $state<UpdateCheckInterval>("disabled");
  let releaseNotesTranslationEnabled = $state(false);
  let releaseNotesTranslationLanguage = $state("en");
  let translationCacheStatus = $state("");

  function clearTranslationCache(): void {
    const removed = clearReleaseNotesTranslationCache();
    translationCacheStatus = removed === 1 ? "Cleared 1 saved translation." : `Cleared ${removed} saved translations.`;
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
    disabled: "Off",
    hourly: "Hourly",
    daily: "Daily",
    weekly: "Weekly",
    monthly: "Monthly",
  };
  const updateCheckDescriptions: Record<UpdateCheckInterval, string> = {
    disabled: "Only check when you ask. Updainium won't look for updates in the background.",
    hourly: "Check your apps every hour and send one summary notification when updates are found.",
    daily: "Check your apps once a day and send one summary notification when updates are found.",
    weekly: "Check your apps once a week and send one summary notification when updates are found.",
    monthly: "Check your apps once a month and send one summary notification when updates are found.",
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
        title: "Back to apps",
        category: "Settings",
        keywords: ["library", "home"],
        when: () => !busy,
        run: () => goto("/"),
      }),
      registerCommand({
        id: "settings.export",
        title: "Export settings",
        category: "Settings",
        keywords: ["backup", "json"],
        when: () => !busy,
        run: () => run(exportJson),
      }),
      registerCommand({
        id: "settings.import",
        title: "Import settings",
        category: "Settings",
        keywords: ["backup", "json"],
        when: () => !busy,
        run: () => run(importJson),
      }),
      registerCommand({
        id: "settings.loadBackups",
        title: "Load GitHub backups",
        category: "GitHub",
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
              showSnackbar("GitHub rejected your saved API token. Update checks fall back to anonymous requests; remove it and save a new one to keep checks reliable.", 10000, "error");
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
    connectionStatus = "Connecting to GitHub…";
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
      showSnackbar(connectionStatus.startsWith("Uploading")
        ? "Cancelled. An upload already received by GitHub may still have been saved."
        : "Cancelled.");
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
    }, await isEnabled()), null, 2);
  }

  async function exportJson(): Promise<void> {
    const saved = await invoke<boolean>("export_settings_file", { content: await backupContent() });
    if (saved) showSnackbar("JSON backup saved.");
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
    const previousAutostart = await isEnabled();
    const previousBackground = getSettings().backgroundEnabled;
    const current = importMode === "merge" ? getSettings().sources : [];
    const nextSources = restoreSources(backup, current, importMode);
    try {
      if (applyPreferences) {
        if (backup.settings.startOnLogin) await enable(); else await disable();
        await invoke("set_background_mode", { enabled: backup.settings.backgroundEnabled });
      }
      await updateSettings((current) => ({
        ...current,
        sources: nextSources,
        backgroundEnabled: applyPreferences ? backup.settings.backgroundEnabled : current.backgroundEnabled,
        startOnLogin: applyPreferences ? backup.settings.startOnLogin : current.startOnLogin,
        mainBackups: backup.settings.mainBackups ? { ...current.mainBackups, ...backup.settings.mainBackups } : current.mainBackups,
        plugins: backup.settings.plugins ? { ...current.plugins, ...backup.settings.plugins } : current.plugins,
      }));
    } catch (cause) {
      const rollbackErrors: string[] = [];
      try { await updateSettings(() => oldSettings); } catch (rollback) { rollbackErrors.push(messageOf(rollback)); }
      if (applyPreferences) {
        for (const restore of [
          () => previousAutostart ? enable() : disable(),
          () => invoke("set_background_mode", { enabled: previousBackground }),
        ]) {
          try { await restore(); } catch (rollback) { rollbackErrors.push(messageOf(rollback)); }
        }
      }
      throw new Error(`Import failed: ${messageOf(cause)}${rollbackErrors.length ? ` Some settings could not be restored: ${rollbackErrors.join("; ")}` : " Your previous settings were restored."}`);
    }
    if (applyPreferences) {
      backgroundEnabled = backup.settings.backgroundEnabled;
      startOnLogin = backup.settings.startOnLogin;
    }
    pendingBackup = null;
    showSnackbar(`Import complete. ${nextSources.length} apps in your catalog. Return to Apps to check their releases on this computer.`);
  }

  async function loadGists(): Promise<void> {
    connectionStatus = "Connecting to GitHub and loading backups…";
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
    connectionStatus = "Checking the latest backup on GitHub…";
    const info = await invoke<{ gist: Gist; revision: string }>("github_backup_info", { id: selectedGist });
    if (attempt !== githubAttempt) return;
    gists = gists.map((gist) => gist.id === info.gist.id ? info.gist : gist);
    cacheGists(login, gists);
    expectedRevision = info.revision;
    confirmUpload = true;
  }

  async function prepareRestore(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = "Loading backup revision history from GitHub…";
    const history = await invoke<GistRevision[]>("github_backup_history", { id: selectedGist });
    if (attempt !== githubAttempt) return;
    revisions = history;
    selectedRevision = "";
    showRestore = true;
  }

  async function connectToken(): Promise<void> {
    const attempt = githubAttempt;
    const token = accessToken.trim();
    connectionStatus = "Validating your token and saving sign-in. If macOS asks for Keychain access, allow it to continue.";
    const account = await invoke<{ login: string }>("github_connect_token", { accessToken: token });
    if (attempt !== githubAttempt) return;
    accessToken = "";
    login = account.login;
    connectionStatus = `Connected as ${login}. Loading backups…`;
    await loadGists();
    showSnackbar(`Connected as ${login}.`);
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
    showSnackbar("Disconnected from GitHub on this device.");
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
      showSnackbar("Token saved. Release and update checks will now use it.");
    });
  }

  async function clearApiToken(): Promise<void> {
    await runApiToken(async () => {
      await invoke("github_api_token_clear");
      apiTokenSaved = false;
      showSnackbar("GitHub API token removed. Checks fall back to anonymous requests.");
    });
  }

  async function openGist(input: string): Promise<void> {
    await openUrl(`https://gist.github.com/${parseGistId(input)}`);
  }

  async function uploadGist(id: string | null): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = "Uploading your backup to GitHub…";
    const content = await backupContent();
    if (attempt !== githubAttempt) return;
    const gist = await invoke<Gist>("github_write_backup", { id, content, isPublic: gistVisibility === "public", expectedRevision: id ? expectedRevision : null });
    if (attempt !== githubAttempt) return;
    confirmUpload = false;
    selectMainBackup(gist.id);
    await loadGists();
    showSnackbar(`Backup saved to a ${gist.public ? "public" : "secret"} GitHub gist: https://gist.github.com/${gist.id}`);
  }

  async function downloadGist(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = "Downloading your backup from GitHub…";
    const content = await invoke<string>("github_read_backup", { id: parseGistId(selectedGist), revision: selectedRevision || null });
    if (attempt === githubAttempt) previewImport(content);
  }

  async function importSharedGist(): Promise<void> {
    const attempt = githubAttempt;
    connectionStatus = "Downloading the shared gist from GitHub…";
    const content = await invoke<string>("github_read_backup", { id: parseGistId(sharedGist) });
    if (attempt === githubAttempt) previewImport(content, false);
  }

  onMount(async () => {
    await loadSettings();
    backgroundEnabled = getSettings().backgroundEnabled;
    updateCheckInterval = normalizeUpdateCheckInterval(getSetting("plugins.updateChecks.interval"));
    releaseNotesTranslationEnabled = getSetting("plugins.releaseNotes.enabled") === true;
    releaseNotesTranslationLanguage = (getSetting("plugins.releaseNotes.language") as string) || "en";
    try {
      startOnLogin = await isEnabled();
    } catch (cause) {
      showSnackbar(messageOf(cause), 6000, "error");
    } finally {
      ready = true;
    }
  });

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
      if (enabled) await enable();
      else await disable();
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
    releaseNotesTranslationDownloadProgress = "Downloading translation model…";
    releaseNotesTranslationDownloadPct = 0;
    try {
      await preloadTranslationModel("en", releaseNotesTranslationLanguage, (status) => {
        releaseNotesTranslationDownloadProgress = status;
        // Parse percentage if present
        const match = status.match(/(\d+)%/);
        if (match) releaseNotesTranslationDownloadPct = Number(match[1]);
      });
      await setReleaseNotesTranslationEnabled(true);
      releaseNotesTranslationConfirmOpen = false;
      releaseNotesTranslationDownloadProgress = null;
      releaseNotesTranslationDownloadPct = 0;
      showSnackbar("Local translation enabled.", 4000, "info");
    } catch (cause) {
      releaseNotesTranslationDownloadProgress = `Failed: ${cause instanceof Error ? cause.message : String(cause)}`;
      showSnackbar(`Model download failed: ${cause instanceof Error ? cause.message : String(cause)}`, 6000, "error");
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
  <title>Updainium — Settings</title>
  <meta name="description" content="Configure how Updainium starts and runs." />
</svelte:head>

{#snippet backupVisibility()}
  <label class="field">Backup visibility
    <select bind:value={gistVisibility} disabled={busy}>
      <option value="secret">Secret — unlisted, readable by anyone with the link</option>
      <option value="public">Public — visible to everyone and discoverable on GitHub</option>
    </select>
  </label>
  {#if gistVisibility === "public"}<p class="warning">A public backup shares your tracked apps and startup preferences with everyone.</p>{/if}
{/snippet}

<main class="settings-page">
  <section class="content">
      <div class="page-heading">
      <a class="back-button" href="/" aria-label="Back to apps" data-tooltip="Back to apps">
        <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M640-80 240-480l400-400 71 71-329 329 329 329-71 71Z"/></svg>
      </a>
      <div>
        <h1>Settings</h1>
        <p>App behavior, backups, and migration</p>
        </div>
      </div>

      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="startup-heading">
        <h2 id="startup-heading">App behavior</h2>
        <label class="setting-row">
          <span class="setting-copy">
            <strong>Keep running in the background</strong>
            <span>Keep Updainium available in the system tray when its window is closed.</span>
          </span>
          <span class="material-switch">
            <input
              type="checkbox"
              checked={backgroundEnabled}
              disabled={!ready || busy}
              onchange={(event) => run(() => setBackgroundEnabled(event.currentTarget.checked))}
            />
            <span class="switch-track"></span>
          </span>
        </label>
        <label class="setting-row">
          <span class="setting-copy">
            <strong>Start when the system starts</strong>
            <span>Launch Updainium automatically when you sign in.</span>
          </span>
          <span class="material-switch">
            <input
              type="checkbox"
              checked={startOnLogin}
              disabled={!ready || busy}
              onchange={(event) => run(() => setStartOnLogin(event.currentTarget.checked))}
            />
            <span class="switch-track"></span>
          </span>
        </label>
      </section>
      <section class="settings-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="update-checks-heading" style="margin-top: 24px;">
        <h2 id="update-checks-heading">Automatic update checks</h2>
        <div class="setting-row interval-row">
          <span class="setting-copy">
            <strong>Frequency: {updateCheckLabels[updateCheckInterval]}</strong>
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
                aria-label="Automatic update check interval"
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
        <h2 id="release-notes-translation-heading">Release notes translation</h2>
        <div class="group-body">
          <label class="setting-row">
            <span class="setting-copy">
              <strong>Translate release notes locally</strong>
              <span>Translate release notes on this device. No release content is sent to external services.</span>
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
          <label class="field">Preferred language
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
            <button class="secondary" type="button" disabled={busy} onclick={clearTranslationCache}>Clear translation cache</button>
          </div>
          {#if translationCacheStatus}
            <p style="margin: 0 26px 18px; font-size: 13px;">{translationCacheStatus}</p>
          {/if}
        </div>
      </section>
      <section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="backup-heading">
        <h2 id="backup-heading">Import and export</h2>
        <div class="group-body">
          <p>Move your tracked apps and startup preferences between computers using a JSON backup. Downloaded files, release caches, and GitHub credentials are excluded.</p>
          <div class="actions">
            <button disabled={!ready || busy} onclick={() => run(exportJson)}>Export JSON</button>
            <button disabled={!ready || busy} onclick={() => run(importJson)}>Import JSON</button>
          </div>
          <label class="field">Import from a shared gist
            <input bind:value={sharedGist} disabled={busy} placeholder="https://gist.github.com/username/gist-id or a gist ID" />
          </label>
          <p>Import apps someone shared with you. Sign-in is not required for public or secret gists.</p>
          <div class="actions"><button class="secondary" disabled={!ready || busy || !sharedGist.trim()} onclick={() => runGithub(importSharedGist)}>Preview gist import</button></div>
        </div>
      </section>

      {#if pendingBackup}
        <section class="settings-group backup-group review-panel" aria-labelledby="preview-heading">
          <h2 id="preview-heading">Review backup</h2>
          <div class="group-body">
            <p>{pendingBackup.sources.length} apps · Exported {pendingBackup.exportedAt}</p>
            {#if pendingBackup.sources.length}
              <ul>{#each pendingBackup.sources.slice(0, 8) as source}<li>{source.repo}</li>{/each}</ul>
              {#if pendingBackup.sources.length > 8}<p>And {pendingBackup.sources.length - 8} more apps.</p>{/if}
            {/if}
            <label class="field">Import behavior
              <select bind:value={importMode} disabled={busy}>
                <option value="merge">Add to current apps — keep existing apps and add missing apps</option>
                <option value="replace">Clean and import — replace the entire app catalog</option>
              </select>
            </label>
            {#if importMode === "replace"}<p class="warning">This replaces all currently tracked apps with the apps in this backup.</p>{/if}
            <label class="check-field"><input type="checkbox" bind:checked={applyPreferences} disabled={busy} />Apply startup and background preferences</label>
            <p>Backup preferences: background {pendingBackup.settings.backgroundEnabled ? "on" : "off"}, start on login {pendingBackup.settings.startOnLogin ? "on" : "off"}.</p>
            <p>App identifiers and file preferences are preserved. You may need to adjust them when moving to a different operating system.</p>
            <div class="actions">
              <button disabled={busy} onclick={() => run(applyImport)}>Confirm import</button>
              <button class="secondary" disabled={busy} onclick={() => pendingBackup = null}>Cancel</button>
            </div>
          </div>
        </section>
      {/if}

      <section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="github-heading">
        <h2 id="github-heading">GitHub Gist backups</h2>
        <div class="group-body">
          <p>Save and restore the same JSON backup through your GitHub account, or share your app catalog with a gist link.</p>
          {#if githubBusy}<p role="status" aria-live="polite">{connectionStatus || "Working with GitHub…"}</p>{/if}
          {#if login}
            <div class="account-row"><strong>Connected as {login}</strong><button class="secondary" disabled={busy} onclick={() => runGithub(disconnect)}>Disconnect</button></div>
            <p>Your sign-in is saved in this computer’s system credential store. Tokens are never included in JSON or gist backups.</p>
            {#if !backupsLoaded}
              <p>Load your existing backups before creating or updating one.</p>
              <div class="actions"><button disabled={busy} onclick={() => runGithub(loadGists)}>Load backups</button></div>
            {:else if !gists.length}
              <p>Create your main backup once, then update the same gist. Older versions stay in its revision history.</p>
              {@render backupVisibility()}
              <div class="actions">
                <button disabled={!ready || busy} onclick={() => runGithub(() => uploadGist(null))}>Create backup</button>
                <button class="secondary" disabled={busy} onclick={() => runGithub(loadGists)}>Refresh</button>
              </div>
            {:else}
              {#if gists.length > 1}
                <label class="field">Main backup
                  <select value={selectedGist} disabled={busy} onchange={(event) => selectMainBackup(event.currentTarget.value)}>
                    <option value="">Choose your main backup</option>
                    {#each gists as gist}<option value={gist.id}>{gist.description || "Updainium backup"} · {new Date(gist.updated_at).toLocaleString()} · {gist.id.slice(0, 8)} · {gist.public ? "public" : "secret"}</option>{/each}
                  </select>
                </label>
                <p>Your choice is remembered for this GitHub account on this computer. Other gists are kept.</p>
              {/if}
              {#if mainBackup}
                <p><strong>Main backup · {mainBackup.public ? "Public" : "Secret"}</strong><br />Last updated {new Date(mainBackup.updated_at).toLocaleString()}</p>
                <p>Updates reuse this gist and preserve its previous versions.</p>
              {:else}
                <p>Select the gist you want to keep updating.</p>
              {/if}
              <div class="actions">
                <button disabled={!ready || busy || !mainBackup} onclick={() => runGithub(prepareUpdate)}>Update backup</button>
                <button class="secondary" disabled={!ready || busy || !mainBackup} onclick={() => runGithub(prepareRestore)}>Restore backup</button>
                <button class="secondary" disabled={busy || !mainBackup} onclick={() => runGithub(() => openGist(selectedGist))}>Open gist</button>
                <button class="secondary" disabled={busy} onclick={() => runGithub(loadGists)}>Refresh</button>
              </div>
              {#if confirmUpload && mainBackup}
                <div class="upload-confirm">
                  <p>The latest backup was updated {new Date(mainBackup.updated_at).toLocaleString()}. Check this date if another computer also uses this backup.</p>
                  <p>Upload your current apps and preferences as a new revision? Existing revisions and visibility will be preserved.</p>
                  <div class="actions">
                    <button disabled={busy} onclick={() => runGithub(() => uploadGist(selectedGist))}>Confirm update</button>
                    <button class="secondary" disabled={busy} onclick={() => confirmUpload = false}>Cancel</button>
                  </div>
                </div>
              {/if}
              {#if showRestore}
                <div class="upload-confirm">
                  <label class="field">Version to restore
                    <select bind:value={selectedRevision} disabled={busy}>
                      <option value="">Latest version</option>
                      {#each revisions.slice(1) as revision}<option value={revision.version}>{new Date(revision.committed_at).toLocaleString()} · {revision.version.slice(0, 8)}</option>{/each}
                    </select>
                  </label>
                  <p>Choose the latest backup or an older revision. You can review the apps and choose add or replace before importing.</p>
                  <div class="actions">
                    <button disabled={busy} onclick={() => runGithub(downloadGist)}>Preview restore</button>
                    <button class="secondary" disabled={busy} onclick={() => showRestore = false}>Cancel</button>
                  </div>
                </div>
              {/if}
              <details class="additional-backup">
                <summary>Create a separate backup</summary>
                <p>Use another gist for a separate app collection. It becomes your main backup; existing gists are kept.</p>
                {@render backupVisibility()}
                <div class="actions"><button class="secondary" disabled={!ready || busy} onclick={() => runGithub(() => uploadGist(null))}>Create separate backup</button></div>
              </details>
            {/if}
          {:else}
            <p>Create a GitHub personal access token with the <strong>gist</strong> scope, then paste it here. A fine-grained token with Gists read and write permission also works.</p>
            <div class="actions">
              <button type="button" class="secondary" disabled={busy} onclick={() => runGithub(() => openUrl("https://github.com/settings/tokens/new?scopes=gist&description=Updainium"))}>Create GitHub token</button>
            </div>
            <form onsubmit={(event) => { event.preventDefault(); if (accessToken.trim()) void runGithub(connectToken); }}>
              <label class="field">GitHub token<input type="password" bind:value={accessToken} disabled={busy} autocomplete="off" spellcheck="false" /></label>
              <div class="actions"><button type="submit" disabled={busy || !accessToken.trim()}>{githubBusy ? "Connecting…" : "Connect token"}</button></div>
            </form>
          {/if}
        </div>
      </section>

      <section class="settings-group backup-group" class:review-dimmed={!!pendingBackup} inert={!!pendingBackup} aria-labelledby="api-token-heading">
        <h2 id="api-token-heading">GitHub API token</h2>
        <div class="group-body">
          <p>Release and update checks contact the GitHub API. In some regions or behind some networks, GitHub blocks unauthenticated requests. A personal access token keeps those checks reliable. This is separate from the gist-backup sign-in and does not need the gist scope.</p>
          {#if apiTokenSaved}
            <div class="account-row">
              <strong>A GitHub API token is saved on this device</strong>
              <button class="secondary" disabled={busy} onclick={clearApiToken}>{apiTokenBusy ? "Removing…" : "Remove token"}</button>
            </div>
            <p>It is stored in this computer’s system credential store and never included in JSON or gist backups.</p>
          {:else}
            <p>Create a token without any scopes — a plain classic token can read public repository data — then paste it here. The token is checked against GitHub before saving.</p>
            <div class="actions">
              <button type="button" class="secondary" disabled={busy} onclick={() => void openUrl("https://github.com/settings/tokens/new?description=Updainium")}>Create GitHub token</button>
            </div>
            <form onsubmit={(event) => { event.preventDefault(); if (apiToken.trim()) void saveApiToken(); }}>
              <label class="field">GitHub token<input type="password" bind:value={apiToken} disabled={busy} autocomplete="off" spellcheck="false" /></label>
              <div class="actions"><button type="submit" disabled={busy || !apiToken.trim()}>{apiTokenBusy ? "Verifying…" : "Save token"}</button></div>
            </form>
          {/if}
        </div>
      </section>
      {#if busy}<p role="status" class="busy-status">Working…</p>{/if}
  </section>
</main>

<dialog bind:this={githubDialog} class="github-progress" aria-labelledby="github-progress-title" oncancel={(event) => { event.preventDefault(); void cancelGithub(); }}>
  <h2 id="github-progress-title">Connecting to GitHub</h2>
  <div class="group-body">
    <div class="progress-track" aria-hidden="true"><span></span></div>
    <p role="status" aria-live="polite">{connectionStatus || "Waiting for GitHub…"}</p>
    <div class="actions"><button class="secondary" disabled={cancellingGithub} onclick={cancelGithub}>{cancellingGithub ? "Cancelling…" : "Cancel"}</button></div>
  </div>
</dialog>
{#if releaseNotesTranslationConfirmOpen}
  <dialog bind:this={releaseNotesTranslationDialog} class="release-notes-translation-dialog" aria-labelledby="rnt-dialog-title" oncancel={(event) => { event.preventDefault(); cancelReleaseNotesTranslation(); }}>
    <h2 id="rnt-dialog-title">Enable local translation?</h2>
    <div class="group-body">
      <p>Local translation may require significant memory and storage. A comfortable setup is at least 4 GB of RAM (8 GB recommended) and roughly 60–140 MB per language model. Models are downloaded on demand when you first translate.</p>
      <p>If local translation is unavailable or fails, Updainium keeps showing the original release notes.</p>
      {#if releaseNotesTranslationDownloadProgress}
        <p class="release-notes-translation-legend">{releaseNotesTranslationDownloadProgress}</p>
        <div class="progress-track" aria-hidden="true">
          <span style="width: {releaseNotesTranslationDownloadPct}%"></span>
        </div>
      {/if}
      <div class="actions">
        <button class="secondary" type="button" disabled={releaseNotesTranslationPending} onclick={cancelReleaseNotesTranslation}>Cancel</button>
        <button type="button" disabled={releaseNotesTranslationPending} onclick={confirmReleaseNotesTranslation}>
          {releaseNotesTranslationPending ? "Downloading…" : "Download and enable"}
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
