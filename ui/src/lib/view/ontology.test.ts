// The polish of the ontology view: the floating bar, the source box, the „+“ on hover of the
// content, new annotations, the columns of annotations, the value type popup, the gap after sections, imports and
// prefixes, and the room below the content.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, mount, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { FieldEditDto, ModelChanged, OntologyView, Row, TaskStatusDto } from "../api/bindings";
import { mfgView, row, shownAt } from "../fixtures";
import ContextPopup from "../popup/ContextPopup.svelte";
import { Hover } from "../popup/hover.svelte";
import IriLine from "../row/IriLine.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { ToolLayout } from "../tools/layout.svelte";
import ProjectTool from "../tools/ProjectTool.svelte";
import { flatten, folding } from "./flatten";
import { arrangeOntology, typeColumn } from "./model";
import ViewTab from "./ViewTab.svelte";
import { cleanUp, emitCore, mountTest, unmountTest, until } from "../../test/helpers";
import { foreign, msg, worded } from "../i18n/i18n.svelte";

let component: ReturnType<typeof mount> | null = null;
let ws: Workspace | null = null;

afterEach(() => cleanUp({ afterUnmount: () => {
  ws?.stop();
  ws = null;
} }));

const COMMENT = "http://www.w3.org/2000/01/rdf-schema#comment";

/** An editable annotation row of the header: `rdfs:comment` with `value` of the type `label` shows. */
function annotationRow(key: number, value: string, label = "@en"): Row {
  const value_type = label === "" ? ({ type: "Plain" } as const) : ({ type: "Language", tag: label.slice(1) } as const);
  return {
    ...row(key, [{ type: "Entity", kind: "AnnotationProperty", iri: COMMENT, text: "rdfs:comment" }]),
    fields: [{ kind: "Annotation", text: value }],
    annotation: {
      property: { type: "Entity", kind: "AnnotationProperty", iri: COMMENT, text: "rdfs:comment" },
      value: {
        text: value,
        value_type,
        type_label: label,
        display: { markdown: false, blocks: [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text: value, bold: false, italic: false }] }] },
      },
    },
  };
}

/** The view of mfg with annotation rows in its header. */
function annotated(): OntologyView {
  const view = mfgView();
  return { ...view, header: { ...view.header, annotations: [annotationRow(5, "About mfg."), annotationRow(6, "Über mfg.", "@de-CH")] } };
}

interface Calls {
  edits: FieldEditDto[];
  links: string[];
}

/** Mounts the ontology tab of mfg; `edit` answers `edit_field` (a thrown object is an error of the core). */
async function mountMfg(view: OntologyView = annotated(), edit?: (edit: FieldEditDto) => unknown, extra?: (cmd: string, args: unknown) => unknown): Promise<Calls> {
  const calls: Calls = { edits: [], links: [] };
  mockIPC(
    (cmd, args) => {
      const answer = extra?.(cmd, args);
      if (answer !== undefined) return answer;
      switch (cmd) {
        case "view_ontology":
          return view;
        case "edit_field": {
          const value = (args as { edit: FieldEditDto }).edit;
          calls.edits.push(value);
          const answer = edit?.(value);
          if (answer !== undefined) return answer;
          return { revision: view.revision, label: foreign(""), effect: false, changed_docs: [], created: [], renamed: [] };
        }
        case "value_types":
          return { revision: view.revision, languages: ["de", "en", "x-unknown"], datatypes: [] };
        case "open_link":
          calls.links.push((args as { href: string }).href);
          return null;
        case "undo_state":
          return { revision: view.revision, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  w.listen();
  w.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  w.current = 3;
  w.openTab({ type: "ontology", doc: 3 });
  const tab = w.tab(w.active);
  if (!tab) throw new Error("no tab");
  component = mountTest(ViewTab, { target: document.body, props: { ws: w, tab } });
  await until(() => document.querySelector('.tr[data-table="imports.direct"]:not(.th)') !== null);
  return calls;
}

/** The event of a change of the head or the prefixes on disk, which names no row. */
function changedOnDisk(revision: number): ModelChanged {
  return {
    revision, label: msg("undo-external-change"), changed_docs: [3], changed_iris: [], headers: [], prefixes: [], texts: [3], saved: [],
    current_ontology: false, current: null, documents_added: [], documents_removed: [], documents_moved: [], undo_forgotten: [3],
    axioms: { added: [], removed: [], replaced: [] }, rerender: true, input: null,
  };
}

function fieldError(message: string, part: "Text" | "Name") {
  return { code: "Field", message, rejection: null, field: { message, range: null, part }, unsaved: null };
}

describe("ontology view polish", () => {
  async function switchWithPrefix(openMenu: boolean) {
    const view = annotated();
    let loading = false;
    const calls = await mountMfg(view, undefined, (cmd, args) => {
      if (cmd === "view_ontology" && (args as { doc: number }).doc === 7) {
        loading = true;
        return new Promise(() => {});
      }
    });
    const tab = ws?.tab(ws.active);
    if (!ws || !tab) throw new Error("no tab");
    ws.know([{ ...view.doc, id: 7, name: "other", path: shownAt("/p/other.ttl") }]);
    if (openMenu) {
      const cell = document.querySelector<HTMLElement>('.cell[data-key="p:bfo"]');
      if (!cell) throw new Error("missing prefix");
      cell.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      await until(() => document.querySelector(".menu-pop") !== null);
    }
    tab.target = { type: "ontology", doc: 7 };
    tab.key = "doc:7";
    await until(() => loading);
    return calls;
  }

  it("a_visible_prefix_cannot_be_renamed_in_the_next_ontology", async () => {
    const calls = await switchWithPrefix(false);
    document.querySelector<HTMLElement>('.cell[data-key="p:bfo"] [aria-label="Edit Prefix Name"]')?.click();
    await tick();
    const box = document.querySelector<HTMLElement>('[contenteditable][aria-label="Prefix Name"]');
    if (box) {
      box.textContent = "renamed:";
      box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      await tick();
    }
    expect(calls.edits).toEqual([]);
  });

  it("a_refused_prefix_draft_ends_with_its_ontology", async () => {
    const view = annotated();
    const other = { ...view, doc: { ...view.doc, id: 7, name: "other", path: shownAt("/p/other.ttl") } };
    const calls = await mountMfg(
      view,
      () => { throw fieldError("Prefix exists already", "Name"); },
      (cmd, args) => (cmd === "view_ontology" && (args as { doc: number }).doc === 7 ? other : undefined),
    );
    const tab = ws?.tab(ws.active);
    if (!ws || !tab) throw new Error("no tab");
    ws.know([other.doc]);
    const box = () => document.querySelector<HTMLElement>('[contenteditable][aria-label="Prefix Name"]');
    document.querySelector<HTMLElement>('.cell[data-key="p:bfo"] [aria-label="Edit Prefix Name"]')?.click();
    await until(() => box() !== null);
    const field = box();
    if (!field) throw new Error("no field");
    field.textContent = "taken:";
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => calls.edits.length === 1);
    await tick();
    expect(box()).not.toBeNull();
    tab.target = { type: "ontology", doc: 7 };
    tab.key = "doc:7";
    await until(() => ws?.documents.get(7) !== undefined && document.querySelector('.cell[data-key="p:bfo"]') !== null);
    await new Promise((resolve) => setTimeout(resolve, 50));
    box()?.dispatchEvent(new FocusEvent("blur"));
    await tick();
    expect(box()).toBeNull();
    expect(calls.edits.filter((e) => "doc" in e.target && e.target.doc === 7)).toEqual([]);
  });

  it("open_prefix_menu_cannot_delete_in_the_next_ontology", async () => {
    const calls = await switchWithPrefix(true);
    const item = [...document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi")].find((b) => b.textContent?.includes("Delete"));
    item?.click();
    await tick();
    expect(calls.edits).toEqual([]);
  });

  it("prefix_button_cannot_delete_in_the_next_ontology", async () => {
    const calls = await switchWithPrefix(false);
    document.querySelector<HTMLButtonElement>('.cell[data-key="p:bfo"] [aria-label="Delete Prefix"]')?.click();
    await tick();
    expect(calls.edits).toEqual([]);
  });

  it("alt_up_cannot_move_a_prefix_in_the_next_ontology_while_it_loads", async () => {
    const view = annotated();
    const moves: unknown[] = [];
    let loading = false;
    await mountMfg(view, undefined, (cmd, args) => {
      if (cmd === "view_ontology" && (args as { doc: number }).doc === 7) {
        loading = true;
        return new Promise(() => {});
      }
      if (cmd === "move_in_text") moves.push(args);
    });
    const tab = ws?.tab(ws.active);
    if (!ws || !tab) throw new Error("no tab");
    ws.know([{ ...view.doc, id: 7, name: "other", path: shownAt("/p/other.ttl") }]);
    const prefix = () => document.querySelector<HTMLElement>('.cell[data-key="p:bfo"]');
    await until(() => prefix() !== null);
    tab.target = { type: "ontology", doc: 7 };
    tab.key = "doc:7";
    await until(() => loading);
    const cell = prefix();
    cell?.focus();
    cell?.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", altKey: true, bubbles: true, cancelable: true }));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(moves).toEqual([]);
  });

  it("compact_empty_imports_and_read_only_groups", () => {
    const source = mfgView();
    source.imports = [];
    source.indirect_imports = [];
    const view = arrangeOntology(source);
    const compact = flatten(view, folding());
    expect(compact.some((it) => it.type === "group" && it.group.id.startsWith("imports."))).toBe(false);
    // An empty section has no caret and does not open; its plus shows the row to add while it is being added.
    expect(compact.find((it) => it.type === "section" && it.id === "imports")).toMatchObject({ foldable: false, open: false });
    expect(compact.some((it) => it.type === "add")).toBe(false);
    const adding = folding();
    adding.adding.add("imports.direct");
    expect(flatten(view, adding).some((it) => it.type === "add" && it.group.id === "imports.direct")).toBe(true);
    expect(flatten(view, folding(), false).filter((it) => it.type === "group" && it.group.id.startsWith("imports."))).toHaveLength(2);
    source.imports = mfgView().imports;
    const indirect = flatten(arrangeOntology(source), folding()).find((it) => it.type === "group" && it.group.id === "imports.indirect");
    expect(indirect).toMatchObject({ foldable: false, open: false });
  });

  it("add_general_class_axiom", async () => {
    const calls = await mountMfg();
    const button = document.querySelector<HTMLButtonElement>('[aria-label="Add General Class Axioms"]');
    expect(button).not.toBeNull();
    button?.click();
    await until(() => document.querySelector('[aria-label="New General Class Axioms"][contenteditable]') !== null);
    const input = document.querySelector<HTMLElement>('[aria-label="New General Class Axioms"][contenteditable]');
    if (!input) throw new Error("no GCA editor");
    input.textContent = "A and B SubClassOf C";
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => calls.edits.length > 0);
    expect(calls.edits[0].target).toEqual({ type: "AddToOntology", doc: 3, group: "GeneralClassAxioms" });
  });
  it("floating_bar_one_line_without_label", () => {
    component = mountTest(IriLine, { target: document.body, props: { label: "Ontology IRI", value: "https://w3id.org/acme/mfg", editable: false, flat: true } });
    flushSync();
    // Above the content the IRI stands alone, on one line; in the list it keeps its label.
    expect(document.querySelector(".iri.flat")).not.toBeNull();
    expect(document.querySelector(".lbl")).toBeNull();
    void unmountTest(component);
    component = mountTest(IriLine, { target: document.body, props: { label: "Ontology IRI", value: "https://w3id.org/acme/mfg", editable: false } });
    flushSync();
    expect(document.querySelector(".lbl")?.textContent).toBe("Ontology IRI");
  });

  it("origin_box_after_version_iri", async () => {
    await mountMfg();
    const ids = document.querySelector(".idg");
    const parts = [...(ids?.children ?? [])].map((c) => c.className.split(" ")[0]);
    expect(parts).toEqual(["iris", "obox"]);
    const labels = [...document.querySelectorAll(".iris .lbl")].map((l) => l.textContent);
    expect(labels).toEqual(["Ontology IRI", "Version IRI"]);
    // No label in the box; its file is no reference of its own.
    const box = document.querySelector(".obox");
    expect(box?.textContent).toContain("Project File");
    expect(box?.textContent).not.toContain("Source");
    expect(box?.querySelector("[data-file]")).toBeNull();
  });

  it("add_button_on_content_hover", async () => {
    await mountMfg();
    const head = () => [...document.querySelectorAll<HTMLElement>(".grp-h")].find((h) => h.textContent?.includes("Annotations"));
    const add = () => head()?.querySelector(".add");
    expect(add()?.classList.contains("show")).toBe(false);
    // Over a row of the group, its „+“ shows.
    document.querySelector('[data-row="r:3:5"]')?.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    flushSync();
    expect(add()?.classList.contains("show")).toBe(true);
    // Over the imports, the imports' „+“.
    document.querySelector('.tr[data-table="imports.direct"]:not(.th)')?.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
    flushSync();
    expect(add()?.classList.contains("show")).toBe(false);
  });

  it("add_row_on_top", () => {
    const view = arrangeOntology(annotated());
    const state = folding();
    state.adding.add("header.annotations");
    const items = flatten(view, state);
    const at = items.findIndex((it) => it.key === "g:header.annotations");
    // The column headings precede the add row, which stays above the existing rows.
    expect(items[at + 1].type).toBe("annotationHead");
    expect(items[at + 2].type).toBe("add");
    expect(items[at + 3].key).toBe("r:3:5");
  });

  it("new_annotation_property_empty_focused", async () => {
    const calls = await mountMfg();
    const head = [...document.querySelectorAll<HTMLElement>(".grp-h")].find((h) => h.textContent?.includes("Annotations"));
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    await until(() => document.querySelector('[aria-label="Annotation Property"][contenteditable]') !== null);
    // The property first, empty, with the focus.
    const property = document.querySelector<HTMLElement>('[aria-label="Annotation Property"][contenteditable]');
    expect(property?.textContent).toBe("");
    expect(document.activeElement).toBe(property);
    // On to the value; an empty value is sent as it is.
    if (property) property.textContent = "rdfs:comment";
    property?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => document.querySelector('[aria-label="Annotation Value"][contenteditable]') !== null);
    document.querySelector('[aria-label="Annotation Value"][contenteditable]')?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => calls.edits.length === 1);
    expect(calls.edits[0].value).toEqual({ type: "Annotation", property: "rdfs:comment", value: "", value_type: { type: "Plain" } });
  });

  it("the_field_of_a_new_import_says_what_it_takes", async () => {
    await mountMfg();
    const head = [...document.querySelectorAll<HTMLElement>(".grp-h")].find((h) => h.textContent?.includes("Direct"));
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    await until(() => document.querySelector('[contenteditable="plaintext-only"]') !== null);
    const label = document.querySelector('[contenteditable="plaintext-only"]')?.getAttribute("aria-label");
    expect(label).toBe("New Import");
  });

  const told = () => ws!.notifications.list.map((n) => worded(n.text));
  /** Opens the row to add of the group `title` and types `texts` into its fields, with Enter between them. */
  async function begin(title: string, ...texts: string[]) {
    await mountMfg();
    const head = [...document.querySelectorAll<HTMLElement>(".grp-h, .sec-h")].find((h) => h.textContent?.includes(title));
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    let last: Element | null = null;
    for (const [at, text] of texts.entries()) {
      await until(() => document.activeElement?.hasAttribute("contenteditable") === true && document.activeElement !== last);
      last = document.activeElement;
      last!.textContent = text;
      if (at < texts.length - 1) last!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    }
  }

  it.each([
    ["Annotations", ["rdfs:comment"], "New Annotation “rdfs:comment” Not Added: No Value"],
    ["Annotations", ["rdfs:comment", ""], "New Annotation “rdfs:comment” Not Added: No Value"],
    ["Prefixes", ["ab"], "New Prefix “ab” Not Added: No Namespace"],
    ["Prefixes", ["ab", ""], "New Prefix “ab” Not Added: No Namespace"],
  ])("a_new_entry_half_typed_is_told_as_its_row_goes: %s %j", async (title, texts, says) => {
    await begin(title, ...texts);
    await unmountTest(component!);
    await until(() => told().length > 0);
    expect(told()).toEqual([says]);
  });

  it.each(["escape", "whole", "empty"])("a_new_entry_given_up_or_whole_is_not_told: %s", async (how) => {
    await begin("Annotations", ...{ escape: ["rdfs:comment", ""], whole: ["rdfs:comment", "a"], empty: [""] }[how]!);
    if (how === "escape") document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await unmountTest(component!);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(told()).toEqual([]);
  });

  it.each([
    ["p:bfo", "Change Name…", "Prefix Name", "bfo:"],
    ["r:3:5", "Change Property…", "Annotation Property", null],
  ])("the_name_and_the_property_are_changed_from_the_menu_of_the_keyboard: %s", async (at, entry, field, text) => {
    await mountMfg();
    const row = document.querySelector<HTMLElement>(`[data-focus="${at}"]`);
    row!.focus();
    row!.dispatchEvent(new KeyboardEvent("keydown", { key: "ContextMenu", bubbles: true, cancelable: true }));
    const entries = () => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
    await until(() => entries().length > 0);
    entries().find((e) => e.textContent?.includes(entry))!.click();
    await until(() => document.activeElement?.getAttribute("aria-label") === field);
    if (text !== null) expect(document.activeElement?.textContent).toBe(text);
  });

  it("each_row_of_the_tree_says_its_place_among_its_siblings", async () => {
    await mountMfg();
    const rows = [...document.querySelectorAll<HTMLElement>('[role="treeitem"]')].map((e) => ["level", "posinset", "setsize"].map((name) => Number(e.getAttribute(`aria-${name}`))));
    expect(rows.length).toBeGreaterThan(5);
    const seen: number[] = [];
    for (const [level, at, of] of rows) {
      seen.length = level + 1;
      expect(at).toBe((seen[level] ?? 0) + 1);
      expect(of).toBeGreaterThanOrEqual(at);
      seen[level] = at;
    }
    const sections = rows.filter(([level]) => level === 1);
    expect(sections.every(([, , of]) => of === sections[0][2])).toBe(true);
  });

  it("escape_in_the_property_of_a_new_annotation_ends_it", async () => {
    await mountMfg();
    const property = () => document.querySelector<HTMLElement>('[aria-label="Annotation Property"][contenteditable]');
    const head = [...document.querySelectorAll<HTMLElement>(".grp-h")].find((h) => h.textContent?.includes("Annotations"));
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    await until(() => property() !== null);
    property()?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    for (let i = 0; i < 5; i++) await tick();
    expect(property()).toBeNull();
  });

  it("another_field_takes_the_focus_from_a_new_annotation", async () => {
    await mountMfg();
    const property = () => document.querySelector<HTMLElement>('[aria-label="Annotation Property"][contenteditable]');
    const head = [...document.querySelectorAll<HTMLElement>(".grp-h")].find((h) => h.textContent?.includes("Annotations"));
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    await until(() => property() !== null);
    const other = document.body.appendChild(document.createElement("input"));
    other.focus();
    for (let i = 0; i < 5; i++) await tick();
    const focused = document.activeElement;
    other.remove();
    expect(focused === other).toBe(true);
  });

  it("annotation_columns_property_type_value", async () => {
    await mountMfg();
    const annb = document.querySelector('[data-row="r:3:5"] .annb');
    expect([...(annb?.children ?? [])].map((c) => c.className.split(" ")[0])).toEqual(["pcell", "tcell", "vv"]);
    // The type column as wide as the widest pill of the group: „@de-CH“.
    const group = arrangeOntology(annotated())
      .sections.flatMap((s) => s.groups)
      .find((g) => g.id === "header.annotations");
    const width = group ? typeColumn(group) : null;
    expect(width).toBe(Math.ceil(6 * 6.6) + 12);
    const cell = document.querySelector<HTMLElement>('[data-row="r:3:5"]')?.closest<HTMLElement>(".cell");
    expect(cell?.style.getPropertyValue("--type-w")).toBe(`${width}px`);
  });

  it("no_provenance_in_header_tables", async () => {
    await mountMfg();
    // Ontology annotations and general class axioms belong to the document of the view.
    expect(document.querySelector('[data-row="r:3:5"] .ont')).toBeNull();
    expect(document.querySelector('[data-row="r:3:247"]')).not.toBeNull();
    expect(document.querySelector('[data-row="r:3:247"] .ont')).toBeNull();
  });

  it("value_type_change_while_error", async () => {
    await mountMfg(annotated(), (edit) => {
      if (edit.value.type === "Annotation" && edit.value.value_type?.type === "Iri") throw fieldError("`About mfg.` is no valid IRI", "Text");
      return undefined;
    });
    const tag = () => document.querySelector<HTMLButtonElement>('[data-row="r:3:5"] .tag');
    const choose = async (name: string) => {
      tag()?.click();
      await until(() => document.querySelector("[aria-label='Value Type']") !== null);
      [...document.querySelectorAll<HTMLButtonElement>(".seg button")].find((b) => b.textContent === name)?.click();
      await tick();
    };
    await choose("IRI");
    await until(() => document.querySelector('[data-row="r:3:5"] .fb.ed.err') !== null);
    expect(tag()?.textContent).toBe("IRI");
    // Another type while the error shows: it takes, the error goes.
    await choose("None");
    await until(() => tag()?.textContent === "none");
    expect(document.querySelector('[data-row="r:3:5"] .fb.ed.err')).toBeNull();
  });

  it("languages_without_at_with_name", async () => {
    await mountMfg();
    document.querySelector<HTMLButtonElement>('[data-row="r:3:5"] .tag')?.click();
    await until(() => document.querySelectorAll("[aria-label='Value Type'] .topt").length === 3);
    const options = [...document.querySelectorAll<HTMLElement>("[aria-label='Value Type'] .topt")];
    expect(options.map((o) => o.firstChild?.textContent)).toEqual(["de", "en", "x-unknown"]);
    expect(options.map((o) => o.querySelector(".lname")?.textContent)).toEqual(["German", "English", ""]);
    // A list follows the segments: room beneath them.
    expect(document.querySelector(".seg")?.classList.contains("over")).toBe(true);
  });

  it("section_gap_folds", () => {
    const view = arrangeOntology(annotated());
    const state = folding();
    const keys = flatten(view, state).map((it) => it.key);
    // A gap after every section but the last, inside it.
    const header = keys.indexOf("sg:header");
    expect(header).toBeGreaterThan(keys.indexOf("g:header.metrics"));
    expect(keys[header + 1]).toBe("s:imports");
    expect(keys.at(-1)).not.toMatch(/^sg:/);
    // A folded group keeps it; a folded section takes it along.
    state.collapsed.add("header.metrics");
    expect(flatten(view, state).map((it) => it.key)).toContain("sg:header");
    state.collapsed.add("header");
    expect(flatten(view, state).map((it) => it.key)).not.toContain("sg:header");
  });

  it("import_source_pills_link", async () => {
    const view = mfgView();
    const web = {
      ...view.imports[0],
      row: row(2, []),
      iri: "https://example.org/web",
      resolved: null,
      source: { type: "Web" as const, file: shownAt("/c/web.ttl"), iri: "https://mapped.example/v2", address: "https://mapped.example/web" },
    };
    web.info = { ...web.info, cached: { checked_ms: Date.now() - 3 * 86_400_000, stale: false }, path: "/c/web.ttl" };
    const unresolved = {
      ...view.imports[0],
      row: row(8, []),
      iri: "https://example.org/gone",
      resolved: null,
      source: { type: "Unresolved" as const, catalog: null },
    };
    unresolved.info = { ...unresolved.info, reason: foreign("Offline and not in the cache"), path: null };
    const refreshed: unknown[] = [];
    const calls = await mountMfg({ ...view, imports: [...view.imports, web, unresolved] }, undefined, (cmd, args) => {
      if (cmd !== "refresh_import") return undefined;
      refreshed.push(args);
      return view.revision;
    });
    const rows = [...document.querySelectorAll<HTMLElement>('.tr[data-table="imports.direct"]:not(.th)')];
    // Web: a link to the browser; cached, in the text font, with Refresh.
    const pill = rows[1].querySelector<HTMLButtonElement>("button.chip.link");
    expect(pill?.textContent).toBe("Web");
    pill?.click();
    await until(() => calls.links.length === 1);
    expect(calls.links).toEqual(["https://example.org/web"]);
    expect(rows[1].querySelector(".from .cached")?.textContent).toBe("Cached 3 Days Ago");
    expect(rows[1].querySelector(".from .mono")).toBeNull();
    // Refresh names the address fetched: a catalog sends the import there.
    rows[1].querySelector<HTMLButtonElement>('button[aria-label="Refresh https://example.org/web"]')?.click();
    await until(() => refreshed.length === 1);
    expect(refreshed).toEqual([{ address: "https://mapped.example/web" }]);
    // A file in monospace; an unresolved import without a catalog entry is no link, its reason in the text font.
    expect(rows[0].querySelector(".from .mono")?.textContent).toBe("imports/bfo-2020.owl");
    expect(rows[2].querySelector("button.chip")).toBeNull();
    expect(rows[2].querySelector(".from .why")?.textContent).toBe("Offline and not in the cache");
  });

  it("a_view_says_when_the_servers_of_its_imports_were_not_reached", async () => {
    const first = mfgView();
    const source = { type: "Web" as const, file: shownAt("/c/web.ttl"), iri: "https://e/web", address: "https://e/web" };
    const copy = { checked_ms: Date.now() - 3 * 86_400_000, stale: false };
    const of = (cached: typeof copy) => ({ ...first, source, cached, imports: [{ ...first.imports[0], source, info: { ...first.imports[0].info, cached } }] });
    let view = of(copy);
    await mountMfg(view, undefined, (cmd) => (cmd === "view_ontology" ? view : undefined));
    const cached = () => document.querySelector<HTMLElement>(".from .cached");
    const origin = () => document.querySelector(".obox")?.textContent;
    expect(cached()?.textContent).toBe("Cached 3 Days Ago");
    expect(origin()).toContain("From the Web, Cached 3 Days Ago");
    view = of({ ...copy, stale: true });
    await emitCore("ImportsAsked", { revision: first.revision });
    await until(() => cached()?.textContent === "Cached 3 Days Ago, Possibly Out of Date");
    expect(cached()?.parentElement?.title).toContain("Possibly Out of Date");
    expect(origin()).toContain("Cached 3 Days Ago, Possibly Out of Date");
    // A server that confirmed the copy makes it as young as the answer.
    view = of({ checked_ms: Date.now(), stale: false });
    await emitCore("ImportsAsked", { revision: first.revision });
    await until(() => cached()?.textContent === "Cached Just Now");
  });

  it("a_web_ontology_being_fetched_turns_everywhere", async () => {
    const address = "https://mapped.example/web";
    const view = mfgView();
    const source = { type: "Web" as const, file: shownAt("/c/web.ttl"), iri: "https://mapped.example/v2", address };
    const web = { ...view.imports[0], row: row(2, []), iri: "https://example.org/web", resolved: null, source, info: { ...view.imports[0].info, cached: { checked_ms: Date.now() - 86_400_000, stale: false }, path: "/c/web.ttl" } };
    let load!: () => void;
    const loaded = new Promise<number>((done) => (load = () => done(view.revision)));
    let asked = 0;
    await mountMfg({ ...view, imports: [web] }, undefined, (cmd) => {
      if (cmd === "refresh_import") return asked++, loaded;
      if (cmd === "project_files") return { revision: view.revision, folder: "", entries: [] };
      if (cmd === "project_external") return { revision: view.revision, files: [], web: [{ name: address, path: "/c/web.ttl", doc: 6, iri: "https://mapped.example/v2", via: null, cached: { checked_ms: Date.now() - 86_400_000, stale: false }, address }] };
      if (cmd === "view_import_paths") return { revision: view.revision, iri: web.iri, doc: null, source, info: web.info, paths: [], cycle: false };
      return undefined;
    });
    const w = ws!;
    mountTest(ProjectTool, { target: document.body, props: { ws: w, layout: new ToolLayout() } });
    const hover = new Hover(() => {});
    mountTest(ContextPopup, { target: document.body, props: { hover, ws: w, revision: view.revision, tagClass: () => "" } });
    hover.showAt(document.body, { type: "import", doc: 3, iri: web.iri });
    await until(() => document.querySelector('[data-tool="project"] .tchev') !== null);
    [...document.querySelectorAll<HTMLElement>('[data-tool="project"] .tchev')].at(-1)?.click();
    const button = (area: string) => document.querySelector<HTMLButtonElement>(`${area} button.refresh`);
    const AREAS = ['.tr[data-table="imports.direct"]', '[data-tool="project"]', ".gpop"];
    await until(() => AREAS.every((area) => button(area) !== null));
    const turning = () => AREAS.map((area) => ({ turns: button(area)?.classList.contains("turning"), off: button(area)?.disabled }));
    const all = (going: boolean) => AREAS.map(() => ({ turns: going, off: going }));
    expect(turning()).toEqual(all(false));
    // Another window or the core itself fetches it.
    const status: TaskStatusDto = { id: 9, parent: 8, title: foreign("Refresh"), kind: "Load", priority: "Medium", cancellable: true, state: "Running", progress: null, step: null, eta_ms: null, docs: [], fetches: address };
    await emitCore("TaskProgress", { type: "Queued", status });
    await until(() => button(AREAS[0])?.disabled === true);
    expect(turning()).toEqual(all(true));
    // It ends, cancelled or not.
    await emitCore("TaskProgress", { type: "Finished", id: 9, end: { type: "Cancelled" } });
    await until(() => button(AREAS[0])?.disabled === false);
    expect(turning()).toEqual(all(false));
    // Asked for in one place of this window: until it is loaded.
    button(AREAS[1])?.click();
    await until(() => button(AREAS[0])?.disabled === true);
    expect(turning()).toEqual(all(true));
    button(AREAS[2])?.click();
    load();
    await until(() => button(AREAS[0])?.disabled === false);
    expect(turning()).toEqual(all(false));
    expect(asked).toBe(1);
  });

  it("via_leads_to_via", async () => {
    await mountMfg();
    const via = document.querySelector('.tr[data-table="imports.indirect"]:not(.th) .via');
    // „via b“ leads to b, „+1“ shows the paths.
    expect(via?.querySelector(".ref[data-href]")?.getAttribute("data-href")).toBe("http://example.org/b");
    expect(via?.querySelector(".more")?.getAttribute("data-import")).toBe("http://example.org/c");
    expect(via?.hasAttribute("data-import")).toBe(false);
  });

  it("prefix_draft_keeps_name", async () => {
    const calls = await mountMfg(annotated(), (edit) => {
      if (edit.target.type === "Prefix" && edit.value.type === "Prefix" && edit.value.name === "bfo")
        throw fieldError("Prefix `bfo:` already exists; edit its row", "Name");
      return undefined;
    });
    const head = [...document.querySelectorAll<HTMLElement>(".grp-h, .sec-h")].find((h) => h.textContent?.includes("Prefixes"));
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    await until(() => document.querySelector('[aria-label="Prefix Name"][contenteditable]') !== null);
    const name = document.querySelector<HTMLElement>('[aria-label="Prefix Name"][contenteditable]');
    if (name) name.textContent = "bfo";
    name?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => document.querySelector('[aria-label="Prefix Namespace"][contenteditable]') !== null);
    // The name stays while the namespace is typed.
    expect(document.querySelector('.tr.add [aria-label="Edit Prefix Name"]')?.textContent).toBe("bfo");
    const namespace = document.querySelector<HTMLElement>('[aria-label="Prefix Namespace"][contenteditable]');
    if (namespace) namespace.textContent = "http://bla.example/";
    namespace?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => calls.edits.length === 1);
    // A name the core refuses opens the name again with its error.
    await until(() => document.querySelector('[aria-label="Prefix Name"][contenteditable].err') !== null);
    // With another name the namespace is still there, and goes out with it.
    const again = document.querySelector<HTMLElement>('[aria-label="Prefix Name"][contenteditable]');
    if (again) again.textContent = "bla";
    again?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => document.querySelector('[aria-label="Prefix Namespace"][contenteditable]') !== null);
    const kept = document.querySelector<HTMLElement>('[aria-label="Prefix Namespace"][contenteditable]');
    expect(kept?.textContent).toBe("http://bla.example/");
    kept?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => calls.edits.length === 2);
    expect(calls.edits[1].value).toEqual({ type: "Prefix", name: "bla", namespace: "http://bla.example/" });
    await until(() => document.querySelector(".tr.add") === null);
  });

  it("what_is_typed_for_a_prefix_goes_to_it_under_its_new_name", async () => {
    const answers: (() => void)[] = [];
    const calls = await mountMfg(annotated(), (edit) => {
      const { target, value } = edit;
      const renamed = target.type === "Prefix" && value.type === "Prefix" && target.name && value.name ? [{ before: target.name, after: value.name }] : [];
      const revision = 4 + calls.edits.length;
      return new Promise((resolve) => answers.push(() => resolve({ revision, label: foreign(""), effect: true, changed_docs: [3], created: [], renamed })));
    });
    const open = async (part: string) => {
      document.querySelector<HTMLElement>(`.cell[data-key="p:bfo"] [aria-label="Edit Prefix ${part}"]`)?.click();
      await until(() => document.querySelector(`[contenteditable][aria-label="Prefix ${part}"]`) !== null);
      return document.querySelector<HTMLElement>("[contenteditable]")!;
    };
    const box = await open("Name");
    box.textContent = "b:";
    box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => calls.edits.length === 1);
    box.textContent = "bf:";
    // The namespace takes the field before either is answered.
    const namespace = await open("Namespace");
    namespace.textContent = "http://bfo.example/";
    namespace.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    answers[0]();
    await until(() => calls.edits.length === 2);
    answers[1]();
    await until(() => calls.edits.length === 3);
    answers[2]();
    const sent = calls.edits.map(({ target, value }) => [target.type === "Prefix" && target.name, value]);
    expect(sent[0]).toEqual(["bfo", { type: "Prefix", name: "b", namespace: null }]);
    // Each under the name the prefix has by then, and neither brings the part of the other as the view still shows it.
    expect(sent.slice(1).map(([, value]) => value)).toEqual(
      expect.arrayContaining([
        { type: "Prefix", name: "bf", namespace: null },
        { type: "Prefix", name: null, namespace: "http://bfo.example/" },
      ]),
    );
    expect(sent[1][0]).toBe("b");
    expect(["b", "bf"]).toContain(sent[2][0]);
    expect(sent[2][0]).toBe((sent[1][1] as { name: string | null }).name ?? "b");
  });

  /** Opens the row to add of the group `title` and gives its fields `texts`, each with Enter. The core takes the last
   *  one, which makes the view `after`. */
  async function add(title: string, texts: string[], after: OntologyView) {
    let view = annotated();
    await mountMfg(view, undefined, (cmd) => {
      if (cmd === "view_ontology") return view;
      if (cmd !== "edit_field") return undefined;
      view = after;
      void emitCore("ModelChanged", { ...changedOnDisk(after.revision), label: foreign("Add"), undo_forgotten: [] });
      return { revision: after.revision, label: foreign(""), effect: true, changed_docs: [3], created: [], renamed: [] };
    });
    const head = [...document.querySelectorAll<HTMLElement>(".grp-h, .sec-h")].find((h) => h.textContent?.includes(title));
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    let last: Element | null = null;
    for (const text of texts) {
      await until(() => document.activeElement?.hasAttribute("contenteditable") === true && document.activeElement !== last);
      last = document.activeElement;
      last!.textContent = text;
      last!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    }
    await until(() => document.querySelector("[contenteditable]") === null);
    await until(() => document.activeElement !== document.body);
  }

  it("a_new_prefix_has_the_focus_once_it_is_there", async () => {
    const view = { ...annotated(), revision: 5 };
    view.prefixes = [{ name: "ab", namespace: "http://ab.example/", usages: 0, built_in: false }, ...view.prefixes];
    await add("Prefixes", ["ab", "http://ab.example/"], view);
    expect(document.activeElement?.getAttribute("data-focus")).toBe("p:ab");
  });

  it("a_new_import_has_the_focus_once_it_is_there", async () => {
    const view = { ...annotated(), revision: 5 };
    const [first] = view.imports;
    view.imports = [...view.imports, { ...first, iri: "http://example.org/new", row: { ...first.row, id: { doc: 3, key: 902 } } }];
    await add("Direct", ["http://example.org/new"], view);
    expect(document.activeElement?.getAttribute("data-focus")).toBe("i:3:902");
  });

  const prefixes = '.tr[data-table="prefixes"]';
  const direct = '.tr[data-table="imports.direct"]';
  const withoutBfo = (view: OntologyView) => ({ ...view, prefixes: view.prefixes.filter((prefix) => prefix.name !== "bfo") });
  const VERSION = "http://example.org/version/typed-over";
  /** The button for a new prefix. */
  const adder = () =>
    [...document.querySelectorAll<HTMLElement>(".sec-h .add")].find((button) => button.closest(".sec-h")?.textContent?.includes("Prefixes"));
  it.each<[string, string, (view: OntologyView) => OntologyView, "ModelChanged" | "NamesChanged", (() => boolean)?]>([
    ["name_of_a_prefix", `${prefixes}[aria-label="Prefix bfo:"] [aria-label="Edit Prefix Name"]`, withoutBfo, "ModelChanged"],
    ["namespace_of_a_prefix", `${prefixes}[aria-label="Prefix bfo:"] [aria-label="Edit Prefix Namespace"]`, withoutBfo, "ModelChanged"],
    ["prefix_whose_view_comes_before_the_change_is_told", `${prefixes}[aria-label="Prefix bfo:"] [aria-label="Edit Prefix Name"]`, withoutBfo, "NamesChanged"],
    ["new_prefix_of_an_ontology_that_became_read_only", ".sec-h .add", (view) => ({ ...view, doc: { ...view.doc, editable: false } }), "ModelChanged", () => adder() === undefined],
    ["version_iri", '[aria-label="Edit Version IRI"]', (view) => ({ ...view, header: { ...view.header, version_iri: null } }), "ModelChanged", () => !document.body.textContent?.includes(VERSION)],
    ["import_whose_view_comes_before_the_change_is_told", `${direct}:not(.th) [aria-label="Edit Import"]`, (view) => ({ ...view, imports: [] }), "NamesChanged"],
  ])("a_text_being_typed_stays_when_its_field_goes_on_disk: %s", async (_name, field, after, told, gone = () => document.querySelector(field) === null) => {
    const first = annotated();
    first.header = { ...first.header, version_iri: VERSION };
    const [imp] = first.imports;
    first.imports = [{ ...imp, row: { ...imp.row, fields: [{ kind: "Iri", text: imp.iri }] } }];
    let view = first;
    await mountMfg(view, undefined, (cmd) => (cmd === "view_ontology" ? view : undefined));
    expect(gone()).toBe(false);
    (field === ".sec-h .add" ? adder() : document.querySelector<HTMLElement>(field))!.click();
    await until(() => document.activeElement?.hasAttribute("contenteditable") === true);
    const typed = () => document.querySelector("[contenteditable]")?.textContent;
    document.activeElement!.textContent = "typed";

    view = { ...after(first), revision: 5 };
    if (told === "NamesChanged") await emitCore("NamesChanged", { revision: 5 });
    else await emitCore("ModelChanged", changedOnDisk(5));
    await new Promise((done) => setTimeout(done, 20));
    expect(typed()).toBe("typed");
    expect(document.querySelector(".edhint")?.textContent).toMatch(/^\s*Changed (on Disk|elsewhere)/);

    // Escape takes what the file says.
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await until(() => document.querySelector("[contenteditable]") === null);
    await until(gone);
  });

  it("escape_in_a_new_prefix_leaves_the_focus_in_the_view", async () => {
    await mountMfg();
    const head = [...document.querySelectorAll<HTMLElement>(".grp-h, .sec-h")].find((h) => h.textContent?.includes("Prefixes"));
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    await until(() => document.activeElement?.hasAttribute("contenteditable") === true);
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await until(() => document.querySelector(".tr.add") === null);
    await until(() => document.activeElement !== document.body);
    expect(document.activeElement?.getAttribute("data-focus")).toMatch(/^p:/);
    // Again, the row opens at its field.
    head?.querySelector<HTMLButtonElement>(".add")?.click();
    await until(() => document.activeElement?.hasAttribute("contenteditable") === true);
  });

  it("list_tail_room", async () => {
    await mountMfg();
    // Room below the content to scroll past its end.
    expect(document.querySelector(".viewport > .tail")).not.toBeNull();
  });
});
