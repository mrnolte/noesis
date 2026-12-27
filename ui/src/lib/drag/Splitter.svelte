<!--
  A border that changes a size: between tool windows or editors, at the right of a column. The pointer drags it; with the
  focus on it the arrow keys move it, with Shift further. A double click or Enter gives the size of the start.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { followPress } from "./drag.svelte";

  let {
    axis,
    look = "gap",
    label,
    title,
    value,
    min,
    max,
    begin,
    reset,
    divides,
    onfocusout,
  }: {
    /** The direction it moves in. */
    axis: "x" | "y";
    /** The gap between two islands, or the line at the right of the column it stands in. */
    look?: "gap" | "column";
    label: string;
    title: string;
    /** The size it sets, in px or percent; without it the width of the element it stands in. */
    value?: number;
    min: number;
    /** Without it the size of the window. */
    max?: number;
    /** Takes hold of it: gives the function that sets the size for a way in px from here, to the right or down. */
    begin: (splitter: HTMLElement) => (px: number) => void;
    reset: () => void;
    /** The ids of the tool windows it belongs to. */
    divides?: string;
    onfocusout?: () => void;
  } = $props();

  /** The px of a key, and of one with Shift. */
  const STEP = 10;
  const FAR = 50;

  let node: HTMLElement;
  let held = $state(false);
  let measured = $state(0);
  const measure = () => (measured = node?.parentElement?.offsetWidth ?? 0);
  onMount(measure);
  const now = $derived(Math.round(value ?? measured));

  function press(event: PointerEvent) {
    if (event.button !== 0) return;
    event.stopPropagation();
    const at = (e: PointerEvent) => (axis === "x" ? e.clientX : e.clientY);
    const start = at(event);
    const move = begin(node);
    held = true;
    followPress(event, (e) => move(at(e) - start), () => {
      held = false;
      measure();
    });
  }

  /** The pointer selects no text and leaves the focus where it is: Enter would undo the size just set. */
  function onmousedown(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const step = event.shiftKey ? FAR : STEP;
    if (event.key === (axis === "x" ? "ArrowRight" : "ArrowDown")) begin(node)(step);
    else if (event.key === (axis === "x" ? "ArrowLeft" : "ArrowUp")) begin(node)(-step);
    else if (event.key === "Enter" && !event.shiftKey) reset();
    else return;
    event.preventDefault();
    event.stopPropagation();
    requestAnimationFrame(measure);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (a separator that moves is a control) -->
<div
  bind:this={node}
  class="splitter {look} {axis}"
  class:held
  role="separator"
  tabindex="0"
  aria-orientation={axis === "x" ? "vertical" : "horizontal"}
  aria-label={label}
  aria-valuenow={now}
  aria-valuemin={Math.min(min, now)}
  aria-valuemax={max ?? Math.max(now, axis === "x" ? window.innerWidth : window.innerHeight)}
  data-divides={divides}
  {title}
  onpointerdown={press}
  {onmousedown}
  {onfocusout}
  ondblclick={reset}
  onfocus={measure}
  {onkeydown}
></div>

<style>
  /* The 6 px gaps between the islands. */
  .gap {
    flex: none;
  }
  .gap.x {
    width: 6px;
    cursor: col-resize;
  }
  .gap.y {
    height: 6px;
    cursor: row-resize;
  }
  .gap:focus-visible {
    border-radius: var(--radius-small);
  }
  /* The border at the right of a column: a line in the middle of the room between the columns, stronger while the
     pointer is on it. */
  .column {
    position: absolute;
    top: -4px;
    bottom: -4px;
    right: calc(-3px - var(--gap, 10px) / 2);
    width: 6px;
    cursor: col-resize;
    z-index: 1;
    background: linear-gradient(var(--separator), var(--separator)) center / 1px 55% no-repeat;
  }
  .column:hover,
  .column:focus-visible,
  .column.held {
    background: linear-gradient(var(--accent), var(--accent)) center / 2px 100% no-repeat;
  }
</style>
