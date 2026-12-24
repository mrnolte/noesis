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
  import { mounted } from "./mounted";
  import type { Workspace } from "./workspace.svelte";
  import { worded } from "../i18n/i18n.svelte";

  let { ws, iris, names, onclose }: { ws: Workspace; iris: string[]; names: string[]; onclose: () => void } = $props();

  let preview = $state<DeletePreview | null>(null);
  /** Whether the preview showing replaced one that was out of date when the user confirmed it. */
  let renewed = $state(false);
  const action = new DialogAction();
  let ok: HTMLButtonElement | undefined = $state();
  const shown = mounted();

  function load() {
    const session = ws.session;
    void call(commands.previewDeleteEntities(iris))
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
  const n = (k: number, one: string, many: string) => `${k} ${k === 1 ? one : many}`;
  const title = $derived(iris.length === 1 ? `Delete ${names[0] ?? "Entity"}` : `Delete ${iris.length} Entities`);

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
      <div class="names">{names.slice(0, 8).join(", ")}{names.length > 8 ? ` and ${names.length - 8} more` : ""}</div>
    {/if}
    {#if preview === null}
      <div class="muted">…</div>
    {:else}
      {#if preview.removed.length > 0}
        <div>{n(preview.removed.length, "Axiom", "Axioms")} with {iris.length === 1 ? "it" : "them"} will be removed:</div>
        <ul class="docs">
          {#each preview.per_document as [doc, name, count] (doc)}
            <li><span class="od {ws.tagClass(doc)}"></span><span class="ont strong">{name}</span><span class="muted">{n(count, "Axiom", "Axioms")}</span></li>
          {/each}
        </ul>
      {/if}
      {#if renewed}<div class="chk">Changed since the preview; this is what deleting means now.</div>{/if}
      {#each preview.checks as check, i (i)}<div class="chk" class:block={check.blocker}>{worded(check.message)}</div>{/each}
    {/if}
  </div>
  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>Cancel</button>
    <button type="button" class="btn pri" bind:this={ok} disabled={blocked || action.busy} onclick={() => void run()}>Delete</button>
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
  .chk {
    color: var(--warning-text);
  }
  .chk.block {
    color: var(--error-text);
  }
</style>
