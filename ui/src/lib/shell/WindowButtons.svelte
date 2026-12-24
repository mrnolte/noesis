<!-- Custom window controls; macOS keeps native traffic lights. -->
<script lang="ts">
  import { app } from "../actions/platform.svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { icons } from "../icons";
  import { t } from "../i18n/i18n.svelte";

  let { maximize = true }: { maximize?: boolean } = $props();
  let maximized = $state(false);
  const mac = $derived(app.info.platform === "macos");

  onMount(() => {
    if (mac || !maximize) return;
    const win = getCurrentWindow();
    const update = () => void win.isMaximized().then((m) => (maximized = m)).catch(() => {});
    update();
    const listening = win.onResized(update);
    return () => void listening.then((stop) => stop()).catch(() => {});
  });

  const win = () => getCurrentWindow();
</script>

{#if !mac}
  <div class="wc">
    <button type="button" aria-label={t("window-minimize")} title={t("window-minimize")} onclick={() => void win().minimize()}>{@html icons.minus}</button>
    {#if maximize}
      <button
        type="button"
        aria-label={maximized ? t("window-restore") : t("window-maximize")}
        title={maximized ? t("window-restore") : t("window-maximize")}
        onclick={() => void win().toggleMaximize()}>{@html maximized ? icons.restore : icons.square}</button
      >
    {/if}
    <button type="button" class="x" aria-label={t("window-close")} title={t("button-close")} onclick={() => void win().close()}>{@html icons.x}</button>
  </div>
{/if}

<style>
  .wc {
    display: flex;
    align-self: stretch;
    margin-left: 6px;
  }
  .wc button {
    width: 46px;
    height: 40px;
    border: 0;
    background: none;
    color: var(--text-soft);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    padding: 0;
  }
  .wc button :global(svg) {
    width: 14px;
    height: 14px;
  }
  .wc button:hover {
    background: var(--bg-control-hover);
  }
  .wc button.x:hover {
    background: var(--close-hover);
    color: var(--text-on-accent);
  }
</style>
