<!--
  Floats over the top right of a text, beside its scroll bar and the marks there; takes no room and only the clicks on
  itself. Stands in the positioned box of the editor, before it for the Tab key.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import type { OverText } from "./overText";

  let { place, children }: { place: OverText; children: Snippet } = $props();
</script>

<div class="over" {@attach place.floating}>{@render children()}</div>

<style>
  .over {
    position: absolute;
    /* The scroll bar takes 10px; in the focus mode the bar of its tools lies further in. */
    right: var(--float-right, 14px);
    /* Over the text and its bars, beneath the tooltips of the editor. */
    z-index: 9;
    box-sizing: border-box;
    height: 26px;
    padding-left: 10px;
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-control);
    background: var(--bg-editor);
  }
  .over :global(.pp) {
    height: 100%;
    gap: 0;
  }
  .over :global(.pill) {
    height: 24px;
    padding: 0 6px 0 2px;
    background: none;
  }
  .over :global(.ib) {
    width: 24px;
    height: 24px;
  }
  /* In the room before the numbers, which must not move as the sign comes and goes with each key. */
  .over :global(.busy) {
    position: absolute;
    left: 3px;
    margin: 0;
  }
</style>
