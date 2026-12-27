<!--
  Tab label and activation/close/unpin buttons inside FramedTab. File targets show their path in the tooltip and
  an absolute file's folder beside the title; preview/read-only labels are italic, that of a deleted file is struck
  through. Only the active tab is tabbable.
-->
<script lang="ts">
  import { actionTip } from "../actions/menus";
  import { closeTab } from "../actions/tab";
  import { icons } from "../icons";
  import { badgeLetter } from "../kinds";
  import FramedTab from "./FramedTab.svelte";
  import type { Tab } from "./workspace.svelte";
  import { isAbsolute, parentOf } from "../paths";
  import { t } from "../i18n/i18n.svelte";

  let {
    tab,
    active,
    first,
    pinned,
    onactivate,
    onclose,
    onunpin,
  }: {
    /** What the button shows of the tab; also a tab restored from the kept state before its project is open. */
    tab: Pick<Tab, "target" | "kind" | "title" | "readOnly" | "preview" | "dirty" | "gone">;
    /** The active tab of its group: pressed, seamless. */
    active: boolean;
    /** The first tab of the bar: active, it ends flush with the editor's left edge, without a curve there. */
    first: boolean;
    pinned: boolean;
    onactivate: () => void;
    onclose: () => void;
    onunpin: () => void;
  } = $props();

  const file = $derived(tab.target.type === "file" ? tab.target.path : null);
  const tip = $derived.by(() => {
    const name = tab.target.type === "entity" ? tab.target.iri : (file ?? tab.title);
    const known = tab.gone ? t("tab-gone", { name }) : name;
    return tab.preview ? t("tab-preview", { name: known }) : known;
  });
  /** The folder of a file outside the project (an absolute path). */
  const outside = $derived(file !== null && isAbsolute(file) ? parentOf(file) : null);
</script>

<FramedTab {active} {first} extra={[tab.readOnly ? "ro" : "", tab.preview ? "preview" : "", pinned ? "pinned" : ""].join(" ")}>
  <button
    type="button"
    class="tbtn"
    role="tab"
    aria-selected={active}
    aria-keyshortcuts="Delete"
    tabindex={active ? 0 : -1}
    title={tip}
    onclick={onactivate}
  >
    {#if file !== null}
      <span class="fi" aria-hidden="true">{@html icons.fileText}</span>
    {:else}
      <span class="kb kb-{tab.kind}" aria-hidden="true">{badgeLetter(tab.kind)}</span>
    {/if}
    <span class="tl" class:mono={tab.kind !== "Ontology"} class:gone={tab.gone}>{tab.title}</span>
    {#if outside !== null}<span class="tpath">{outside}</span>{/if}
    {#if tab.readOnly}<span class="lk" title={t("read-only")} role="img" aria-label={t("read-only")}>{@html icons.lock}</span>{/if}
    {#if tab.dirty}
      {@const unsaved = tab.gone ? t("tab-deleted") : t("tab-unsaved")}
      <span class="dirty" title={unsaved} role="img" aria-label={unsaved}></span>
    {/if}
  </button>
  <!-- A tab list holds tabs only, so a screen reader does not see these: there Delete closes a tab, and its menu does
       both. -->
  {#if pinned}
    <button type="button" class="tx tx-pin" tabindex="-1" aria-hidden="true" title={t("action-unpin-tab")} aria-label={t("tab-unpin", { title: tab.title })} onclick={onunpin}>{@html icons.pin}</button>
  {:else}
    <button type="button" class="tx tx-x" tabindex="-1" aria-hidden="true" title={actionTip(closeTab)} aria-label={t("tab-close", { title: tab.title })} onclick={onclose}>{@html icons.x}</button>
  {/if}
</FramedTab>

<style>
  :global(.tab.ro) .tl,
  :global(.tab.preview) .tl {
    font-style: italic;
  }
  .tbtn {
    display: flex;
    align-items: center;
    gap: 7px;
    background: none;
    border: 0;
    padding: 0;
    height: 100%;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .tbtn:focus-visible {
    outline: 1px solid var(--focus);
    outline-offset: -1px;
    border-radius: var(--radius-small);
  }
  .tl.mono {
    font-family: var(--font-mono);
    font-size: var(--size-mono);
  }
  .tl.gone {
    text-decoration: line-through;
  }
  .fi {
    display: inline-flex;
    color: var(--text-muted);
  }
  .fi :global(svg) {
    width: 14px;
    height: 14px;
  }
  .tpath {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-muted);
    font-size: var(--size-small);
  }
  .lk {
    display: inline-flex;
    color: var(--text-faint);
  }
  .lk :global(svg) {
    width: 11px;
    height: 11px;
  }
  .dirty {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
  }
  .tx {
    width: 18px;
    height: 18px;
    border-radius: var(--radius-pill);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 0;
    background: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: 0;
  }
  .tx :global(svg) {
    width: 11px;
    height: 11px;
  }
  .tx-x {
    opacity: 0;
  }
  :global(.tab:hover) .tx-x,
  :global(.tab.on) .tx-x,
  .tx-x:focus-visible {
    opacity: 1;
  }
  .tx:hover {
    background: var(--hover-tint);
    color: var(--text);
  }
</style>
