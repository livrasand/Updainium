<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { ask, open, save } from "@tauri-apps/plugin-dialog";
  import { readFile, readTextFile, writeFile } from "@tauri-apps/plugin-fs";
  import JSZip from "jszip";
  import { exportProfileToJSON, importProfileFromJSON, profileManager, type Profile } from "../../lib/profiles/index.ts";
  import { showSnackbar } from "../../lib/snackbar.svelte.ts";
  import { t } from "../../lib/i18n.ts";
  import ProfileCreationDialog from "../../lib/components/ProfileCreationDialog.svelte";
  import ProfileTable from "../../lib/components/ProfileTable.svelte";
  import ProfileSettingsPanel from "../../lib/components/ProfileSettingsPanel.svelte";

  let profiles = $state<Profile[]>([]);
  let activeProfile = $state<Profile | null>(null);
  let selectedProfile = $state<Profile | null>(null);
  let showCreateDialog = $state(false);
  let loading = $state(true);

  onMount(async () => {
    await loadProfiles();
  });

  async function loadProfiles() {
    loading = true;
    try {
      profiles = await profileManager.getProfiles();
      activeProfile = await profileManager.getActiveProfile();
      selectedProfile = activeProfile;
    } catch (error) {
      console.error("Failed to load profiles:", error);
    } finally {
      loading = false;
    }
  }

  async function handleCreate(
    name: string,
    type: "workflow" | "platform",
    options?: {
      workflowType?: "dev" | "prod" | "utils" | "gaming" | "custom";
      platform?: "macos" | "linux" | "windows";
      description?: string;
    },
  ) {
    try {
      const newProfile = await profileManager.createProfile(name, type, options);
      await loadProfiles();
      selectedProfile = newProfile;
    } catch (error) {
      console.error("Failed to create profile:", error);
      throw error;
    }
  }

  async function handleRename(profileId: string, newName: string) {
    try {
      await profileManager.renameProfile(profileId, newName);
      await loadProfiles();
      const updated = profiles.find((p) => p.id === profileId);
      if (updated) selectedProfile = updated;
    } catch (error) {
      console.error("Failed to rename profile:", error);
      throw error;
    }
  }

  async function handleDelete(profileId: string) {
    try {
      await profileManager.deleteProfile(profileId);
      await loadProfiles();
      selectedProfile = activeProfile;
    } catch (error) {
      console.error("Failed to delete profile:", error);
      throw error;
    }
  }

  async function handleDuplicate(profileId: string) {
    try {
      const duplicated = await profileManager.duplicateProfile(profileId);
      await loadProfiles();
      selectedProfile = duplicated;
    } catch (error) {
      console.error("Failed to duplicate profile:", error);
      throw error;
    }
  }

  function profileFileName(profile: Profile): string {
    return `profile-${profile.name.replace(/[^a-zA-Z0-9_-]/g, "-")}.json`;
  }

  async function handleExport(profileId: string) {
    const profile = profiles.find((p) => p.id === profileId);
    if (!profile) return;
    try {
      await invoke<boolean>("export_settings_file", {
        content: exportProfileToJSON(profile),
        fileName: profileFileName(profile),
      });
    } catch (error) {
      showSnackbar(error instanceof Error ? error.message : String(error), 6000, "error");
    }
  }

  async function handleExportAll() {
    try {
      const path = await save({ defaultPath: "updainium-profiles.zip", filters: [{ name: "ZIP", extensions: ["zip"] }] });
      if (!path) return;
      const zip = new JSZip();
      for (const profile of profiles) zip.file(profileFileName(profile), exportProfileToJSON(profile));
      await writeFile(path, await zip.generateAsync({ type: "uint8array" }));
    } catch (error) {
      showSnackbar(error instanceof Error ? error.message : String(error), 6000, "error");
    }
  }

  async function importProfileText(content: string) {
    const name = importProfileFromJSON(content).name;
    const existing = profiles.find((p) => p.name === name);
    if (existing && (await ask(t("profiles.mergeConfirm", { name }), { kind: "info" }))) {
      const merged = await profileManager.mergeImportedProfile(content, existing.id);
      await loadProfiles();
      selectedProfile = profiles.find((p) => p.id === merged.id) ?? null;
      return;
    }
    const imported = await profileManager.importProfile(content);
    await loadProfiles();
    selectedProfile = profiles.find((p) => p.id === imported.id) ?? null;
  }

  async function handleImport() {
    try {
      const selected = await open({ multiple: false, filters: [{ name: "Profiles", extensions: ["json", "zip"] }] });
      if (typeof selected !== "string") return;
      if (selected.toLowerCase().endsWith(".zip")) {
        const zip = await JSZip.loadAsync(await readFile(selected));
        for (const entry of Object.values(zip.files)) {
          if (!entry.dir && entry.name.endsWith(".json")) await importProfileText(await entry.async("string"));
        }
      } else {
        await importProfileText(await readTextFile(selected));
      }
    } catch (error) {
      showSnackbar(error instanceof Error ? error.message : String(error), 6000, "error");
    }
  }

  async function handleUpdateSettings(settings: any) {
    if (!selectedProfile) return;
    try {
      await profileManager.updateProfileSettings(selectedProfile.id, settings);
      await loadProfiles();
      const updated = profiles.find((p) => p.id === selectedProfile?.id);
      if (updated) selectedProfile = updated;
    } catch (error) {
      console.error("Failed to update profile settings:", error);
      throw error;
    }
  }
</script>

<section class="settings-group" aria-labelledby="profiles-heading" style="margin-top: var(--space-24);">
  <h2 id="profiles-heading" class="md-typescale-title-medium">
    <svg class="section-icon" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="currentColor" aria-hidden="true"><path d="M5,17.85q1.35-1.33 3.14-2.09T12,15t3.86,0.76T19,17.85V5H5V17.85Zm9.48-5.88Q15.5,10.95 15.5,9.5T14.48,7.02T12,6T9.53,7.02T8.5,9.5t1.03,2.47T12,13t2.48-1.03ZM5,21q-0.83,0-1.41-0.59T3,19V5Q3,4.17 3.59,3.59T5,3H19q0.83,0 1.41,0.59T21,5V19q0,0.82-0.59,1.41T19,21H5Zm1.73-2H17.28q-1.1-0.98-2.49-1.49T12,17T9.19,17.51Q7.78,18.02 6.73,19Zm4.21-8.44Q10.5,10.13 10.5,9.5t0.44-1.06T12,8t1.06,0.44T13.5,9.5t-0.44,1.06T12,11t-1.06-0.44ZM12,11.43Z"/></svg>
    {t("settingsPage.profiles")}
  </h2>
  <p class="section-guide">{t("guide.profiles")}</p>

  {#if loading}
    <div class="loading">{t("profiles.loading")}</div>
  {:else}
    <div class="profiles-container">
      <div class="profiles-info">
        <div class="info-card">
          <div class="info-label">{t("profiles.activeProfile")}</div>
          <div class="info-value">{activeProfile?.name || "—"}</div>
          <div class="info-detail">{t("profiles.apps", { count: activeProfile?.metadata.appCount || 0 })}</div>
        </div>
      </div>

      <div class="profiles-list">
        <div class="list-header">
          <h3 class="md-typescale-title-small">{t("profiles.allProfiles")}</h3>
          <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
          <md-outlined-button type="button" onclick={handleImport}>
            <md-icon slot="icon">upload</md-icon>
            {t("profiles.import")}
          </md-outlined-button>
          <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
          <md-outlined-button type="button" onclick={handleExportAll}>
            <md-icon slot="icon">download</md-icon>
            {t("profiles.exportAll")}
          </md-outlined-button>
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <md-filled-button
            type="button"
            onclick={() => (showCreateDialog = true)}
            onkeydown={(e: KeyboardEvent) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                showCreateDialog = true;
              }
            }}
          >
            <md-icon slot="icon">add</md-icon>
            {t("profiles.newProfile")}
          </md-filled-button>
        </div>

        <ProfileTable
          {profiles}
          activeProfileId={activeProfile?.id || ""}
          onRename={handleRename}
          onDelete={handleDelete}
          onDuplicate={handleDuplicate}
          onExport={handleExport}
        />
      </div>

      <div class="profiles-settings">
        <h3 class="md-typescale-title-small">{t("profiles.profileSettings")}</h3>
        <ProfileSettingsPanel
          profile={selectedProfile}
          onUpdate={handleUpdateSettings}
        />
      </div>
    </div>

    <ProfileCreationDialog
      open={showCreateDialog}
      onClose={() => (showCreateDialog = false)}
      onCreate={handleCreate}
    />
  {/if}
</section>

<style>
  .settings-group { max-width: 760px; overflow: hidden; border: 1px solid transparent; border-radius: 24px; background: var(--surface); }
  h2 { margin: 0; padding: var(--space-24) var(--space-24) var(--space-16); color: var(--text); font-size: var(--text-headline); font-weight: 500; }
  .section-icon { display: inline-flex; vertical-align: -5px; margin-right: var(--space-8); font-size: 22px; color: var(--accent); }
  .section-guide { margin: 0 0 var(--space-16); padding: 0 var(--space-24); color: var(--muted); font-size: var(--text-body); line-height: 1.5; }

  .loading {
    padding: var(--space-24);
    text-align: center;
    color: var(--md-sys-color-on-surface-variant);
  }

  .profiles-container {
    display: flex;
    flex-direction: column;
    gap: var(--space-24);
    margin-top: var(--space-16);
    padding: 0 var(--space-24) var(--space-24);
  }

  .profiles-info {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(250px, 1fr));
    gap: var(--space-16);
  }

  .info-card {
    padding: var(--space-16);
    border-radius: 12px;
    border: 1px solid var(--md-sys-color-outline);
    background-color: var(--md-sys-color-surface-container-low);
  }

  .info-label {
    font-size: var(--text-caption);
    color: var(--md-sys-color-on-surface-variant);
    text-transform: none;
    letter-spacing: 0;
  }

  .info-value {
    font-size: var(--text-headline);
    font-weight: 500;
    color: var(--md-sys-color-on-surface);
    margin-top: var(--space-8);
  }

  .info-detail {
    font-size: var(--text-caption);
    color: var(--md-sys-color-on-surface-variant);
    margin-top: var(--space-8);
  }

  .profiles-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-16);
  }

  .list-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .list-header h3 {
    margin: 0;
  }

  .profiles-settings {
    display: flex;
    flex-direction: column;
    gap: var(--space-16);
  }

  .profiles-settings h3 {
    margin: 0;
  }

  md-filled-button {
    --md-filled-button-container-color: var(--md-sys-color-primary);
    --md-filled-button-label-text-color: var(--md-sys-color-on-primary);
  }
</style>
