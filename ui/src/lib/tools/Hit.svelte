<!-- Highlight the first case-insensitive match of the trimmed filter text. -->
<script lang="ts">
  import { hitRange } from "./hit";

  let { text, query = "" }: { text: string; query?: string } = $props();

  const hit = $derived(hitRange(text, query));
</script>

{#if hit === null}{text}{:else}{text.slice(0, hit.from)}<mark class="hit">{text.slice(hit.from, hit.to)}</mark>{text.slice(hit.to)}{/if}

<style>
  .hit {
    background: var(--bg-hit);
    color: inherit;
    border-radius: 2px;
    box-shadow: 0 0 0 1px var(--border-hit);
  }
</style>
