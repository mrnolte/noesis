import { describe, expect, it } from "vitest";
import type { EntityView, NestedAnnotation, OntologyPatch, Row } from "../api/bindings";
import { entity, expr, machineView, mfgView, patchOf, row, withIds } from "../fixtures";
import { locateInView } from "../problems/locate";
import { flatten, folding, keepPlace, nestedKey, opened, segment, touch } from "./flatten";
import { arrangeEntity, arrangeOntology, countRows, onlyDocuments, patchEntity, patchOntology, pending, type Arranged, type VGroup } from "./model";
import { orderOf } from "./reorder";
import { foreign } from "../i18n/i18n.svelte";

function group(view: Arranged, id: string): VGroup {
  const found = view.sections.flatMap((s) => s.groups).find((g) => g.id === id);
  if (!found) throw new Error(`no group ${id}`);
  return found;
}

/** `view` with row `key` replaced by `next`. */
function withRow(view: EntityView, key: number, next: Row): EntityView {
  return withIds({
    ...view,
    sections: view.sections.map((s) => ({
      ...s,
      groups: s.groups.map((g) => ({ ...g, rows: g.rows.map((r) => (r.id.key === key ? next : r)) })),
    })),
  });
}

/** Machine with `n` more SubClass Of rows. */
function bigMachine(n: number, revision = 4): EntityView {
  const view = machineView(revision);
  const rows = Array.from({ length: n }, (_, i) => expr(row(1000 + i, [entity(`Part${i}`, `https://w3id.org/acme/mfg#Part${i}`)])));
  view.sections[1].groups[1].rows = [...view.sections[1].groups[1].rows, ...rows];
  return withIds(view);
}

const gear = () => expr(row(1050, [entity("Gear", "https://w3id.org/acme/mfg#Gear")]));

const keyOf = (e: { type: string; row?: Row }) => e.row?.id.key ?? 0;

describe("arranged views", () => {
  it("patch_reuses_unchanged_groups", () => {
    const before = arrangeEntity(bigMachine(100));
    const next = withRow(bigMachine(100, 5), 1050, gear());
    const after = patchEntity(before, patchOf(next, [{ doc: 3, key: 1050 }]));
    // Sections and groups without the changed row are the same objects.
    expect(after.sections[0]).toBe(before.sections[0]);
    expect(after.sections[2]).toBe(before.sections[2]);
    expect(group(after, "class.equivalentTo")).toBe(group(before, "class.equivalentTo"));
    // The changed group is new; its unchanged rows keep their entries, the changed row has a new one.
    const old = group(before, "class.subClassOf");
    const now = group(after, "class.subClassOf");
    expect(now).not.toBe(old);
    expect(now.entries.length).toBe(old.entries.length);
    expect(now.entries[0]).toBe(old.entries[0]);
    expect(now.entries[101]).toBe(old.entries[101]);
    const at = now.entries.findIndex((e) => keyOf(e) === 1050);
    expect(now.entries[at]).not.toBe(old.entries[at]);
    expect(now.entries[at]).toEqual({ type: "row", row: gear() });
    // A patch without changes keeps everything.
    const same = patchEntity(after, patchOf(next, []));
    expect(same.sections.every((s, i) => s === after.sections[i])).toBe(true);
    // Rows moved to another group: both groups are new and show the rows where they are now.
    const moved: EntityView = {
      ...next,
      sections: next.sections.map((s) =>
        s.id !== "description"
          ? s
          : {
              ...s,
              groups: [
                { ...s.groups[0], rows: s.groups[1].rows.slice(0, 2) },
                { ...s.groups[1], rows: s.groups[1].rows.slice(2) },
              ],
            },
      ),
    };
    const third = patchEntity(same, patchOf(moved, []));
    expect(group(third, "class.equivalentTo").entries.map(keyOf)).toEqual([86, 187]);
    expect(group(third, "class.subClassOf").entries.map(keyOf)).toEqual(moved.sections[1].groups[1].rows.map((r) => r.id.key));
    expect(third.sections[0]).toBe(before.sections[0]);
  });

  it("patch_of_ontology_reuses_unchanged_row_groups", () => {
    const view = mfgView(4);
    const before = arrangeOntology(view);
    const patch: OntologyPatch = {
      revision: 5,
      doc: view.doc,
      format: view.format,
      reorder: view.reorder,
      ontology_iri: view.header.ontology_iri,
      version_iri: view.header.version_iri,
      metrics: view.header.metrics,
      annotations: view.header.annotations.map((r) => r.id),
      imports: view.imports,
      indirect_imports: view.indirect_imports,
      prefixes: view.prefixes,
      general_class_axioms: view.general_class_axioms.map((r) => r.id),
      documents: view.documents,
      rows: [],
      source: view.source,
      cached: view.cached,
    };
    const after = patchOntology(before, patch);
    expect(group(after, "header.annotations")).toBe(group(before, "header.annotations"));
    expect(group(after, "gca")).toBe(group(before, "gca"));
    expect(after.sections[3]).toBe(before.sections[3]);
    expect(flatten(after, folding()).map((it) => it.key)).toEqual(flatten(before, folding()).map((it) => it.key));
    // A changed annotation makes its group new.
    const changed = { ...view.header.annotations[0] };
    const third = patchOntology(after, { ...patch, revision: 6, rows: [changed] });
    expect(group(third, "header.annotations")).not.toBe(group(after, "header.annotations"));
    expect(group(third, "gca")).toBe(group(after, "gca"));
  });

  it("section_count_does_not_repeat_its_only_group", () => {
    const items = flatten(arrangeOntology(mfgView(4)), folding());
    const sections = new Map(items.flatMap((it) => (it.type === "section" ? [[it.id, it.count] as const] : [])));
    const groups = new Map(items.flatMap((it) => (it.type === "group" ? [[it.group.id, it.count] as const] : [])));
    // The header's only counted group is its annotations: the header has no count of its own. The metrics are a
    // group of their own below the annotations, without a count.
    expect(groups.get("header.annotations")).toBeGreaterThan(0);
    expect(sections.get("header")).toBeNull();
    expect(groups.get("header.metrics")).toBeNull();
    const order = items.filter((it) => it.type === "group").map((it) => (it.type === "group" ? it.group.id : ""));
    expect(order.indexOf("header.metrics")).toBe(order.indexOf("header.annotations") + 1);
    // Imports has two titled groups: its count sums them.
    expect(sections.get("imports")).toBe((groups.get("imports.direct") ?? 0) + (groups.get("imports.indirect") ?? 0));
  });

  it("flatten_reuses_segments_of_unchanged_groups", () => {
    const state = folding();
    state.collapsed.clear();
    const before = arrangeEntity(bigMachine(100));
    const items = flatten(before, state);
    const declarations = segment(group(before, "declarations"), state);
    const usages = segment(group(before, "usages"), state);
    const next = withRow(bigMachine(100, 5), 1050, gear());
    const after = patchEntity(before, patchOf(next, [{ doc: 3, key: 1050 }]));
    const again = flatten(after, state);
    expect(segment(group(after, "declarations"), state)).toBe(declarations);
    expect(segment(group(after, "usages"), state)).toBe(usages);
    // Same keys in the same order; unchanged rows are the same items.
    expect(again.map((it) => it.key)).toEqual(items.map((it) => it.key));
    const at = items.findIndex((it) => it.key === "r:3:86");
    expect(again[at]).toBe(items[at]);
    const changed = items.findIndex((it) => it.key === "r:3:1050");
    expect(again[changed]).not.toBe(items[changed]);
  });

  it("folding_one_group_rebuilds_only_its_segment", () => {
    const state = folding();
    const view = machineView();
    const note: NestedAnnotation = {
      path: [0],
      mark: "0",
      cell: {
        property: { type: "Entity", kind: "AnnotationProperty", iri: "http://www.w3.org/2000/01/rdf-schema#comment", text: "rdfs:comment" },
        value: { text: "A note", value_type: { type: "Plain" }, type_label: "", display: { markdown: false, blocks: [] } },
      },
      fields: [],
      annotations: [],
    };
    view.sections[1].groups[1].rows[0] = { ...view.sections[1].groups[1].rows[0], annotations: [note] };
    const arranged = arrangeEntity(view);
    const items = flatten(arranged, state);
    const declarations = segment(group(arranged, "declarations"), state);
    const subClassOf = segment(group(arranged, "class.subClassOf"), state);
    // Expanding the annotations of row 86 touches its group only.
    state.expanded.add("r:3:86");
    touch(state, "class.subClassOf");
    const after = flatten(arranged, state);
    expect(segment(group(arranged, "declarations"), state)).toBe(declarations);
    expect(segment(group(arranged, "class.subClassOf"), state)).not.toBe(subClassOf);
    expect(after.length).toBe(items.length + 1);
    const nested = after[after.findIndex((it) => it.key === "r:3:86") + 1];
    expect(nested.type === "nested" ? nested.group.id : null).toBe("class.subClassOf");
    // Without a group, every segment is built again.
    touch(state);
    flatten(arranged, state);
    expect(segment(group(arranged, "declarations"), state)).not.toBe(declarations);
    // Collapsing a group keeps its segment; opening it shows the same items again.
    const kept = segment(group(arranged, "class.subClassOf"), state);
    state.collapsed.add("class.subClassOf");
    expect(flatten(arranged, state).some((it) => it.key === "r:3:86")).toBe(false);
    state.collapsed.delete("class.subClassOf");
    expect(flatten(arranged, state).some((it) => it.key === "r:3:86")).toBe(true);
    expect(segment(group(arranged, "class.subClassOf"), state)).toBe(kept);
  });
});

describe("annotations shown in another order than the axiom has them", () => {
  const note = (text: string, path: number[], annotations: NestedAnnotation[] = []): NestedAnnotation => ({
    path,
    mark: `mark of ${text}`,
    cell: {
      property: { type: "Entity", kind: "AnnotationProperty", iri: "http://www.w3.org/2000/01/rdf-schema#comment", text: "rdfs:comment" },
      value: { text, value_type: { type: "Plain" }, type_label: "", display: { markdown: false, blocks: [] } },
    },
    fields: [{ kind: "Annotation", text }],
    annotations,
  });
  const noted = (revision: number, ...annotations: NestedAnnotation[]) => {
    const next = { ...gear(), annotations };
    return { row: next, view: arrangeEntity(withRow(bigMachine(100, revision), 1050, next)) };
  };
  const shown = (items: ReturnType<typeof flatten>) => items.flatMap((it) => (it.type === "nested" ? [it.annotation.cell.value.text] : []));

  it("a_problem_marks_the_annotation_the_axiom_has_at_its_place", () => {
    const { row, view } = noted(4, note("second", [1], [note("inner b", [1, 1]), note("inner a", [1, 0])]), note("first", [0]));
    const at = (...path: number[]) => locateInView(view, { type: "Row", axiom: row.id, iri: null, literal: null }, path)?.key;
    expect(at(0)).toBe(nestedKey(row, row.annotations[1]));
    expect(at(1)).toBe(nestedKey(row, row.annotations[0]));
    expect(at(1, 0)).toBe(nestedKey(row, row.annotations[0].annotations[1]));
  });

  it("an_open_field_stays_where_its_annotation_showed", () => {
    const state = folding();
    state.expanded.add("r:3:1050");
    const before = noted(4, note("second", [1]), note("first", [0]), note("third", [2]));
    const items = flatten(before.view, state);
    expect(shown(items)).toEqual(["second", "first", "third"]);
    const field = opened(items, nestedKey(before.row, before.row.annotations[1]))!;
    // The same places in the axiom, shown otherwise: the field would jump to the top.
    const after = noted(5, note("first", [0]), note("second", [1]), note("third", [2]));
    const kept = keepPlace(flatten(after.view, state), field, state);
    expect(shown(kept)).toEqual(["second", "first", "third"]);
    // It still says where the axiom has it.
    expect(kept.flatMap((it) => (it.type === "nested" ? [it.annotation.path] : []))).toEqual([[1], [0], [2]]);
    // Unmoved though the axiom has it elsewhere, nothing changes.
    const same = flatten(noted(5, note("second", [0]), note("first", [1]), note("third", [2])).view, state);
    expect(keepPlace(same, field, state)).toBe(same);
  });
});

describe("items after a patch", () => {
  it("an_unchanged_row_belongs_to_its_group_as_it_is_after_a_reorder", () => {
    const dto = mfgView();
    dto.general_class_axioms = [row(99001, []), row(99002, [])];
    dto.general_class_axiom_ids = dto.general_class_axioms.map((r) => r.id);
    const before = arrangeOntology(dto);
    const state = folding();
    flatten(before, state);
    const patch: OntologyPatch = {
      revision: dto.revision + 1,
      doc: dto.doc,
      format: dto.format,
      reorder: dto.reorder,
      ontology_iri: dto.header.ontology_iri,
      version_iri: dto.header.version_iri,
      metrics: dto.header.metrics,
      annotations: dto.header.annotations.map((r) => r.id),
      imports: dto.imports,
      indirect_imports: dto.indirect_imports,
      prefixes: dto.prefixes,
      general_class_axioms: [...dto.general_class_axiom_ids].reverse(),
      documents: dto.documents,
      rows: [],
      source: dto.source,
      cached: dto.cached,
    };
    const after = patchOntology(before, patch);
    const item = flatten(after, state).find((i) => i.key === "r:3:99002");
    if (item?.type !== "entry") throw new Error("no row item");
    const current = group(after, item.group.id);
    expect(item.group).toBe(current);
    // First now: it moves down only.
    expect(orderOf(item.group, item.group.entries.indexOf(item.entry), { type: "Keeps" }, true)).toEqual({ up: false, down: true, reason: null });
  });
});

describe("axioms of chosen documents", () => {
  it("characteristics_of_other_documents_are_left_out_and_counted", () => {
    const dto: EntityView = machineView();
    const assertion = row(99003, []);
    dto.sections.push({ id: "characteristics", title: foreign("Characteristics"), groups: [{ id: "object.functional", title: foreign("Functional"), add: "Characteristic", rows: [assertion], ids: [assertion.id] }] });
    const view = arrangeEntity(dto);
    const all = countRows(view);
    const filtered = onlyDocuments(view, new Set([99]));
    const entry = filtered.sections.find((s) => s.id === "characteristics")?.groups[0].entries[0];
    if (entry?.type !== "characteristics") throw new Error("no characteristics");
    // The group stays with its title and its „+“; the axiom of the other document goes.
    expect(entry.groups[0].title).toEqual(foreign("Functional"));
    expect(entry.groups[0].add).toBe("Characteristic");
    expect(entry.groups[0].rows).toEqual([]);
    expect(countRows(filtered)).toBe(0);
    expect(all).toBeGreaterThan(0);
    // Its own document keeps it.
    const kept = onlyDocuments(view, new Set([assertion.provenance.doc]));
    const same = kept.sections.find((s) => s.id === "characteristics")?.groups[0].entries[0];
    expect(same).toBe(view.sections.find((s) => s.id === "characteristics")?.groups[0].entries[0]);
  });
});

describe("rows whose content is still to come", () => {
  /** Machine with a row of SubClass Of whose content has not come. */
  function waiting(): EntityView {
    const view = machineView();
    const group = view.sections[1].groups[0];
    group.ids = [...group.ids, { doc: 3, key: 77777 }];
    return view;
  }

  function placeholder(view: Arranged) {
    for (const s of view.sections)
      for (const g of s.groups)
        for (const e of g.entries) if (e.type === "row" && e.row.id.key === 77777) return e.row;
    throw new Error("no placeholder");
  }

  it("each_view_has_its_own_placeholders", () => {
    const one = placeholder(arrangeEntity(waiting()));
    const two = placeholder(arrangeEntity(waiting()));
    expect(pending(one)).toBe(true);
    expect(two).not.toBe(one);
  });

  it("a_patch_keeps_the_placeholder_until_its_content_comes", () => {
    const before = arrangeEntity(waiting());
    const first = placeholder(before);
    const again = patchEntity(before, patchOf(machineView(5), []));
    expect(again.rows).toBe(before.rows);
    expect(pending(first)).toBe(true);
  });
});

describe("axiom identity", () => {
  it("axioms_of_any_document_and_key_stay_apart", () => {
    const view = machineView();
    const group = view.sections[1].groups[0];
    const far = { ...group.rows[0], id: { doc: 0, key: 2 ** 32 } };
    const near = { ...group.rows[0], id: { doc: 1, key: 0 } };
    const big = { ...group.rows[0], id: { doc: 2 ** 21, key: 1 } };
    const next = { ...group.rows[0], id: { doc: 2 ** 21, key: 2 } };
    group.rows = [...group.rows, far, near, big, next];
    group.ids = [...group.ids, far.id, near.id, big.id, next.id];
    const arranged = arrangeEntity(view);
    const shown = arranged.sections[1].groups[0].entries.flatMap((e) => (e.type === "row" ? [e.row] : []));
    for (const row of [far, near, big, next]) expect(shown).toContain(row);
  });
});
