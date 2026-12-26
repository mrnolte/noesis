<!--
  Startup progress window. Native startup events report the ten-second timeout; readiness waits
  for the version or a 300 ms fallback (the theme applies before the page mounts).
-->
<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount, tick } from "svelte";
  import { commands, events, type Message, type SplashEvent } from "../lib/api/bindings";
  import Logo from "../lib/shell/Logo.svelte";
  import { msg, t, worded } from "../lib/i18n/i18n.svelte";

  let step = $state.raw<Message>(msg("app-step-core"));
  let failed = $state(false);
  let version = $state("");

  onMount(() => {
    // The window shows once its content is drawn; at the latest after 300 ms.
    // The start may have moved on, or given up, before this page was up: it asks once it listens, and an event heard
    // meanwhile is newer still.
    let heard = false;
    const take = (state: SplashEvent) => {
      step = state.step;
      failed = failed || state.failed;
    };
    const listening = events.splashEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      heard = true;
      take(payload);
    });
    void listening
      .then(() => commands.splashState())
      .then((state) => {
        if (!heard && state) take(state);
      })
      .catch(() => {});
    const versioned = commands
      .appInfo()
      .then((info) => (version = info.version))
      .catch(() => {});
    const late = new Promise((resolve) => setTimeout(resolve, 300));
    void Promise.race([versioned, late])
      .then(() => tick())
      .then(() => commands.splashReady())
      .catch(() => {});
    return () => {
      void listening.then((stop) => stop()).catch(() => {});
    };
  });
</script>

<div class="splash" data-tauri-drag-region>
  <span class="logo"><Logo size={64} /></span>
  <div class="name">Noesis</div>
  <div class="ver">{version}</div>
  {#if failed}
    <div class="err" role="alert">{t("splash-failed", { step })}</div>
    <button type="button" class="btn pri" onclick={() => void commands.exit()}>{t("button-close")}</button>
  {:else}
    <div class="step" aria-live="polite">{worded(step)}</div>
  {/if}
</div>

<style>
  :global(#app) {
    height: 100%;
  }
  .splash {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    background: var(--bg-island);
    border: 1px solid var(--border-popup);
    user-select: none;
  }
  .logo {
    display: inline-flex;
    margin-bottom: 8px;
  }
  .name {
    font-size: 20px;
    font-weight: 600;
    color: var(--text-strong);
  }
  .ver {
    font-size: var(--size-list);
    color: var(--text-faint);
    min-height: 17px;
  }
  .step {
    margin-top: 20px;
    font-size: var(--size-list);
    color: var(--text-muted);
  }
  .err {
    margin: 20px 24px 8px;
    text-align: center;
    color: var(--error-text);
  }
</style>
