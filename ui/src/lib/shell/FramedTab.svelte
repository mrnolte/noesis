<!--
  Shared editor/Language tab frame. The active tab covers the bar's bottom line with --tab-content
  (editor background by default); the first tab omits its left flare. Interaction belongs to the child snippet.
-->
<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    active,
    first = false,
    extra = "",
    children,
  }: {
    active: boolean;
    /** The first tab of its bar: active, it ends flush with the bar's left edge, without a curve there. */
    first?: boolean;
    /** Classes of the tab's own kind. */
    extra?: string;
    children: Snippet;
  } = $props();
</script>

<div class="tab {extra}" class:on={active} class:first>
  {@render children()}
  {#if active}
    <svg class="frame" aria-hidden="true">
      <rect />
      <svg class="fl" y="100%" overflow="visible">
        <path class="cover" d="M5.5 -5.5A5 5 0 0 1 0.5 -0.5L0.5 0L6 0L6 -5.5Z" />
        <path class="arc" d="M5.5 -5.5A5 5 0 0 1 0.5 -0.5L0 -0.5" />
      </svg>
      <svg x="100%" y="100%" overflow="visible">
        <path class="cover" d="M-5.5 -5.5A5 5 0 0 0 -0.5 -0.5L-0.5 0L-6 0L-6 -5.5Z" />
        <path class="arc" d="M-5.5 -5.5A5 5 0 0 0 -0.5 -0.5L0 -0.5" />
      </svg>
    </svg>
  {/if}
</div>

<style>
  .tab {
    /* The radius of the curves at the foot, drawn in `.frame` (5 = --radius-control, as the top corners). */
    --flare: 5px;
    position: relative;
    display: flex;
    align-items: center;
    gap: 4px;
    height: 100%;
    padding: 0 5px 0 11px;
    border: 1px solid transparent;
    border-bottom: 0;
    border-radius: var(--radius-control) var(--radius-control) 0 0;
    color: var(--text-muted);
    font-size: var(--size-ui);
    white-space: nowrap;
    cursor: pointer;
  }
  .tab:hover {
    color: var(--text);
    background: var(--hover-tint);
  }
  .tab.on {
    --tab-edge: var(--border);
    z-index: 1;
    color: var(--text);
    background: var(--tab-content, var(--bg-editor));
  }
  /* The frame of the active tab, one drawing so that sides and curves meet on the same device pixel at any scale: the
     rounded top and the sides (the rect, cut off at the foot), and at each foot a quarter circle from the side down
     into the line, its corner filled with the content's color to cover the line and the side below the curve. The
     first tab ends flush with the bar's left edge: no side, no curve there. */
  .frame {
    position: absolute;
    top: -1px;
    left: calc(-1px - var(--flare));
    width: calc(100% + 2px + 2 * var(--flare));
    height: calc(100% + 1px);
    pointer-events: none;
  }
  .frame rect {
    x: 5.5px;
    y: 0.5px;
    width: calc(100% - 11px);
    height: calc(100% + 10px);
    rx: 5px;
    fill: none;
    stroke: var(--tab-edge);
  }
  .first .frame rect {
    x: -10px;
    width: calc(100% + 4.5px);
  }
  .first .frame .fl {
    display: none;
  }
  .frame .cover {
    fill: var(--tab-content, var(--bg-editor));
  }
  .frame .arc {
    fill: none;
    stroke: var(--tab-edge);
  }
</style>
