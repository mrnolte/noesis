<!--
  Asks whether to add the declarations a change needs to stay in the file: without them the format could not read
  the change back.
-->
<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import type { MissingDeclarations } from "./declarations.svelte";

  let { declarations }: { declarations: MissingDeclarations } = $props();

  /** The question „Remember My Decision“ was ticked for: a new question starts without it. */
  let rememberFor: number | null = $state(null);

  const question = $derived(declarations.question);
  const remember = $derived(question !== null && rememberFor === question.token);

  function add() {
    void declarations.add(remember);
  }

  function cancel() {
    declarations.cancel();
  }
</script>

{#if question}
  {@const count = question.iris.length}
  <Dialog title={count === 1 ? "Add Missing Declaration?" : `Add ${count} Missing Declarations?`} onclose={cancel}>
    <p>
      The format of the file only keeps the change if {count === 1 ? "this entity is" : "these entities are"} declared
      in it or in an ontology it imports:
    </p>
    <ul class="iris">
      {#each question.iris as iri, i (i)}<li>{iri}</li>{/each}
    </ul>
    <label class="check"><input
        type="checkbox"
        checked={remember}
        onchange={(e) => (rememberFor = e.currentTarget.checked ? question.token : null)}
      /> Remember My Decision</label>
    {#snippet footer()}
      <button type="button" class="btn" onclick={cancel}>Cancel</button>
      <button type="button" class="btn pri" onclick={add}>{count === 1 ? "Add Declaration" : "Add Declarations"}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  p {
    margin: 0 0 10px;
  }
  .iris {
    margin: 0 0 10px;
    padding-left: 18px;
    font-family: var(--font-mono);
    font-size: var(--size-small);
    word-break: break-all;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-muted);
  }
</style>
