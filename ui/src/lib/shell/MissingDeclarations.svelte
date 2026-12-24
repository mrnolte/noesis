<!--
  Asks whether to add the declarations a change needs to stay in the file: without them the format could not read
  the change back.
-->
<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import type { MissingDeclarations } from "./declarations.svelte";
  import { t } from "../i18n/i18n.svelte";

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
  <Dialog title={t("declare-title", { count })} onclose={cancel}>
    <p>{t("declare-why", { count })}</p>
    <ul class="iris">
      {#each question.iris as iri, i (i)}<li>{iri}</li>{/each}
    </ul>
    <label class="check"><input
        type="checkbox"
        checked={remember}
        onchange={(e) => (rememberFor = e.currentTarget.checked ? question.token : null)}
      /> {t("remember-decision")}</label>
    {#snippet footer()}
      <button type="button" class="btn" onclick={cancel}>{t("button-cancel")}</button>
      <button type="button" class="btn pri" onclick={add}>{t("declare-add", { count })}</button>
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
