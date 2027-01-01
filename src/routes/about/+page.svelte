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
        <svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="currentColor" aria-hidden="true"><path d="M640-80 240-480l400-400 71 71-329 329 329 329-71 71Z"/></svg>
      </a>
      <div>
        <h1 class="md-typescale-headline-medium">About</h1>
      </div>
    </div>

    <section class="about-hero">
      <img class="about-logo" src={import.meta.env.VITE_RELEASE_CHANNEL === "canary" ? "/logo-canary.svg" : import.meta.env.VITE_RELEASE_CHANNEL === "beta" ? "/logo-beta.svg" : "/logo.svg"} alt="Updainium" />
      <strong class="about-name">Updainium</strong>
      {#if version}<span class="about-version">{version}</span>{/if}
      <p class="about-love">Made with <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="18px" width="18px" fill="#1f1f1f" aria-hidden="true"><path d="M12,21l-1.45-1.3q-2.53-2.27-4.18-3.92q-1.65-1.65-2.63-2.96Q2.78,11.5 2.39,10.4T2,8.15Q2,5.8 3.58,4.22T7.5,2.65q1.3,0 2.48,0.55T12,4.75q0.85-1 2.03-1.55T16.5,2.65q2.35,0 3.93,1.57T22,8.15q0,1.15-0.39,2.25t-1.36,2.41q-0.97,1.31-2.63,2.96q-1.65,1.65-4.17,3.92L12,21Zm0-2.7q2.4-2.15 3.95-3.69t2.45-2.67t1.25-2.03Q20,9.02 20,8.15q0-1.5-1-2.5t-2.5-1q-1.17,0-2.17,0.66q-1,0.66-1.38,1.69h-1.9Q10.68,5.97 9.68,5.31T7.5,4.65q-1.5,0-2.5,1T4,8.15Q4,9.02 4.35,9.91T5.6,11.94t2.45,2.67T12,18.3Zm0-6.83Z"/></svg> in Mexico</p>
    </section>

    <section class="about-list">
      <button type="button" class="about-row" onclick={() => aboutDialog.showModal()}>
        <span class="about-icon"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f" aria-hidden="true"><path d="M11,17h2V11H11v6Zm1.71-8.29Q13,8.42 13,8q0-0.43-0.29-0.71T12,7T11.29,7.29T11,8q0,0.42 0.29,0.71T12,9t0.71-0.29ZM12,22q-2.07,0-3.9-0.79q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22Zm0-2q3.35,0 5.68-2.32T20,12T17.68,6.32T12,4T6.33,6.32T4,12t2.33,5.68T12,20Zm0-8Z"/></svg></span>
        <span class="about-copy"><strong>About</strong><span>What Updainium is and how it works</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => void openUrl("https://github.com/livrasand/Updainium/wiki")}>
        <span class="about-icon"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f" aria-hidden="true"><path d="M7,22q-0.82,0-1.41-0.59T5,20V4Q5,3.17 5.59,2.59T7,2h6.18q0.4,0 0.76,0.15t0.64,0.43l3.85,3.85Q18.7,6.7 18.85,7.06T19,7.82V20q0,0.82-0.59,1.41T17,22H7ZM11,4H7V20H17V10H14q-1.25,0-2.13-0.88T11,7V4Zm2,0V7q0,0.43 0.29,0.71T14,8h3V7.82L13.18,4H13ZM10,19q-0.42,0-0.71-0.29Q9,18.43 9,18t0.29-0.71Q9.58,17 10,17h2q0.43,0 0.71,0.29T13,18t-0.29,0.71T12,19H10Zm0-4q-0.42,0-0.71-0.29T9,14t0.29-0.71Q9.58,13 10,13h4q0.43,0 0.71,0.29T15,14t-0.29,0.71T14,15H10Z"/></svg></span>
        <span class="about-copy"><strong>Wiki</strong><span>Find answers to frequently asked questions and usage guides.</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => void openUrl("https://matrix.to/#/#updainium:matrix.org")}>
        <span class="about-icon"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f" aria-hidden="true"><path d="M22,22l-4-4H8q-0.82,0-1.41-0.59T6,16V15H17q0.82,0 1.41-0.59T19,13V6h1q0.83,0 1.41,0.59Q22,7.18 22,8V22ZM4,12.18L5.18,11H15V4H4v8.17ZM2,17V4Q2,3.17 2.59,2.59T4,2H15q0.83,0 1.41,0.59T17,4v7q0,0.82-0.59,1.41T15,13H6L2,17Zm2-6V4v7Z"/></svg></span>
        <span class="about-copy"><strong>Matrix</strong><span>Join our Matrix room to discuss or contribute.</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => void openUrl("https://github.com/livrasand/Updainium")}>
        <span class="about-icon"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><title>github</title><path d="M12,2A10,10 0 0,0 2,12C2,16.42 4.87,20.17 8.84,21.5C9.34,21.58 9.5,21.27 9.5,21C9.5,20.77 9.5,20.14 9.5,19.31C6.73,19.91 6.14,17.97 6.14,17.97C5.68,16.81 5.03,16.5 5.03,16.5C4.12,15.88 5.1,15.9 5.1,15.9C6.1,15.97 6.63,16.93 6.63,16.93C7.5,18.45 8.97,18 9.54,17.76C9.63,17.11 9.89,16.67 10.17,16.42C7.95,16.17 5.62,15.31 5.62,11.5C5.62,10.39 6,9.5 6.65,8.79C6.55,8.54 6.2,7.5 6.75,6.15C6.75,6.15 7.59,5.88 9.5,7.17C10.29,6.95 11.15,6.84 12,6.84C12.85,6.84 13.71,6.95 14.5,7.17C16.41,5.88 17.25,6.15 17.25,6.15C17.8,7.5 17.45,8.54 17.35,8.79C18,9.5 18.38,10.39 18.38,11.5C18.38,15.32 16.04,16.16 13.81,16.41C14.17,16.72 14.5,17.33 14.5,18.26C14.5,19.6 14.5,20.68 14.5,21C14.5,21.27 14.66,21.59 15.17,21.5C19.14,20.16 22,16.42 22,12A10,10 0 0,0 12,2Z" /></svg></span>
        <span class="about-copy"><strong>GitHub</strong><span>Get the Updainium source code from GitHub.</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => copyAddress("bc1q5uctqtwv4tjvgysut7qvulcxhkz6tqs5l3046x")}>
        <span class="about-icon"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><title>currency-btc</title><path d="M17.06 11.57C17.65 10.88 18 10 18 9C18 7.14 16.73 5.57 15 5.13V3H13V5H11V3H9V5H6V7H8V17H6V19H9V21H11V19H13V21H15V19C17.21 19 19 17.21 19 15C19 13.55 18.22 12.27 17.06 11.57M10 7H14C15.1 7 16 7.9 16 9S15.1 11 14 11H10V7M15 17H10V13H15C16.1 13 17 13.9 17 15S16.1 17 15 17Z" /></svg></span>
        <span class="about-copy"><strong>Bitcoin</strong><span>Donate with Bitcoin. Copy the BTC address</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => copyAddress("8Bn4tC8mDQT4BPMPJwBEYFTEpZf4DxfviNVLQJ2zxJKePPvNcqnCgc7YyRzBvUbBieSBC9832mEhTctT4rdXzEyYAPBWf5k")}>
        <span class="about-icon about-symbol ms" aria-hidden="true">payments</span>
        <span class="about-copy"><strong>Monero</strong><span>Donate with Monero. Copy the XMR address</span></span>
      </button>
      <button type="button" class="about-row" onclick={() => void openUrl("https://github.com/sponsors/livrasand")}>
        <span class="about-icon"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" height="24px" width="24px" fill="#1f1f1f" aria-hidden="true"><path d="M12,21l-1.45-1.3q-2.53-2.27-4.18-3.92q-1.65-1.65-2.63-2.96Q2.78,11.5 2.39,10.4T2,8.15Q2,5.8 3.58,4.22T7.5,2.65q1.3,0 2.48,0.55T12,4.75q0.85-1 2.03-1.55T16.5,2.65q2.35,0 3.93,1.57T22,8.15q0,1.15-0.39,2.25t-1.36,2.41q-0.97,1.31-2.63,2.96q-1.65,1.65-4.17,3.92L12,21Zm0-2.7q2.4-2.15 3.95-3.69t2.45-2.67t1.25-2.03Q20,9.02 20,8.15q0-1.5-1-2.5t-2.5-1q-1.17,0-2.17,0.66q-1,0.66-1.38,1.69h-1.9Q10.68,5.97 9.68,5.31T7.5,4.65q-1.5,0-2.5,1T4,8.15Q4,9.02 4.35,9.91T5.6,11.94t2.45,2.67T12,18.3Zm0-6.83Z"/></svg></span>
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
  .back-button svg { width: 23px; height: 23px; fill: currentColor; stroke: none; }
  h1, h2 { margin: 0; color: var(--text); font-weight: 500; }
  .about-hero { display: grid; justify-items: center; gap: var(--space-8); padding: var(--space-32) var(--space-24); border: 1px solid var(--border); border-radius: 24px; background: var(--surface); text-align: center; }
  .about-logo { width: 112px; height: 112px; }
  .about-name { font-size: var(--text-title); letter-spacing: -.5px; }
  .about-version { color: var(--muted); font-size: var(--text-body); }
  .about-love { margin: var(--space-8) 0 0; color: var(--muted); font-size: var(--text-body); }
  .about-love svg { fill: #e0245e; vertical-align: -3px; }
  .about-list { display: grid; gap: var(--space-8); margin-top: var(--space-24); }
  .about-row { display: flex; width: 100%; align-items: center; gap: var(--space-16); padding: var(--space-16) var(--space-24); border: 1px solid var(--border); border-radius: 20px; background: var(--surface); color: var(--text); font: inherit; text-align: left; cursor: pointer; transition: background .16s ease, border-color .16s ease; }
  .about-row:hover { background: var(--surface-muted); border-color: var(--accent); }
  .about-icon { display: grid; width: 40px; height: 40px; flex: 0 0 auto; place-items: center; border-radius: 12px; background: var(--surface-muted); }
  .about-icon svg { fill: currentColor; }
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
