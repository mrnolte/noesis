<!--
  Shows editable-document removals and read-only warnings from the core preview.
  Apply uses the preview revision and removes deleted entities from navigation history.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type DeletePreview } from "../api/bindings";
  import { call, conflicting } from "../api/core";
  import { DialogAction } from "./dialogs.svelte";
  import Dialog from "./Dialog.svelte";
  import Note from "./Note.svelte";
  import Notes from "./Notes.svelte";
  import { mounted } from "./mounted";
  import type { Workspace } from "./workspace.svelte";
  import { t, worded } from "../i18n/i18n.svelte";
  import { irisInMessage, withNames } from "../names.svelte";

  let { ws, iris, names, onclose }: { ws: Workspace; iris: string[]; names: string[]; onclose: () => void } = $props();

  let preview = $state<DeletePreview | null>(null);
  /** Whether the preview showing replaced one that was out of date when the user confirmed it. */
  let renewed = $state(false);
  const action = new DialogAction();
  let ok: HTMLButtonElement | undefined = $state();
  const shown = mounted();

  function load() {
    const session = ws.session;
    void withNames(call(commands.previewDeleteEntities(iris)), ({ checks }) => checks.flatMap((check) => [...irisInMessage(check.message)]))
      .then((p) => {
        if (!shown()) return;
        preview = p;
        queueMicrotask(() => ok?.focus());
      })
      .catch((err) => {
        if (!shown() || !session.alive) return;
        ws.report(err);
        onclose();
      });
  }
  onMount(load);

  const blocked = $derived(preview === null || preview.checks.some((c) => c.blocker));
  const title = $derived(iris.length === 1 ? t("dialog-delete-named", { name: names[0] ?? iris[0] }) : t("dialog-delete-entities", { count: iris.length }));

  async function run() {
    if (blocked) return;
    // Taken now: Cancel clears what the props are read from, and the deletion goes on without the dialog.
    const gone = new Set(iris);
    const session = ws.session;
    await action.run(async () => {
      await call(commands.deleteEntities([...gone], preview?.revision ?? ws.revision));
      if (!session.alive) return;
      ws.forgetShown((target) => target.type === "entity" && gone.has(target.iri));
      onclose();
    }, (err) => {
      if (!session.alive) return;
      if (!conflicting(err)) return ws.report(err);
      // Nothing was deleted: the user looks at what deleting means now.
      if (!shown()) return;
      preview = null;
      renewed = true;
      load();
    });
  }

</script>

<Dialog onsubmit={run} busy={action.busy} submitReady={!blocked} {title} {onclose}>
  <div class="del">
    {#if iris.length > 1}
      <div class="names">{names.length > 8 ? t("dialog-names-more", { names: names.slice(0, 8).join(", "), count: names.length - 8 }) : names.join(", ")}</div>
    {/if}
    {#if preview === null}
      <div class="muted">…</div>
    {:else}
      {#if preview.removed.length > 0}
        <div>{t("dialog-delete-axioms", { count: preview.removed.length, entities: iris.length })}</div>
        <ul class="docs">
          {#each preview.per_document as [doc, name, count] (doc)}
            <li><span class="od {ws.tagClass(doc)}"></span><span class="ont strong">{name}</span><span class="muted">{t("axioms-count", { count })}</span></li>
          {/each}
        </ul>
      {/if}
    {/if}
    <Notes>
      {#if renewed}<Note kind="warn">{t("dialog-delete-changed")}</Note>{/if}
      {#each preview?.checks ?? [] as check, i (i)}<Note kind={check.blocker ? "error" : "warn"}>{worded(check.message)}</Note>{/each}
    </Notes>
  </div>
  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("button-cancel")}</button>
    <button type="button" class="btn pri" bind:this={ok} disabled={blocked || action.busy} onclick={() => void run()}>{t("action-delete")}</button>
  {/snippet}
</Dialog>

<style>
  .del {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(460px, calc(100vw - 80px));
    font-size: var(--size-small);
    color: var(--text);
  }
  .names {
    font-family: var(--font-mono);
    color: var(--text-strong);
    overflow-wrap: anywhere;
  }
  .docs {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .docs li {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .muted {
    color: var(--text-faint);
  }
</style>
