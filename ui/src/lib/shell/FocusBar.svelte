<!-- Focus-mode navigation and view controls float above the editor content. -->
<script lang="ts">
  import { icons } from "../icons";
  import { changeUiSetting } from "../settings.svelte";
  import Popup from "./Popup.svelte";
  import { focusMenu } from "./tabbar";
  import ViewToggle from "./ViewToggle.svelte";
  import type { Workspace } from "./workspace.svelte";

  let { ws }: { ws: Workspace } = $props();

  const tab = $derived(ws.focusTab);
  const entries = $derived(
    focusMenu({
      shows: tab === null ? null : tab.target.type,
      maximized: ws.shell?.maximized() ?? null,
      wideTables: ws.wideTables,
      actions: {
        copyIri: () => {
          if (tab) void ws.copyIri(tab.id);
        },
        copyPath: () => {
          if (tab) void ws.copyPath(tab.id);
        },
        maximize: () => ws.shell?.toggleMaximized(),
        setWideTables: (mode) => void changeUiSetting({ wideTables: mode }).catch((err) => ws.report(err)),
      },
    }),
  );
</script>

{#if (tab && tab.target.type !== "file") || entries.length > 0 || ws.focusBack.length > 0 || ws.focusForward.length > 0}
  <div class="fbar" role="toolbar" aria-label="Focus Mode">
    {#if ws.focusBack.length > 0}
      <button type="button" class="ib sm" title="Go Back" aria-label="Go Back" onclick={() => ws.focusGoBack()}>{@html icons.arrowLeft}</button>
    {/if}
    {#if ws.focusForward.length > 0}
      <button type="button" class="ib sm" title="Go Forward" aria-label="Go Forward" onclick={() => ws.focusGoForward()}>{@html icons.arrowRight}</button>
    {/if}
    <!-- A text tab has one view only. -->
    {#if tab && tab.target.type !== "file"}<ViewToggle {tab} />{/if}
    {#if entries.length > 0}
      <Popup {entries} label="Focus Mode Actions">
        {#snippet button({ open, toggle })}
          <button
            type="button"
            class="ib sm"
            class:on={open}
            title="Focus Mode Actions"
            aria-label="Focus Mode Actions"
            aria-haspopup="menu"
            aria-expanded={open}
            onclick={toggle}>{@html icons.dotsVertical}</button
          >
        {/snippet}
      </Popup>
    {/if}
  </div>
{/if}

<style>
  /* Over the content, clear of its scroll bar; what floats above the content keeps clear of it (EditorArea). */
  .fbar {
    position: absolute;
    top: 2px;
    right: 16px;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-control);
    background: var(--bg-editor);
  }
</style>
