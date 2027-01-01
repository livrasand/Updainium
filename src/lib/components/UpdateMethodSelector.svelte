<script lang="ts">
  import { PackageManagerName } from "../packageManagers";
  import type { DetectionResult, PackageManagerName as PM } from "../packageManagers";
  import PackageManagerBadge from "./PackageManagerBadge.svelte";
  import { sourceDisplay } from "../providers/display";
  import { t } from "../i18n.ts";

  type PackageManagerNameType = PM;

  export let detectedManagers: DetectionResult[] = [];
  export let sourceUrl: string;
  export let sourceVersion: string | null = null;
  export let selectedMethod: PackageManagerNameType | "source" = "source";
  export let onMethodChange: (method: PackageManagerNameType | "source") => void = () => {};

  const hasMultipleSources = detectedManagers.length > 0;
  $: sourceInfo = sourceDisplay(sourceUrl);
</script>

{#if hasMultipleSources}
  <div class="method-selector">
    <div class="label">{t("packageManager.chooseMethod")}</div>
    <div class="methods">
      <label class="method-option">
        <input
          type="radio"
          name="update-method"
          value="source"
          checked={selectedMethod === "source"}
          on:change={() => onMethodChange("source")}
        />
        <div class="method-label">{t("packageManager.downloadFromSource", { source: sourceInfo.name, version: sourceVersion })}</div>
      </label>

      {#each detectedManagers as manager (manager.packageManager)}
        <label class="method-option">
          <input
            type="radio"
            name="update-method"
            value={manager.packageManager}
            checked={selectedMethod === manager.packageManager}
            on:change={() => onMethodChange(manager.packageManager)}
          />
          <div class="method-label">
            <span>{manager.packageManager}</span>
            {#if manager.version}
              <span class="version">v{manager.version}</span>
            {/if}
          </div>
        </label>
      {/each}
    </div>
  </div>
{/if}

<style>
  .method-selector {
    margin: var(--space-16) 0;
  }

  .label {
    font-weight: 500;
    margin-bottom: var(--space-16);
    font-size: var(--text-body);
  }

  .methods {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .method-option {
    display: flex;
    align-items: center;
    gap: var(--space-16);
    padding: var(--space-16);
    border-radius: 8px;
    border: 1px solid var(--md-sys-color-outline-variant);
    cursor: pointer;
    transition: all 0.2s ease;
  }

  .method-option:hover {
    background-color: var(--md-sys-color-surface-container-low);
  }

  .method-option input[type="radio"] {
    cursor: pointer;
  }

  .method-option input[type="radio"]:checked ~ .method-label {
    font-weight: 500;
  }

  .method-label {
    flex: 1;
    font-size: var(--text-body);
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .version {
    font-size: var(--text-caption);
    color: var(--md-sys-color-on-surface-variant);
  }
</style>
