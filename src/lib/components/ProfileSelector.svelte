<script lang="ts">
  import { profileManager, type Profile } from "../profiles/index.ts";
  import { t } from "../i18n.ts";

  let { onswitch, refreshKey = 0, compact = false, isOpen = $bindable(false) }: { onswitch?: (profile: Profile) => void; refreshKey?: number; compact?: boolean; isOpen?: boolean } = $props();

  let profiles = $state<Profile[]>([]);
  let activeProfile = $state<Profile | null>(null);
  let loading = $state(true);

  $effect(() => {
    void refreshKey;
    loadProfiles();
  });

  async function loadProfiles() {
    loading = true;
    try {
      profiles = await profileManager.getProfiles();
      activeProfile = await profileManager.getActiveProfile();
    } catch (error) {
      console.error("Failed to load profiles:", error);
    } finally {
      loading = false;
    }
  }

  async function switchProfile(profileId: string) {
    try {
      const profile = await profileManager.switchProfile(profileId);
      activeProfile = profile;
      isOpen = false;
      onswitch?.(profile);
    } catch (error) {
      console.error("Failed to switch profile:", error);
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

<div class="profile-selector" class:compact>
  {#if compact}
    <md-icon-button class="profile-switch-button" type="button" aria-label={t("profiles.switch")} data-tooltip={t("profiles.switch")} aria-expanded={isOpen} disabled={loading} onclick={() => (isOpen = !isOpen)}>
      <md-icon aria-hidden="true">switch_account</md-icon>
    </md-icon-button>
  {:else}
  <button
    class="profile-button"
    type="button"
    onclick={() => (isOpen = !isOpen)}
    aria-expanded={isOpen}
    aria-haspopup="listbox"
    disabled={loading}
  >
    <md-icon aria-hidden="true">{activeProfile ? getProfileIcon(activeProfile) : "folder"}</md-icon>
    <span class="profile-name">{activeProfile?.name || t("profiles.loadingShort")}</span>
    <md-icon aria-hidden="true" class="chevron" class:open={isOpen}>expand_more</md-icon>
  </button>
  {/if}

  {#if isOpen}
    <div class="profile-menu" role="listbox">
      {#each profiles as profile (profile.id)}
        <button
          class="profile-item"
          class:active={profile.id === activeProfile?.id}
          type="button"
          role="option"
          aria-selected={profile.id === activeProfile?.id}
          onclick={() => switchProfile(profile.id)}
        >
          <md-icon aria-hidden="true">{getProfileIcon(profile)}</md-icon>
          <span class="item-name">{profile.name}</span>
          <span class="item-type" aria-hidden="true">
            {profile.type === "platform" ? `(${profile.platform})` : `(${profile.workflowType || "custom"})`}
          </span>
          {#if profile.id === activeProfile?.id}
            <md-icon aria-hidden="true" class="checkmark">check_circle</md-icon>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .profile-selector {
    position: relative;
    display: flex;
    align-items: center;
  }

  .profile-selector.compact .profile-menu {
    left: auto;
    right: 0;
  }

  .profile-button {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-8) var(--space-16);
    background: transparent;
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 8px;
    color: var(--md-sys-color-on-surface);
    font-size: var(--text-body);
    font-weight: 500;
    cursor: pointer;
    transition: all 0.2s;
  }

  .profile-button:hover:not(:disabled) {
    background-color: var(--md-sys-color-surface-container-low);
    border-color: var(--md-sys-color-outline-variant);
  }

  .profile-button:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .profile-button md-icon {
    width: 20px;
    height: 20px;
    font-size: var(--text-headline);
  }

  .profile-name {
    max-width: 150px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chevron {
    transition: transform 0.2s;
  }

  .chevron.open {
    transform: rotate(180deg);
  }

  .profile-menu {
    position: absolute;
    top: 100%;
    left: 0;
    margin-top: var(--space-8);
    background: var(--md-sys-color-surface);
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 12px;
    box-shadow: 0 4px 12px #0003;
    z-index: 1000;
    min-width: 200px;
    max-height: 300px;
    overflow-y: auto;
  }

  .profile-item {
    display: flex;
    align-items: center;
    gap: var(--space-16);
    width: 100%;
    padding: var(--space-16) var(--space-16);
    background: transparent;
    border: none;
    text-align: left;
    color: var(--md-sys-color-on-surface);
    font-size: var(--text-body);
    cursor: pointer;
    transition: background-color 0.2s;
  }

  .profile-item:hover {
    background-color: var(--md-sys-color-surface-container-low);
  }

  .profile-item.active {
    background-color: var(--md-sys-color-primary-container);
    color: var(--md-sys-color-on-primary-container);
  }

  .profile-item md-icon {
    width: 20px;
    height: 20px;
    font-size: var(--text-headline);
    flex-shrink: 0;
  }

  .item-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item-type {
    font-size: var(--text-caption);
    opacity: 0.7;
    margin: 0 var(--space-8);
  }

  .checkmark {
    flex-shrink: 0;
  }
</style>
