<!-- Axioms, annotations and add rows share field editing. Core fields determine editability; provenance determines lock, tag and outside/stale styling. -->
<script lang="ts">
  import { onDestroy } from "svelte";
  import { Requests } from "../async/requests";
  import { focusedElement } from "../focus.svelte";
  import LockMark from "./LockMark.svelte";
  import Failed from "./icons/Failed.svelte";
  import type { AnnotationCell, FieldError, FieldKind, FieldTarget, Message, NestedAnnotation, Row, ValueTypeDto } from "../api/bindings";
  import { lineOf, shownText, shownToken, writtenText } from "../names.svelte";
  import { icons } from "../icons";
  import { kindLabel } from "../kinds";
  import type { RowInfo } from "../view/menus";
  import type { VGroup } from "../view/model";
  import { tab, type FieldText } from "../view/context";
  import type { FieldEdit } from "../view/fieldedits.svelte";
  import { marked, entryKey, nestedKey } from "../view/flatten";
  import FieldBox from "./FieldBox.svelte";
  import RichText from "./RichText.svelte";
  import Tokens from "./Tokens.svelte";
  import { classes, ids, marksForRow, typeKey } from "../problems/anchors";
  import ValueTypeTag from "./ValueTypeTag.svelte";
  import { msg, t, worded } from "../i18n/i18n.svelte";

  type Props =
    | { mode: "row"; row: Row; group: VGroup; depth?: number; annotation?: undefined; to?: undefined }
    | { mode: "nested"; row: Row; annotation: NestedAnnotation; depth: number; group?: undefined; to?: undefined }
    | { mode: "add"; group: VGroup; row?: undefined; depth?: number; annotation?: undefined; to?: undefined }
    | { mode: "addNested"; row: Row; to: NestedAnnotation | null; depth: number; group?: undefined; annotation?: undefined };

  let props: Props = $props();
  const ctx = tab();

  const key = $derived(
    props.mode === "row"
      ? entryKey({ type: "row", row: props.row })
      : props.mode === "nested"
        ? nestedKey(props.row, props.annotation)
        : props.mode === "add"
          ? `a:${props.group.id}`
          : `an:${props.to === null ? entryKey({ type: "row", row: props.row }) : nestedKey(props.row, props.to)}`,
  );
  const depth = $derived(props.depth ?? 0);
  const row = $derived(props.mode === "add" ? null : props.row);
  /** What the problems of the view mark in this row. */
  const marks = $derived(row ? marksForRow(row, ctx.problems.ofAxiom(row.id)) : null);
  const editable = $derived(row?.provenance.editable ?? true);

  const editingKey = (part: string): boolean => ctx.editing.is(key, part);
  /** The edit of the field that was opened last. */
  let edit = $state.raw<FieldEdit | null>(null);
  /** The edit of the open field. */
  const held = $derived(editingKey("property") || editingKey("value") ? edit : null);
  /** The annotation the row is made for: the row itself, or the one a new annotation is of. */
  const made = $derived(props.mode === "nested" ? props.annotation : props.mode === "addNested" ? props.to : null);
  /** The annotation as the axiom has it now, while a field is open: the row stays also when its annotation goes. */
  const found = $derived(held === null || held.mark === null ? made : marked(row?.annotations ?? [], held.mark));
  let last: NestedAnnotation | null = null;
  const annotation = $derived(found === null && held !== null ? last : (last = found));
  /** The annotation of the open field is no more, and no own change made it another one. */
  const gone = $derived(held !== null && held.mark !== null && found === null && !held.changing);

  const cell: AnnotationCell | null = $derived(
    props.mode === "nested" ? (annotation?.cell ?? null) : props.mode === "row" ? (row?.annotation ?? null) : null,
  );
  const fields = $derived(props.mode === "nested" ? (annotation?.fields ?? []) : props.mode === "row" ? props.row.fields : []);
  const field = $derived(fields[0] ?? null);
  const addKind: FieldKind | null = $derived(
    props.mode === "add" ? props.group.add : props.mode === "addNested" ? "Annotation" : null,
  );
  const annotations = $derived(props.mode === "nested" ? (annotation?.annotations ?? []) : props.mode === "row" ? props.row.annotations : []);
  const doc = $derived(row ? ctx.ws.documents.get(row.provenance.doc) : undefined);
  const current = $derived(row !== null && row.provenance.doc === ctx.ws.current);
  /** Ontology annotations and general class axioms belong to the document of the view: no ontology tag. */
  const ownDoc = $derived(props.mode === "row" && (props.group.id === "header.annotations" || props.group.id === "gca"));

  // A new annotation starts empty, its property first.
  let newProperty = $state("");
  let newType: ValueTypeDto = $state({ type: "Plain" });
  /** A value type the value does not suit (e.g. IRI for `0.2`): it waits for a new value, the error says why. Another
   *  type chosen meanwhile replaces it and the error goes. */
  let pending = $state<{ type: ValueTypeDto; error: FieldError | null } | null>(null);
  /** The value type the open or last value field sends with its text; `null`: the one the annotation has. */
  let choice: { type: ValueTypeDto | null } | null = null;
  /** Changes of the value type: an answer acts only while no newer one came and the editing was not cancelled. */
  const typeEdits = new Requests();
  /** What was typed for a new annotation went out, or was given up. */
  let settled = false;
  let destroyed = false;
  onDestroy(() => {
    choice = null;
    typeEdits.end();
    destroyed = true;
    // After its fields, whose text can go out now.
    if (addKind === "Annotation" && newProperty !== "") queueMicrotask(() => settled || dropped(newProperty));
  });
  /** The row of a new annotation went before it had a value: what was typed is told, as nothing else shows it. */
  function dropped(property: string) {
    ctx.ws.notify({ kind: "warning", text: msg("annotation-half-new", { property }) });
  }
  // It waits for the value field alone.
  $effect(() => {
    if (!editingKey("value")) pending = null;
  });
  let valueBox: FieldBox | undefined = $state();
  let typeTag: ValueTypeTag | undefined = $state();
  /** The type the tag shows when it is not the cell's: the pending one, or the new annotation's. */
  const shownType = $derived(pending?.type ?? (cell ? null : newType));

  const setEditing = (part: string, on: boolean) => {
    if (on && !editingKey(part)) {
      edit = ctx.open(target());
    }
    ctx.editing.set(key, part, on);
  };

  /** What an edit of the row is for. */
  function target(): FieldTarget {
    if (props.mode === "row") return { type: "Row", id: props.row.id, annotation: null, subject: ctx.subject };
    if (props.mode === "nested") return { type: "Row", id: props.row.id, annotation: annotation?.mark ?? null, subject: null };
    if (props.mode === "addNested") return { type: "AddAnnotation", id: props.row.id, annotation: annotation?.mark ?? null };
    const group = props.group;
    if (ctx.subject !== null) return { type: "AddToEntity", doc: ctx.ws.current, iri: ctx.subject, group: group.id };
    return {
      type: "AddToOntology",
      doc: ctx.doc ?? 0,
      group: group.id === "imports.direct" ? "Imports" : group.id === "gca" ? "GeneralClassAxioms" : "Annotations",
    };
  }

  /** The ontology of the row with what its pill says of it. */
  const pillName = $derived.by((): string | Message => {
    if (!doc) return msg("kind-ontology");
    const named: string | Message = doc.editable ? doc.name : msg("read-only-named", { name: doc.name });
    return row?.provenance.outside ? msg("row-outside", { name: named }) : named;
  });

  /** What the value field sends. Of an annotation that is there only what changes: the core has the rest. */
  function openValue(): FieldText {
    const to = edit ?? ctx.open(target());
    const annotating = (addKind ?? field?.kind) === "Annotation";
    const property = addKind !== null ? newProperty : null;
    const mine = { type: addKind !== null ? newType : (pending?.type ?? null) };
    choice = mine;
    return {
      doc: to.doc,
      begun: annotating && property !== null && property !== "",
      commit: async (text, moved) => {
        settled = true;
        const error = await to.send(annotating ? { type: "Annotation", property, value: text, value_type: mine.type } : { type: "Text", text });
        if (error !== null) return error;
        if (addKind === null) mine.type = null;
        if (choice === mine) {
          pending = null;
          if (!moved() && to.here) closeAdd();
        }
        return null;
      },
    };
  }

  function openProperty(): FieldText {
    const to = edit ?? ctx.open(target());
    if (addKind === null) return { doc: to.doc, commit: (text) => to.send({ type: "Annotation", property: text, value: null, value_type: null }) };
    return {
      doc: to.doc,
      part: true,
      dropped,
      commit: async (text) => {
        if (text.trim() === "") return { message: msg("annotation-property-missing"), range: null, part: "Property" };
        newProperty = text;
        setEditing("value", true);
        return null;
      },
    };
  }

  async function changeType(next: ValueTypeDto) {
    valueBox?.clearError();
    if (editingKey("value") && choice !== null) choice.type = next;
    if (addKind !== null) {
      newType = next;
      return;
    }
    // The value waits for another text: the type goes with it, the error of the old type goes.
    if (pending !== null) {
      typeEdits.drop();
      pending = { type: next, error: null };
      setEditing("value", true);
      return;
    }
    const together = props.mode === "row" ? ctx.typedWith(props.row) : [];
    if (together.length > 1) {
      const error = await ctx.changeTypes(together, next);
      if (error) ctx.refused(t("value-type"), next.type === "Plain" ? t("value-type-without") : labelOf(next), error);
      return;
    }
    const ticket = typeEdits.next();
    const error = await ctx.edit(target(), { type: "Annotation", property: null, value: null, value_type: next });
    if (error === null || (!ticket.current && !destroyed)) return;
    // The value does not suit the type: the value opens with the error, Enter takes both.
    if (error.part === "Text" && !destroyed) {
      pending = { type: next, error };
      setEditing("value", true);
    } else {
      ctx.refused(t("value-type"), next.type === "Plain" ? t("value-type-without") : labelOf(next), error);
    }
  }

  /** What the tag shows for the value type `type`. */
  function labelOf(type: ValueTypeDto): string {
    switch (type.type) {
      case "Language":
        return `@${type.tag}`;
      case "Iri":
        return t("iri");
      case "Datatype":
        return type.iri.split(/[#/]/).pop() ?? "";
      default:
        return "";
    }
  }

  /** Escape in a field: answers under way no longer act on the row, and one to add closes. */
  function cancel(part: string) {
    choice = null;
    typeEdits.drop();
    pending = null;
    setEditing(part, false);
    closeAdd();
  }

  function closeAdd() {
    settled = true;
    if (props.mode === "add") ctx.adding(props.group.id, false);
    if (props.mode === "addNested") ctx.addNested(key.slice(3), false);
  }

  function remove() {
    if (props.mode === "nested") {
      void ctx.edit(target(), { type: "Delete" });
    } else if (props.mode === "row") {
      void ctx.run(msg("undo-delete", { name: lineOf(props.row.tokens) }), [{ type: "RemoveComponent", id: props.row.id }]);
    }
  }

  /** Called by the list for Enter and Delete and by the context menu. */
  export function act(what: "edit" | "name" | "delete" | "annotate" | "valueType" | "copyTo") {
    if (what === "edit" && (field || addKind)) setEditing("value", true);
    if (what === "name" && cell && valueEditable) setEditing("property", true);
    if (what === "delete" && editable && (props.mode === "row" || props.mode === "nested")) remove();
    if (what === "annotate" && canAnnotate) ctx.addNested(key, true);
    if (what === "valueType" && valueEditable) typeTag?.openPopup();
    if (what === "copyTo" && canCopy && row) void ctx.copy(row);
  }

  /** What the context menu offers for the row. */
  export function menuInfo(): RowInfo {
    return {
      canEdit: valueEditable,
      canAnnotate,
      canDelete,
      canCopyTo: canCopy,
      canMove: !!row && editable && props.mode === "row",
      text: cell ? `${cell.property.text} ${cell.value.text}` : row ? writtenText(row.tokens) : "",
      value: cell ? cell.value.text : null,
      canChangeType: valueEditable,
    };
  }

  const typesFor = () => ctx.valueTypes(row?.provenance.doc ?? ctx.ws.current ?? ctx.doc ?? 0);
  const valueEditable = $derived(field !== null || addKind !== null);
  const markdown = $derived(cell?.value.display.markdown ?? false);

  // The actions are only in the DOM while the pointer or the focus is on the row: their icons were a third of the
  // time to mount a row.
  let pointer = $state(false);
  let element: HTMLElement | undefined = $state();
  /** The keyboard focus is in the row. */
  const within = $derived(element?.contains(focusedElement()) ?? false);
  const actions = $derived(pointer || within || ctx.focus === key);
  const canAnnotate = $derived(!!row && editable && depth < 3 && props.mode !== "addNested");
  const canCopy = $derived(!!row && !editable && props.mode === "row" && ctx.ws.current !== null);
  const canDelete = $derived(!!row && editable && (props.mode === "row" || props.mode === "nested"));
  // Their room is kept while they are away: showing them must not narrow the value.
  const actionsWidth = $derived.by(() => {
    const n = Number(canAnnotate) + Number(canCopy) + Number(canDelete);
    return n === 0 ? 0 : n * 23 - 1;
  });

  // A row to add opens at its first field: an annotation at its property while that is empty, else at its value.
  $effect(() => {
    if (ctx.editing.opening(key)) {
      setEditing(addKind === "Annotation" && newProperty === "" ? "property" : "value", true);
    }
  });
</script>

<div
  class="row"
  class:ro={!editable}
  class:stale={row?.stale}
  class:child={depth > 0}
  class:add={props.mode === "add" || props.mode === "addNested"}
  class:inf={row?.provenance.inferred}
  class:out={row?.provenance.outside}
  data-row={key}
  tabindex="-1"
  role="group"
  onpointerenter={() => (pointer = true)}
  onpointerleave={() => (pointer = false)}
  bind:this={element}
  aria-label={cell ? `${shownToken(cell.property)} ${cell.value.text}` : row ? shownText(row.tokens) : t("row-new")}
>
  <div class="rb d{Math.min(depth, 3)} {classes(marks?.whole)}" data-problems={ids(marks?.whole)}>
    {#if cell || addKind === "Annotation"}
      <div class="annb">
        <span class="pcell">
          <FieldBox
            text={cell?.property.text ?? newProperty}
            editable={valueEditable}
            mono
            label={kindLabel("AnnotationProperty")}
            placeholder={t("row-property")}
            fresh={cell === null}
            outside={ctx.editing.outside(key)}
            elsewhere={gone}
            bind:editing={() => editingKey("property"), (on) => setEditing("property", on)}
            onopen={openProperty}
            oncancel={() => cancel("property")}
          >
            {#snippet display()}
              {#if cell && cell.property.type === "Entity"}
                {@const mark = marks?.iris.get(cell.property.iri)}
                <span class="ref k-AnnotationProperty {classes(mark)}" data-ref={cell.property.iri} data-problems={ids(mark)}>{shownToken(cell.property)}</span>
              {:else if newProperty !== ""}
                <span class="k-AnnotationProperty">{newProperty}</span>
              {:else}
                <span class="faint">{t("row-property")}</span>
              {/if}
            {/snippet}
          </FieldBox>
        </span>
        <span class="tcell">
          <ValueTypeTag
            bind:this={typeTag}
            mark={cell ? marks?.types.get(typeKey(annotation?.path)) : undefined}
            value={shownType ?? cell?.value.value_type ?? newType}
            label={shownType === null ? (cell?.value.type_label ?? "") : labelOf(shownType)}
            editable={valueEditable}
            load={typesFor}
            onchange={changeType}
          />
        </span>
        <span class="vv">
          <span class="vf">
            <FieldBox
              text={field?.text ?? cell?.value.text ?? ""}
              editable={valueEditable}
              mono={cell?.value.value_type.type === "Iri"}
              {markdown}
              multiline={!markdown}
              label={t("row-annotation-value")}
              placeholder={t("row-value")}
              bind:this={valueBox}
              fresh={cell === null || pending !== null}
              outside={ctx.editing.outside(key)}
              elsewhere={gone}
              bind:editing={() => editingKey("value"), (on) => setEditing("value", on)}
              problem={pending?.error ?? null}
              onopen={openValue}
              oncancel={() => cancel("value")}
            >
              {#snippet display()}
                {#if cell}
                  {@const mark = marks?.literals.get(cell.value.text)}
                  <span class={classes(mark)} data-problems={ids(mark)}><RichText text={cell.value.display} /></span>
                {/if}
              {/snippet}
            </FieldBox>
          </span>
        </span>
      </div>
    {:else}
      <span class="axb">
        <FieldBox
          text={field?.text ?? (row ? writtenText(row.tokens) : "")}
          editable={valueEditable}
          mono
          label={addKind === "Iri" ? t("import-new") : props.mode === "add" ? t("row-new-of", { title: props.group.title }) : t("row-expression")}
          placeholder={addKind === "Iri" ? t("ontology-iri") : t("row-manchester")}
          fresh={addKind !== null}
          outside={ctx.editing.outside(key)}
          elsewhere={gone}
          bind:editing={() => editingKey("value"), (on) => setEditing("value", on)}
          onopen={openValue}
          oncancel={() => cancel("value")}
        >
          {#snippet display()}
            {#if row}<Tokens tokens={row.tokens} marks={marks?.tokens} />{/if}
          {/snippet}
        </FieldBox>
      </span>
    {/if}
  </div>
  <span class="rm">
    {#if row?.stale}
      <span class="stl" title={t("row-source-error", { line: String(row.stale.line) })}
        ><Failed />{t("row-error-line", { line: String(row.stale.line) })}</span
      >
    {/if}
    {#if annotations.length > 0}
      <button
        type="button"
        class="kids"
        title={t("row-show-annotations")}
        aria-label={t("annotations-count", { count: annotations.length })}
        aria-expanded={ctx.folding.expanded.has(key)}
        onclick={() => ctx.toggle(key)}>{annotations.length}</button
      >
    {/if}
    <span class="acts" style:width="{actionsWidth}px">
      {#if actions}
        {#if canAnnotate}
          <button type="button" class="ib sm" title={t("action-add-annotation")} aria-label={t("action-add-annotation")} onclick={() => ctx.addNested(key, true)}>{@html icons.chatText}</button>
        {/if}
        {#if canCopy}
          <button type="button" class="ib sm" title={t("action-copy-to-current")} aria-label={t("action-copy-to-current")} onclick={() => row && ctx.copy(row)}>{@html icons.fileArrowDown}</button>
        {/if}
        {#if canDelete}
          <button type="button" class="ib sm" title={t("action-delete-key")} aria-label={t("action-delete")} onclick={remove}>{@html icons.trash}</button>
        {/if}
      {/if}
    </span>
    {#if row && !editable}
      <LockMark doc={row?.provenance.doc ?? 0} title={t("read-only-of", { name: doc?.name ?? msg("row-imported") })} />
    {/if}
    {#if row && props.mode === "row" && !ownDoc && editable}
      <!-- An editable row moves by its pill. -->
      <button
        type="button"
        class="ont {ctx.ws.tagClass(row.provenance.doc)}"
        class:cur={current}
        data-doc={row.provenance.doc}
        title={doc ? t("row-pill-tip", { name: pillName }) : t("kind-ontology")}
        aria-haspopup="menu"
        onclick={(e) => {
          e.stopPropagation();
          if (row) ctx.pillMenu(row, e.currentTarget);
        }}><span class="od"></span>{doc?.name ?? "…"}</button
      >
    {:else if row && props.mode === "row" && !ownDoc}
      <span
        class="ont {ctx.ws.tagClass(row.provenance.doc)}"
        class:cur={current}
        data-doc={row.provenance.doc}
        title={typeof pillName === "string" ? pillName : worded(pillName)}
        ><span class="od"></span>{doc?.name ?? "…"}</span
      >
    {/if}
  </span>
</div>

<style>
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 4px;
    align-items: start;
    padding: 3px 0 3px var(--row-indent, 0);
    border-bottom: 1px solid var(--border-row);
    line-height: var(--row-line);
    outline: none;
  }
  /* Hover tints whatever lies beneath (focus, nested, stale), as on the title rows. */
  .row:hover {
    background-image: linear-gradient(var(--row-tint, var(--hover-tint)), var(--row-tint, var(--hover-tint)));
  }
  .row:focus,
  :global(.cell.focused) .row {
    background: var(--bg-focus);
  }
  .row.child {
    background: var(--bg-child);
  }
  .row.stale {
    background: var(--bg-stale);
  }
  .row.add {
    background: var(--bg-add);
  }
  .row.ro {
    color: var(--text-soft);
  }
  /* Outside the import closure of the current ontology: grey, as the entities of other files. */
  .row.out {
    color: var(--text-faint);
  }
  .lock {
    flex: none;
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
  .rb {
    min-width: 0;
    position: relative;
  }
  .rb.d1 {
    padding-left: 24px;
  }
  .rb.d2 {
    padding-left: 48px;
  }
  .rb.d3 {
    padding-left: 72px;
  }
  .rb.d1::before,
  .rb.d2::before,
  .rb.d3::before {
    content: "";
    position: absolute;
    top: 4px;
    width: 9px;
    height: 9px;
    border-left: 1px solid var(--border-tree);
    border-bottom: 1px solid var(--border-tree);
  }
  .rb.d1::before {
    left: 8px;
  }
  .rb.d2::before {
    left: 32px;
  }
  .rb.d3::before {
    left: 56px;
  }
  .axb {
    display: block;
    font-family: var(--font-mono);
    font-size: var(--size-mono);
  }
  /* The property column is 200 px, but at most 45 % of the row: in a narrow editor group the value
     keeps its room instead of breaking after every few letters. */
  /* Property, value type, value: the type column as wide as the widest pill of the group
     (`--type-w`, set by the view). */
  .annb {
    display: grid;
    grid-template-columns: var(--prop-col, minmax(80px, min(200px, 45%))) var(--type-w, auto) minmax(0, 1fr);
    column-gap: 8px;
    align-items: start;
  }
  .rb.d1 .annb {
    grid-template-columns: var(--prop-col-1, minmax(72px, min(176px, 42%))) var(--type-w, auto) minmax(0, 1fr);
  }
  .rb.d2 .annb {
    grid-template-columns: var(--prop-col-2, minmax(64px, min(152px, 39%))) var(--type-w, auto) minmax(0, 1fr);
  }
  .rb.d3 .annb {
    grid-template-columns: var(--prop-col-3, minmax(56px, min(128px, 36%))) var(--type-w, auto) minmax(0, 1fr);
  }
  .tcell {
    position: relative;
    min-width: 0;
    display: flex;
  }
  .faint {
    color: var(--text-faint);
  }
  .pcell {
    position: relative;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: var(--size-list);
  }
  .vv {
    min-width: 0;
    display: flex;
    align-items: flex-start;
  }
  .vf {
    min-width: 0;
    flex: 0 1 auto;
  }
  .rm {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 var(--scroll-guard) 0 8px;
    min-height: 22px;
  }
  .acts {
    flex: none;
    display: flex;
    gap: 1px;
    opacity: 0;
    transition: opacity 0.12s;
  }
  .row:hover .acts,
  .row:focus-within .acts,
  :global(.cell.focused) .acts {
    opacity: 1;
  }
  .stl {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 7px;
    border-radius: var(--radius-round);
    background: var(--bg-warning);
    color: var(--warning);
    font-size: var(--size-badge);
    font-weight: 600;
    white-space: nowrap;
    gap: 4px;
  }
  .stl :global(svg) {
    width: 11px;
    height: 11px;
  }
  /* The pill of an editable row is a button, with a hover like the others. */
  button.ont {
    cursor: pointer;
  }
  button.ont:hover {
    box-shadow: inset 0 0 0 1px var(--focus);
  }
  .ont.cur {
    background: transparent;
    color: var(--text-faint);
  }
</style>
