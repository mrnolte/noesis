<!-- Virtual table row sharing columns and horizontal offset with its table. Wrap, per-table scroll and whole-view scroll follow the workspace setting; the wheel listener is removed on destroy. -->
<script lang="ts">
  import type { Snippet } from "svelte";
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

  /** Shift+wheel and sideways swipes scroll the table under the pointer, not the list. */
  function wheel(node: HTMLElement) {
    const on = (event: WheelEvent) => {
      if (ctx.ws.wideTables !== "Scroll") return;
      const dx = sideways(wheelPixels(event, node, event.shiftKey), event.shiftKey);
      if (dx === 0) return;
      if (ctx.tables.by(table, dx) || event.shiftKey) event.preventDefault();
    };
    node.addEventListener("wheel", on, { passive: false });
    return {
      destroy() {
        node.removeEventListener("wheel", on);
      },
    };
  }
</script>

<div class="tclip" use:wheel>
  <div
    class="tr {cls}"
    class:th={head}
    class:wrap={mode === "Wrap"}
    data-table={table}
    role={head ? "row" : "group"}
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
  /* Cuts the row off at the view's edge; it moves sideways inside. */
  .tclip {
    overflow: hidden;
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
    box-shadow: inset 2px 0 0 var(--focus);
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
