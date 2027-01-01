<script lang="ts">
  import { t } from "../i18n.ts";
  import { updateCheckIntervals, type UpdateCheckInterval } from "../updateSchedule.ts";

  interface Props {
    value: UpdateCheckInterval;
    disabled?: boolean;
    onCommit?: (interval: UpdateCheckInterval) => void;
  }

  let { value = $bindable(), disabled = false, onCommit }: Props = $props();

  const labels: Record<UpdateCheckInterval, string> = {
    disabled: t("settingsPage.updateChecksDisabled"),
    hourly: t("settingsPage.updateChecksHourly"),
    daily: t("settingsPage.updateChecksDaily"),
    weekly: t("settingsPage.updateChecksWeekly"),
    monthly: t("settingsPage.updateChecksMonthly"),
  };
  const index = $derived(updateCheckIntervals.indexOf(value));
</script>

<div class="interval-slider" style="--fill: calc(16px + (100% - 32px) * {index / (updateCheckIntervals.length - 1)});">
  <div class="interval-control">
    <div class="interval-track" aria-hidden="true">
      {#each updateCheckIntervals as interval, position (interval)}
        <span class="interval-stop" class:reached={position <= index} style="left: calc(16px + (100% - 32px) * {position / (updateCheckIntervals.length - 1)});"></span>
      {/each}
    </div>
    <input
      class="interval-input"
      type="range"
      min="0"
      max={updateCheckIntervals.length - 1}
      step="1"
      value={index}
      {disabled}
      aria-label={t("settingsPage.updateChecksFrequency")}
      aria-valuetext={labels[value]}
      oninput={(event) => (value = updateCheckIntervals[Number(event.currentTarget.value)])}
      onchange={(event) => onCommit?.(updateCheckIntervals[Number(event.currentTarget.value)])}
    />
  </div>
  <div class="interval-stops" aria-hidden="true">
    {#each updateCheckIntervals as interval, position (interval)}
      <span
        class:active={interval === value}
        style="left: calc(16px + (100% - 32px) * {position / (updateCheckIntervals.length - 1)});"
      >{labels[interval]}</span>
    {/each}
  </div>
</div>

<style>
  .interval-slider { display: grid; width: 100%; gap: var(--space-8); min-width: 220px; padding-top: var(--space-8); }
  .interval-control { position: relative; height: 44px; }
  .interval-track { position: absolute; top: 50%; right: 0; left: 0; height: 16px; transform: translateY(-50%); border-radius: 999px; background: linear-gradient(to right, var(--accent, #705394) var(--fill), var(--surface-muted) var(--fill)); }
  .interval-stop { position: absolute; top: 50%; width: 4px; height: 4px; margin: -2px 0 0 -2px; border-radius: 50%; background: var(--accent, #705394); }
  .interval-stop.reached { background: var(--md-sys-color-on-primary, #fff); }
  .interval-input { position: absolute; inset: 0 14px; height: 100%; margin: 0; background: transparent; appearance: none; -webkit-appearance: none; cursor: pointer; }
  .interval-input::-webkit-slider-runnable-track { height: 100%; background: transparent; }
  .interval-input::-webkit-slider-thumb { -webkit-appearance: none; width: 4px; height: 28px; margin-top: var(--space-8); border: 0; border-radius: 2px; background: var(--accent, #705394); }
  .interval-input::-moz-range-track { height: 100%; background: transparent; }
  .interval-input::-moz-range-thumb { width: 4px; height: 28px; margin-top: var(--space-8); border: 0; border-radius: 2px; background: var(--accent, #705394); }
  .interval-input:focus-visible { outline: none; }
  .interval-input:focus-visible::-webkit-slider-thumb { box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent, #705394) 25%, transparent); }
  .interval-input:disabled { cursor: default; opacity: .5; }
  .interval-stops { position: relative; height: 40px; font-size: var(--text-caption); color: var(--muted); }
  .interval-stops span { position: absolute; top: 8px; transform: translateX(-50%); white-space: nowrap; width: 64px; text-align: center; letter-spacing: 0; font-weight: 500; }


  .interval-stops .active { color: var(--accent); font-weight: 500; }
</style>
