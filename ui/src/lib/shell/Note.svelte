<!-- A line that says more about what is above it: where a value comes from, what is wrong (an error keeps from going on), what it
  risks. The sign tells an error from a warning, not the color alone. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { icons } from "../icons";

  let { kind = null, icon = kind !== null, small = false, id, children }: { kind?: "error" | "warn" | null; icon?: boolean; small?: boolean; id?: string; children: Snippet } = $props();
</script>

<div class="note {kind ?? ''}" class:small {id}>
  {#if icon}{@html kind === "error" ? icons.warningCircle : icons.warning}{/if}
  {@render children()}
</div>

<style>
  .note {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin-top: 3px;
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }
  .note.small {
    font-size: var(--size-small);
  }
  .note :global(svg) {
    flex: none;
    align-self: center;
    width: 13px;
    height: 13px;
  }
  .note.error {
    color: var(--error-text);
  }
  .note.warn {
    color: var(--warning-text);
  }
  .note :global(.act) {
    flex: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--link);
    font: inherit;
    cursor: pointer;
  }
  .note :global(.act:hover) {
    text-decoration: underline;
  }
</style>
