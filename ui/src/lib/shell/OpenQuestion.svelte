<!--
  Chooses whether a project opens in this window or a new one. Opening owns the transition
  and any confirmation before replacing the current project.
-->
<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import type { Opening } from "./opening.svelte";

  let { opening }: { opening: Opening } = $props();
</script>

{#if opening.question}
  {@const question = opening.question}
  <Dialog title={`Open ${question.name}`} onclose={() => void opening.answer("cancel")}>
    <p>Open the project in this window or in a new one? This window closes its project first.</p>
    <p class="path">{question.path}</p>
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => void opening.answer("cancel")}>Cancel</button>
      <button type="button" class="btn" onclick={() => void opening.answer("new")}>New Window</button>
      <button type="button" class="btn pri" onclick={() => void opening.answer("this")}>This Window</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  p {
    margin: 0 0 8px;
  }
  .path {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    color: var(--text-muted);
    word-break: break-all;
  }
</style>
