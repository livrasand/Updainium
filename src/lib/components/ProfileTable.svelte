<script lang="ts">
  import { t } from "../i18n.ts";
  import { profileManager, type Profile } from "../profiles/index.ts";

  interface Props {
    profiles: Profile[];
    activeProfileId: string;
    onRename?: (profileId: string, newName: string) => Promise<void>;
    onDelete?: (profileId: string) => Promise<void>;
    onDuplicate?: (profileId: string) => Promise<void>;
    onExport?: (profileId: string) => void;
  }

  let { profiles = [], activeProfileId = "", onRename, onDelete, onDuplicate, onExport }: Props = $props();

  let renaming = $state<string | null>(null);
  let renameValue = $state("");
  let loading = $state<string | null>(null);
  let pendingDelete = $state<string | null>(null);

  function startRename(profile: Profile) {
    renaming = profile.id;
    renameValue = profile.name;
  }

  async function confirmRename(profileId: string) {
    if (!renameValue.trim()) {
      renaming = null;
      return;
    }

    loading = profileId;
    try {
      await onRename?.(profileId, renameValue);
      renaming = null;
    } catch (error) {
      console.error("Failed to rename profile:", error);
    } finally {
      loading = null;
    }
  }

  function handleDelete(profileId: string) {
    pendingDelete = profileId;
  }

  async function confirmDelete() {
    const profileId = pendingDelete;
    pendingDelete = null;
    if (!profileId) return;
    loading = profileId;
    try {
      await onDelete?.(profileId);
    } catch (error) {
      console.error("Failed to delete profile:", error);
    } finally {
      loading = null;
    }
  }

  async function handleDuplicate(profileId: string) {
    loading = profileId;
    try {
      await onDuplicate?.(profileId);
    } catch (error) {
      console.error("Failed to duplicate profile:", error);
    } finally {
      loading = null;
    }
  }

  function getProfileIcon(profile: Profile): string {
    if (profile.type === "platform") {
      return profile.platform === "macos"
        ? "desktop_mac"
        : profile.platform === "linux"
          ? "laptop_chromebook"
          : "computer";
    }
    return profile.workflowType === "dev"
      ? "code"
      : profile.workflowType === "prod"
        ? "shield"
        : profile.workflowType === "utils"
          ? "settings"
          : profile.workflowType === "gaming"
            ? "sports_esports"
            : "folder";
  }
</script>

<div class="profile-table-container">
  <table class="profile-table" role="grid">
    <thead>
      <tr>
        <th>{t("profiles.colProfile")}</th>
        <th>{t("profiles.colType")}</th>
        <th>{t("profiles.colApps")}</th>
        <th>{t("profiles.colCreated")}</th>
        <th>{t("profiles.colActions")}</th>
      </tr>
    </thead>
    <tbody>
      {#each profiles as profile (profile.id)}
        <tr class:active={profile.id === activeProfileId}>
          <td class="name-cell">
            {#if renaming === profile.id}
              <md-outlined-text-field
                type="text"
                value={renameValue}
                oninput={(e: Event) => (renameValue = (e.target as HTMLInputElement).value)}
                onkeydown={(e: KeyboardEvent) => {
                  if (e.key === "Enter") confirmRename(profile.id);
                  if (e.key === "Escape") renaming = null;
                }}
              ></md-outlined-text-field>
            {:else}
              <div class="name-content">
                <md-icon aria-hidden="true">{getProfileIcon(profile)}</md-icon>
                <span>{profile.name}</span>
                {#if profile.id === activeProfileId}
                  <span class="badge">{t("profiles.badgeActive")}</span>
                {/if}
              </div>
            {/if}
          </td>
          <td class="type-cell">
            <span class="type-badge" class:workflow={profile.type === "workflow"} class:platform={profile.type === "platform"}>
              {profile.type === "platform" ? `${profile.platform}` : `${profile.workflowType || "custom"}`}
            </span>
          </td>
          <td class="count-cell">{profile.metadata.appCount}</td>
          <td class="date-cell">
            {new Date(profile.metadata.created).toLocaleDateString()}
          </td>
          <td class="actions-cell">
            {#if renaming === profile.id}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <md-icon-button
                type="button"
                size="small"
                onclick={() => confirmRename(profile.id)}
                disabled={loading === profile.id}
                aria-label={t("profiles.confirm")}
              >
                <md-icon>check</md-icon>
              </md-icon-button>
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <md-icon-button
                type="button"
                size="small"
                onclick={() => (renaming = null)}
                disabled={loading === profile.id}
                aria-label={t("profiles.cancel")}
              >
                <md-icon>close</md-icon>
              </md-icon-button>
            {:else}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <md-icon-button
                type="button"
                size="small"
                onclick={() => startRename(profile)}
                disabled={profiles.length === 1 || loading !== null}
                aria-label={t("profiles.rename")}
              >
                <md-icon>edit</md-icon>
              </md-icon-button>
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <md-icon-button
                type="button"
                size="small"
                onclick={() => handleDuplicate(profile.id)}
                disabled={loading !== null}
                aria-label={t("profiles.duplicate")}
              >
                <md-icon>content_copy</md-icon>
              </md-icon-button>
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <md-icon-button
                type="button"
                size="small"
                onclick={() => onExport?.(profile.id)}
                disabled={loading !== null}
                aria-label={t("profiles.export")}
              >
                <md-icon>download</md-icon>
              </md-icon-button>
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <md-icon-button
                type="button"
                size="small"
                onclick={() => handleDelete(profile.id)}
                disabled={profiles.length === 1 || loading !== null}
                aria-label={t("profiles.delete")}
              >
                <md-icon>delete</md-icon>
              </md-icon-button>
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<md-dialog
  type="alert"
  open={pendingDelete !== null}
  oncancel={(event: Event) => { event.preventDefault(); pendingDelete = null; }}
  onclosed={() => (pendingDelete = null)}
>
  <div slot="headline">{t("dialogs.confirm")}</div>
  <div slot="content">{t("profiles.confirmDelete")}</div>
  <div slot="actions">
    <md-text-button type="button" onclick={() => (pendingDelete = null)}>{t("actions.cancel")}</md-text-button>
    <md-filled-button type="button" class="destructive-md-button" onclick={confirmDelete}>{t("profiles.delete")}</md-filled-button>
  </div>
</md-dialog>

<style>
  .destructive-md-button {
    --md-filled-button-container-color: var(--md-sys-color-error);
    --md-filled-button-label-text-color: var(--md-sys-color-on-error);
    --md-filled-button-icon-color: var(--md-sys-color-on-error);
    --md-filled-button-hover-label-text-color: var(--md-sys-color-on-error);
  }

  .profile-table-container {
    overflow-x: auto;
    border-radius: 12px;
    border: 1px solid var(--md-sys-color-outline);
  }

  .profile-table {
    width: 100%;
    border-collapse: collapse;
  }

  thead {
    background-color: var(--md-sys-color-surface-container);
  }

  th {
    padding: var(--space-16) var(--space-16);
    text-align: left;
    font-size: var(--text-caption);
    font-weight: 500;
    color: var(--md-sys-color-on-surface-variant);
    border-bottom: 1px solid var(--md-sys-color-outline);
  }

  tbody tr {
    border-bottom: 1px solid var(--md-sys-color-outline);
    transition: background-color 0.2s;
  }

  tbody tr:hover {
    background-color: var(--md-sys-color-surface-container-low);
  }

  tbody tr.active {
    background-color: var(--md-sys-color-primary-container);
  }

  td {
    padding: var(--space-16) var(--space-16);
    color: var(--md-sys-color-on-surface);
    font-size: var(--text-body);
  }

  .name-cell {
    font-weight: 500;
  }

  .name-content {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .name-content md-icon {
    font-size: var(--text-headline);
    width: 20px;
    height: 20px;
  }

  .badge {
    font-size: var(--text-caption);
    padding: 2px var(--space-8);
    background-color: var(--md-sys-color-secondary);
    color: var(--md-sys-color-on-secondary);
    border-radius: 4px;
  }

  .type-badge {
    display: inline-block;
    font-size: var(--text-caption);
    padding: var(--space-8) var(--space-8);
    border-radius: 4px;
    background-color: var(--md-sys-color-tertiary-container);
    color: var(--md-sys-color-on-tertiary-container);
  }

  .type-badge.workflow {
    background-color: var(--md-sys-color-secondary-container);
    color: var(--md-sys-color-on-secondary-container);
  }

  .count-cell {
    text-align: center;
  }

  .date-cell {
    font-size: var(--text-caption);
    opacity: 0.8;
  }

  .actions-cell {
    display: flex;
    gap: var(--space-8);
  }

  md-outlined-text-field {
    width: 100%;
  }

  md-icon-button {
    --md-icon-button-state-layer-size: 36px;
  }
</style>
