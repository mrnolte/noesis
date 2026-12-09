<!--
  A drag shows its target area and a ghost at the pointer. Without a preview rectangle the ghost names the target.
  The layer is hidden from accessibility APIs and never intercepts pointer events.
-->
<script lang="ts">
  import { dragging } from "./drag.svelte";

  const item = $derived(dragging.item);
  const target = $derived(dragging.target);
  const preview = $derived(target?.preview ?? null);
</script>

{#if item}
  <div class="layer" aria-hidden="true">
    {#if preview}
      <!-- Row insertion gaps show as lines, without a target label. -->
      <div class="preview" class:line={preview.h <= 3} style:left="{preview.x}px" style:top="{preview.y}px" style:width="{preview.w}px" style:height="{preview.h}px">
        {#if preview.h > 3}<span class="where">{target?.label}</span>{/if}
      </div>
    {/if}
    <div class="ghost" class:none={target === null} style:left="{dragging.x + 14}px" style:top="{dragging.y + 10}px">
      {#if item.badge}<span class="kb {item.badge}">{item.icon}</span>{:else}<span class="ic">{@html item.icon}</span>{/if}
      <span class="t">{item.title}</span>
      {#if target?.label && !preview}<span class="where-inline">{target.label}</span>{/if}
    </div>
  </div>
{/if}

<style>
  .layer {
    position: fixed;
    inset: 0;
    z-index: var(--z-drag);
    pointer-events: none;
    cursor: grabbing;
  }
  .preview {
    position: absolute;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-island);
    background: var(--bg-drop);
    transition:
      left 0.08s ease,
      top 0.08s ease,
      width 0.08s ease,
      height 0.08s ease;
  }
  .preview.line {
    border-radius: 1px;
    background: var(--accent);
  }
  .where {
    padding: 3px 10px;
    border-radius: var(--radius-island);
    background: var(--bg-popup);
    color: var(--text);
    box-shadow: var(--shadow-menu);
    font-size: var(--size-small);
    font-weight: 600;
    white-space: nowrap;
  }
  .ghost {
    position: absolute;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 28px;
    padding: 0 10px;
    border-radius: var(--radius-control);
    border: 1px solid var(--border-popup);
    background: var(--bg-island);
    color: var(--text-strong);
    box-shadow: var(--shadow-menu);
    white-space: nowrap;
    opacity: 0.95;
  }
  .ghost.none {
    opacity: 0.6;
  }
  .ic {
    display: inline-flex;
    color: var(--text-muted);
  }
  .ic :global(svg) {
    width: 15px;
    height: 15px;
  }
  .where-inline {
    margin-left: 4px;
    color: var(--text-muted);
    font-size: var(--size-small);
    font-weight: 600;
  }
  @media (prefers-reduced-motion: reduce) {
    .preview {
      transition: none;
    }
  }
</style>
