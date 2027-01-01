<!--
  Chooses an editable destination and previews moves, duplicate removals and optional imports.
  Apply sends the preview revision; the core owns validation and the undo transaction.
-->
<script lang="ts">
  import { commands, type AxiomIdDto } from "../api/bindings";
  import { call, conflicting, messageOf } from "../api/core";
  import { irisInTokens, withNames } from "../names.svelte";
  import Tokens from "../row/Tokens.svelte";
  import { checkedInput } from "./checked.svelte";
  import { DialogAction } from "./dialogs.svelte";
  import Dialog from "./Dialog.svelte";
  import Note from "./Note.svelte";
  import Notes from "./Notes.svelte";
  import type { Workspace } from "./workspace.svelte";
  import { fileName } from "../paths";
  import { around, GAP, t, worded } from "../i18n/i18n.svelte";

  let { ws, ids, to: first = null, onclose }: { ws: Workspace; ids: AxiomIdDto[]; to?: number | null; onclose: () => void } = $props();

  const sources = $derived(new Set(ids.map((id) => id.doc)));
  /** The editable documents the axioms can go to: all but a single source. */
  const targets = $derived(
    ws
      .infos()
      .filter((info) => ws.documents.get(info.id)?.editable ?? info.origin.type === "Project")
      .filter((info) => !(sources.size === 1 && sources.has(info.id))),
  );
  const name = (doc: number) => {
    const path = ws.infos().find((d) => d.id === doc)?.path.path;
    return ws.documents.get(doc)?.name ?? (path === undefined ? "…" : fileName(path));
  };

  // svelte-ignore state_referenced_locally
  let to = $state<number | null>(first ?? (ws.current !== null && !sources.has(ws.current) ? ws.current : null));
  let addImports = $state(true);
  const action = new DialogAction();
  let details = $state(false);

  $effect(() => {
    if (to === null && targets.length > 0) to = targets[0].id;
  });

  const request = $derived(to === null ? null : { ids, to });
  // The preview of the target chosen now only: one asked for before, also for the same target, does not count.
  const checked = checkedInput(
    () => request,
    (asked) => (asked === null ? Promise.resolve(null) : withNames(call(commands.previewMove(asked.ids, asked.to)), ({ axioms }) => axioms.flatMap((tokens) => [...irisInTokens(tokens)]))),
    // Shown in the dialog as `failed`, for the target it was asked for only.
    () => {},
    0,
  );
  const preview = $derived(checked.current);
  const error = $derived(checked.failed === null ? "" : worded(messageOf(checked.failed)));

  const blocked = $derived(preview === null || preview.checks.some((c) => c.blocker));
  const count = $derived(preview ? preview.moved.length + preview.removed.length : ids.length);

  /** „3 Axioms Moved · 1 Already There, Removed · 1 Import Added“. */
  const summary = $derived.by(() => {
    if (!preview) return "";
    const parts: string[] = [];
    if (preview.moved.length > 0) parts.push(t("move-moved", { count: preview.moved.length }));
    if (preview.removed.length > 0) parts.push(t("move-removed", { count: preview.removed.length }));
    if (preview.imports.length > 0 && addImports) parts.push(t("move-imports-added", { count: preview.imports.length }));
    return parts.join(" · ");
  });

  async function run() {
    const destination = to;
    if (blocked || destination === null) return;
    const session = ws.session;
    await action.run(async () => {
      await call(commands.moveAxioms(ids, destination, addImports && (preview?.imports.length ?? 0) > 0, preview?.revision ?? ws.revision));
      if (session.alive) onclose();
    }, (err) => {
      if (!session.alive) return;
      // Nothing was moved: the user looks at what moving means now.
      if (conflicting(err)) checked.renew();
      else ws.report(err);
    });
  }

</script>

<Dialog onsubmit={run} busy={action.busy} submitReady={!blocked && to !== null} title={t("move-axioms", { count })} {onclose}>
  <div class="mv">
    <div class="lab">{t("move-to-ontology")}</div>
    <div class="targets" role="listbox" aria-label={t("ontology-target")}>
      {#each targets as info (info.id)}
        <button
          type="button"
          class="target"
          role="option"
          aria-selected={to === info.id}
          class:on={to === info.id}
          onclick={() => (to = info.id)}
          ondblclick={() => void run()}
          onkeydown={(e) => {
            if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
            e.preventDefault();
            const at = targets.findIndex((t) => t.id === to) + (e.key === "ArrowDown" ? 1 : -1);
            const next = targets[Math.max(0, Math.min(targets.length - 1, at))];
            to = next.id;
            (e.currentTarget.parentElement?.children[targets.indexOf(next)] as HTMLElement | undefined)?.focus();
          }}
          ><span class="od {ws.tagClass(info.id)}"></span><span class="ont strong">{name(info.id)}</span>{#if info.id === ws.current}<span class="cur"
              >{t("ontology-current")}</span
            >{/if}<span class="path">{fileName(info.path.path)}</span></button
        >
      {:else}
        <Note kind="error" small>{t("pick-no-other")}</Note>
      {/each}
    </div>
    {#if preview && preview.imports.length > 0 && to !== null}
      {@const [before, between, after] = around("move-add-imports", { count: preview.imports.length, imports: GAP, file: GAP })}
      <label class="row check">
        <input type="checkbox" bind:checked={addImports} />
        <span
          >{before}{#each preview.imports as imp, i (imp.iri)}{i > 0 ? ", " : ""}<span class="ont strong">{imp.name}</span
            >{/each}{between}<span class="ont strong">{name(to)}</span>{after}</span
        >
      </label>
      <p class="note">{t("move-without-import", { file: name(to) })}</p>
    {/if}
    {#if preview}
      <div class="sum">{summary}</div>
      <Notes>
        {#if checked.renewed}<Note kind="warn" small>{t("dialog-move-changed")}</Note>{/if}
        {#each preview.checks as check, i (i)}
          <Note kind={check.blocker ? "error" : "warn"} small>{worded(check.message)}</Note>
        {/each}
      </Notes>
      {#if preview.axioms.length > 0}
        <button type="button" class="more" aria-expanded={details} onclick={() => (details = !details)}>{details ? t("move-hide-axioms") : t("move-show-axioms")}</button>
        {#if details}
          <ul class="axioms">
            {#each preview.axioms as tokens, i (i)}
              <li class:gone={i >= preview.moved.length}><Tokens {tokens} /></li>
            {/each}
          </ul>
        {/if}
      {/if}
    {:else if error}
      <Note kind="error" small>{error}</Note>
    {:else}
      <div class="sum muted">…</div>
    {/if}
  </div>
  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("button-cancel")}</button>
    <button type="button" class="btn pri" disabled={blocked || action.busy} onclick={() => void run()}>{t("button-move")}</button>
  {/snippet}
</Dialog>

<style>
  .mv {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 380px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .lab {
    font-size: var(--size-small);
    color: var(--text-muted);
    margin-bottom: -6px;
  }
  .targets {
    display: flex;
    flex-direction: column;
    max-height: 180px;
    overflow: auto;
    overscroll-behavior: none;
    border: 1px solid var(--border-field);
    border-radius: var(--radius-control);
    padding: 2px;
  }
  .target {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .target:hover {
    background: var(--hover-tint);
  }
  .target.on {
    background: var(--bg-select);
  }
  .target .cur {
    font-size: var(--size-small);
    color: var(--text-muted);
  }
  .target .path {
    margin-left: auto;
    font-size: var(--size-small);
    color: var(--text-faint);
  }

  .check {
    align-items: flex-start;
    gap: 8px;
  }
  .check input {
    margin-top: 3px;
  }
  .note {
    margin: -6px 0 0 22px;
    font-size: var(--size-small);
    color: var(--text-faint);
  }
  .sum {
    color: var(--text-strong);
  }
  .sum.muted {
    color: var(--text-faint);
  }
  .more {
    align-self: flex-start;
    padding: 0;
    border: 0;
    background: none;
    color: var(--link);
    font: inherit;
    font-size: var(--size-small);
    cursor: pointer;
  }
  .axioms {
    margin: 0;
    padding: 0 0 0 16px;
    font-family: var(--font-mono);
    font-size: var(--size-list);
    max-height: 200px;
    overflow: auto;
    overscroll-behavior: none;
  }
  .axioms li.gone {
    text-decoration: line-through;
    color: var(--text-faint);
  }
</style>
