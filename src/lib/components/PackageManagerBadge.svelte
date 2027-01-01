<script lang="ts">
  import { PackageManagerName } from "../packageManagers";
  import type { PackageManagerName as PM } from "../packageManagers";
  import { SiHomebrew, SiDebian, SiArchlinux, SiFedora, SiAlpinelinux, SiNixos, SiBox, SiChocolatey } from "@icons-pack/svelte-simple-icons";

  type PackageManagerNameType = PM;

  export let manager: PackageManagerNameType;
  export let version: string | null = null;
  export let selected: boolean = false;

  const iconComponents: Record<PackageManagerName, any> = {
    [PackageManagerName.HOMEBREW]: SiHomebrew,
    [PackageManagerName.APT]: SiDebian,
    [PackageManagerName.PACMAN]: SiArchlinux,
    [PackageManagerName.DNF]: SiFedora,
    [PackageManagerName.APK]: SiAlpinelinux,
    [PackageManagerName.NIX]: SiNixos,
    [PackageManagerName.WINGET]: SiBox,
    [PackageManagerName.CHOCO]: SiChocolatey,
    [PackageManagerName.ASDF]: SiBox,
    [PackageManagerName.MISE]: SiBox
  };

  const names: Record<PackageManagerName, string> = {
    [PackageManagerName.HOMEBREW]: "Homebrew",
    [PackageManagerName.APT]: "apt",
    [PackageManagerName.PACMAN]: "pacman",
    [PackageManagerName.DNF]: "dnf",
    [PackageManagerName.APK]: "apk",
    [PackageManagerName.NIX]: "nix",
    [PackageManagerName.WINGET]: "winget",
    [PackageManagerName.CHOCO]: "choco",
    [PackageManagerName.ASDF]: "asdf",
    [PackageManagerName.MISE]: "mise"
  };

  const Icon = iconComponents[manager];
</script>

<div class="manager-badge" class:selected aria-selected={selected}>
  <div class="icon">
    <svelte:component this={Icon} size={24} title={names[manager]} />
  </div>
  <div class="info">
    <div class="name">{names[manager]}</div>
    {#if version}
      <div class="version">{version}</div>
    {/if}
  </div>
  {#if selected}
    <md-icon class="checkmark">check_circle</md-icon>
  {/if}
</div>

<style>
  .manager-badge {
    display: flex;
    align-items: center;
    gap: var(--space-16);
    padding: var(--space-16);
    border-radius: 12px;
    border: 1px solid var(--md-sys-color-outline-variant);
    background-color: var(--md-sys-color-surface);
    cursor: pointer;
    transition: all 0.2s ease;
  }

  .manager-badge:hover {
    background-color: var(--md-sys-color-surface-dim);
    border-color: var(--md-sys-color-outline);
  }

  .manager-badge.selected {
    background-color: var(--md-sys-color-primary-container);
    border-color: var(--md-sys-color-primary);
  }

  .icon {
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

  .info {
    flex: 1;
    min-width: 0;
  }

  .name {
    font-weight: 500;
    font-size: var(--text-body);
  }

  .version {
    font-size: var(--text-caption);
    color: var(--md-sys-color-on-surface-variant);
  }

  .checkmark {
    color: var(--md-sys-color-primary);
    flex-shrink: 0;
  }
</style>
