<script lang="ts">
  import { profileManager, type Profile, type ProfileSettings } from "../profiles/index.ts";
  import { t } from "../i18n.ts";
  import UpdateIntervalSlider from "./UpdateIntervalSlider.svelte";
  import { formats } from "../assets.ts";

  const extensionOptions = [...new Set(Object.values(formats).flat())];

  interface Props {
    profile: Profile | null;
    onUpdate?: (settings: Partial<ProfileSettings>) => Promise<void>;
  }

  let { profile = null, onUpdate }: Props = $props();

  let settings = $state<ProfileSettings>({});
  let loading = $state(false);

  $effect(() => {
    if (profile) {
      settings = JSON.parse(JSON.stringify(profile.settings || {})) as ProfileSettings;
    }
  });

  async function updateSetting(key: keyof ProfileSettings, value: unknown) {
    loading = true;
    try {
      await onUpdate?.({ [key]: value });
      settings[key] = value as any;
    } catch (error) {
      console.error("Failed to update setting:", error);
    } finally {
      loading = false;
    }
  }

  function formatBytes(value: string): string {
    if (!value) return "";
    const num = parseInt(value, 10);
    if (num >= 1024 ** 3) return `${(num / 1024 ** 3).toFixed(1)} GB`;
    if (num >= 1024 ** 2) return `${(num / 1024 ** 2).toFixed(1)} MB`;
    if (num >= 1024) return `${(num / 1024).toFixed(1)} KB`;
    return `${num} B`;
  }
</script>

{#if profile}
  <div class="settings-panel">
    <h3 class="md-typescale-title-medium">{profile.name}</h3>

    <div class="setting-group">
      <label for="description">{t("profiles.description")}</label>
      <md-outlined-text-field
        id="description"
        type="text"
        placeholder={t("profiles.descriptionPlaceholder")}
        value={profile.metadata.description || ""}
        disabled={loading}
      ></md-outlined-text-field>
    </div>

    <div class="setting-group">
      <label>{t("profiles.checkFrequency")}</label>
      <label>
        <md-switch
          selected={settings.updateCheckInterval === undefined}
          onchange={(e: Event) =>
            updateSetting(
              "updateCheckInterval",
              (e.target as HTMLElement & { selected: boolean }).selected ? undefined : "daily",
            )}
          disabled={loading}
        ></md-switch>
        <span>{t("profiles.useGlobal")}</span>
      </label>
      {#if settings.updateCheckInterval !== undefined}
        <UpdateIntervalSlider
          value={settings.updateCheckInterval}
          disabled={loading}
          onCommit={(interval) => updateSetting("updateCheckInterval", interval)}
        />
      {/if}
    </div>

    <div class="setting-group">
      <label>
        <md-switch
          selected={settings.notificationsEnabled !== false}
          onchange={(e: Event) =>
            updateSetting(
              "notificationsEnabled",
              (e.target as HTMLElement & { selected: boolean }).selected,
            )}
          disabled={loading}
        ></md-switch>
        <span>{t("profiles.notifications")}</span>
      </label>
    </div>

    <div class="setting-group">
      <label>{t("profiles.updateChannel")}</label>
      <md-outlined-select
        value={settings.updateChannel ?? "stable"}
        disabled={loading}
        onchange={(e: Event) => updateSetting("updateChannel", (e.currentTarget as HTMLInputElement).value)}
      >
        <md-select-option value="stable"><div slot="headline">{t("profiles.channelStable")}</div></md-select-option>
        <md-select-option value="pre-release"><div slot="headline">{t("profiles.channelPreRelease")}</div></md-select-option>
      </md-outlined-select>
    </div>

    <div class="setting-group">
      <label>{t("profiles.preferredExtension")}</label>
      <md-outlined-select
        value={settings.preferredAssetExtension ?? ""}
        disabled={loading}
        onchange={(e: Event) => updateSetting("preferredAssetExtension", (e.currentTarget as HTMLInputElement).value || undefined)}
      >
        <md-select-option value=""><div slot="headline">{t("profiles.extensionAny")}</div></md-select-option>
        {#each extensionOptions as extension}
          <md-select-option value={extension}><div slot="headline">{extension}</div></md-select-option>
        {/each}
      </md-outlined-select>
    </div>

    {#if profile.type === "platform"}
      <div class="setting-group">
        <label>
          <md-switch
            selected={settings.installDebWithCommand === true}
            onchange={(e: Event) =>
              updateSetting(
                "installDebWithCommand",
                (e.target as HTMLElement & { selected: boolean }).selected,
              )}
            disabled={loading}
          ></md-switch>
          <span>{t("profiles.installDeb")}</span>
        </label>
      </div>

      <div class="setting-group">
        <label for="portable-dir">{t("profiles.portableDir")}</label>
        <md-outlined-text-field
          id="portable-dir"
          type="text"
          placeholder="C:\Portable"
          value={settings.portableDir || ""}
          oninput={(e: Event) =>
            updateSetting(
              "portableDir",
              (e.target as HTMLInputElement).value || undefined,
            )}
          disabled={loading}
        ></md-outlined-text-field>
      </div>

      <div class="setting-group">
        <label>
          <md-switch
            selected={settings.startOnLogin === true}
            onchange={(e: Event) =>
              updateSetting("startOnLogin", (e.target as HTMLElement & { selected: boolean }).selected)}
            disabled={loading}
          ></md-switch>
          <span>{t("profiles.startOnLogin")}</span>
        </label>
      </div>

      <div class="setting-group">
        <label>
          <md-switch
            selected={settings.trayIcon === true}
            onchange={(e: Event) => updateSetting("trayIcon", (e.target as HTMLElement & { selected: boolean }).selected)}
            disabled={loading}
          ></md-switch>
          <span>{t("profiles.trayIcon")}</span>
        </label>
      </div>
    {/if}

  </div>
{:else}
  <div class="no-profile">
    <md-icon>info</md-icon>
    <p>{t("profiles.selectProfile")}</p>
  </div>
{/if}

<style>
  .settings-panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-24);
    padding: var(--space-24);
    background-color: var(--md-sys-color-surface-container-low);
    border-radius: 12px;
  }

  h3 {
    margin: 0;
    color: var(--md-sys-color-on-surface);
  }

  .setting-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .setting-group label {
    font-size: var(--text-body);
    font-weight: 500;
    color: var(--md-sys-color-on-surface);
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  md-outlined-text-field {
    width: 100%;
  }

  .no-profile {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-16);
    padding: var(--space-48) var(--space-24);
    color: var(--md-sys-color-on-surface-variant);
  }

  .no-profile md-icon {
    font-size: 48px;
    width: 48px;
    height: 48px;
    opacity: 0.5;
  }
</style>
