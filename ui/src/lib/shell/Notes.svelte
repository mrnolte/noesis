<!-- The notes on what a dialog holds now (`Note.svelte`), which come and go while the user types: a screen reader is told of
  each as it comes, and of all at the field that names `id` as its description. It is no box of its own. -->
<script lang="ts">
  import type { Snippet } from "svelte";

  let { id, children }: { id?: string; children: Snippet } = $props();
</script>

<div class="notes" role="status" {id}>{@render children()}</div>

<style>
  .notes {
    display: contents;
  }
</style>
