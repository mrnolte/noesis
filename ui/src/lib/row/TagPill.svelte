<!-- Shared value-type and language-target popup button. None is dashed, overflow truncates, and a problem with the type is marked on the tag. -->
<script lang="ts">
  import { classes, ids, type Mark } from "../problems/anchors";

  let {
    mark,
    text,
    none = false,
    open = false,
    disabled = false,
    title,
    label,
    onclick,
    element = $bindable(),
  }: {
    /** What the pill shows; for `none` the word that says there is none. */
    text: string;
    none?: boolean;
    mark?: Mark;
    /** Its popup is open. */
    open?: boolean;
    disabled?: boolean;
    title: string;
    label: string;
    onclick: (event: MouseEvent) => void;
    element?: HTMLButtonElement;
  } = $props();
</script>

<button bind:this={element} type="button" class="pill tag {classes(mark)}" data-problems={ids(mark)} class:none class:on={open} {disabled} {title} aria-label={label} aria-expanded={open} {onclick}
  >{text}</button
>

<style>
  /* A block, so that a long type ends in an ellipsis; a border, so that "none" can be dashed. */
  .tag {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 100%;
    display: inline-block;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 16px;
    font-family: var(--font-mono);
    font-size: var(--size-badge);
    color: var(--text-muted);
    border: 1px solid var(--border-pill);
    box-shadow: none;
    padding: 0 5px;
    cursor: pointer;
  }
  .tag:hover:not(:disabled) {
    border-color: var(--border-field-hover);
    color: var(--text);
  }
  .tag[data-problems] {
    text-underline-offset: 2px;
  }
  .tag.none {
    background: transparent;
    border: 1px dashed var(--border-tree);
    color: var(--text-faint);
  }
  /* No frame of a button: it only tells the type. */
  .tag:disabled {
    cursor: default;
    border-color: transparent;
  }
  .tag.on {
    border-color: var(--focus);
    color: var(--text-strong);
  }
  /* The edge has the color of the focus, which shows around it. */
  .tag.on:focus-visible {
    outline-offset: 1px;
  }
</style>
