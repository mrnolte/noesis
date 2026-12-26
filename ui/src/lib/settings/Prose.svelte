<!-- A sentence about an option: what stands in backticks shows as code, hits of the search are marked. -->
<script lang="ts">
  import Hit from "../tools/Hit.svelte";

  let { text, query = "" }: { text: string; query?: string } = $props();
  const pieces = $derived(text.split("`"));
</script>

<span
  >{#each pieces as piece, at (at)}{#if at % 2 === 1}<code><Hit text={piece} {query} /></code>{:else}<Hit text={piece} {query} />{/if}{/each}</span
>

<style>
  code {
    font-family: var(--font-mono);
    font-size: 0.95em;
  }
</style>
