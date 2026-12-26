// Arranges core views and patches into sections, groups and entries. Unchanged row objects survive patches
// so keyed rendering can preserve DOM, focus and editing state; ontology rules remain in the core.

import type {
  AxiomIdDto,
  DocRef,
  EntityKindDto,
  EntityPatch,
  EntityView,
  FieldKind,
  ImportedFrom,
  ImportRow,
  IndirectImport,
  Message,
  NestedAnnotation,
  NameDto,
  Metric,
  OntologyPatch,
  OntologyView,
  PrefixRow,
  Reorder,
  Row,
} from "../api/bindings";
import { kindLabel } from "../kinds";
import { originOf, type Origin } from "../row/resolution";
import { msg, sameMessage, t, worded } from "../i18n/i18n.svelte";

/** The key of an axiom. */
export function axiomKey(id: AxiomIdDto): string {
  return `${id.doc}:${id.key}`;
}

export type Entry =
  | { type: "row"; row: Row }
  | { type: "import"; imp: ImportRow }
  | { type: "indirect"; imp: IndirectImport }
  | { type: "prefix"; prefix: PrefixRow }
  /** The IRIs of an ontology and where it comes from. */
  | { type: "ids"; ontologyIri: string | null; versionIri: string | null; origin: Origin; refreshAddress: string | null }
  /** Its figures, in a group of their own below the annotations. */
  | { type: "metrics"; metrics: Metric[] }
  /** All declarations of an entity as one entry of tags; made by `segment`, not by the arrangement. */
  | { type: "declarations"; rows: Row[] }
  | { type: "characteristics"; groups: { id: string; title: Message; rows: Row[]; add: FieldKind | null }[] };

export interface VGroup {
  id: string;
  title: Message;
  /** Without a header of its own: the only group of its section. */
  bare: boolean;
  add: FieldKind | null;
  entries: Entry[];
}

interface VSection {
  id: string;
  title: Message;
  groups: VGroup[];
}

/** What a tab's view is about: its badge and title show above the content
 *  while its tab is out of sight, its IRI is the first line (entities) or the Ontology IRI of the header. */
interface Head {
  kind: EntityKindDto | "Ontology";
  title: string;
  /** What the badge stands for in the language of the moment, e.g. „Annotation Property“ or „Ontology (Turtle)“. */
  kindLabel: () => string;
  /** Where the title comes from as its tooltip says it in the language of the moment, e.g. „From rdfs:label@en“ or
   *  „From the Short Name with Prefix acme:“. */
  titleSource: () => string;
  iri: string | null;
  editable: boolean;
  /** The read-only ontology an entity comes from: lock and ontology tag on its IRI line. */
  importedFrom: ImportedFrom | null;
}

/** A view arranged for the list: what an entity or ontology tab shows. */
export interface Arranged {
  revision: number;
  head: Head;
  sections: VSection[];
  documents: DocRef[];
  /** A document it reads has no source text yet; patches keep it, the text's event loads the view anew. */
  partial: boolean;
  /** The rows by axiom key, for patches. Patches only add to it: a row that is gone is no longer in the order. */
  rows: Map<string, Row>;
  /** Whether the rows of an ontology document move in its text. */
  reorder?: Reorder;
}

/** Where the name an entity shows comes from, for its tooltip: „From rdfs:label@en“, and the name it shares
 *  with others if it was told apart from them. */
export function nameSource(shown: NameDto): string {
  return shown.ambiguous === null ? worded(shown.source) : t("name-shared", { name: worded(shown.source), shared: shown.ambiguous });
}

/** The name an entity shows, as the core chose it. */
export function shownName(entity: { shown: NameDto }): string {
  return entity.shown.text;
}

function entityHead(view: { iri: string; shown: NameDto; kinds: EntityKindDto[]; editable: boolean; imported_from: ImportedFrom | null }): Head {
  const kind = view.kinds[0] ?? "Class";
  return {
    kind,
    title: shownName(view),
    kindLabel: () => view.kinds.length === 0 ? "IRI" : view.kinds.map(kindLabel).join(" · "),
    titleSource: () => nameSource(view.shown),
    iri: view.iri,
    editable: view.editable,
    importedFrom: view.imported_from,
  };
}

// The entry of each row object: a patch keeps unchanged rows, so their entries are kept too.
const entries = new WeakMap<Row, Entry>();

/** Rows whose content is still to come: a long list sends the order of all rows and the content of the first ones.
 * Kept per axiom with the rows of a view (its patches share them), so a group rebuilt keeps its placeholders; they
 * go with the view, and one goes when its content comes. */
const stubs = new WeakMap<Map<string, Row>, Map<string, Row>>();
const stubbed = new WeakSet<Row>();

/** The placeholders of the rows of `rows`. */
function stubsOf(rows: Map<string, Row>): Map<string, Row> {
  let own = stubs.get(rows);
  if (own === undefined) {
    own = new Map();
    stubs.set(rows, own);
  }
  return own;
}

/** What the view says of the documents of its rows, which holds for placeholders too. */
interface Places {
  editable: Set<number>;
  /** Outside the import closure of the current ontology. */
  outside: Set<number>;
}

function placesOf(documents: DocRef[], outside: number[] = []): Places {
  return { editable: new Set(documents.filter((d) => d.editable).map((d) => d.id)), outside: new Set(outside) };
}

/** The placeholder of the row of `id` (its key `key`) among `own`, until its content comes. */
function stub(id: AxiomIdDto, key: string, own: Map<string, Row>, places: Places): Row {
  let row = own.get(key);
  if (row === undefined) {
    const provenance = { doc: id.doc, inferred: false, editable: places.editable.has(id.doc), outside: places.outside.has(id.doc) };
    row = { id, provenance, tokens: [], stale: null, fields: [], annotation: null, annotations: [], owners: [] };
    own.set(key, row);
    stubbed.add(row);
  }
  return row;
}

/** Whether `row` is a placeholder whose content is still to come. */
export function pending(row: Row): boolean {
  return stubbed.has(row);
}

function rowEntry(row: Row): Entry {
  let entry = entries.get(row);
  if (entry === undefined) {
    entry = { type: "row", row };
    entries.set(row, entry);
  }
  return entry;
}

/** The entries of `ids` in a group that was `previous`: unchanged rows at the start and the end keep their
 * entries by position, only the rows between are looked up. */
function rowEntries(ids: AxiomIdDto[], rows: Map<string, Row>, changed: Set<string>, places: Places, previous: Entry[] = []): Entry[] {
  const same = (entry: Entry | undefined, id: AxiomIdDto) => {
    if (entry?.type !== "row") return false;
    const key = axiomKey(id);
    return axiomKey(entry.row.id) === key && !changed.has(key);
  };
  let start = 0;
  const max = Math.min(ids.length, previous.length);
  while (start < max && same(previous[start], ids[start])) start++;
  let end = 0;
  while (end < max - start && same(previous[previous.length - 1 - end], ids[ids.length - 1 - end])) end++;
  const out: Entry[] = previous.slice(0, start);
  const own = stubsOf(rows);
  for (let i = start; i < ids.length - end; i++) {
    const key = axiomKey(ids[i]);
    out.push(rowEntry(rows.get(key) ?? stub(ids[i], key, own, places)));
  }
  for (let i = previous.length - end; i < previous.length; i++) out.push(previous[i]);
  return out;
}

/** Whether `entries` are the rows of `ids` in this order and none of them changed. */
function sameRows(entries: Entry[], ids: AxiomIdDto[], changed: Set<string>): boolean {
  if (entries.length !== ids.length) return false;
  for (let i = 0; i < ids.length; i++) {
    const entry = entries[i];
    const key = axiomKey(ids[i]);
    if (entry.type !== "row" || axiomKey(entry.row.id) !== key || changed.has(key)) return false;
  }
  return true;
}

/** `previous` if it is the group `next` would make, else `next()`: the list keeps what it built for it. */
function keepGroup(
  previous: VGroup | undefined,
  group: { id: string; title: Message; bare: boolean; add: FieldKind | null; ids: AxiomIdDto[] },
  rows: Map<string, Row>,
  changed: Set<string>,
  places: Places,
): VGroup {
  if (
    previous !== undefined &&
    sameMessage(previous.title, group.title) &&
    previous.bare === group.bare &&
    previous.add === group.add &&
    sameRows(previous.entries, group.ids, changed)
  ) {
    return previous;
  }
  return {
    id: group.id,
    title: group.title,
    bare: group.bare,
    add: group.add,
    entries: rowEntries(group.ids, rows, changed, places, previous?.entries),
  };
}

/** `previous` if it has the same title and group objects, else a new section of them. */
function keepSection(previous: VSection | undefined, id: string, title: Message, groups: VGroup[]): VSection {
  if (
    previous !== undefined &&
    sameMessage(previous.title, title) &&
    previous.groups.length === groups.length &&
    previous.groups.every((g, i) => g === groups[i])
  ) {
    return previous;
  }
  return { id, title, groups };
}

/** The rows of `ids`, placeholders where the content is still to come. */
function rowsFor(ids: AxiomIdDto[], rows: Map<string, Row>, places: Places): Row[] {
  const own = stubsOf(rows);
  return ids.map((id) => {
    const key = axiomKey(id);
    return rows.get(key) ?? stub(id, key, own, places);
  });
}

type CharacteristicGroup = Extract<Entry, { type: "characteristics" }>["groups"][number];

/** The characteristics section: one entry with all groups, kept as a whole when nothing in it changed. */
function characteristics(
  previous: VSection | undefined,
  section: { id: string; title: Message; groups: { id: string; title: Message; add: FieldKind | null; ids: AxiomIdDto[] }[] },
  rows: Map<string, Row>,
  changed: Set<string>,
  places: Places,
): VSection {
  const before = previous?.groups[0]?.entries[0];
  const old = before?.type === "characteristics" ? before.groups : [];
  const unchanged =
    previous !== undefined &&
    sameMessage(previous.title, section.title) &&
    old.length === section.groups.length &&
    section.groups.every(
      (g, i) =>
        old[i].id === g.id &&
        sameMessage(old[i].title, g.title) &&
        old[i].add === g.add &&
        sameRows(old[i].rows.map(rowEntry), g.ids, changed),
    );
  if (unchanged) return previous;
  const groups: CharacteristicGroup[] = section.groups.map((g) => ({
    id: g.id,
    title: g.title,
    add: g.add,
    rows: rowsFor(g.ids, rows, places),
  }));
  return characteristicsSection(section.id, section.title, groups);
}

function characteristicsSection(id: string, title: Message, groups: CharacteristicGroup[]): VSection {
  return {
    id,
    title,
    groups: [{ id: "characteristics", title, bare: true, add: null, entries: [{ type: "characteristics", groups }] }],
  };
}

function entitySections(
  sections: { id: string; title: Message; groups: { id: string; title: Message; add: FieldKind | null; ids: AxiomIdDto[]; rows: Row[] }[] }[],
  rows: Map<string, Row>,
  places: Places,
): VSection[] {
  return sections.map((section) => {
    if (section.id === "characteristics") {
      const groups = section.groups.map((g) => ({ id: g.id, title: g.title, add: g.add, rows: rowsFor(g.ids, rows, places) }));
      return characteristicsSection(section.id, section.title, groups);
    }
    const bare = section.groups.length === 1;
    return {
      id: section.id,
      title: section.title,
      groups: section.groups.map((group) => ({
        id: group.id,
        title: group.title,
        bare,
        add: group.add,
        // A long group has the content of its first rows only: placeholders for the others.
        entries: rowEntries(group.ids, rows, new Set(), places),
      })),
    };
  });
}

/** An entity view arranged. */
export function arrangeEntity(view: EntityView): Arranged {
  const rows = new Map<string, Row>();
  for (const s of view.sections) for (const g of s.groups) for (const r of g.rows) rows.set(axiomKey(r.id), r);
  const sections = entitySections(view.sections, rows, placesOf(view.documents, view.outside));
  return {
    revision: view.revision,
    head: entityHead(view),
    sections,
    documents: view.documents,
    partial: view.partial,
    rows,
  };
}

/** The keys of the rows of a patch, which are put into `rows`. */
function applyRows(rows: Map<string, Row>, patched: Row[]): Set<string> {
  const changed = new Set<string>();
  const own = stubs.get(rows);
  for (const row of patched) {
    const key = axiomKey(row.id);
    rows.set(key, row);
    own?.delete(key);
    changed.add(key);
  }
  return changed;
}

/**
 * `previous` with `patch` applied: rows not in the patch keep their objects, groups and sections whose rows are the
 * same and unchanged are kept as they were, so the list only rebuilds what changed.
 */
export function patchEntity(previous: Arranged, patch: EntityPatch): Arranged {
  const rows = previous.rows;
  const changed = applyRows(rows, patch.rows);
  const places = placesOf(patch.documents, patch.outside);
  const sections = patch.sections.map((section) => {
    const before = previous.sections.find((s) => s.id === section.id);
    if (section.id === "characteristics") return characteristics(before, section, rows, changed, places);
    const bare = section.groups.length === 1;
    const groups = section.groups.map((group) =>
      keepGroup(
        before?.groups.find((g) => g.id === group.id),
        { id: group.id, title: group.title, bare, add: group.add, ids: group.ids },
        rows,
        changed,
        places,
      ),
    );
    return keepSection(before, section.id, section.title, groups);
  });
  return {
    revision: patch.revision,
    head: entityHead(patch),
    sections,
    documents: patch.documents,
    partial: previous.partial,
    rows,
  };
}

function ontologySections(
  view: Pick<OntologyView, "imports" | "indirect_imports" | "prefixes"> & {
    ontologyIri: string | null;
    versionIri: string | null;
    origin: Origin;
    refreshAddress: string | null;
    metrics: Metric[];
    annotations: VGroup;
    gca: VGroup;
    editable: boolean;
  },
  previous: VSection[] = [],
): VSection[] {
  const before = (id: string) => previous.find((s) => s.id === id);
  return [
    {
      id: "header",
      title: msg("section-header"),
      groups: [
        {
          id: "header.ids",
          title: msg("section-header"),
          bare: true,
          add: null,
          entries: [{ type: "ids", ontologyIri: view.ontologyIri, versionIri: view.versionIri, origin: view.origin, refreshAddress: view.refreshAddress }],
        },
        view.annotations,
        { id: "header.metrics", title: msg("section-metrics"), bare: false, add: null, entries: [{ type: "metrics", metrics: view.metrics }] },
      ],
    },
    {
      id: "imports",
      title: msg("section-imports"),
      groups: [
        {
          id: "imports.direct",
          title: msg("section-imports-direct"),
          bare: false,
          add: view.editable ? "Iri" : null,
          entries: view.imports.map((imp) => ({ type: "import" as const, imp })),
        },
        {
          id: "imports.indirect",
          title: msg("section-imports-indirect"),
          bare: false,
          add: null,
          entries: view.indirect_imports.map((imp) => ({ type: "indirect" as const, imp })),
        },
      ],
    },
    {
      id: "prefixes",
      title: msg("section-prefixes"),
      groups: [
        {
          id: "prefixes",
          title: msg("section-prefixes"),
          bare: true,
          add: view.editable ? "Prefix" : null,
          entries: view.prefixes.map((prefix) => ({ type: "prefix" as const, prefix })),
        },
      ],
    },
    keepSection(before("gca"), "gca", GCA.title, [view.gca]),
  ];
}

const ANNOTATIONS = { id: "header.annotations", title: msg("section-annotations"), bare: false };
const GCA = { id: "gca", title: msg("section-general-class-axioms"), bare: true };

/** The group of the rows of `ids` (or `previous` again, see `keepGroup`). */
function ontologyGroup(
  previous: Arranged | null,
  group: { id: string; title: Message; bare: boolean; add: FieldKind | null },
  ids: AxiomIdDto[],
  rows: Map<string, Row>,
  changed: Set<string>,
  doc: DocRef,
): VGroup {
  const before = previous?.sections.flatMap((s) => s.groups).find((g) => g.id === group.id);
  return keepGroup(before, { ...group, ids }, rows, changed, placesOf([doc]));
}

function ontologyHead(doc: DocRef, ontologyIri: string | null, format: string): Head {
  return {
    kind: "Ontology",
    title: doc.name,
    kindLabel: () => t("popup-ontology", { format }),
    titleSource: () => t("name-from-file"),
    iri: ontologyIri,
    editable: doc.editable,
    importedFrom: null,
  };
}

/** An ontology view arranged. */
export function arrangeOntology(view: OntologyView): Arranged {
  const rows = new Map<string, Row>();
  const changed = applyRows(rows, [...view.header.annotations, ...view.general_class_axioms]);
  const add = view.doc.editable ? ("Annotation" as const) : null;
  const ids = (list: Row[]) => list.map((r) => r.id);
  return {
    revision: view.revision,
    head: ontologyHead(view.doc, view.header.ontology_iri, view.format),
    sections: ontologySections({
      ...view,
      ontologyIri: view.header.ontology_iri,
      versionIri: view.header.version_iri,
      origin: originOf(view.source, view.cached_ms, view.doc.path),
      refreshAddress: view.source?.type === "Web" && view.cached_ms !== null ? view.source.address : null,
      metrics: view.header.metrics,
      annotations: ontologyGroup(null, { ...ANNOTATIONS, add }, ids(view.header.annotations), rows, changed, view.doc),
      gca: ontologyGroup(null, { ...GCA, add: view.doc.editable ? "Expression" : null }, view.general_class_axiom_ids, rows, changed, view.doc),
      editable: view.doc.editable,
    }),
    documents: view.documents,
    partial: view.partial,
    rows,
    reorder: view.reorder,
  };
}

/** `previous` with the content of rows that were placeholders: the groups that hold them are new, the
 *  others kept. */
export function withRows(previous: Arranged, rows: Row[]): Arranged {
  const changed = applyRows(previous.rows, rows);
  if (changed.size === 0) return previous;
  const now = (row: Row) => previous.rows.get(axiomKey(row.id)) ?? row;
  const filled = (entry: Entry): Entry => {
    if (entry.type !== "row" && entry.type !== "characteristics") return entry;
    if (!rowsOf(entry).some((row) => changed.has(axiomKey(row.id)))) return entry;
    if (entry.type === "row") return rowEntry(now(entry.row));
    return { ...entry, groups: entry.groups.map((g) => ({ ...g, rows: g.rows.map(now) })) };
  };
  const sections = previous.sections.map((section) => {
    const groups = section.groups.map((group) => {
      const entries = group.entries.map(filled);
      return entries.every((e, i) => e === group.entries[i]) ? group : { ...group, entries };
    });
    return groups.every((g, i) => g === section.groups[i]) ? section : { ...section, groups };
  });
  return { ...previous, sections };
}

/** `previous` with `patch` applied; unchanged row groups are kept as in `patchEntity`. */
export function patchOntology(previous: Arranged, patch: OntologyPatch): Arranged {
  const rows = previous.rows;
  const changed = applyRows(rows, patch.rows);
  const add = patch.doc.editable ? ("Annotation" as const) : null;
  return {
    revision: patch.revision,
    head: ontologyHead(patch.doc, patch.ontology_iri, patch.format),
    sections: ontologySections(
      {
        imports: patch.imports,
        indirect_imports: patch.indirect_imports,
        prefixes: patch.prefixes,
        ontologyIri: patch.ontology_iri,
        versionIri: patch.version_iri,
        origin: originOf(patch.source, patch.cached_ms, patch.doc.path),
        refreshAddress: patch.source?.type === "Web" && patch.cached_ms !== null ? patch.source.address : null,
        metrics: patch.metrics,
        annotations: ontologyGroup(previous, { ...ANNOTATIONS, add }, patch.annotations, rows, changed, patch.doc),
        gca: ontologyGroup(previous, { ...GCA, add: patch.doc.editable ? "Expression" : null }, patch.general_class_axioms, rows, changed, patch.doc),
        editable: patch.doc.editable,
      },
      previous.sections,
    ),
    documents: patch.documents,
    partial: previous.partial,
    rows,
    reorder: patch.reorder,
  };
}

/** Value-type pill geometry: JetBrains Mono at 11 px (0.6 em), plus padding and border. */
const PILL_CHAR = 6.6;
const PILL_ROOM = 12;
/** The narrowest value type column: one character and „…“ in the pill. */
export const TYPE_MIN = Math.ceil(2 * PILL_CHAR) + PILL_ROOM;
const typeColumns = new WeakMap<VGroup, number | null>();

/** The width of the value type column of `group` in px: as wide as the widest pill of its
 *  annotations and their nested ones, at least as wide as „none“; `null` if it has no annotations. */
export function typeColumn(group: VGroup): number | null {
  const kept = typeColumns.get(group);
  if (kept !== undefined) return kept;
  let widest = -1;
  const visit = (list: NestedAnnotation[]) => {
    for (const nested of list) {
      widest = Math.max(widest, nested.cell.value.type_label.length);
      visit(nested.annotations);
    }
  };
  for (const entry of group.entries) {
    if (entry.type !== "row") continue;
    if (entry.row.annotation) widest = Math.max(widest, entry.row.annotation.value.type_label.length);
    visit(entry.row.annotations);
  }
  const add = group.add === "Annotation";
  const width = widest < 0 && !add ? null : Math.ceil(Math.max(widest, "none".length) * PILL_CHAR) + PILL_ROOM;
  typeColumns.set(group, width);
  return width;
}

/** The rows of axioms `entry` shows: a row, an import's row, the declarations, each characteristic; none for what
 *  is no axiom (prefixes, the IRIs, figures, indirect imports). A new kind of entry must say which it shows. */
export function rowsOf(entry: Entry): Row[] {
  switch (entry.type) {
    case "row":
      return [entry.row];
    case "import":
      return [entry.imp.row];
    case "declarations":
      return entry.rows;
    case "characteristics":
      return entry.groups.flatMap((g) => g.rows);
    case "indirect":
    case "prefix":
    case "ids":
    case "metrics":
      return [];
    default: {
      const unknown: never = entry;
      return unknown;
    }
  }
}

/** How many rows of axioms `view` has. */
export function countRows(view: Arranged): number {
  let n = 0;
  for (const section of view.sections) for (const group of section.groups) for (const entry of group.entries) n += rowsOf(entry).length;
  return n;
}

/** `view` without the rows of axioms that documents outside `allowed` hold; all of it for
 *  `null`. Imports, prefixes and the other entries of a group are not axioms and stay. */
export function onlyDocuments(view: Arranged, allowed: Set<number> | null): Arranged {
  if (allowed === null) return view;
  return onlyRows(view, (row) => allowed.has(row.provenance.doc));
}

/** The view with the rows `keep` accepts. Imports are not filtered; a group of characteristics keeps its title and
 *  its „+“ without the rows left out, and stays the same entry when it keeps them all. */
export function onlyRows(view: Arranged, keep: (row: Row) => boolean): Arranged {
  const kept = (entry: Entry): Entry[] => {
    switch (entry.type) {
      case "row":
        return keep(entry.row) ? [entry] : [];
      case "characteristics":
        if (rowsOf(entry).every(keep)) return [entry];
        return [{ ...entry, groups: entry.groups.map((g) => ({ ...g, rows: g.rows.filter(keep) })) }];
      default:
        return [entry];
    }
  };
  return {
    ...view,
    sections: view.sections.map((section) => ({
      ...section,
      groups: section.groups.map((group) => ({
        ...group,
        entries: group.entries.flatMap(kept),
      })),
    })),
  };
}
