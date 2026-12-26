<!-- Usage owner navigation, axiom text and provenance. Enter opens the first owner; provenance determines copy/delete actions. -->
<script lang="ts">
  import { focusedElement } from "../focus.svelte";
  import LockMark from "./LockMark.svelte";
  import Warning from "./icons/Warning.svelte";
  import type { OwnerDto, Row } from "../api/bindings";
  import { icons } from "../icons";
  import { tab } from "../view/context";
  import { entryKey } from "../view/flatten";
  import { badgeLetter } from "../kinds";
  import TableRow from "./TableRow.svelte";
  import Tokens from "./Tokens.svelte";
  import { classes, ids, marksForRow } from "../problems/anchors";
  import { msg, t, worded } from "../i18n/i18n.svelte";

  let { row }: { row: Row } = $props();
  const ctx = tab();

  const key = $derived(entryKey({ type: "row", row }));
  const marks = $derived(marksForRow(row, ctx.problems.ofAxiom(row.id)));
  const editable = $derived(row.provenance.editable);
  const doc = $derived(ctx.ws.documents.get(row.provenance.doc));
  const current = $derived(row.provenance.doc === ctx.ws.current);

  const PARTS = { GeneralClassAxioms: msg("section-general-class-axioms"), Header: msg("section-header") } as const;

  /** The text of an owner: the entity's short name, or „mfg › General Class Axioms“. */
  function ownerText(owner: OwnerDto): string {
    return owner.type === "Entity" ? owner.text : `${owner.name} › ${worded(PARTS[owner.part])}`;
  }

  /** Opens the tab of `owner`. */
  function open(owner: OwnerDto) {
    if (owner.type === "Entity") ctx.ws.openTab({ type: "entity", iri: owner.iri });
    else ctx.ws.openTab({ type: "ontology", doc: owner.doc });
  }

  function remove() {
    const text = row.tokens.map((t) => t.text).join("");
    void ctx.run(msg("undo-delete", { name: text }), [{ type: "RemoveComponent", id: row.id }]);
  }

  /** Called by the list for Enter and Delete. */
  export function act(what: "edit" | "delete") {
    if (what === "edit" && row.owners.length > 0) open(row.owners[0]);
    if (what === "delete" && editable) remove();
  }

  // The actions are only in the DOM while the pointer or the focus is on the row.
  let pointer = $state(false);
  let element: HTMLElement | undefined = $state();
  /** The keyboard focus is in the row. */
  const within = $derived(element?.contains(focusedElement()) ?? false);
  const actions = $derived(pointer || within || ctx.focus === key);
</script>

<div
  class="ur"
  data-row={key}
  role="presentation"
  onpointerenter={() => (pointer = true)}
  onpointerleave={() => (pointer = false)}
  bind:this={element}
>
  <TableRow table="usages" cls={[editable ? "" : "ro", row.stale ? "stale" : ""].join(" ")} label={row.tokens.map((t) => t.text).join("")}>
    <span class="mk">
      {#if row.stale}
        <span class="warn" title={t("row-source-error", { line: String(row.stale.line) })}><Warning /></span>
      {/if}
    </span>
    <span class="td owners">
      {#each row.owners as owner, i (i)}
        {#if i > 0}<span class="sep">, </span>{/if}
        {#if owner.type === "Entity"}
          <button
            type="button"
            class="ref own k-{owner.kind ?? 'Iri'}"
            data-ref={owner.iri}
            data-click
            title={t("open-something", { name: owner.text })}
            onclick={(e) => !(e.ctrlKey || e.metaKey) && open(owner)}
            ><span class="kb kb-{owner.kind ?? 'Iri'}">{badgeLetter(owner.kind ?? "Iri")}</span><span class="on">{ownerText(owner)}</span></button
          >
        {:else}
          <button
            type="button"
            class="ref own"
            data-doc={owner.doc}
            data-click
            title={t("open-something", { name: ownerText(owner) })}
            onclick={(e) => !(e.ctrlKey || e.metaKey) && open(owner)}
            ><span class="kb kb-Ontology">{badgeLetter("Ontology")}</span><span class="on">{ownerText(owner)}</span></button
          >
        {/if}
      {:else}
        <span class="none" title={t("row-no-view")}>—</span>
      {/each}
    </span>
    <span class="td flow axb {classes(marks.whole)}" data-problems={ids(marks.whole)}><Tokens tokens={row.tokens} marks={marks.tokens} /></span>
    <span class="td">
      <span
        class="ont {ctx.ws.tagClass(row.provenance.doc)}"
        class:cur={current}
        data-doc={row.provenance.doc}
        title={!doc ? t("kind-ontology") : doc.editable ? doc.name : t("read-only-named", { name: doc.name })}><span class="od"></span>{doc?.name ?? "…"}</span
      >
    </span>
    <span class="end">
      {#if row.annotations.length > 0}
        <button
          type="button"
          class="kids"
          title={t("row-show-annotations")}
          aria-label={t("annotations-count", { count: row.annotations.length })}
          aria-expanded={ctx.folding.expanded.has(key)}
          onclick={() => ctx.toggle(key)}>{row.annotations.length}</button
        >
      {/if}
      {#if !editable && actions && ctx.ws.current !== null}
        <button type="button" class="ib sm acts" title={t("action-copy-to-current")} aria-label={t("action-copy-to-current")} onclick={() => ctx.copy(row)}
          >{@html icons.copy}</button
        >
      {/if}
      {#if editable}
        {#if actions}
          <button type="button" class="ib sm acts" title={t("action-delete-key")} aria-label={t("action-delete")} onclick={remove}>{@html icons.trash}</button>
        {/if}
      {:else}
        <LockMark doc={row.provenance.doc} title={t("read-only-of", { name: doc?.name ?? msg("row-imported") })} />
      {/if}
    </span>
  </TableRow>
</div>

<style>
  .owners {
    display: block;
  }
  .own {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    font-family: var(--font-mono);
    font-size: var(--size-mono);
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .on {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .own:hover {
    text-decoration: underline;
  }
  .own :global(.kb) {
    flex: none;
  }
  .sep,
  .none {
    color: var(--text-faint);
  }
  .axb {
    font-family: var(--font-mono);
    font-size: var(--size-mono);
  }
  .warn {
    display: inline-flex;
    color: var(--warning);
  }
  .warn :global(svg) {
    width: 12px;
    height: 12px;
  }
  .lock {
    width: 22px;
    height: 22px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-faint);
  }
  .lock :global(svg) {
    width: 12px;
    height: 12px;
  }
  .ont.cur {
    background: transparent;
    color: var(--text-faint);
  }
</style>
