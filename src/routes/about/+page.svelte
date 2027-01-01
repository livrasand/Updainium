<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { showSnackbar } from "#lib/snackbar.svelte";
  import { t } from "#lib/i18n";

  let version = $state("");
  let aboutDialog: HTMLDialogElement;

  onMount(() => {
    void getVersion()
      .then((value) => {
        version = value;
      })
      .catch(() => {});
  });

  function copyAddress(address: string): void {
    void navigator.clipboard.writeText(address).then(
      () => showSnackbar("Address copied", 3000, "info"),
      () => showSnackbar("Could not copy the address", 3000, "error"),
    );
  }
</script>

<main class="about-page">
  <section class="content">
    <div class="page-heading">
      <a class="back-button" href="/" aria-label={t("settingsPage.backToApps")} data-tooltip={t("settingsPage.backToApps")}>
        <md-icon aria-hidden="true">arrow_back</md-icon>
      </a>
      <div>
        <h1 class="md-typescale-headline-medium">About</h1>
      </div>
    </div>

    <section class="about-hero">
      <img class="about-logo" src={import.meta.env.VITE_RELEASE_CHANNEL === "canary" ? "/logo-canary.svg" : import.meta.env.VITE_RELEASE_CHANNEL === "beta" ? "/logo-beta.svg" : "/logo.svg"} alt="Updainium" />
      <strong class="about-name">Updainium</strong>
      {#if version}<span class="about-version">{version}</span>{/if}
      <p class="about-love">Made with <md-icon aria-hidden="true">favorite</md-icon> in Mexico</p>
    </section>

    <section class="about-list">
      <button type="button" class="about-row" onclick={() => aboutDialog.showModal()}>
        <span class="about-icon"><md-icon aria-hidden="true">info</md-icon></span>
        <span class="about-copy"><strong>About</strong><span>What Updainium is and how it works</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => void openUrl("https://github.com/livrasand/Updainium/wiki")}>
        <span class="about-icon"><md-icon aria-hidden="true">menu_book</md-icon></span>
        <span class="about-copy"><strong>Wiki</strong><span>Find answers to frequently asked questions and usage guides.</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => void openUrl("https://matrix.to/#/#updainium:matrix.org")}>
        <span class="about-icon"><md-icon aria-hidden="true">chat</md-icon></span>
        <span class="about-copy"><strong>Matrix</strong><span>Join our Matrix room to discuss or contribute.</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => void openUrl("https://github.com/livrasand/Updainium")}>
        <span class="about-icon"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><title>github</title><path d="M12,2A10,10 0 0,0 2,12C2,16.42 4.87,20.17 8.84,21.5C9.34,21.58 9.5,21.27 9.5,21C9.5,20.77 9.5,20.14 9.5,19.31C6.73,19.91 6.14,17.97 6.14,17.97C5.68,16.81 5.03,16.5 5.03,16.5C4.12,15.88 5.1,15.9 5.1,15.9C6.1,15.97 6.63,16.93 6.63,16.93C7.5,18.45 8.97,18 9.54,17.76C9.63,17.11 9.89,16.67 10.17,16.42C7.95,16.17 5.62,15.31 5.62,11.5C5.62,10.39 6,9.5 6.65,8.79C6.55,8.54 6.2,7.5 6.75,6.15C6.75,6.15 7.59,5.88 9.5,7.17C10.29,6.95 11.15,6.84 12,6.84C12.85,6.84 13.71,6.95 14.5,7.17C16.41,5.88 17.25,6.15 17.25,6.15C17.8,7.5 17.45,8.54 17.35,8.79C18,9.5 18.38,10.39 18.38,11.5C18.38,15.32 16.04,16.16 13.81,16.41C14.17,16.72 14.5,17.33 14.5,18.26C14.5,19.6 14.5,20.68 14.5,21C14.5,21.27 14.66,21.59 15.17,21.5C19.14,20.16 22,16.42 22,12A10,10 0 0,0 12,2Z" /></svg></span>
        <span class="about-copy"><strong>GitHub</strong><span>Get the Updainium source code from GitHub.</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => copyAddress("bc1q5uctqtwv4tjvgysut7qvulcxhkz6tqs5l3046x")}>
        <span class="about-icon"><md-icon aria-hidden="true">currency_bitcoin</md-icon></span>
        <span class="about-copy"><strong>Bitcoin</strong><span>Donate with Bitcoin. Copy the BTC address</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => copyAddress("8Bn4tC8mDQT4BPMPJwBEYFTEpZf4DxfviNVLQJ2zxJKePPvNcqnCgc7YyRzBvUbBieSBC9832mEhTctT4rdXzEyYAPBWf5k")}>
        <span class="about-icon about-symbol ms" aria-hidden="true">payments</span>
        <span class="about-copy"><strong>Monero</strong><span>Donate with Monero. Copy the XMR address</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => void openUrl("https://github.com/sponsors/livrasand")}>
        <span class="about-icon"><md-icon aria-hidden="true">favorite</md-icon></span>
        <span class="about-copy"><strong>GitHub Sponsors</strong><span>Donate through GitHub Sponsors.</span></span>
      </button>
    </section>
  </section>
</main>

<dialog bind:this={aboutDialog} class="about-dialog" aria-labelledby="about-dialog-title">
  <h2 id="about-dialog-title">About Updainium</h2>
  <div class="about-dialog-body">
    <p>Updainium is not a package manager. It complements apt, dnf, pacman, winget, Homebrew, and Flatpak by helping you track and update apps that are not in your system repositories: standalone .exe and .msi installers, portable .zip archives, macOS .dmg disk images, and Linux .AppImage, .deb, or .rpm packages published directly on GitHub, GitLab, Gitea, Forgejo, or Codeberg.</p>
    <p>Unlike a traditional app store, Updainium does not own, license, or distribute any application. All applications, descriptions, screenshots, images, logos, and other content in Updainium are obtained, downloaded, and/or displayed directly from the source you added the software from. Updainium works exactly like a gateway or a browser, allowing you to download and update software. Please note that Updainium has no approval, sponsorship, or authorization from the authors of these software projects, from the software downloaded through Updainium, or from software developers; it also has no affiliation, cooperation, or connection with them.</p>
  </div>
  <div class="about-dialog-actions">
    <!-- svelte-ignore a11y_click_events_have_key_events,a11y_no_static_element_interactions -->
    <md-text-button type="button" onclick={() => aboutDialog.close()}>Close</md-text-button>
  </div>
</dialog>

<style>
  .content { width: min(880px, 100%); margin: 0 auto; padding: 72px var(--space-48) var(--space-48); }
  .page-heading { display: flex; align-items: center; gap: var(--space-16); margin-bottom: var(--space-32); }
  .back-button { display: grid; width: 38px; height: 38px; flex: 0 0 auto; place-items: center; border-radius: 50%; color: var(--text); text-decoration: none; transition: background .16s ease, transform .16s ease; }
  .back-button:hover { background: var(--surface-muted); }
  .back-button:active { transform: translateX(-2px); }
  .back-button md-icon { font-size: 23px; }
  h1, h2 { margin: 0; color: var(--text); font-weight: 500; }
  .about-hero { display: grid; justify-items: center; gap: var(--space-8); padding: var(--space-32) var(--space-24); border: 1px solid var(--border); border-radius: 24px; background: var(--surface); text-align: center; }
  .about-logo { width: 112px; height: 112px; }
  .about-name { font-size: var(--text-title); letter-spacing: -.5px; }
  .about-version { color: var(--muted); font-size: var(--text-body); }
  .about-love { margin: var(--space-8) 0 0; color: var(--muted); font-size: var(--text-body); }
  .about-love md-icon { font-size: 18px; color: #e0245e; vertical-align: -4px; }
  .about-list { display: grid; gap: var(--space-8); margin-top: var(--space-24); }
  .about-row { display: flex; width: 100%; align-items: center; gap: var(--space-16); padding: var(--space-16) var(--space-24); border: 1px solid var(--border); border-radius: 20px; background: var(--surface); color: var(--text); font: inherit; text-align: left; cursor: pointer; transition: background .16s ease, border-color .16s ease; }
  .about-row:hover { background: var(--surface-muted); border-color: var(--accent); }
  .about-icon { display: grid; width: 40px; height: 40px; flex: 0 0 auto; place-items: center; border-radius: 12px; background: var(--surface-muted); }
  
  .about-symbol { font-size: var(--text-headline); color: var(--text); }
  .about-copy { display: grid; gap: var(--space-8); }
  .about-copy strong { font-size: var(--text-body); font-weight: 500; }
  .about-copy span { color: var(--muted); font-size: var(--text-body); line-height: 1.45; }
  .about-dialog { width: min(620px, calc(100vw - 40px)); max-height: calc(100vh - 48px); padding: 0; border: 1px solid var(--border); border-radius: 24px; color: var(--text); background: var(--surface-raised); box-shadow: 0 16px 64px #0004; }
  .about-dialog::backdrop { background: #0006; }
  .about-dialog h2 { padding: var(--space-24) var(--space-24) var(--space-16); font-size: var(--text-headline); }
  .about-dialog-body { padding: 0 var(--space-24); overflow-y: auto; }
  .about-dialog-body p { margin: 0 0 var(--space-16); color: var(--muted); font-size: var(--text-body); line-height: 1.5; text-align: justify; }
  .about-dialog-actions { display: flex; justify-content: flex-end; padding: var(--space-8) var(--space-16) var(--space-16); }
  @media (max-width: 760px) {
    .content { padding: var(--space-48) var(--space-24) var(--space-48); }
    .page-heading { margin-bottom: var(--space-24); }
    .back-button { width: 34px; height: 34px; }
    h1 { font-size: var(--text-title); }
  }
</style>
