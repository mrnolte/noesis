<!--
  Shows per-file consequences and undo storage from the core preview, the affected imports one by one on demand.
  Apply refreshes the undo state; the tabs of the files follow the event of the deletion, in every window.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type DeleteFilesPreview } from "../api/bindings";
  import { call, previewChanged } from "../api/core";
  import { icons } from "../icons";
  import { DialogAction } from "./dialogs.svelte";
  import Dialog from "./Dialog.svelte";
  import Note from "./Note.svelte";
  import Notes from "./Notes.svelte";
  import { mounted } from "./mounted";
  import type { Workspace } from "./workspace.svelte";
  import { fileName } from "../paths";
  import { t, worded } from "../i18n/i18n.svelte";
  import { irisInMessage, withNames } from "../names.svelte";

  let { ws, paths, onclose }: { ws: Workspace; paths: string[]; onclose: () => void } = $props();

  let preview = $state<DeleteFilesPreview | null>(null);
  /** Whether the preview showing replaced one that was out of date when the user confirmed it. */
  let renewed = $state(false);
  const action = new DialogAction();
  const shown = mounted();

  function load() {
    const session = ws.session;
    void withNames(call(commands.previewDeleteFiles(paths)), ({ files, checks }) =>
      [...files.flatMap((file) => [...file.notes, ...file.details]), ...checks.map((check) => check.message)].flatMap((message) => [...irisInMessage(message)]),
    )
      .then((p) => (preview = p))
      .catch((err) => {
        if (!shown() || !session.alive) return;
        ws.report(err);
        onclose();
      });
  }

  onMount(load);

  const blocked = $derived(preview === null || preview.checks.some((c) => c.blocker));
  /** Neither undo nor the trash brings them back. */
  const forGood = $derived(preview !== null && !preview.undoable && !preview.trash);
  const title = $derived(paths.length === 1 ? t("dialog-delete-named", { name: fileName(paths[0]) }) : t("dialog-delete-files", { count: paths.length }));

  async function run() {
    if (blocked || preview === null) return;
    // Taken now: Cancel clears what the props are read from, and the deletion goes on without the dialog.
    const files = paths;
    const key = preview.key;
    const session = ws.session;
    await action.run(async () => {
      try {
        await call(commands.deleteFiles(files, key));
      } catch (err) {
        if (!previewChanged(err)) throw err;
        // Nothing was deleted: the user looks at what deleting means now.
        if (session.alive && shown()) {
          preview = null;
          renewed = true;
          load();
        }
        return;
      }
      if (!session.alive) return;
      onclose();
      await ws.loadUndo();
    }, (err) => {
      if (session.alive) ws.report(err);
    });
  }

</script>

<Dialog onsubmit={run} busy={action.busy} submitReady={!blocked} {title} {onclose}>
  <div class="df">
    {#if preview === null}
      <div class="muted">…</div>
    {:else}
      {#each preview.files as file (file.path)}
        <div class="file">
          <div class="name">
            <span class="fi" aria-hidden="true">{@html file.kind === "Folder" ? icons.folderFill : icons.file}</span><span class="mono">{file.path}</span>
          </div>
          <ul class="notes">
            {#each file.notes as note, i (i)}<li>{worded(note)}</li>{/each}
          </ul>
          {#if file.details.length > 0}
            <details>
              <summary>{t("dialog-import-details")}</summary>
              <ul>
                {#each file.details as detail, i (i)}<li>{worded(detail)}</li>{/each}
              </ul>
            </details>
          {/if}
        </div>
      {/each}
      <Notes>
        {#if renewed}<Note kind="warn">{t("dialog-delete-changed")}</Note>{/if}
        {#each preview.checks as check, i (i)}<Note kind={check.blocker ? "error" : "warn"}>{worded(check.message)}</Note>{/each}
      </Notes>
      {#if !preview.undoable}
        <div class="muted">
          {forGood ? t("dialog-undo-off-gone", { count: paths.length }) : t("dialog-undo-off-trash", { count: paths.length })}
        </div>
      {:else if !preview.trash}
        <div class="muted">{t("dialog-kept", { count: paths.length })}</div>
      {/if}
    {/if}
  </div>
  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("button-cancel")}</button>
    <button type="button" class="btn pri" disabled={blocked || action.busy} onclick={() => void run()}>{forGood ? t("dialog-delete-for-good") : t("action-delete")}</button>
  {/snippet}
</Dialog>

<style>
  .df {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: min(540px, calc(100vw - 80px));
    font-size: var(--size-small);
    color: var(--text);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .fi {
    display: inline-flex;
    color: var(--text-muted);
  }
  .fi :global(svg) {
    width: 14px;
    height: 14px;
  }
  .mono {
    font-family: var(--font-mono);
    color: var(--text-strong);
    overflow-wrap: anywhere;
  }
  .notes {
    margin: 4px 0 0 20px;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    color: var(--text-muted);
  }
  details {
    margin: 4px 0 0 20px;
    color: var(--text-muted);
  }
  details ul {
    margin: 2px 0 0;
    padding-left: 20px;
    overflow-wrap: anywhere;
  }
  .muted {
    color: var(--text-faint);
  }
</style>
