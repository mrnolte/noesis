<!-- Highlights the first case-insensitive match of the trimmed filter text, or what of one lies in this part of a text (`hitRanges`). -->
<script lang="ts">
  import { hitRange, type Range } from "./hit";

  let { text, query = "", part }: { text: string; query?: string; part?: Range | null } = $props();

  const hit = $derived(part === undefined ? hitRange(text, query) : part);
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
