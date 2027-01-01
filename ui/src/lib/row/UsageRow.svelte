<!-- Usage owner navigation, axiom text and provenance. Enter goes to the owner or opens a choice; provenance determines copy/delete actions. -->
<script lang="ts">
  import { focusedElement } from "../focus.svelte";
  import ContextMenu, { menuAt, type OpenMenu } from "../shell/ContextMenu.svelte";
  import LockMark from "./LockMark.svelte";
  import Failed from "./icons/Failed.svelte";
  import type { OwnerDto, Row } from "../api/bindings";
  import { icons } from "../icons";
  import { tab } from "../view/context";
  import { entryKey } from "../view/flatten";
  import { cutNameOr, labelsApart, lineOf, nameOr, shownText } from "../names.svelte";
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

  /** The text of an owner: the entity's name, a long one cut by `named` where there is no room, or „mfg › General Class
   *  Axioms“. */
  function ownerText(owner: OwnerDto, named = nameOr): string {
    return owner.type === "Entity" ? named(owner.iri, owner.text) : `${owner.name} › ${worded(PARTS[owner.part])}`;
  }

  /** Opens the tab of `owner`. */
  function open(owner: OwnerDto) {
    if (owner.type === "Entity") ctx.ws.openTab({ type: "entity", iri: owner.iri });
    else ctx.ws.openTab({ type: "ontology", doc: owner.doc });
  }

  function remove() {
    void ctx.run(msg("undo-delete", { name: lineOf(row.tokens) }), [{ type: "RemoveComponent", id: row.id }]);
  }

  let button: HTMLButtonElement | undefined = $state();
  let menu = $state.raw<OpenMenu | null>(null);
  const title = $derived(row.owners.length === 1 ? t("row-go-to-owner", { name: ownerText(row.owners[0]) }) : t("row-choose-owner"));

  function go(event?: MouseEvent) {
    if (row.owners.length === 0) return;
    if (row.owners.length === 1) return open(row.owners[0]);
    const labels = labelsApart(row.owners.map((owner) => ({ cut: ownerText(owner, cutNameOr), whole: ownerText(owner) })));
    menu = {
      ...menuAt(null, button ?? null),
      keyboard: !event?.detail,
      label: title,
      entries: row.owners.map((owner, i) => {
        const { label, title } = labels[i];
        // A name made of the IRI has it already.
        const more = owner.type === "Entity" ? (title?.includes(owner.iri) ? undefined : owner.iri) : ownerText(owner);
        const kind = owner.type === "Entity" ? (owner.kind ?? "Iri") : "Ontology";
        return {
          kind: "item",
          label,
          title: [title, more].filter(Boolean).join("\n"),
          cut: title !== undefined,
          badge: { letter: badgeLetter(kind), kind },
          run: () => open(owner),
        };
      }),
    };
  }

  /** Called by the list for Enter and Delete. */
  export function act(what: "edit" | "delete") {
    if (what === "edit") go();
    if (what === "delete" && editable) remove();
  }

  // Copy and Delete are only in the DOM while the pointer or focus is on the row.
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
  <TableRow table="usages" cls={[editable ? "" : "ro", row.stale ? "stale" : ""].join(" ")} label={shownText(row.tokens)}>
    <span class="mk">
      {#if row.stale}
        <span class="warn" title={t("row-source-error", { line: String(row.stale.line) })}><Failed /></span>
      {/if}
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
      {#if row.owners.length}
        <button type="button" class="ib sm go" bind:this={button} {title} aria-label={title}
          aria-haspopup={row.owners.length > 1 ? "menu" : undefined}
          aria-expanded={row.owners.length > 1 ? menu !== null : undefined}
          onclick={go}>{@html icons.arrowSquareIn}</button>
      {/if}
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
          >{@html icons.fileArrowDown}</button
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

{#if menu}<ContextMenu {menu} onclose={() => (menu = null)} />{/if}

<style>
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
