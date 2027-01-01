<!-- Highlights the first case-insensitive match of the trimmed filter text, or what of one or several lies in this part of a text (`hitRanges`,
     `splitRanges`). -->
<script lang="ts">
  import { hitRange, type Range } from "./hit";

  let { text, query = "", part }: { text: string; query?: string; part?: Range | Range[] | null } = $props();

  const hits = $derived([part === undefined ? hitRange(text, query) : part].flat().filter((hit) => hit !== null));
</script>

{#each hits as hit, i (i)}{text.slice(hits[i - 1]?.to ?? 0, hit.from)}<mark class="hit">{text.slice(hit.from, hit.to)}</mark>{/each}{text.slice(hits.at(-1)?.to ?? 0)}

<style>
  .hit {
    background: var(--bg-hit);
    color: inherit;
    border-radius: 2px;
    box-shadow: 0 0 0 1px var(--border-hit);
  }
</style>
