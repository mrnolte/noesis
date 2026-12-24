<!--
  Renders document/text save conflicts, rewrite confirmation, failures, merge notices and
  unsaved-close questions. Saving owns the queue and all save/close operations.
-->
<script lang="ts">
  import { fileName } from "../paths";
  import Dialog from "./Dialog.svelte";
  import type { Workspace } from "./workspace.svelte";

  let { ws }: { ws: Workspace } = $props();

  const saving = $derived(ws.saving);
  const dialog = $derived(saving.dialog);

  function names(docs: number[]): string {
    return docs.map((doc) => ws.fileName(doc)).join(", ");
  }

  /** „pizza.ttl“ for one file, „3 Files“ for more. */
  function subject(docs: number[]): string {
    return docs.length === 1 ? ws.fileName(docs[0]) : `${docs.length} Files`;
  }
</script>

{#if dialog?.type === "external"}
  {@const docs = dialog.changes.map((c) => c.doc)}
  {@const allDeleted = dialog.deleted}
  <Dialog title={`${subject(docs)} ${allDeleted ? "Deleted" : "Changed"} on Disk`} onclose={() => saving.dismiss()}>
    <p>
      {#if allDeleted}
        Another program deleted or moved {docs.length === 1 ? "the file" : "the files"}, and you have unsaved changes in
        {docs.length === 1 ? "it" : "them"}.
      {:else}
        Another program changed {docs.length === 1 ? "the file" : "the files"} on disk, and you have unsaved changes in
        {docs.length === 1 ? "it" : "them"}.
      {/if}
    </p>
    {#if docs.length > 1}<p class="files">{names(docs)}</p>{/if}
    {#if !dialog.deleted}
      <p class="hint">Merge takes the changes on disk into yours; where both changed the same axiom, yours is kept.</p>
    {/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.takeExternal(docs)}
        >{allDeleted ? "Discard Mine" : "Take External Changes and Discard Mine"}</button
      >
      {#if !dialog.deleted}
        <button type="button" class="btn" onclick={() => saving.merge(docs)}>Merge</button>
      {/if}
      <button type="button" class="btn pri" onclick={() => saving.keepMine(dialog.changes, dialog.saving)}
        >{allDeleted ? "Keep Mine (Recreate File on Save)" : "Keep Mine (Overwrite File on Save)"}</button
      >
    {/snippet}
  </Dialog>
{:else if dialog?.type === "rewrite"}
  {@const docs = dialog.docs}
  <Dialog title={`Save ${subject(docs)}`} onclose={() => saving.dismiss()}>
    <p>
      Noesis cannot keep the layout of {docs.length === 1 ? "this file" : "these files"}. Saving writes
      {docs.length === 1 ? "it" : "them"} anew: order, indentation and comments change. You are asked once per file.
    </p>
    {#if docs.length > 1}<p class="files">{names(docs)}</p>{/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.dismiss()}>Cancel</button>
      <button type="button" class="btn pri" onclick={() => saving.confirmRewrite(docs)}>Reformat and Save</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "failed"}
  {@const docs = dialog.errors.map((e) => e.doc)}
  <Dialog title={`${subject(docs)} ${dialog.merging ? "Not Merged" : "Not Saved"}`} onclose={() => saving.dismiss()}>
    <ul class="errors">
      {#each dialog.errors as error (error.doc)}
        <li><span class="file">{ws.fileName(error.doc)}</span> {error.message}</li>
      {/each}
    </ul>
    {#snippet footer()}
      <button
        type="button"
        class="btn"
        onclick={() => {
          // Before the dialog goes: `docs` follows it.
          void (dialog.merging ? saving.merge(docs) : saving.save(docs));
          saving.dismiss();
        }}>Retry</button
      >
      <button type="button" class="btn pri" onclick={() => saving.dismiss()}>OK</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "merged"}
  {@const docs = dialog.conflicts.map((c) => c.doc)}
  <Dialog title={`${subject(docs)} Merged`} onclose={() => saving.dismiss()}>
    <ul class="errors">
      {#each dialog.conflicts as merged (merged.doc)}
        <li>
          <span class="file">{ws.fileName(merged.doc)}</span>
          {merged.conflicts === 1 ? "1 change" : `${merged.conflicts} changes`} on disk touched what you changed too; your
          version was kept.
        </li>
      {/each}
    </ul>
    <p class="hint">The merged document is not saved yet.</p>
    {#snippet footer()}
      <button type="button" class="btn pri" onclick={() => saving.dismiss()}>OK</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "unsaved"}
  {@const all = [...dialog.docs.map((doc) => ws.fileName(doc)), ...dialog.files.map(fileName)]}
  {@const { lost } = dialog}
  <Dialog title={all.length > 0 ? `${dialog.subject} Has Unsaved Changes` : `${subject(lost)} Deleted on Disk`} onclose={() => saving.dismiss()}>
    {#if all.length > 0}
      <p>Save the changes to {all.length === 1 ? all[0] : `${all.length} files`} before closing?</p>
      {#if all.length > 1}<p class="files">{all.join(", ")}</p>{/if}
    {/if}
    {#if lost.length === 1}
      <p>The file {names(lost)} is gone and read-only. Its text is lost if you close it.</p>
    {:else if lost.length > 1}
      <p>These files are gone and read-only. Their text is lost if you close them.</p>
      <p class="files">{names(lost)}</p>
    {/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.dismiss()}>Cancel</button>
      {#if all.length > 0}
        <button type="button" class="btn" onclick={() => saving.answerUnsaved(false)}>Don't Save</button>
        <button type="button" class="btn pri" disabled={saving.busy} onclick={() => saving.answerUnsaved(true)}>Save All</button>
      {:else}
        <button type="button" class="btn pri" onclick={() => saving.answerUnsaved(false)}>Close</button>
      {/if}
    {/snippet}
  </Dialog>
{:else if dialog?.type === "textConflict"}
  <Dialog title={`${fileName(dialog.path)} Changed on Disk`} onclose={() => saving.dismiss()}>
    <p>Another program changed the file on disk, and you have unsaved changes in it.</p>
    <p class="files">{dialog.path}</p>
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.dismiss()}>Cancel</button>
      <button type="button" class="btn" onclick={() => saving.reloadText(dialog.path)}>Reload</button>
      <button type="button" class="btn pri" onclick={() => saving.overwrite(dialog.path, dialog.disk)}>Overwrite</button>
    {/snippet}
  </Dialog>
{:else if dialog?.type === "closeText"}
  {@const doc = dialog.doc === undefined ? undefined : ws.documents.get(dialog.doc)}
  {@const gone = dialog.doc !== undefined || (ws.texts.get(dialog.path)?.gone ?? false)}
  {@const writable = doc?.editable ?? true}
  <Dialog title={gone ? `${fileName(dialog.path)} Deleted on Disk` : `Save Changes to ${fileName(dialog.path)}?`} onclose={() => saving.dismiss()}>
    <p>
      {#if gone}
        {writable
          ? "The file is gone. Its text is lost if you close it without saving; saving creates the file again."
          : "The file is gone. Its text is lost if you close it."}
      {:else}
        The file has unsaved changes. They are lost if you close it without saving.
      {/if}
    </p>
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => saving.dismiss()}>Cancel</button>
      {#if writable}
        <button type="button" class="btn" onclick={() => saving.answerCloseText(false)}>Don't Save</button>
        <button type="button" class="btn pri" onclick={() => saving.answerCloseText(true)}>Save</button>
      {:else}
        <button type="button" class="btn pri" onclick={() => saving.answerCloseText(false)}>Close</button>
      {/if}
    {/snippet}
  </Dialog>
{:else if dialog?.type === "closeUntaken"}
  {@const docs = dialog.docs}
  <Dialog title={`${dialog.action} ${subject(docs)} With Input Not Taken?`} onclose={() => saving.dismiss()}>
    <p>
      The ontology did not take your source edits. Continue to discard them, or cancel to keep editing.
    </p>
    {#if docs.length > 1}<p class="files">{names(docs)}</p>{/if}
    {#snippet footer()}
      <button type="button" class="btn pri" onclick={() => saving.dismiss()}>Cancel</button>
      <button type="button" class="btn" onclick={() => saving.answerCloseUntaken()}>{dialog.action} and Discard</button>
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
  .file {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    color: var(--text-strong);
  }
</style>
