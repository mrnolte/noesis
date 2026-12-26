<!--
  Chooses whether a project opens in this window or a new one. Opening owns the transition
  and any confirmation before replacing the current project.
-->
<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import type { Opening } from "./opening.svelte";
  import { t } from "../i18n/i18n.svelte";

  let { opening }: { opening: Opening } = $props();
</script>

{#if opening.question}
  {@const question = opening.question}
  <Dialog title={t("open-something", { name: question.name })} onclose={() => void opening.answer("cancel")}>
    {#if opening.busy !== null}
      <p>{t("open-question-opening", { name: opening.busy })}</p>
    {:else}
      <p>{t("open-question")}</p>
    {/if}
    <p class="path">{question.path}</p>
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => void opening.answer("cancel")}>{t("button-cancel")}</button>
      <button type="button" class="btn" class:pri={opening.busy !== null} onclick={() => void opening.answer("new")}>{t("open-new-window")}</button>
      {#if opening.busy === null}
        <button type="button" class="btn pri" onclick={() => void opening.answer("this")}>{t("open-this-window")}</button>
      {/if}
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
