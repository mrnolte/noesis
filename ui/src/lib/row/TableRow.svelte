<!-- Virtual table row sharing columns and horizontal offset with its table. Wrap, per-table scroll and whole-view scroll follow the workspace setting; the wheel listener is removed on destroy. -->
<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { tab } from "../view/context";
  import { gridColumns, LEAD, minWidth, sideways, GAP } from "../view/tables.svelte";
  import { wheelPixels } from "../scroll/wheel";

  let {
    table,
    head = false,
    cls = "",
    label,
    children,
  }: {
    /** The id of the table's group, e.g. `usages`. */
    table: string;
    /** The header row. */
    head?: boolean;
    /** More classes of the row: `ro`, `stale`, `add`, `cycle`. */
    cls?: string;
    label?: string;
    children: Snippet;
  } = $props();

  const ctx = tab();
  const mode = $derived(ctx.ws.wideTables);
  const offset = $derived(mode === "Scroll" ? ctx.tables.of(table) : 0);

  let clip: HTMLElement | undefined = $state();

  /** Room kept beside the caret, in px. */
  const CARET = 12;

  /** The stretch of `target` to have in sight: all of it or, where a text field is wider than the row, its caret. */
  function stretch(target: Element, room: number): { left: number; right: number } {
    const whole = target.getBoundingClientRect();
    const selection = window.getSelection();
    if (whole.width <= room || !(target as HTMLElement).isContentEditable || !selection?.focusNode || !target.contains(selection.focusNode)) return whole;
    const range = document.createRange();
    range.setStart(selection.focusNode, selection.focusOffset);
    const at = range.getBoundingClientRect();
    // An empty field has no place for its caret.
    if (at.height === 0) return whole;
    return { left: Math.max(whole.left, at.left - CARET), right: Math.min(whole.right, at.right + CARET) };
  }

  /** Moves the table so that `target` in this row is in sight, its start if it is wider. */
  function show(target: Element) {
    if (!clip || ctx.ws.wideTables !== "Scroll") return;
    const box = clip.getBoundingClientRect();
    const at = stretch(target, box.width);
    const before = at.left - box.left;
    const after = at.right - box.right;
    if (before < 0) ctx.tables.by(table, Math.floor(before));
    else if (after > 0) ctx.tables.by(table, Math.ceil(Math.min(after, before)));
  }

  // The keys on a splitter make its column wider and push it out of sight.
  $effect(() => {
    void minWidth(table, ctx.ws.columns);
    const active = document.activeElement;
    if (active?.getAttribute("role") === "separator" && clip?.contains(active)) untrack(() => show(active));
  });

  /** Shift+wheel and sideways swipes scroll the table under the pointer, not the list; so does the focus. */
  function sidewaysBy(node: HTMLElement) {
    const on = (event: WheelEvent) => {
      if (ctx.ws.wideTables !== "Scroll") return;
      const dx = sideways(wheelPixels(event, node, event.shiftKey), event.shiftKey);
      if (dx === 0) return;
      if (ctx.tables.by(table, dx) || event.shiftKey) event.preventDefault();
    };
    // Not for a press of the pointer: what it is on would move away before it is let go.
    const reveal = (event: FocusEvent) => {
      const target = event.target as Element;
      if (target.matches(":focus-visible")) show(target);
      if ((target as HTMLElement).isContentEditable) document.addEventListener("selectionchange", follow);
    };
    // A text field grows as it is typed into, and its caret moves in it.
    const follow = () => {
      const field = document.activeElement;
      if (field && node.contains(field)) show(field);
    };
    const leave = () => document.removeEventListener("selectionchange", follow);
    node.addEventListener("wheel", on, { passive: false });
    node.addEventListener("focusin", reveal);
    node.addEventListener("focusout", leave);
    return {
      destroy() {
        node.removeEventListener("wheel", on);
        node.removeEventListener("focusin", reveal);
        node.removeEventListener("focusout", leave);
        leave();
      },
    };
  }
</script>

<div class="tclip" bind:this={clip} use:sidewaysBy>
  <div
    class="tr {cls}"
    class:th={head}
    class:wrap={mode === "Wrap"}
    data-table={table}
    role="group"
    aria-label={label}
    style:grid-template-columns={gridColumns(table, mode, ctx.ws.columns)}
    style:min-width={mode === "Wrap" ? undefined : `${minWidth(table, ctx.ws.columns)}px`}
    style:transform={offset > 0 ? `translateX(${-offset}px)` : undefined}
    style:--lead="{LEAD}px"
    style:--gap="{GAP}px"
  >
    {@render children()}
  </div>
</div>

<style>
  /* Cuts the row off at the view's edge; it moves sideways inside, and only as the whole table does: the browser scrolls
     what is hidden to the focus, not what is clipped. What hangs beneath a field in it stays whole. */
  .tclip {
    overflow: hidden;
    overflow: clip visible;
  }
  .tr {
    display: grid;
    column-gap: var(--gap);
    align-items: start;
    padding: 3px var(--scroll-guard) 3px var(--lead);
    border-bottom: 1px solid var(--border-row);
    line-height: var(--row-line);
    box-sizing: border-box;
  }
  .tr:not(.th):hover {
    background-image: linear-gradient(var(--row-tint, var(--hover-tint)), var(--row-tint, var(--hover-tint)));
  }
  :global(.cell.focused) .tr:not(.th) {
    background: var(--bg-focus);
  }
  /* The header row: as high as a group's title row, the titles muted. */
  .th {
    align-items: center;
    height: 28px;
    padding-top: 0;
    padding-bottom: 0;
    font-size: var(--size-small);
    color: var(--text-faint);
    white-space: nowrap;
  }
  .tr.ro {
    color: var(--text-soft);
  }
  .tr.stale {
    background: var(--bg-stale);
  }
  .tr.add {
    background: var(--bg-add);
  }
  .tr.cycle {
    background: var(--bg-warning);
  }
  /* Cells: one line with an ellipsis where the table has its width; wrapped where it takes the view's. */
  .tr > :global(*) {
    min-width: 0;
  }
  .tr > :global(.td) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tr > :global(.td.flow) {
    white-space: normal;
  }
  .tr.wrap > :global(.td) {
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .tr > :global(.num) {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .tr > :global(.end) {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 1px;
    min-height: 22px;
  }
  .tr > :global(.mk) {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 22px;
  }
</style>
