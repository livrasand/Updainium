<script lang="ts">
  import { t } from "../i18n.ts";
  import type { ProfileType, WorkflowType, PlatformType } from "../profiles/index.ts";

  interface Props {
    open: boolean;
    onClose: () => void;
    onCreate: (name: string, type: ProfileType, options?: {
      workflowType?: WorkflowType;
      platform?: PlatformType;
      description?: string;
    }) => Promise<void>;
  }

  let { open = false, onClose, onCreate }: Props = $props();

  let profileName = $state("");
  let profileType = $state<ProfileType>("workflow");
  let workflowType = $state<WorkflowType>("custom");
  let platformType = $state<PlatformType>("macos");
  let description = $state("");
  let loading = $state(false);
  let error = $state("");

  async function handleCreate() {
    if (!profileName.trim()) {
      error = t("profiles.nameEmpty");
      return;
    }

    loading = true;
    error = "";

    try {
      await onCreate(profileName, profileType, {
        workflowType: profileType === "workflow" ? workflowType : undefined,
        platform: profileType === "platform" ? platformType : undefined,
        description: description || undefined,
      });

      profileName = "";
      description = "";
      workflowType = "custom";
      platformType = "macos";
      onClose();
    } catch (err) {
      error = err instanceof Error ? err.message : t("profiles.createFailed");
    } finally {
      loading = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      onClose();
    } else if (e.key === "Enter") {
      handleCreate();
    }
  }
</script>

{#if open}
  <div class="dialog-backdrop" role="presentation" onclick={onClose}></div>
  <dialog class="profile-dialog" open>
    <div class="dialog-content">
      <h2 class="md-typescale-title-large">{t("profiles.newProfileTitle")}</h2>

      <div class="form-field">
        <label for="profile-name">{t("profiles.nameLabel")}</label>
        <md-outlined-text-field
          id="profile-name"
          type="text"
          placeholder="e.g., Development, Production"
          value={profileName}
          oninput={(e: Event) => (profileName = (e.target as HTMLInputElement).value)}
          disabled={loading}
          onkeydown={handleKeydown}
        ></md-outlined-text-field>
      </div>

      <div class="form-field">
        <label>{t("profiles.typeLabel")}</label>
        <div class="radio-group">
          <label class="radio-label">
            <input
              type="radio"
              name="type"
              value="workflow"
              bind:group={profileType}
              disabled={loading}
            />
            <span>{t("profiles.workflowContext")}</span>
            <span class="radio-hint">{t("profiles.workflowContextHint")}</span>
          </label>
          <label class="radio-label">
            <input
              type="radio"
              name="type"
              value="platform"
              bind:group={profileType}
              disabled={loading}
            />
            <span>{t("profiles.platformSpecific")}</span>
            <span class="radio-hint">{t("profiles.platformSpecificHint")}</span>
          </label>
        </div>
      </div>

      {#if profileType === "workflow"}
        <div class="form-field">
          <label for="workflow-type">{t("profiles.workflowTypeLabel")}</label>
          <md-outlined-select
            id="workflow-type"
            value={workflowType}
            disabled={loading}
            onchange={(event: Event) => {
              workflowType = (event.currentTarget as HTMLInputElement).value as WorkflowType;
            }}
          >
            <md-select-option value="dev"><div slot="headline">{t("profiles.typeDevelopment")}</div></md-select-option>
            <md-select-option value="prod"><div slot="headline">{t("profiles.typeProduction")}</div></md-select-option>
            <md-select-option value="utils"><div slot="headline">{t("profiles.typeUtilities")}</div></md-select-option>
            <md-select-option value="gaming"><div slot="headline">{t("profiles.typeGaming")}</div></md-select-option>
            <md-select-option value="custom"><div slot="headline">{t("profiles.typeCustom")}</div></md-select-option>
          </md-outlined-select>
        </div>
      {/if}

      {#if profileType === "platform"}
        <div class="form-field">
          <label for="platform-type">{t("profiles.osLabel")}</label>
          <select id="platform-type" bind:value={platformType} disabled={loading}>
            <option value="macos">macOS</option>
            <option value="linux">Linux</option>
            <option value="windows">Windows</option>
          </select>
        </div>
      {/if}

      <div class="form-field">
        <label for="profile-desc">{t("profiles.descriptionOptional")}</label>
        <md-outlined-text-field
          id="profile-desc"
          type="text"
          placeholder={t("profiles.descriptionPlaceholder")}
          value={description}
          oninput={(e: Event) => (description = (e.target as HTMLInputElement).value)}
          disabled={loading}
        ></md-outlined-text-field>
      </div>

      {#if error}
        <div class="error-message">{error}</div>
      {/if}

      <div class="dialog-actions">
        <md-outlined-button type="button" onclick={onClose} disabled={loading}>
          Cancel
        </md-outlined-button>
        <md-filled-button type="button" onclick={handleCreate} disabled={loading}>
          Create Profile
        </md-filled-button>
      </div>
    </div>
  </dialog>
{/if}

<style>
  .dialog-backdrop {
    position: fixed;
    inset: 0;
    background-color: rgba(0, 0, 0, 0.32);
    z-index: 999;
  }

  .profile-dialog {
    position: fixed;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    z-index: 1000;
    background: var(--md-sys-color-surface);
    border: none;
    border-radius: 16px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.14);
    max-width: 500px;
    width: 90%;
  }

  .dialog-content {
    padding: 32px;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  h2 {
    margin: 0;
    color: var(--md-sys-color-on-surface);
  }

  .form-field {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  label {
    font-size: 14px;
    font-weight: 500;
    color: var(--md-sys-color-on-surface);
  }

  md-outlined-text-field,
  md-outlined-select {
    width: 100%;
  }

  select {
    padding: 12px;
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 8px;
    background-color: var(--md-sys-color-surface);
    color: var(--md-sys-color-on-surface);
    font-size: 14px;
    font-family: inherit;
  }

  select:focus {
    outline: none;
    border-color: var(--md-sys-color-primary);
  }

  select:disabled {
    opacity: 0.5;
  }

  .radio-group {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .radio-label {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px;
    border-radius: 8px;
    border: 1px solid var(--md-sys-color-outline);
    cursor: pointer;
    transition: background-color 0.2s;
  }

  .radio-label:hover {
    background-color: var(--md-sys-color-surface-container-low);
  }

  .radio-label input[type="radio"] {
    margin: 0;
    cursor: pointer;
  }

  .radio-label span:first-of-type {
    font-weight: 500;
  }

  .radio-hint {
    font-size: 12px;
    opacity: 0.7;
    margin-left: auto;
  }

  .error-message {
    padding: 12px;
    background-color: rgba(244, 67, 54, 0.12);
    color: #f44336;
    border-radius: 8px;
    font-size: 14px;
  }

  .dialog-actions {
    display: flex;
    gap: 12px;
    justify-content: flex-end;
    margin-top: 12px;
  }
</style>
