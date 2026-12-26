<!-- Axioms, annotations and add rows share field editing. Core fields determine editability; provenance determines lock, tag and outside/stale styling. -->
<script lang="ts">
  import { onDestroy } from "svelte";
  import { Requests } from "../async/requests";
  import { focusedElement } from "../focus.svelte";
  import LockMark from "./LockMark.svelte";
  import Warning from "./icons/Warning.svelte";
  import type { AnnotationCell, FieldError, FieldKind, FieldValueDto, Message, NestedAnnotation, Row, ValueTypeDto } from "../api/bindings";
  import { icons } from "../icons";
  import { kindLabel } from "../kinds";
  import type { RowInfo } from "../view/menus";
  import type { VGroup } from "../view/model";
  import { tab } from "../view/context";
  import { entryKey, nestedKey } from "../view/flatten";
  import FieldBox from "./FieldBox.svelte";
  import RichText from "./RichText.svelte";
  import Tokens from "./Tokens.svelte";
  import { classes, ids, marksForRow } from "../problems/anchors";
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
        ? nestedKey(props.row, props.annotation.path)
        : props.mode === "add"
          ? `a:${props.group.id}`
          : `an:${props.to === null ? entryKey({ type: "row", row: props.row }) : nestedKey(props.row, props.to.path)}`,
  );
  const depth = $derived(props.depth ?? 0);
  const row = $derived(props.mode === "add" ? null : props.row);
  /** What the problems of the view mark in this row. */
  const marks = $derived(row ? marksForRow(row, ctx.problems.ofAxiom(row.id)) : null);
  const editable = $derived(row?.provenance.editable ?? true);
  const cell: AnnotationCell | null = $derived(
    props.mode === "nested" ? props.annotation.cell : props.mode === "row" ? (row?.annotation ?? null) : null,
  );
  const fields = $derived(props.mode === "nested" ? props.annotation.fields : props.mode === "row" ? props.row.fields : []);
  const field = $derived(fields[0] ?? null);
  const addKind: FieldKind | null = $derived(
    props.mode === "add" ? props.group.add : props.mode === "addNested" ? "Annotation" : null,
  );
  const annotations = $derived(props.mode === "nested" ? props.annotation.annotations : props.mode === "row" ? props.row.annotations : []);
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
  /** Commits of the value and changes of its type, each in its own order: an answer changes `pending` and the add
   *  state only while no newer one of its kind came and the editing was not cancelled. A type change does not make a
   *  value commit under way stale (it is written either way). */
  const edits = new Requests();
  const typeEdits = new Requests();
  onDestroy(() => {
    edits.end();
    typeEdits.end();
  });
  let valueBox: FieldBox | undefined = $state();
  let typeTag: ValueTypeTag | undefined = $state();
  /** The type the tag shows when it is not the cell's: the pending one, or the new annotation's. */
  const shownType = $derived(pending?.type ?? (cell ? null : newType));

  const editingKey = (part: string): boolean => ctx.editing.is(key, part);
  const setEditing = (part: string, on: boolean) => {
    if (on && !editingKey(part)) opened = annotation()?.mark ?? null;
    ctx.editing.set(key, part, on);
  };

  /** The annotation the row is of now: another one may take its place in the axiom. */
  const annotation = (): NestedAnnotation | null => (props.mode === "nested" ? props.annotation : props.mode === "addNested" ? props.to : null);
  /** The mark of the one whose field was opened: what is typed there is for it alone. */
  let opened: string | null = null;

  /** The annotations beside `annotation()`, and itself. */
  function beside(): NestedAnnotation[] {
    let list = props.mode === "nested" || props.mode === "addNested" ? props.row.annotations : [];
    for (const i of annotation()?.path.slice(0, -1) ?? []) list = list[i]?.annotations ?? [];
    return list;
  }

  /** Sends what was typed into the open field. Taken, the annotation is another one with a mark of its own, maybe at
   *  another place: what is typed on is for that one. */
  async function send(value: FieldValueDto): Promise<FieldError | null> {
    const before = new Set(beside().map((one) => one.mark));
    const text = props.mode === "nested" && value.type === "Annotation" ? value.value : annotation()?.cell.value.text;
    const error = await ctx.edit(target(opened ?? undefined), value);
    if (error !== null || opened === null) return error;
    const fresh = beside().filter((one) => !before.has(one.mark));
    opened = (fresh.length === 1 ? fresh[0] : fresh.find((one) => one.cell.value.text === text))?.mark ?? opened;
    return null;
  }

  /** What an edit of the row is for; `mark`: of which annotation, if it is of one. */
  function target(mark: string | null = annotation()?.mark ?? null) {
    if (props.mode === "row") {
      return { type: "Row" as const, id: props.row.id, annotation: null, subject: ctx.subject };
    }
    if (props.mode === "nested") {
      return { type: "Row" as const, id: props.row.id, annotation: mark, subject: null };
    }
    if (props.mode === "addNested") {
      return { type: "AddAnnotation" as const, id: props.row.id, annotation: mark };
    }
    const group = props.group;
    if (ctx.subject !== null) return { type: "AddToEntity" as const, iri: ctx.subject, group: group.id };
    return {
      type: "AddToOntology" as const,
      doc: ctx.doc ?? 0,
      group: group.id === "imports.direct" ? ("Imports" as const) : group.id === "gca" ? ("GeneralClassAxioms" as const) : ("Annotations" as const),
    };
  }

  /** The ontology of the row with what its pill says of it. */
  const pillName = $derived.by((): string | Message => {
    if (!doc) return msg("kind-ontology");
    const named: string | Message = doc.editable ? doc.name : msg("read-only-named", { name: doc.name });
    return row?.provenance.outside ? msg("row-outside", { name: named }) : named;
  });

  function annotationValue(part: { property?: string; value?: string; type?: ValueTypeDto }): FieldValueDto {
    return {
      type: "Annotation",
      property: part.property ?? cell?.property.text ?? newProperty,
      value: part.value ?? cell?.value.text ?? "",
      value_type: part.type ?? cell?.value.value_type ?? newType,
    };
  }

  async function commitValue(text: string, moved: () => boolean) {
    const kind = props.mode === "add" || props.mode === "addNested" ? addKind : field?.kind;
    const value: FieldValueDto =
      kind === "Annotation" ? annotationValue({ value: text, type: pending?.type }) : { type: "Text", text };
    const ticket = edits.next();
    const error = await send(value);
    if (ticket.current && error === null) {
      pending = null;
      if (!moved()) closeAdd();
    }
    return error;
  }

  async function commitProperty(text: string): Promise<FieldError | null> {
    if (props.mode === "add" || props.mode === "addNested") {
      if (text.trim() === "") return { message: msg("annotation-property-missing"), range: null, part: "Property" };
      newProperty = text;

      setEditing("value", true);
      return null;
    }
    return send(annotationValue({ property: text }));
  }

  async function changeType(next: ValueTypeDto) {
    valueBox?.clearError();
    if (props.mode === "add" || props.mode === "addNested") {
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
    const ticket = typeEdits.next();
    const error = await ctx.edit(target(), annotationValue({ type: next }));
    // The value does not suit the type: the value opens with the error, Enter takes both.
    if (ticket.current && error !== null && error.part === "Text") {
      pending = { type: next, error };
      setEditing("value", true);
    }
  }

  /** Escape in a field: answers under way no longer act on the row, and one to add closes. */
  function cancel(part: string) {
    edits.drop();
    typeEdits.drop();
    pending = null;
    setEditing(part, false);
    closeAdd();
  }

  function closeAdd() {
    if (props.mode === "add") ctx.adding(props.group.id, false);
    if (props.mode === "addNested") ctx.addNested(key.slice(3), false);
  }

  function remove() {
    if (props.mode === "nested") {
      void ctx.edit(target(), { type: "Delete" });
    } else if (props.mode === "row") {
      const text = props.row.tokens.map((t) => t.text).join("");
      void ctx.run(msg("undo-delete", { name: text }), [{ type: "RemoveComponent", id: props.row.id }]);
    }
  }

  /** Called by the list for Enter and Delete and by the context menu. */
  export function act(what: "edit" | "delete" | "annotate" | "valueType" | "copyTo") {
    if (what === "edit" && (field || addKind)) setEditing("value", true);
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
      text: cell ? `${cell.property.text} ${cell.value.text}` : row ? row.tokens.map((t) => t.text).join("") : "",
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
  aria-label={cell ? `${cell.property.text} ${cell.value.text}` : row ? row.tokens.map((t) => t.text).join("") : t("row-new")}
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
            bind:editing={() => editingKey("property"), (on) => setEditing("property", on)}
            oncommit={commitProperty}
            oncancel={() => cancel("property")}
          >
            {#snippet display()}
              {#if cell && cell.property.type === "Entity"}
                {@const mark = marks?.iris.get(cell.property.iri)}
                <span class="ref k-AnnotationProperty {classes(mark)}" data-ref={cell.property.iri} data-problems={ids(mark)}>{cell.property.text}</span>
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
            value={shownType ?? cell?.value.value_type ?? newType}
            label={shownType === null
              ? (cell?.value.type_label ?? "")
              : shownType.type === "Language"
                ? `@${shownType.tag}`
                : shownType.type === "Iri"
                  ? t("iri")
                  : shownType.type === "Datatype"
                    ? (shownType.iri.split(/[#/]/).pop() ?? "")
                    : ""}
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
              bind:editing={() => editingKey("value"), (on) => setEditing("value", on)}
              problem={pending?.error ?? null}
              oncommit={commitValue}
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
          text={field?.text ?? (row ? row.tokens.map((t) => t.text).join("") : "")}
          editable={valueEditable}
          mono
          label={props.mode === "add" ? t("row-new-of", { title: props.group.title }) : t("row-expression")}
          placeholder={addKind === "Iri" ? t("ontology-iri") : t("row-manchester")}
          fresh={addKind !== null}
          outside={ctx.editing.outside(key)}
          bind:editing={() => editingKey("value"), (on) => setEditing("value", on)}
          oncommit={commitValue}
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
        ><Warning />{t("row-error-line", { line: String(row.stale.line) })}</span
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
          <button type="button" class="ib sm" title={t("action-copy-to-current")} aria-label={t("action-copy-to-current")} onclick={() => row && ctx.copy(row)}>{@html icons.copy}</button>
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
    box-shadow: inset 2px 0 0 var(--focus);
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
