<!--
  Renders document/text save conflicts, rewrite confirmation, failures, merge notices and
  unsaved-close questions. Saving owns the queue and all save/close operations.
-->
<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import { nameOr } from "../names.svelte";
  import type { Workspace } from "./workspace.svelte";
  import { type Given, msg, oneOf, t, worded } from "../i18n/i18n.svelte";

  let { ws }: { ws: Workspace } = $props();

  const saving = $derived(ws.saving);
  const dialog = $derived(saving.dialog);

  function names(docs: number[]): string {
    return docs.map((doc) => ws.fileName(doc)).join(", ");
  }

  /** Those of `docs` that Noesis writes anew, without their comments and layout. */
  function anew(docs: number[]): number[] {
    return docs.filter((doc) => ws.project?.documents.find((known) => known.id === doc)?.keeps_text === false);
  }

  /** „pizza.ttl“ for one file, „3 Files“ for more. */
  function subject(docs: number[]): Given {
    return docs.length === 1 ? ws.fileName(docs[0]) : msg("files-count", { count: docs.length });
  }
</script>

{#if dialog?.type === "external"}
  {@const docs = dialog.changes.map((c) => c.doc)}
  {@const allDeleted = dialog.deleted}
  <Dialog title={allDeleted ? t("disk-deleted", { name: subject(docs) }) : t("disk-changed", { name: subject(docs) })} onclose={() => saving.dismiss()}>
    <p>{allDeleted ? t("disk-deleted-files", { count: docs.length }) : t("disk-changed-files", { count: docs.length })}</p>
    {#if docs.length > 1}<p class="files">{names(docs)}</p>{/if}
    {#if !dialog.deleted}
      {@const rewritten = anew(docs)}
      {#if rewritten.length < docs.length}<p class="hint">{t("disk-merge-why")}</p>{/if}
      {#if rewritten.length > 0}<p class="hint">{t("disk-merge-why-anew", { name: names(rewritten) })}</p>{/if}
      <p class="hint">{t("disk-merge-both")}</p>
    {/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.takeExternal(docs)}
        >{allDeleted ? t("disk-discard-mine") : t("disk-take-external")}</button
      >
      {#if !dialog.deleted}
        <button type="button" class="btn" onclick={() => saving.merge(docs)}>{t("button-merge")}</button>
      {/if}
      <button type="button" class="btn pri" onclick={() => saving.keepMine(dialog.changes, dialog.saving)}
        >{allDeleted ? t("disk-keep-recreate") : t("disk-keep-overwrite")}</button
      >
    {/snippet}
  </Dialog>
{:else if dialog?.type === "rewrite"}
  {@const docs = dialog.docs}
  <Dialog title={t("save-named", { name: subject(docs) })} onclose={() => saving.dismiss()}>
    <p>{t("save-rewrite-why", { count: docs.length })}</p>
    {#if docs.length > 1}<p class="files">{names(docs)}</p>{/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.dismiss()}>{t("button-cancel")}</button>
      <button type="button" class="btn pri" onclick={() => saving.confirmRewrite(docs)}>{t("save-reformat")}</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "failed"}
  {@const docs = dialog.errors.map((e) => e.doc)}
  <Dialog title={dialog.merging ? t("save-not-merged", { name: subject(docs) }) : t("save-not-saved", { name: subject(docs) })} onclose={() => saving.dismiss()}>
    <ul class="errors">
      {#each dialog.errors as error (error.doc)}
        <li><span class="file">{ws.fileName(error.doc)}</span> {worded(error.message)}</li>
      {/each}
    </ul>
    {#snippet footer()}
      <button
        type="button"
        class="btn"
        onclick={() => void (dialog.merging ? saving.merge(docs) : saving.saveAgain(docs))}>{t("button-retry")}</button
      >
      <button type="button" class="btn pri" onclick={() => saving.dismiss()}>{t("button-ok")}</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "mergeLoses"}
  {@const { losses } = dialog}
  {@const docs = losses.map((loss) => loss.doc)}
  <Dialog title={t("merge-loses", { name: subject(docs) })} onclose={() => saving.dismiss()}>
    {@const rewritten = anew(docs)}
    {#if rewritten.length < docs.length}<p>{t("merge-loses-why")}</p>{/if}
    {#if rewritten.length > 0}<p>{t("merge-loses-why-anew", { name: names(rewritten) })}</p>{/if}
    {#each losses as loss (loss.doc)}
      {#if losses.length > 1}<p class="files">{ws.fileName(loss.doc)}</p>{/if}
      <ul class="lost" aria-label={t("merge-loses-text", { name: ws.fileName(loss.doc) })}>
        {#each loss.texts as text (text)}<li>{text}</li>{/each}
      </ul>
    {/each}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.merge(docs, losses)}>{t("merge-anyway")}</button>
      <button type="button" class="btn pri" onclick={() => saving.dismiss()}>{t("button-cancel")}</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "merged"}
  {@const docs = dialog.merged.map((c) => c.doc)}
  <Dialog title={t("save-merged", { name: subject(docs) })} onclose={() => saving.dismiss()}>
    <ul class="errors">
      {#each dialog.merged as merged (merged.doc)}
        {@const file = ws.fileName(merged.doc)}
        <li>
          <span class="file">{file}</span>
          {#if merged.conflicts > 0}{t("save-merged-kept", { count: merged.conflicts })}{/if}
          {#if merged.both.length > 0}
            {t("save-merged-both", { count: merged.both.length })}
            <ul class="both" aria-label={t("save-merged-both-in", { name: file })}>
              {#each merged.both as both, i (i)}
                <li>
                  <span class="file">{both.subject === null ? file : both.subject_iri === null ? both.subject : nameOr(both.subject_iri, both.subject)} {nameOr(both.property_iri, both.property)}</span>
                  {t("save-merged-both-values", { mine: both.mine.join(", "), theirs: both.theirs.join(", ") })}
                </li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="hint">{t("save-merged-unsaved")}</p>
    {#snippet footer()}
      <button type="button" class="btn pri" onclick={() => saving.dismiss()}>{t("button-ok")}</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "unsaved"}
  {@const all = [...dialog.docs.map((doc) => ws.fileName(doc)), ...dialog.files.map((path) => ws.nameOfFile(path))]}
  {@const { lost } = dialog}
  <Dialog title={all.length > 0 ? t("save-unsaved-title", { name: dialog.subject }) : t("disk-deleted", { name: subject(lost) })} onclose={() => saving.dismiss()}>
    {#if all.length > 0}
      <p>{all.length === 1 ? t("save-before-closing", { name: all[0] }) : t("save-before-closing-many", { count: all.length })}</p>
      {#if all.length > 1}<p class="files">{all.join(", ")}</p>{/if}
    {/if}
    {#if lost.length === 1}
      <p>{t("save-gone-one", { name: names(lost) })}</p>
    {:else if lost.length > 1}
      <p>{t("save-gone-many")}</p>
      <p class="files">{names(lost)}</p>
    {/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.dismiss()}>{t("button-cancel")}</button>
      {#if all.length > 0}
        <button type="button" class="btn" onclick={() => saving.answerUnsaved(false)}>{t("button-dont-save")}</button>
        <button type="button" class="btn pri" disabled={saving.busy} onclick={() => saving.answerUnsaved(true)}>{t("action-save-all")}</button>
      {:else}
        <button type="button" class="btn pri" onclick={() => saving.answerUnsaved(false)}>{t("button-close")}</button>
      {/if}
    {/snippet}
  </Dialog>
{:else if dialog?.type === "textConflict"}
  <Dialog title={t("disk-changed", { name: ws.nameOfFile(dialog.path) })} onclose={() => saving.dismiss()}>
    <p>{t("disk-changed-why")}</p>
    <p class="files">{dialog.path}</p>
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.dismiss()}>{t("button-cancel")}</button>
      <button type="button" class="btn" onclick={() => saving.reloadText(dialog.path)}>{t("button-reload")}</button>
      <button type="button" class="btn pri" onclick={() => saving.overwrite(dialog.path, dialog.disk)}>{t("button-overwrite")}</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "closeText"}
  {@const doc = dialog.doc === undefined ? undefined : ws.documents.get(dialog.doc)}
  {@const gone = dialog.doc !== undefined || (ws.texts.get(dialog.path)?.gone ?? false)}
  {@const writable = doc?.editable ?? true}
  <Dialog title={gone ? t("disk-deleted", { name: ws.nameOfFile(dialog.path) }) : t("save-question", { name: ws.nameOfFile(dialog.path) })} onclose={() => saving.dismiss()}>
    <p>
      {#if gone}
        {writable
          ? t("save-text-gone")
          : t("save-text-gone-read-only")}
      {:else}
        {t("save-text-unsaved")}
      {/if}
    </p>
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.dismiss()}>{t("button-cancel")}</button>
      {#if writable}
        <button type="button" class="btn" onclick={() => saving.answerCloseText(false)}>{t("button-dont-save")}</button>
        <button type="button" class="btn pri" onclick={() => saving.answerCloseText(true)}>{t("action-save")}</button>
      {:else}
        <button type="button" class="btn pri" onclick={() => saving.answerCloseText(false)}>{t("button-close")}</button>
      {/if}
    {/snippet}
  </Dialog>
{:else if dialog?.type === "closeUntaken"}
  {@const docs = dialog.docs}
  <Dialog title={t("save-input-title", { action: oneOf(dialog.action), name: subject(docs) })} onclose={() => saving.dismiss()}>
    <p>
      {t("save-input-why")}
    </p>
    {#if docs.length > 1}<p class="files">{names(docs)}</p>{/if}
    {#snippet footer()}
      <button type="button" class="btn pri" onclick={() => saving.dismiss()}>{t("button-cancel")}</button>
      <button type="button" class="btn" onclick={() => saving.answerCloseUntaken()}>{t("save-input-discard", { action: oneOf(dialog.action) })}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  p {
    margin: 0 0 10px;
  }
  .files {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    color: var(--text-muted);
    word-break: break-all;
  }
  .hint {
    color: var(--text-faint);
    font-size: var(--size-small);
  }
  .errors {
    margin: 0 0 10px;
    padding-left: 18px;
  }
  .both {
    max-height: 200px;
    overflow: auto;
    overscroll-behavior: none;
    padding-left: 18px;
    overflow-wrap: anywhere;
  }
  .lost {
    max-height: 200px;
    overflow: auto;
    overscroll-behavior: none;
    margin: 0 0 10px;
    padding-left: 18px;
    font-family: var(--font-mono);
    font-size: var(--size-small);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .file {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    color: var(--text-strong);
  }
</style>
