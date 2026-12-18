<!--
  Shows per-file consequences and undo storage from the core preview.
  Apply removes deleted file tabs/history and refreshes the undo state.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type DeleteFilesPreview } from "../api/bindings";
  import { call, CoreError } from "../api/core";
  import { icons } from "../icons";
  import { DialogAction } from "./dialogs.svelte";
  import Dialog from "./Dialog.svelte";
  import { mounted } from "./mounted";
  import type { Workspace } from "./workspace.svelte";
  import { fileName } from "../paths";

  let { ws, paths, onclose }: { ws: Workspace; paths: string[]; onclose: () => void } = $props();

  let preview = $state<DeleteFilesPreview | null>(null);
  /** Whether the preview showing replaced one that was out of date when the user confirmed it. */
  let renewed = $state(false);
  const action = new DialogAction();
  const shown = mounted();

  function load() {
    const session = ws.session;
    void call(commands.previewDeleteFiles(paths))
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
  const title = $derived(paths.length === 1 ? `Delete ${fileName(paths[0])}` : `Delete ${paths.length} Files`);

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
        if (!(err instanceof CoreError && err.error.code === "PreviewChanged")) throw err;
        // Nothing was deleted: the user looks at what deleting means now.
        if (session.alive && shown()) {
          preview = null;
          renewed = true;
          load();
        }
        return;
      }
      if (!session.alive) return;
      try {
        await ws.forgetFiles(files);
      } finally {
        if (session.alive) {
          onclose();
          await ws.loadUndo();
        }
      }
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
            {#each file.notes as note, i (i)}<li>{note}</li>{/each}
          </ul>
        </div>
      {/each}
      {#if renewed}<div class="chk">Changed since the preview; this is what deleting means now.</div>{/if}
      {#each preview.checks as check, i (i)}<div class="chk" class:block={check.blocker}>{check.message}</div>{/each}
      {@const them = paths.length === 1 ? "it" : "them"}
      {#if !preview.undoable}
        <div class="muted">
          Undo is turned off: Edit ▸ Undo cannot bring {them} back.{#if forGood} {paths.length === 1 ? "It is" : "They are"}
            deleted for good.{:else} {paths.length === 1 ? "It goes" : "They go"} to the trash.{/if}
        </div>
      {:else if preview.trash}
        <div class="muted">Moves {them} to the trash; Edit ▸ Undo brings {them} back.</div>
      {:else}
        <div class="muted">Kept in memory until Noesis closes; Edit ▸ Undo brings {them} back.</div>
      {/if}
    {/if}
  </div>
  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>Cancel</button>
    <button type="button" class="btn pri" disabled={blocked || action.busy} onclick={() => void run()}>{forGood ? "Delete for Good" : "Delete"}</button>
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
  .muted {
    color: var(--text-faint);
  }
  .chk {
    color: var(--warning-text);
  }
  .chk.block {
    color: var(--error-text);
  }
</style>
