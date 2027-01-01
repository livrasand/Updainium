<script lang="ts">
  import { PackageManagerName } from "../packageManagers";
  import type { DetectionResult, PackageManagerName as PM } from "../packageManagers";
  import { SiGithub, SiGitlab, SiCodeberg } from "@icons-pack/svelte-simple-icons";
  import { sourceDisplay } from "../providers/display";
  import PackageManagerBadge from "./PackageManagerBadge.svelte";

  type PackageManagerNameType = PM;
  import { t } from "#lib/i18n";

  export let detectedManagers: DetectionResult[] = [];
  export let sourceUrl: string;
  export let sourceVersion: string | null = null;
  export let selectedMethod: PackageManagerNameType | "source" = "source";
  export let onMethodChange: (method: PackageManagerNameType | "source") => void = () => {};

  const sourceIcons: Record<string, any> = { github: SiGithub, gitlab: SiGitlab, codeberg: SiCodeberg };
  $: sourceInfo = sourceDisplay(sourceUrl);
  export let isDetecting: boolean = false;

  const getVersionLabel = (version: string | null): string => {
    if (!version) return t("detail.notDetected");
    return version;
  };

  const isOutdated = (
    managerVersion: string | null,
    githubVersionCompare: string | null
  ): boolean => {
    if (!managerVersion || !githubVersionCompare) return false;
    return managerVersion.localeCompare(githubVersionCompare, undefined, {
      numeric: true
    }) < 0;
  };
</script>

<section class="detail-card update-sources-card" aria-label={t("detail.updateSources")}>
  <div class="detail-section-label">{t("detail.updateSources")}</div>

  {#if isDetecting}
    <div class="detecting-state">
      <md-icon class="spinning">progress_activity</md-icon>
      <span>{t("detail.detectingPackageManagers")}</span>
    </div>
  {:else}
    <div class="sources-grid">
      <button
        class="source-button"
        class:selected={selectedMethod === "source"}
        on:click={() => onMethodChange("source")}
      >
        <div class="github-badge">
          <div class="github-icon">
            {#if sourceInfo.icon && sourceIcons[sourceInfo.icon]}
              <svelte:component this={sourceIcons[sourceInfo.icon]} size={24} title={sourceInfo.name} />
            {:else}
              <md-icon>cloud</md-icon>
            {/if}
          </div>
          <div class="github-info">
            <div class="github-name">{sourceInfo.name}</div>
            <div class="github-version">{sourceVersion}</div>
          </div>
          {#if selectedMethod === "source"}
            <md-icon class="checkmark">check_circle</md-icon>
          {/if}
        </div>
      </button>

      {#each detectedManagers as manager (manager.packageManager)}
        <button
          class="source-button"
          class:selected={selectedMethod === manager.packageManager}
          on:click={() => onMethodChange(manager.packageManager)}
        >
          <div class="manager-wrapper">
            <PackageManagerBadge
              manager={manager.packageManager}
              version={getVersionLabel(manager.version)}
              selected={selectedMethod === manager.packageManager}
            />
            {#if isOutdated(manager.version, sourceVersion)}
              <div class="outdated-warning">
                <md-icon>info</md-icon>
                <span>{t("detail.behindSource", { source: sourceInfo.name, version: sourceVersion })}</span>
              </div>
            {/if}
          </div>
        </button>
      {/each}
    </div>
  {/if}
</section>

<style>
  .detail-card {
    overflow: hidden;
    margin-top: var(--space-16);
    padding: var(--space-24) var(--space-24);
    border-radius: 24px;
    background: var(--md-sys-color-surface-container-low);
    color: var(--md-sys-color-on-surface);
  }

  .detail-section-label {
    margin-bottom: var(--space-8);
    color: var(--md-sys-color-on-surface-variant);
    font-size: var(--text-caption);
    font-weight: 500;
  }

  .detecting-state {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-16);
    padding: var(--space-24);
    color: var(--md-sys-color-on-surface-variant);
  }

  .spinning {
    animation: spin 2s linear infinite;
  }

  @keyframes spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .sources-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: var(--space-16);
    padding: var(--space-16) 0;
  }

  .source-button {
    background: none;
    border: none;
    padding: 0;
    cursor: pointer;
    text-align: left;
  }

  .manager-wrapper {
    position: relative;
  }

  .outdated-warning {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-top: var(--space-8);
    padding: var(--space-8) var(--space-8);
    font-size: var(--text-caption);
    background-color: var(--md-sys-color-tertiary-container);
    color: var(--md-sys-color-on-tertiary-container);
    border-radius: 4px;
  }

  .outdated-warning md-icon {
    font-size: var(--text-headline);
  }

  .github-badge {
    display: flex;
    align-items: center;
    gap: var(--space-16);
    padding: var(--space-16);
    border-radius: 12px;
    border: 1px solid var(--md-sys-color-outline-variant);
    background-color: var(--md-sys-color-surface);
    width: 100%;
    transition: background-color 0.2s ease;
  }

  .source-button.selected .github-badge {
    background-color: var(--md-sys-color-primary-container);
    border-color: var(--md-sys-color-primary);
  }

  .github-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    flex-shrink: 0;
    background-color: var(--md-sys-color-surface-container);
    border-radius: 8px;
    color: var(--md-sys-color-on-surface);
    border: 1px solid var(--md-sys-color-outline);
    position: relative;
    z-index: 1;
  }

  .github-info {
    flex: 1;
    min-width: 0;
  }

  .github-name {
    font-weight: 500;
    font-size: var(--text-body);
  }

  .github-version {
    font-size: var(--text-caption);
    color: var(--md-sys-color-on-surface-variant);
  }

  .checkmark {
    color: var(--md-sys-color-primary);
    flex-shrink: 0;
  }
</style>
