<!--
  A tree of a tool window: rows of a fixed height, only those in
  and near the viewport in the DOM, skeleton rows while the top level or a page loads. ↑/↓ move the selection,
  → opens or goes to the first child, ← closes or goes to the parent. A click or the keys select a row, a double
  click or Enter activates it; a row can be dragged (`ondragrow`). Shift+↑/↓,
  Ctrl/Cmd+Click, Shift+Click and Ctrl+A select several, Esc keeps one; a right click opens
  the caller's menu (`onmenu`). The row content is the caller's.
-->
<script lang="ts" generics="N">
  import { eventKey } from "../actions/action";
  import { dispatch, inText } from "../actions/keymap";
  import { TREE_KEY_ACTIONS, type TreeContext } from "../actions/tree";
  import { onMount, untrack, type Snippet } from "svelte";
  import { icons } from "../icons";
  import { holdFocus } from "../list/focus";
  import { placesOf, rowId, treeItem } from "../list/treeitem";
  import { overlayScroll } from "../scroll/overlay";
  import { motion } from "../shell/tabbar";
  import { TREE_ROW } from "../view/skeleton";
  import Skeleton from "../view/Skeleton.svelte";
  import type { TreeModel, TreeRow } from "./tree.svelte";
  import { treeKey } from "./treekeys";
  import { t } from "../i18n/i18n.svelte";

  let {
    model,
    label,
    content,
    onactivate,
    onselect,
    ondragrow,
    onmenu,
    keyContext,
    current = () => false,
    target = () => false,
    empty = "",
  }: {
    model: TreeModel<N>;
    label: string;
    content: Snippet<[N, TreeRow<N>]>;
    /** A double click on the row or Enter: open its tab, or open the row if it has no tab. */
    onactivate: (row: TreeRow<N>) => void;
    /** A row was selected (click, keys): the preview tab may show it. */
    onselect?: (row: TreeRow<N>) => void;
    /** A press on a row, which may become a drag into the editor. */
    ondragrow?: (event: PointerEvent, row: TreeRow<N>) => void;
    /** A right click on a row, or Shift+F10 / the menu key on the focused one: its context menu at `point` (the
     *  pointer) or at the row. The row is selected first. */
    onmenu?: (row: TreeRow<N>, point: { x: number; y: number } | null, element: HTMLElement) => void;
    /** The selection as the keys of the tree act on it (Delete, Shift+F6). */
    keyContext?: () => TreeContext;
    /** Rows of what the active editor tab shows, marked. */
    current?: (node: N) => boolean;
    /** The row files dragged from the Explorer would be copied into. */
    target?: (node: N) => boolean;
    /** What shows in the background when the tree has no rows, e.g. „No Entities Match the Filter“. */
    empty?: string;
  } = $props();

  /** The height of a row. */
  const ROW = TREE_ROW;
  const OVERSCAN = 10;
  /** Skeleton rows shimmer, unless the system asks for reduced motion. */
  const still = motion() === 0;

  let viewport: HTMLDivElement | undefined = $state();

  /** The tree itself: it takes the focus. */
  export function element(): HTMLElement | undefined {
    return viewport;
  }
  let scrollTop = $state(0);
  let height = $state(0);

  const rows = $derived(model.rows);
  const start = $derived(Math.max(0, Math.floor(scrollTop / ROW) - OVERSCAN));
  const end = $derived(Math.min(rows.length, Math.ceil((scrollTop + (height || 600)) / ROW) + OVERSCAN));
  const places = $derived(placesOf(rows));
  const uid = $props.id();
  /** The place of the row the keys are at, -1 for none. */
  const chosen = $derived(model.selected === null ? -1 : rows.findIndex((r) => r.key === model.selected));
  // In the order of the tree. The chosen row stays, however far it is scrolled away: the tree names it to screen readers.
  const visible = $derived.by(() => {
    const shown = rows.slice(start, end).map((row, i) => ({ row, index: start + i }));
    if (chosen < 0 || (chosen >= start && chosen < end)) return shown;
    const kept = { row: rows[chosen], index: chosen };
    return chosen < start ? [kept, ...shown] : [...shown, kept];
  });

  // Measure the viewport initially and whenever it resizes; without ResizeObserver keep the initial measurement.
  onMount(() => {
    if (!viewport) return;
    height = viewport.clientHeight;
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => (height = viewport?.clientHeight ?? 0));
    observer.observe(viewport);
    return () => observer.disconnect();
  });

  // A row opened up to from outside comes into sight, in the middle (Locate, Select in Entities Window).
  $effect(() => {
    if (model.revealed === 0) return;
    const at = untrack(() => rows.findIndex((r) => r.key === model.selected));
    if (at < 0 || !viewport) return;
    viewport.scrollTop = Math.max(0, at * ROW - (viewport.clientHeight - ROW) / 2);
  });

  // Skeletons in view: their pages load.
  $effect(() => {
    if (rows.slice(start, end).some((row) => row.node === null)) void model.fill(start, end);
  });

  function select(index: number) {
    const row = rows[Math.max(0, Math.min(rows.length - 1, index))];
    if (!row) return;
    model.selected = row.key;
    model.selection.only(row.key);
    scrollIntoView(rows.indexOf(row));
    if (row.node !== null) onselect?.(row);
  }

  function scrollIntoView(index: number) {
    if (!viewport) return;
    const top = index * ROW;
    if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (top + ROW > viewport.scrollTop + viewport.clientHeight) viewport.scrollTop = top + ROW - viewport.clientHeight;
  }

  function onkeydown(event: KeyboardEvent) {
    const at = rows.findIndex((r) => r.key === model.selected);
    const row = rows[at];
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && event.shiftKey) {
      // Shift+↑/↓ widens the selection.
      if (model.selection.focus !== model.selected && model.selected !== null) model.selection.only(model.selected);
      const next = model.selection.extend(event.key === "ArrowDown" ? 1 : -1, model.nodeKeys());
      model.selected = next;
      const index = rows.findIndex((r) => r.key === next);
      if (index >= 0) scrollIntoView(index);
    } else if (eventKey(event) === "Mod+A" && !inText(event.target)) model.selection.all(model.nodeKeys());
    else if (event.key === "Escape" && model.selection.many) model.selection.collapse();
    else if (row?.node && keyContext && dispatch(event, "tree", keyContext, TREE_KEY_ACTIONS)) return;
    else {
      const intent = treeKey(event, rows, at);
      if (!intent) return;
      const target = rows[intent.index];
      if (intent.type === "select") select(intent.index);
      else if (intent.type === "expand") void model.expand(target);
      else if (intent.type === "collapse") model.collapse(target.key);
      else if (intent.type === "activate" && target.node) onactivate(target);
      else if (intent.type === "menu") {
        scrollIntoView(intent.index);
        const element = viewport?.querySelector<HTMLElement>(".trow.sel") ?? null;
        if (target.node && element) onmenu?.(target, null, element);
      }
    }
    event.preventDefault();
  }

  function click(row: TreeRow<N>, event: MouseEvent) {
    const ctrl = event.ctrlKey || event.metaKey;
    model.press(row.key, { ctrl, shift: event.shiftKey });
    // Only a plain click shows the row in the preview tab.
    if (!ctrl && !event.shiftKey) onselect?.(row);
  }

  function contextmenu(row: TreeRow<N>, event: MouseEvent) {
    if (!onmenu || row.node === null) return;
    event.preventDefault();
    event.stopPropagation();
    // A row outside the selection is selected alone; one inside keeps the selection.
    if (!model.selection.has(row.key)) model.press(row.key, { ctrl: false, shift: false });
    model.selected = row.key;
    onmenu(row, { x: event.clientX, y: event.clientY }, event.currentTarget as HTMLElement);
  }
</script>

<div
  class="tree"
  use:overlayScroll
  use:holdFocus
  role="tree"
  aria-label={label}
  aria-multiselectable="true"
  aria-activedescendant={chosen < 0 ? undefined : rowId(uid, rows[chosen].key)}
  data-tree={label}
  tabindex="0"
  bind:this={viewport}
  onscroll={() => (scrollTop = viewport?.scrollTop ?? 0)}
  {onkeydown}
>
  {#if !model.ready}<Skeleton shape="tree" />{/if}
  {#if model.ready && rows.length === 0 && empty !== ""}<p class="none">{empty}</p>{/if}
  <div class="space" style:height="{rows.length * ROW}px">
    {#each visible as { row, index } (row.key)}
      <!-- svelte-ignore a11y_interactive_supports_focus (the tree has the focus; its rows are reached with the keys) -->
      <div
        class="trow"
        class:sel={row.key === model.selected}
        class:multi={model.selection.many && model.selection.has(row.key)}
        class:cur={row.node !== null && current(row.node)}
        class:drop={row.node !== null && target(row.node)}
        {...treeItem(uid, row.key, {
          level: row.depth + 1,
          place: places.get(row.key),
          selected: model.selection.has(row.key) || row.key === model.selected,
          open: row.expandable ? row.open : undefined,
        })}
        oncontextmenu={(e) => contextmenu(row, e)}
        style:top="{index * ROW}px"
        style:padding-left="{4 + row.depth * 14}px"
      >
        {#if row.node === null && row.failed}
          <!-- The page of this row could not load; trying again keeps the row until it does. -->
          <span class="fail">{t("tree-could-not-load")}</span>
          <button type="button" class="retry" tabindex="-1" onclick={() => void model.retry(row).catch(() => {})}>{t("button-retry")}</button>
        {:else if row.node === null}
          <span class="skel bone" class:still aria-hidden="true"></span>
        {:else}
          {#if row.expandable}
            <button
              type="button"
              class="tchev"
              tabindex="-1"
              aria-label={row.open ? t("action-collapse") : t("action-expand")}
              title={row.open ? t("action-collapse") : t("action-expand")}
              onclick={() => void model.toggle(row)}><span class="car" class:rot={row.open}>{@html icons.caretRight}</span></button
            >
          {:else}
            <span class="nochev"></span>
          {/if}
          <button
            type="button"
            class="tmain"
            tabindex="-1"
            onclick={(e) => click(row, e)}
            ondblclick={() => onactivate(row)}
            onpointerdown={(e) => ondragrow?.(e, row)}>{@render content(row.node, row)}</button
          >
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .none {
    margin: 0;
    padding: 16px 12px;
    color: var(--text-faint);
    font-size: var(--size-small);
    text-align: center;
  }
  .tree {
    height: 100%;
    overflow: auto;
    overscroll-behavior: none;
    outline: none;
    position: relative;
  }
  .space {
    position: relative;
    min-width: 100%;
  }
  .trow {
    position: absolute;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    height: var(--tree-row);
    /* Clear of the overlay scroll bar, so that counts at the right stay readable. */
    padding-right: 14px;
    white-space: nowrap;
  }
  .trow:hover {
    background: var(--hover-tint);
  }
  /* The active tab's node blue; the keyboard's row framed while the tree has the focus. */
  .trow.cur {
    background: var(--bg-select);
  }
  .trow.drop {
    background: var(--bg-drop);
  }
  /* Rows of a selection of several. */
  .trow.multi {
    background: var(--bg-select);
  }
  .tree:focus-within .trow.sel {
    box-shadow: inset 0 0 0 1px var(--focus);
    border-radius: var(--radius-small);
  }
  .tchev {
    width: 16px;
    height: 20px;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: none;
    border: 0;
    padding: 0;
    color: var(--text-muted);
    cursor: pointer;
    border-radius: var(--radius-small);
  }
  .tchev:hover {
    color: var(--text-strong);
  }
  .car {
    display: inline-flex;
    transition: transform 0.2s ease;
  }
  .car.rot {
    transform: rotate(90deg);
  }
  .car :global(svg) {
    width: 10px;
    height: 10px;
  }
  .nochev {
    width: 16px;
    flex: none;
  }
  .tmain {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: var(--tree-row);
    background: none;
    border: 0;
    padding: 0 2px;
    text-align: left;
    cursor: pointer;
    color: var(--text);
    font: inherit;
    font-size: var(--size-ui);
  }
  .skel {
    margin-left: 22px;
    height: 10px;
    width: 40%;
  }
  .fail {
    margin-left: 22px;
    color: var(--text-muted);
  }
  .retry {
    margin-left: 8px;
    border: none;
    background: none;
    color: var(--link);
    font: inherit;
    font-size: var(--size-ui);
    cursor: pointer;
  }
</style>
