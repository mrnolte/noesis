<!-- Highlight the first case-insensitive match of the trimmed filter text. -->
<script lang="ts">
  let { text, query = "" }: { text: string; query?: string } = $props();

  const needle = $derived(query.trim().toLowerCase());
  const at = $derived(needle === "" ? -1 : text.toLowerCase().indexOf(needle));
</script>

{#if at < 0}{text}{:else}{text.slice(0, at)}<mark class="hit">{text.slice(at, at + needle.length)}</mark>{text.slice(at + needle.length)}{/if}

<style>
  .hit {
    background: var(--bg-hit);
    color: inherit;
    border-radius: 2px;
    box-shadow: 0 0 0 1px var(--border-hit);
  }
</style>
