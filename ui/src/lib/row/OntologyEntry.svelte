<!-- Ontology headers, imports, metrics and prefixes. The core supplies editable fields; indirect imports and built-in prefixes stay read-only. -->
<script lang="ts">
  import { onDestroy, untrack, type Snippet } from "svelte";
  import Lock from "./icons/Lock.svelte";
  import LockMark from "./LockMark.svelte";
  import Warning from "./icons/Warning.svelte";
  import type { FieldError, FieldTarget, FieldValueDto, ImportInfo, ImportSource } from "../api/bindings";
  import OriginLine from "./OriginLine.svelte";
  import { sourceName } from "./resolution";
  import { ago } from "../time";
  import { commands } from "../api/bindings";
  import { call } from "../api/core";
  import { openFile } from "../popup/links";
  import { motion } from "../shell/tabbar";
  import type { Entry } from "../view/model";
  import { tab, type FieldText } from "../view/context";
  import { entryKey } from "../view/flatten";
  import { externalCursor, icons } from "../icons";
  import FieldBox from "./FieldBox.svelte";
  import IriLine from "./IriLine.svelte";
  import LanguageFigures from "./LanguageFigures.svelte";
  import TableRow from "./TableRow.svelte";
  import { classes, ids, marksForRow } from "../problems/anchors";
  import { language, msg, t, worded } from "../i18n/i18n.svelte";

  let { entry, adding = false, importGrip }: { entry: Entry | null; adding?: boolean; importGrip?: Snippet } = $props();
  const ctx = tab();
  const editable = $derived(ctx.doc !== null && (ctx.ws.documents.get(ctx.doc)?.editable ?? false));
  /** The ontology of the row. A row lives as long as its tab shows this ontology, and what is typed in it goes there. */
  const doc = untrack(() => ctx.doc ?? 0);

  /** The key of the item, by which the view knows what is edited. */
  const key = $derived(entry === null ? "a:prefixes" : entryKey(entry));
  const edit = (part: string) => ctx.editing.set(key, part, true);
  /** The draft of a new prefix: its name shows while the namespace is typed; an error of the name
   *  from the core opens the name again, and the namespace stays. */
  let newName = $state("");
  let newNamespace = $state("");
  let nameProblem: FieldError | null = $state(null);
  /** What was typed for the new prefix went out, or was given up. */
  let settled = false;
  onDestroy(() => {
    // After its fields, whose text can go out now.
    if (newName !== "") queueMicrotask(() => settled || dropped(newName));
  });
  /** The row of a new prefix went before it had a namespace: what was typed is told, as nothing else shows it. */
  function dropped(name: string) {
    ctx.ws.notify({ kind: "warning", text: msg("prefix-half-new", { name }) });
  }
  function cancelNew() {
    settled = true;
    ctx.adding("prefixes", false);
  }

  function bind(part: string) {
    return {
      get: () => ctx.editing.is(key, part),
      set: (on: boolean) => ctx.editing.set(key, part, on),
    };
  }

  /** A field whose text goes to `target` as `value` makes it. */
  function sends(target: FieldTarget, value: (text: string) => FieldValueDto): FieldText {
    const edit = ctx.open(target);
    return { doc: edit.doc, commit: (text) => edit.send(value(text)) };
  }

  /** The namespace of a new prefix goes out with the name typed before. */
  function openNewNamespace(): FieldText {
    const to = ctx.open({ type: "Prefix", doc, name: null });
    const name = newName;
    return {
      doc,
      begun: name !== "",
      commit: async (text, moved) => {
        settled = true;
        const error = await to.send({ type: "Prefix", name, namespace: text });
        if (!to.here || moved()) return error;
        if (error === null) {
          newName = "";
          newNamespace = "";
          ctx.adding("prefixes", false);
        } else if (error.part === "Name") {
          newNamespace = text;
          nameProblem = error;
          settled = false;
          edit("name");
          return null;
        }
        return error;
      },
    };
  }

  $effect(() => {
    if (ctx.editing.opening(key)) edit("name");
  });
  const nameEdit = bind("name");
  const valueEdit = bind("value");
  const versionEdit = bind("version");

  /** Where the pill of „Source“ leads: the catalog that resolved the import or holds a wrong
   *  entry for it, the address in the browser; `null` for none. */
  function sourceLink(src: ImportSource, iri: string): { title: string; open: () => void } | null {
    if (src.type === "Catalog") return { title: t("open-something", { name: src.catalog.path }), open: () => openFile(ctx.ws, src.catalog.path) };
    if (src.type === "Unresolved" && src.catalog !== null) {
      const catalog = src.catalog.path;
      return { title: t("import-open-missing", { file: catalog }), open: () => openFile(ctx.ws, catalog) };
    }
    if (src.type === "Web") return { title: t("import-open-named", { name: iri }), open: () => void call(commands.openLink(iri)).catch((err) => ctx.ws.report(err)) };
    return null;
  }

  /** The addresses of web imports being fetched anew: their button turns until the reload is done. */
  let refreshing: string[] = $state([]);
  async function refresh(address: string) {
    if (refreshing.includes(address)) return;
    refreshing = [...refreshing, address];
    try {
      await call(commands.refreshImport(address));
      // The file in the cache is new even when its content is not: the view reads when it was written.
      ctx.reload();
    } catch (err) {
      ctx.ws.report(err);
    } finally {
      refreshing = refreshing.filter((i) => i !== address);
    }
  }

  /** The tooltip of „Resolved From“: why it did not resolve, else the full path of the file (and when it was cached). */
  function resolvedTitle(info: ImportInfo, src: ImportSource): string {
    if (info.reason !== null) return worded(info.reason);
    const file = "file" in src ? src.file.path : info.path;
    if (file === null) return "";
    return info.cached_ms !== null ? t("import-iri-cached", { iri: file, when: ago(info.cached_ms) }) : file;
  }

  /** The import IRI's last segment, as „Imported Via“ names the imports on the way. */
  function short(iri: string): string {
    const trimmed = iri.replace(/[#/]+$/, "");
    return trimmed.slice(Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("#")) + 1) || iri;
  }

  function removeImport(imp: { iri: string; row: { id: { doc: number; key: number } } }) {
    void ctx.run(msg("undo-delete-import", { iri: imp.iri }), [{ type: "RemoveComponent", id: imp.row.id }]);
  }

  function deletePrefix(name: string) {
    void ctx.edit({ type: "Prefix", doc, name }, { type: "Delete" });
  }

  /** Called by the list for Enter and Delete and by the context menu: `edit`
   *  opens the main field (an import's IRI, a prefix's namespace, the ontology IRI), `name` a prefix's name, `version`
   *  the version IRI; `refresh` fetches a cached web import anew. */
  export function act(what: "edit" | "name" | "version" | "delete" | "refresh") {
    if (entry?.type === "ids" && editable) {
      if (what === "edit") edit("value");
      if (what === "version") edit("version");
    } else if (entry?.type === "import") {
      if (what === "edit" && entry.imp.row.fields.length > 0) edit("value");
      if (what === "delete" && editable) removeImport(entry.imp);
      if (what === "refresh" && entry.imp.source.type === "Web") void refresh(entry.imp.source.address);
    } else if (entry?.type === "prefix" && editable && !entry.prefix.built_in) {
      if (what === "edit") edit("value");
      if (what === "name") edit("name");
      if (what === "delete") deletePrefix(entry.prefix.name);
    }
  }

  const count = (n: number | null) => (n === null ? "—" : n.toLocaleString(language()));
</script>

{#snippet source(src: ImportSource, iri: string)}
  {@const link = sourceLink(src, iri)}
  {#if link}
    <button type="button" class="chip link" class:warn={src.type === "Unresolved"} style:cursor={externalCursor} title={link.title} onclick={link.open}
      >{sourceName(src)}</button
    >
  {:else}
    <span class="chip" class:warn={src.type === "Unresolved"}>{sourceName(src)}</span>
  {/if}
{/snippet}

<!-- „Resolved From“: the file in monospace; when it was cached, or why it did not resolve, in the text font.
     A cached web import can be fetched anew. -->
{#snippet resolved(info: ImportInfo, src: ImportSource, iri: string)}
  <!-- Why it did not resolve wraps instead of being cut off. -->
  <span class="td from" class:flow={info.reason !== null} title={resolvedTitle(info, src)}>
    {#if info.reason !== null}
      <span class="why">{worded(info.reason)}</span>
    {:else if info.cached_ms !== null}
      <span class="cached">{t("import-cached", { when: ago(info.cached_ms) })}</span>
      {#if src.type === "Web"}
        {@const address = src.address}
        <button
          type="button"
          class="ib sm refresh"
          class:turning={refreshing.includes(address)}
          class:still={motion() === 0}
          disabled={refreshing.includes(address)}
          title={t("refresh-web")}
          aria-label={t("refresh-something", { name: iri })}
          onclick={() => void refresh(address)}>{@html icons.refresh}</button
        >
      {/if}
    {:else if info.path !== null}
      <span class="mono">{info.path}</span>
    {/if}
  </span>
{/snippet}

{#snippet status(loaded: boolean, src: ImportSource)}
  <span class="mk" class:direct={entry?.type === "import"}>
    {@render importGrip?.()}
    {#if loaded}
      <span class="ok" role="img" aria-label={t("import-loaded")} title={t("import-loaded")}>{@html icons.check}</span>
    {:else if src.type === "Unresolved"}
      <span class="bad" role="img" aria-label={t("import-unresolved")} title={t("import-unresolved")}><Warning /></span>
    {:else}
      <span class="off" role="img" aria-label={t("why-not-loaded")} title={t("why-not-loaded")}></span>
    {/if}
  </span>
{/snippet}

{#if adding}
  <TableRow table="prefixes" cls="add" label={t("prefix-new")}>
    <span class="mk"></span>
    <span class="cellf">
      <FieldBox
        text={newName}
        editable
        mono
        fresh
        label={t("prefix-name")}
        placeholder={t("prefix-name-hint")}
        problem={nameProblem}
        outside={ctx.editing.outside(key)}
        bind:editing={nameEdit.get, nameEdit.set}
        onopen={() => ({
          doc,
          part: true,
          dropped: (text) => dropped(text.trim().replace(/:$/, "")),
          commit: async (text) => {
            const name = text.trim().replace(/:$/, "");
            if (name === "") return { message: msg("field-type-prefix"), range: null, part: "Name" };
            newName = name;
            nameProblem = null;
            edit("value");
            return null;
          },
        })}
        oncancel={cancelNew}
      />
    </span>
    <span class="cellf">
      <FieldBox
        text={newNamespace}
        fresh={newNamespace !== ""}
        editable
        mono
        label={t("prefix-namespace")}
        placeholder={t("namespace-iri")}
        outside={ctx.editing.outside(key)}
        bind:editing={valueEdit.get, valueEdit.set}
        onopen={openNewNamespace}
        oncancel={cancelNew}
      />
    </span>
    <span></span>
    <span></span>
    <span></span>
  </TableRow>
{:else if entry?.type === "ids"}
  <div class="ids">
    <div class="idg">
    <div class="iris">
      <IriLine
        label={t("ontology-iri")}
        value={entry.ontologyIri}
        mark={ctx.problems.header(doc, "OntologyIri")}
        {editable}
        pinned={ctx.ws.pinIri}
        onpin={(on) => (ctx.ws.pinIri = on)}
        bind:editing={valueEdit.get, valueEdit.set}
        onopen={() => sends({ type: "Header", doc, field: "OntologyIri" }, (text) => ({ type: "Text", text }))}
      />
      <IriLine
        label={t("version-iri")}
        value={entry.versionIri}
        mark={ctx.problems.header(doc, "VersionIri")}
        {editable}
        bind:editing={versionEdit.get, versionEdit.set}
        onopen={() => sends({ type: "Header", doc, field: "VersionIri" }, (text) => ({ type: "Text", text }))}
      />
    </div>
    <!-- Where the ontology comes from, apart from what Noesis derives: beside
         the IRIs if there is room, else beneath them. The file is this tab's own: no Ctrl+click. -->
    <div class="obox" role="group" aria-label={t("column-source")}><OriginLine origin={entry.origin} fileLink={false} />
      {#if entry.refreshAddress}
        {@const address = entry.refreshAddress}
        <button type="button" class="ib sm refresh" class:turning={refreshing.includes(address)} class:still={motion() === 0}
          disabled={refreshing.includes(address)} title={t("refresh-web")} aria-label={t("refresh-something", { name: address })}
          onclick={() => void refresh(address)}>{@html icons.refresh}</button>
      {/if}
    </div>
    </div>
  </div>
{:else if entry?.type === "metrics"}
  <div class="mets">
    <div class="kv">
      <div class="cts" role="table" aria-label={t("section-metrics")}>
        {#each entry.metrics as metric (metric.name.id)}
          <div class="cts" role="row"><span class="k" role="rowheader">{worded(metric.name)}</span><span class="v" role="cell">{metric.value}</span></div>
        {/each}
      </div>
      <LanguageFigures />
    </div>
  </div>
{:else if entry?.type === "import"}
  {@const imp = entry.imp}
  {@const imark = marksForRow(imp.row, ctx.problems.ofAxiom(imp.row.id)).whole}
  <TableRow table="imports.direct" cls={editable ? "" : "ro"} label={t("import-named", { name: imp.iri })}>
    {@render status(imp.resolved !== null, imp.source)}
    <span class="cellf">
      <FieldBox
        text={imp.row.fields[0]?.text ?? imp.iri}
        editable={imp.row.fields.length > 0}
        mono
        label={t("section-import")}
        outside={ctx.editing.outside(key)}
        bind:editing={valueEdit.get, valueEdit.set}
        onopen={() => sends({ type: "Row", id: imp.row.id, annotation: null, subject: null }, (text) => ({ type: "Text", text }))}
      >
        {#snippet display()}<span
            class="ref k-Iri {classes(imark)}"
            data-problems={ids(imark)}
            data-href={imp.iri}
            data-doc={imp.resolved ?? undefined}
            data-import={imp.resolved === null ? imp.iri : undefined}
            data-import-doc={imp.resolved === null ? doc : undefined}>{imp.iri}</span
          >{#if imp.info.title}<span class="ttl">{imp.info.title}</span>{/if}{/snippet}
      </FieldBox>
    </span>
    <span class="td">{@render source(imp.source, imp.iri)}</span>
    {@render resolved(imp.info, imp.source, imp.iri)}
    <span class="td num" title={t("import-references")}>{count(imp.info.referenced)}</span>
    <span class="end">
      {#if imp.resolved !== null && imp.resolved === ctx.doc}<span class="stl" title={t("import-itself-tip")}
          >{t("import-itself")}</span
        >{/if}
      {#if editable}
        <button
          type="button"
          class="ib sm acts"
          title={t("action-delete-key")}
          aria-label={t("action-delete-import")}
          onclick={() => removeImport(imp)}>{@html icons.trash}</button
        >
      {:else}
        <LockMark {doc} />
      {/if}
    </span>
  </TableRow>
{:else if entry?.type === "indirect"}
  {@const imp = entry.imp}
  <TableRow table="imports.indirect" cls={imp.cycle ? "ro cycle" : "ro"} label={t("import-indirect-named", { name: imp.iri })}>
    {@render status(imp.resolved !== null, imp.source)}
    <span class="td"
      ><span class="ref k-Iri mono" data-href={imp.iri} data-doc={imp.resolved ?? undefined}>{imp.iri}</span
      >{#if imp.info.title}<span class="ttl">{imp.info.title}</span>{/if}</span
    >
    <!-- The imports on the way are references to them; „+n“ shows every import path. -->
    <span class="td via">
      {#if imp.cycle}<span class="stl">{t("import-cycle")}</span>{/if}
      {t("import-via")} {#each imp.via.slice(0, -1) as step, j (j)}{#if j > 0}{" › "}{/if}<span class="ref" data-href={step}>{short(step)}</span
        >{/each}{#if imp.paths.length > 1}<span class="more ref" data-import={imp.iri} data-import-doc={doc}>+{imp.paths.length - 1}</span>{/if}
    </span>
    {@render resolved(imp.info, imp.source, imp.iri)}
    <span class="td num">{count(imp.info.referenced)}</span>
    <span class="end"><LockMark {doc} /></span>
  </TableRow>
{:else if entry?.type === "prefix"}
  {@const prefix = entry.prefix}
  {@const can = editable && !prefix.built_in}
  {@const pmark = ctx.problems.prefix(doc, prefix.name)}
  <TableRow table="prefixes" cls={can ? "" : "ro"} label={t("prefix-named", { name: prefix.name })}>
    <span class="mk"></span>
    <span class="cellf">
      <FieldBox
        text={prefix.name === "" ? ":" : `${prefix.name}:`}
        editable={can}
        mono
        label={t("prefix-name")}
        outside={ctx.editing.outside(key)}
        bind:editing={nameEdit.get, nameEdit.set}
        onopen={() =>
          sends({ type: "Prefix", doc, name: prefix.name }, (text) => ({ type: "Prefix", name: text.replace(/:$/, ""), namespace: null }))}
      >
        {#snippet display()}<span class={classes(pmark)} data-problems={ids(pmark)}>{prefix.name === "" ? ":" : `${prefix.name}:`}</span>{/snippet}
      </FieldBox>
    </span>
    <span class="cellf">
      <FieldBox
        text={prefix.namespace}
        editable={can}
        mono
        label={t("prefix-namespace")}
        outside={ctx.editing.outside(key)}
        bind:editing={valueEdit.get, valueEdit.set}
        onopen={() => sends({ type: "Prefix", doc, name: prefix.name }, (text) => ({ type: "Prefix", name: null, namespace: text }))}
      >
        {#snippet display()}<span class="ref k-Iri" data-href={prefix.namespace} data-ns={prefix.namespace} data-ns-doc={doc}
            >{prefix.namespace}</span
          >{/snippet}
      </FieldBox>
    </span>
    <span class="td num" title={t("prefix-references")}>{count(prefix.usages)}</span>
    <span class="end">
      {#if can}
        <button
          type="button"
          class="ib sm acts"
          title={t("action-delete-key")}
          aria-label={t("action-delete-prefix")}
          onclick={() => deletePrefix(prefix.name)}>{@html icons.trash}</button
        >
      {:else}
        <span class="lock" title={prefix.built_in ? t("why-built-in") : t("read-only")} role="img" aria-label={t("read-only")}
          ><Lock /></span
        >
      {/if}
    </span>
  </TableRow>
{/if}

<style>
  /* Fields in a cell: as wide as the cell, the IRI and the title on one line. */
  .cellf {
    min-width: 0;
    font-family: var(--font-mono);
    font-size: var(--size-mono);
  }
  .mono {
    font-family: var(--font-mono);
    font-size: var(--size-mono);
  }
  .ttl {
    display: inline-block;
    max-width: calc(100% - 8px);
    overflow-wrap: normal;
    white-space: normal;
    margin-left: 8px;
    color: var(--text-faint);
    font-family: var(--font-ui, inherit);
    font-size: var(--size-list);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 7px;
    border-radius: var(--radius-round);
    background: var(--bg-pill);
    box-shadow: inset 0 0 0 1px var(--border-pill);
    color: var(--text-soft);
    font-size: var(--size-badge);
  }
  .chip.warn {
    background: var(--bg-warning);
    box-shadow: none;
    color: var(--warning);
  }
  .from {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    color: var(--text-soft);
    font-size: var(--size-list);
  }
  .from .mono {
    font-size: var(--size-list);
    overflow-wrap: anywhere;
  }
  .from .why {
    color: var(--warning);
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .chip.link {
    border: 0;
    font-family: inherit;
  }
  .chip.link:hover {
    box-shadow: inset 0 0 0 1px var(--border-field-hover);
    color: var(--text);
  }
  .chip.warn.link:hover {
    box-shadow: inset 0 0 0 1px var(--warning);
  }
  /* Two arrows chasing each other; they turn while the import is fetched anew. */
  .refresh.turning :global(svg) {
    animation: turn 0.9s linear infinite;
  }
  .refresh.turning.still :global(svg) {
    animation: none;
    opacity: 0.5;
  }
  .refresh:disabled {
    cursor: default;
  }
  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }
  .via {
    color: var(--text-soft);
    font-size: var(--size-list);
  }
  .more {
    margin-left: 5px;
    color: var(--text-faint);
  }
  .mk.direct {
    margin-left: auto;
  }
  .ok,
  .bad {
    display: inline-flex;
  }
  .ok {
    color: var(--success);
  }
  .bad {
    color: var(--warning);
  }
  .ok :global(svg),
  .bad :global(svg) {
    width: 12px;
    height: 12px;
  }
  .off {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.4px dashed var(--text-faint);
  }
  /* A read-only row has no delete button; its lock stands in its place. */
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
  .acts {
    opacity: 0;
  }
  :global(.tr:hover) .acts,
  :global(.tr:focus-within) .acts {
    opacity: 1;
  }
  .stl {
    display: inline-flex;
    align-items: center;
    height: 18px;
    margin-right: 4px;
    padding: 0 7px;
    border-radius: var(--radius-round);
    background: var(--bg-warning);
    color: var(--warning);
    font-size: var(--size-badge);
    font-weight: 600;
  }
  /* The IRIs across the line, clear of the scroll bar; the source box beside them from 760 px on, else
     beneath them across the line. */
  .ids {
    container-type: inline-size;
    padding: 2px var(--scroll-guard) 4px var(--row-indent, 0);
  }
  .idg {
    /* The buttons of the IRIs stand where the bar above the content has them, clear of the toolbar there. */
    --iri-tools-right: calc(var(--beside-tools, var(--scroll-guard)) - var(--scroll-guard));
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    column-gap: 16px;
    align-items: start;
  }
  @container (min-width: 760px) {
    .idg {
      /* The box takes the room its file needs, up to all but the IRIs' least width, before it wraps. */
      grid-template-columns: minmax(380px, 1fr) minmax(240px, max-content);
      --iri-tools-right: 0px;
    }
  }
  .iris,
  .obox {
    min-width: 0;
  }
  /* In the style of the metrics. */
  .obox {
    margin: 3px 0 2px;
    padding: 8px 12px;
    background: var(--bg-hover);
    border-radius: var(--radius-popup);
  }
  .mets {
    padding: 2px var(--scroll-guard) 6px var(--row-indent, 0);
  }
  /* Tables and rows for screen readers; the grid around them places the cells. */
  .cts {
    display: contents;
  }
  .kv {
    width: 380px;
    max-width: 100%;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px 12px;
    font-size: var(--size-mono);
    background: var(--bg-hover);
    border-radius: var(--radius-popup);
    padding: 10px 12px;
  }
  .k {
    color: var(--text-muted);
  }
  .v {
    font-family: var(--font-mono);
    font-size: var(--size-list);
    text-align: right;
  }
</style>
