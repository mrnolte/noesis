<!-- Focus-mode navigation and view controls float above the editor content. -->
<script lang="ts">
  import { icons } from "../icons";
  import { entries as menuEntries } from "../actions/menus";
  import { FOCUS_MENU, barContext } from "../actions/tab";
  import Popup from "./Popup.svelte";
  import ViewToggle from "./ViewToggle.svelte";
  import type { Workspace } from "./workspace.svelte";
  import { t } from "../i18n/i18n.svelte";

  /** `width` is the room the bar takes at the right edge of the content, in px; 0 without a bar. */
  let { ws, width = $bindable(0) }: { ws: Workspace; width?: number } = $props();

  const RIGHT = 16;
  function measured(bar: HTMLElement) {
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => (width = RIGHT + bar.offsetWidth));
    observer.observe(bar);
    return () => {
      observer.disconnect();
      width = 0;
    };
  }

  const tab = $derived(ws.focusTab);
  const entries = $derived(menuEntries(FOCUS_MENU, barContext(ws, tab ?? undefined)));
</script>

{#if (tab && tab.target.type !== "file") || entries.length > 0 || ws.focusBack.length > 0 || ws.focusForward.length > 0}
  <div class="fbar" role="toolbar" aria-label={t("action-focus-mode")} style:right="{RIGHT}px" {@attach measured}>
    {#if ws.focusBack.length > 0}
      <button type="button" class="ib sm" title={t("focus-back")} aria-label={t("focus-back")} onclick={() => ws.focusGoBack()}>{@html icons.arrowLeft}</button>
    {/if}
    {#if ws.focusForward.length > 0}
      <button type="button" class="ib sm" title={t("focus-forward")} aria-label={t("focus-forward")} onclick={() => ws.focusGoForward()}>{@html icons.arrowRight}</button>
    {/if}
    <!-- A text tab has one view only. -->
    {#if tab && tab.target.type !== "file"}<ViewToggle {ws} {tab} />{/if}
    {#if entries.length > 0}
      <Popup {entries} label={t("focus-actions")}>
        {#snippet button({ open, trigger })}
          <button
            type="button"
            class="ib sm"
            class:on={open}
            title={t("focus-actions")}
            aria-label={t("focus-actions")}
            {...trigger}>{@html icons.dotsVertical}</button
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
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-control);
    background: var(--bg-editor);
  }
</style>
