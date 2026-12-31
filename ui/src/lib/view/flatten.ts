// Flattens a view for virtualization and keyboard navigation. Collapsed content is omitted; group segments
// are cached by group identity and folding stamps so local patches and folds rebuild only affected segments.

import type { Message, NestedAnnotation, Row } from "../api/bindings";
import { msg, sameMessage } from "../i18n/i18n.svelte";
import { placesOf, type Place } from "../list/treeitem";
import { axiomKey, rowsOf, typeColumn, type Arranged, type Entry, type VGroup } from "./model";
import { isTable } from "./tables.svelte";

export type Item =
  | { type: "head"; key: string }
  | { type: "section"; key: string; id: string; title: Message; count: number | null; open: boolean; foldable: boolean }
  | { type: "group"; key: string; group: VGroup; count: number | null; open: boolean; foldable: boolean }
  /** The header row of a table. */
  | { type: "thead"; key: string; group: VGroup }
  | { type: "annotationHead"; key: string; group: VGroup }
  | { type: "entry"; key: string; entry: Entry; group: VGroup }
  | { type: "nested"; key: string; row: Row; annotation: NestedAnnotation; depth: number; group: VGroup }
  | { type: "add"; key: string; group: VGroup }
  /** The row to add an annotation to `to`, or to the axiom itself. */
  | { type: "addNested"; key: string; row: Row; to: NestedAnnotation | null; depth: number; group: VGroup }
  | { type: "empty"; key: string; group: VGroup }
  /** The room after the content of an open section before the next one: part of the section, so
   *  it folds with it and stays when one of its groups folds. */
  | { type: "gap"; key: string };

/** What is open in a tab: the UI state that patches keep. */
export interface Folding {
  /** Collapsed sections and groups, by id. */
  collapsed: Set<string>;
  /** Rows and nested annotations whose annotations are shown, by key. */
  expanded: Set<string>;
  /** Groups with an open add row, by id. */
  adding: Set<string>;
  /** Rows or nested annotations with an open add row for an annotation, by key. */
  addingNested: Set<string>;
  /**
   * How often `expanded` and `addingNested` changed per group id (`*`: for all groups), so the list rebuilds only
   * the items of those groups (see `touch`).
   */
  stamps: Map<string, number>;
}

export function folding(): Folding {
  // Usages are collapsed until opened.
  return {
    collapsed: new Set(["usages"]),
    expanded: new Set(),
    adding: new Set(),
    addingNested: new Set(),
    stamps: new Map(),
  };
}

/** A copy of `f` that changes on its own; with `collapsedOnly` only `collapsed` is copied, the rest is shared, so the
 *  kept items of the groups stay valid (a fold of sections and groups changes nothing else). */
export function copyFolding(f: Folding, collapsedOnly = false): Folding {
  if (collapsedOnly) return { ...f, collapsed: new Set(f.collapsed) };
  return {
    ...f,
    collapsed: new Set(f.collapsed),
    expanded: new Set(f.expanded),
    adding: new Set(f.adding),
    addingNested: new Set(f.addingNested),
    stamps: new Map(f.stamps),
  };
}

/** Marks that `expanded` or `addingNested` changed for rows of group `group` (all groups without one). */
export function touch(state: Folding, group?: string) {
  const id = group ?? "*";
  state.stamps.set(id, (state.stamps.get(id) ?? 0) + 1);
}

function stamp(state: Folding, group: string): number {
  return (state.stamps.get(group) ?? 0) + (state.stamps.get("*") ?? 0);
}

// Keys of rows by row object: a patch keeps the objects of unchanged rows, so their keys are not built again.
const rowKeys = new WeakMap<Row, string>();

/** The key of an entry. */
export function entryKey(entry: Entry): string {
  switch (entry.type) {
    case "row": {
      let key = rowKeys.get(entry.row);
      if (key === undefined) {
        key = `r:${axiomKey(entry.row.id)}`;
        rowKeys.set(entry.row, key);
      }
      return key;
    }
    case "import":
      return `i:${axiomKey(entry.imp.row.id)}`;
    case "indirect":
      return `ii:${entry.imp.via.join(">")}`;
    case "prefix":
      return `p:${entry.prefix.name}`;
    case "ids":
      return "h:ids";
    case "metrics":
      return "m";
    case "characteristics":
      return "c";
    case "declarations":
      return "d";
  }
}

/** The axiom (`doc:key`) of the row an item key or field key belongs to: rows, imports, nested annotations, the row to
 *  add one. */
export function axiomOfKey(key: string | null): string | null {
  const match = key === null ? null : /^(?:an:)?(?:r|i|n):(\d+:\d+)/.exec(key);
  return match ? match[1] : null;
}

/** The row of the axiom `axiom` (`doc:key`) in `view`, which may be a placeholder. */
export function rowOf(view: Arranged, axiom: string): Row | undefined {
  for (const section of view.sections)
    for (const group of section.groups)
      for (const entry of group.entries) {
        const row = rowsOf(entry).find((row) => axiomKey(row.id) === axiom);
        if (row) return row;
      }
  return undefined;
}

// Which annotation each one is, where it is not the one with its mark (`FieldEdits.identity`).
const identities = new WeakMap<NestedAnnotation, string>();

/** Says which annotation each of `row` is, before the view with it shows: `identity` of its mark. */
export function identify(row: Row, identity: (mark: string) => string) {
  const visit = (list: NestedAnnotation[]) => {
    for (const one of list) {
      const known = identity(one.mark);
      if (known !== one.mark) identities.set(one, known);
      visit(one.annotations);
    }
  };
  visit(row.annotations);
}

/** The key of an item of a nested annotation, or of one to add to it, with `change` of which annotation it is; other
 *  keys stay. */
export function withIdentity(key: string, change: (axiom: string, identity: string) => string): string {
  return key.replace(/^((?:an:)?n:(\d+:\d+):)(.+)$/, (_all, start: string, axiom: string, identity: string) => start + change(axiom, identity));
}

/** The annotation with the mark `mark` in `list` or inside one of it. */
export function marked(list: NestedAnnotation[], mark: string): NestedAnnotation | null {
  for (const one of list) {
    const found = one.mark === mark ? one : marked(one.annotations, mark);
    if (found) return found;
  }
  return null;
}

/** The annotation of `row` the item `key` is of: a nested one, or one to add an annotation to. */
function annotationOf(row: Row, key: string): NestedAnnotation | null {
  const own = key.replace(/^an:/, "");
  const visit = (list: NestedAnnotation[]): NestedAnnotation | null => {
    for (const one of list) {
      const found = nestedKey(row, one) === own ? one : visit(one.annotations);
      if (found) return found;
    }
    return null;
  };
  return visit(row.annotations);
}

/** Whether the item `key` is of an annotation of an axiom. */
const ofAnnotation = (key: string): boolean => /^(?:an:)?n:/.test(key);

/** Whether `view` has what the item `key` with a field is of: the axiom and, wherever it stands now, the annotation of
 *  it; the prefix, the IRIs of the ontology, or the group a row is added to. */
export function holds(view: Arranged, key: string): boolean {
  const axiom = axiomOfKey(key);
  if (axiom !== null) {
    const row = rowOf(view, axiom);
    return row !== undefined && (!ofAnnotation(key) || annotationOf(row, key) !== null);
  }
  const groups = view.sections.flatMap((section) => section.groups);
  if (key.startsWith("a:")) return groups.some((group) => key === `a:${group.id}` && group.add !== null);
  return groups.some((group) => group.entries.some((entry) => entryKey(entry) === key));
}

/** Where the annotation of `row` the item `key` is of shows: its place in its list, after the places of those around
 *  it; `null` if there is none. Its `path` is its place in the axiom instead, whatever order shows. */
function shownAt(row: Row, key: string): number[] | null {
  const own = key.replace(/^an:/, "");
  const visit = (list: NestedAnnotation[], above: number[]): number[] | null => {
    for (const [i, one] of list.entries()) {
      const at = [...above, i];
      const found = nestedKey(row, one) === own ? at : visit(one.annotations, at);
      if (found) return found;
    }
    return null;
  };
  return visit(row.annotations, []);
}

/** `list` with the annotation with the mark `mark` shown at the place `shown`; the others keep their order. */
function placed(list: NestedAnnotation[], shown: number[], mark: string): NestedAnnotation[] {
  const [here, ...below] = shown;
  const held = here === undefined ? undefined : list.find((one) => marked([one], mark) !== null);
  if (held === undefined) return list;
  const others = list.filter((one) => one !== held);
  const copy = { ...held, annotations: placed(held.annotations, below, mark) };
  const identity = identities.get(held);
  if (identity !== undefined) identities.set(copy, identity);
  others.splice(Math.min(here, others.length), 0, copy);
  return others;
}

/** An item of a nested annotation (or of one to add) with an open field, as it was when the field opened. */
export interface Opened {
  item: Extract<Item, { type: "nested" | "addNested" }>;
  /** How many items after that of its axiom. */
  at: number;
  /** Where its annotation showed (`shownAt`). */
  shown: number[];
}

/** The item `key` of `items`, if it is of an annotation of an axiom. */
export function opened(items: Item[], key: string): Opened | null {
  if (!ofAnnotation(key)) return null;
  const at = items.findIndex((it) => it.key === key);
  const item = items[at];
  if (item === undefined || (item.type !== "nested" && item.type !== "addNested")) return null;
  const from = items.findLastIndex((it, i) => i < at && it.type === "entry");
  return { item, at: at - from, shown: shownAt(item.row, key) ?? [] };
}

/** `items` with that of the open field `field` where it was when the field opened: a change of the axiom can move its
 *  annotation, and the field would jump away from the user. One whose annotation is no more stays until the field
 *  closes, which says so. */
export function keepPlace(items: Item[], { item, at, shown }: Opened, state: Folding): Item[] {
  const axiom = axiomKey(item.row.id);
  const start = items.findIndex((it) => it.type === "entry" && it.entry.type === "row" && axiomKey(it.entry.row.id) === axiom);
  const first = items[start];
  if (first?.type !== "entry" || first.entry.type !== "row") return items;
  const { row } = first.entry;
  const isNested = (it: Item) => (it.type === "nested" || it.type === "addNested") && axiomKey(it.row.id) === axiom;
  let end = start + 1;
  while (end < items.length && isNested(items[end])) end++;
  const now = annotationOf(row, item.key);
  if (now === null) {
    const place = Math.min(start + at, end);
    return [...items.slice(0, place), { ...item, row, group: first.group }, ...items.slice(place)];
  }
  const here = shownAt(row, item.key);
  if ((here !== null && here.join() === shown.join()) || !items.slice(start, end).some((it) => it.key === item.key)) return items;
  const own: Item[] = [];
  nested(own, row, placed(row.annotations, shown, now.mark), 1, state, entryKey(first.entry), first.group);
  return [...items.slice(0, start + 1), ...own, ...items.slice(end)];
}

/** The key of the nested annotation `annotation` of `row`. */
export function nestedKey(row: Row, annotation: NestedAnnotation): string {
  return `n:${axiomKey(row.id)}:${identities.get(annotation) ?? annotation.mark}`;
}

function nested(
  out: Item[],
  row: Row,
  list: NestedAnnotation[],
  depth: number,
  state: Folding,
  parent: string,
  group: VGroup,
  to: NestedAnnotation | null = null,
) {
  // The add row first, as in a group.
  if (state.addingNested.has(parent) && depth <= 3) {
    out.push({ type: "addNested", key: `an:${parent}`, row, to, depth, group });
  }
  for (const annotation of list) {
    const key = nestedKey(row, annotation);
    out.push({ type: "nested", key, row, annotation, depth, group });
    if (state.expanded.has(key) || state.addingNested.has(key)) {
      nested(out, row, annotation.annotations, depth + 1, state, key, group, annotation);
    }
  }
}

// The count of each group object.
const counts = new WeakMap<VGroup, number>();

/** Whether a group holds things to count: not only the figures of an ontology. */
function counted(group: VGroup): boolean {
  return !group.entries.some((e) => e.type === "metrics");
}

function count(group: VGroup): number {
  let n = counts.get(group);
  if (n === undefined) {
    n = group.entries.reduce(
      (n, e) => n + (e.type === "characteristics" ? e.groups.filter((g) => g.rows.length > 0).length : e.type === "ids" || e.type === "metrics" ? 0 : 1),
      0,
    );
    counts.set(group, n);
  }
  return n;
}

// Items are cached per entry object, so a patch keeps the items (and the rows shown) of the entries it did not change.
// An item names the group it is in now: a kept item takes the current group, and one whose row shows something of
// its group that changed (title, kind of row to add, the width of the type column) is made anew.
const items = new WeakMap<Entry, Item>();

/** Whether a row shows the same of group `a` as of group `b`. */
function sameLook(a: VGroup, b: VGroup): boolean {
  return a.id === b.id && sameMessage(a.title, b.title) && a.add === b.add && a.bare === b.bare && typeColumn(a) === typeColumn(b);
}

function entryItem(entry: Entry, key: string, group: VGroup): Item {
  const kept = items.get(entry);
  if (kept?.type === "entry" && kept.key === key && sameLook(kept.group, group)) {
    kept.group = group;
    return kept;
  }
  const item: Item = { type: "entry", key, entry, group };
  items.set(entry, item);
  return item;
}

interface Segment {
  expanded: Set<string>;
  addingNested: Set<string>;
  stamp: number;
  adding: boolean;
  items: Item[];
}

// The items of each group object (without its header), with what they were built from.
const segments = new WeakMap<VGroup, Segment>();

/** The items of the open group `group`: the header row of a table, the add or empty row at the top, near the „+“ of
 *  the group, and the rows with their nested annotations. */
export function segment(group: VGroup, state: Folding): Item[] {
  const kept = segments.get(group);
  const now = stamp(state, group.id);
  const adding = state.adding.has(group.id);
  // Read once: `state` may be a proxy of the tab's state, whose every read is tracked (43 000 rows of ChEBI).
  const { expanded, addingNested } = state;
  // The same sets with the same stamps give the same items; a copy of the folding for a fold of sections shares them.
  if (kept !== undefined && kept.expanded === expanded && kept.addingNested === addingNested && kept.stamp === now && kept.adding === adding) {
    return kept.items;
  }
  const out: Item[] = [];
  if (isTable(group.id) && (group.entries.length > 0 || adding)) out.push({ type: "thead", key: `t:${group.id}`, group });
  if ((group.add === "Annotation" || group.entries.some((entry) => entry.type === "row" && entry.row.annotation !== null)) && (group.entries.length > 0 || adding))
    out.push({ type: "annotationHead", key: `t:${group.id}`, group });
  if (group.add !== null && adding) {
    out.push({ type: "add", key: `a:${group.id}`, group });
  } else if (group.add !== null && group.entries.length === 0) {
    out.push({ type: "empty", key: `e:${group.id}`, group });
  }
  // The declarations are tags side by side: one item for all of them.
  const tags = group.id === "declarations" && group.entries.length > 0 && group.entries.every((e) => e.type === "row");
  if (tags) {
    const rows = group.entries.flatMap((e) => (e.type === "row" ? [e.row] : []));
    out.push(entryItem({ type: "declarations", rows }, "d", group));
  }
  for (const entry of tags ? [] : group.entries) {
    const key = entryKey(entry);
    out.push(entryItem(entry, key, group));
    if (entry.type === "row" && (expanded.has(key) || addingNested.has(key))) {
      nested(out, entry.row, entry.row.annotations, 1, state, key, group);
    }
  }
  segments.set(group, { expanded, addingNested, stamp: now, adding, items: out });
  return out;
}

const HEAD: Item = { type: "head", key: "head" };

/** The items of `view` with `state`; an entity's IRI line comes first, an ontology's is in its header. */
export function flatten(view: Arranged, state: Folding, compactEmptySections = true): Item[] {
  const out: Item[] = view.head.kind === "Ontology" ? [] : [HEAD];
  for (const [at, section] of view.sections.entries()) {
    const emptyImports = compactEmptySections && section.id === "imports" && section.groups.every((g) => g.entries.length === 0);
    const groups = emptyImports ? [{ ...section.groups[0], title: msg("section-import"), bare: true }] : section.groups;
    // Without content a section is empty: no caret, not to open; its "+" makes the first row, which shows while it is
    // added.
    const foldable = !compactEmptySections || groups.some((g) => g.entries.length > 0);
    const open = foldable ? !state.collapsed.has(section.id) : groups.some((g) => state.adding.has(g.id));
    // A section whose only titled group holds all of its rows (the header of an ontology and its annotations) has
    // no count of its own: it would repeat the group's.
    const titled = section.groups.filter((g) => !g.bare && counted(g));
    const repeats = titled.length === 1 && section.groups.every((g) => !g.bare || count(g) === 0);
    out.push({
      type: "section",
      key: `s:${section.id}`,
      id: section.id,
      title: section.title,
      count: repeats ? null : section.groups.reduce((n, g) => n + count(g), 0),
      open,
      foldable,
    });
    if (!open) continue;
    for (const group of groups) {
      const groupFoldable = !compactEmptySections || group.entries.length > 0;
      const groupOpen = groupFoldable ? group.bare || !state.collapsed.has(group.id) : state.adding.has(group.id);
      if (!group.bare) {
        out.push({ type: "group", key: `g:${group.id}`, group, count: counted(group) ? count(group) : null, open: groupOpen, foldable: groupFoldable });
      }
      if (!groupOpen) continue;
      // Copies of references; no spread, which has an argument limit.
      for (const item of segment(group, state)) out.push(item);
    }
    if (at < view.sections.length - 1) out.push({ type: "gap", key: `sg:${section.id}` });
  }
  return out;
}

/** The fixed heights of the items, which the skeleton of a view takes too, so nothing jumps when it is replaced. */
export const HEIGHTS = {
  head: 36,
  section: 32,
  group: 28,
  row: 27,
  ids: 62,
  metrics: 290,
  characteristics: 38,
  empty: 30,
  gap: 10,
} as const;

/** The estimated height of an item, before it is measured. */
export function estimate(item: Item): number {
  switch (item.type) {
    case "head":
      return HEIGHTS.head;
    case "section":
      return HEIGHTS.section;
    case "group":
    case "thead":
    case "annotationHead":
      return HEIGHTS.group;
    case "entry":
      return item.entry.type === "metrics"
        ? HEIGHTS.metrics
        : item.entry.type === "ids"
          ? HEIGHTS.ids
          : item.entry.type === "characteristics"
            ? HEIGHTS.characteristics
            : HEIGHTS.row;
    case "empty":
      return HEIGHTS.empty;
    case "gap":
      return HEIGHTS.gap;
    default:
      return HEIGHTS.row;
  }
}

/** How deep the item stands in the tree of the view, from 1: a section holds its groups, or its rows if it has a single
 *  group without a title; a group holds its rows, and these the annotations of their axiom. */
export function levelOf(item: Item): number {
  if (item.type === "head" || item.type === "section" || item.type === "gap") return 1;
  if (item.type === "group") return 2;
  const row = item.group.bare ? 2 : 3;
  return item.type === "nested" || item.type === "addNested" ? row + item.depth : row;
}

/** The place of each item among those under the same one, by its key. */
export function treePlaces(items: readonly Item[]): Map<string, Place> {
  /** The items above the one looked at, by their level. */
  const above: string[] = [];
  return placesOf(
    items.filter((item) => item.type !== "gap").map((item) => {
      const level = levelOf(item);
      above.length = Math.min(above.length, level);
      above[level] = item.key;
      return { key: item.key, parent: above.slice(0, level).findLast((key) => key !== undefined) ?? null };
    }),
  );
}

/** Whether the arrow keys stop at the item. */
export function focusable(item: Item): boolean {
  return item.type === "entry" || item.type === "nested" || item.type === "section" || item.type === "group";
}

/** Whether the item can have the focus: where the arrow keys stop, and the IRI line, which a jump to a problem of the
 *  entity leads to. */
export function reachable(item: Item): boolean {
  return focusable(item) || item.type === "head";
}
