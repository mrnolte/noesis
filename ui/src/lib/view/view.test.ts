import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { EntityView, FieldEditDto, ModelChanged, NestedAnnotation, Row, TaskStatusDto } from "../api/bindings";
import { newer } from "../api/core";
import { entity, expr, machineView, mfgView, patchOf, row, shownAt, withIds } from "../fixtures";
import { Workspace } from "../shell/workspace.svelte";
import { folding as freshFolding, type Item } from "./flatten";
import ViewTab from "./ViewTab.svelte";
import { arrangeEntity, arrangeOntology, rowsOf } from "./model";
import { ViewKeys } from "./keys.svelte";
import { RowMoves } from "./rowmove.svelte";
import { ViewState } from "./state.svelte";
import { runMenu, type MenuHost } from "./targets";
import { cleanUp, emitCore, mountTest, pressAt, stubClipboard, unmountTest, until, windowKeys } from "../../test/helpers";
import { foreign, msg, worded } from "../i18n/i18n.svelte";
import { icons } from "../icons";

const MACHINE = "https://w3id.org/acme/mfg#Machine";

let ws: Workspace | null = null;
/** The view `mountMachine` mounted. */
let shown: Parameters<typeof unmountTest>[0] | null = null;
const restore: (() => void)[] = [];

afterEach(async () => {
  for (const undo of restore.splice(0).reverse()) undo();
  await cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  });
});

function stub(target: object, name: string, descriptor: PropertyDescriptor) {
  const old = Object.getOwnPropertyDescriptor(target, name);
  Object.defineProperty(target, name, { configurable: true, ...descriptor });
  restore.push(() => {
    if (old) Object.defineProperty(target, name, old);
    else delete (target as Record<string, unknown>)[name];
  });
}

/** Animations on (jsdom cannot animate, so `motion()` is 0 otherwise); `reduce` as the system asks. */
function motionOn(reduce = false) {
  stub(Element.prototype, "animate", { value: () => ({}) });
  stub(window, "matchMedia", { value: (query: string) => ({ matches: reduce && query.includes("reduce"), media: query }) });
}

function sleep(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/** The title button of section `id`. */
function sectionButton(id: string): HTMLButtonElement | null {
  return document.querySelector<HTMLButtonElement>(`[data-key="s:${id}"] .sec-t`);
}

/** Whether any item of the list is moved or cut off by a fold. */
function folding(): boolean {
  return [...document.querySelectorAll<HTMLElement>(".item")].some((n) => n.style.transform !== "" || n.style.clipPath !== "");
}

interface Calls {
  names: string[];
  edits: FieldEditDto[];
}

/** Mounts the entity tab of Machine with `answer` for the core's commands. */
async function mountMachine(views: { current: EntityView }, extra?: (cmd: string, args: unknown) => unknown): Promise<Calls> {
  const calls: Calls = { names: [], edits: [] };
  mockIPC(
    (cmd, args) => {
      calls.names.push(cmd);
      const fromExtra = extra?.(cmd, args);
      if (fromExtra !== undefined) return fromExtra;
      switch (cmd) {
        case "view_entity":
          return views.current;
        case "view_entity_patch": {
          const ids = (args as { ids: { doc: number; key: number }[] }).ids;
          return patchOf(views.current, ids);
        }
        case "edit_field":
          calls.edits.push((args as { edit: FieldEditDto }).edit);
          return { revision: views.current.revision, label: foreign(""), effect: false, changed_docs: [], created: [], renamed: [] };
        case "undo_state":
          return { revision: views.current.revision, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  ws = new Workspace();
  ws.listen();
  ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  ws.current = 3;
  ws.openTab({ type: "entity", iri: MACHINE });
  const tab = ws.tab(ws.active);
  if (!tab) throw new Error("no tab");
  shown = mountTest(ViewTab, { target: document.body, props: { ws, tab } });
  await until(() => document.querySelector('[data-row="r:3:86"]') !== null);
  return calls;
}

function changed(revision: number, replaced: { doc: number; key: number }[]): ModelChanged {
  return {
    revision,
    label: foreign("Edit"),
    changed_docs: [3],
    changed_iris: [],
    headers: [],
    prefixes: [],
    texts: [3],
    saved: [],
    current_ontology: false,
    current: null,
    documents_added: [],
    documents_removed: [],
    documents_moved: [],
    undo_forgotten: [],
    axioms: { added: [], removed: [], replaced },
    rerender: false,
    input: null,
  };
}

/** The event of a file changed on disk: rows removed and added, the undo steps of the document gone. */
function external(revision: number, removed: { doc: number; key: number }[], added: { doc: number; key: number }[]): ModelChanged {
  return {
    ...changed(revision, []),
    label: msg("undo-external-change"),
    undo_forgotten: [3],
    axioms: { added, removed, replaced: [] },
  };
}

/** `view` with row `key` of SubClass Of replaced by `next`. */
function withRow(view: EntityView, key: number, next: Row): EntityView {
  return withIds({
    ...view,
    sections: view.sections.map((s) => ({
      ...s,
      groups: s.groups.map((g) => ({ ...g, rows: g.rows.map((r) => (r.id.key === key ? next : r)) })),
    })),
  });
}

function field(key: string): HTMLElement {
  const node = document.querySelector<HTMLElement>(`[data-row="${key}"] .axb .fb`);
  if (!node) throw new Error(`no field in ${key}`);
  return node;
}

function editor(): HTMLElement {
  const node = document.querySelector<HTMLElement>('[contenteditable="plaintext-only"]');
  if (!node) throw new Error("not editing");
  return node;
}

function key(target: Element, name: string) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
}

function machineState(view: EntityView) {
  ws = new Workspace();
  ws.openTab({ type: "entity", iri: MACHINE });
  const tab = ws.tab(ws.active);
  if (!tab) throw new Error("no tab");
  const state = new ViewState(ws, () => tab);
  restore.push(state.dispose);
  state.view = arrangeEntity(view);
  state.shown = tab.key;
  return state;
}

describe("entity tab", () => {
  it("declaration_tags_request_their_missing_rows", async () => {
    const view = machineView();
    const declarations = view.sections[0].groups[0];
    const rows = Array.from({ length: 1001 }, (_, i) => row(1, [], true, i + 10));
    declarations.ids = rows.map((r) => r.id);
    declarations.rows = rows.slice(0, 100);
    view.documents.push(...rows.map((r) => ({ ...view.documents[1], id: r.id.doc, name: String(r.id.doc), path: shownAt(`/p/${r.id.doc}.ttl`) })));
    const requested: Row["id"][] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "view_rows") return null;
      requested.push(...(args as { ids: Row["id"][] }).ids);
      return { revision: view.revision, rows: rows.slice(100) };
    });
    const state = machineState(view);
    expect(state.indexOf("d")).toBeGreaterThan(0);
    state.fill(0, state.items.length);
    await tick();
    expect(requested).toContainEqual(rows[100].id);
  });

  it("closure_filter_excludes_pending_rows_of_a_known_outside_document", () => {
    const view = machineView();
    const group = view.sections[1].groups[1];
    const outside = row(701, [], false, 9);
    outside.provenance.outside = true;
    view.documents.push({ ...view.documents[0], id: 9 });
    view.outside.push(9);
    group.rows.push(outside);
    group.ids.push(outside.id, { doc: 9, key: 702 });
    const state = machineState(view);
    state.ws.setTabScope(state.current.id, { mode: "Closure", chosen: [] });
    expect(state.hidden).toBe(2);
  });

  function switchedOntology() {
    const dto = mfgView();
    ws = new Workspace();
    ws.know([dto.doc, { ...dto.doc, id: 7, name: "other", path: shownAt("/p/other.ttl") }]);
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    const state = new ViewState(ws, () => tab);
    restore.push(state.dispose);
    state.view = arrangeOntology(dto);
    state.shown = tab.key;
    expect(state.items.some((i) => i.key === "p:bfo")).toBe(true);
    tab.target = { type: "ontology", doc: 7 };
    tab.key = "doc:7";
    expect(state.target).toEqual({ type: "ontology", doc: 7 });
    return state;
  }

  it("switching_ontologies_blocks_deleting_previous_prefixes", () => {
    const state = switchedOntology();
    const calls: unknown[] = [];
    const keys = new ViewKeys(state, {
      run: async (_, commands) => (calls.push(...commands), true),
      openMenu() {}, toggleFold() {}, keyContexts: () => [],
    });
    state.selection.all(["p:", "p:bfo"]);
    keys.deleteSelected();
    expect(calls).toEqual([]);
  });

  it("switching_ontologies_blocks_moves_of_previous_prefixes", async () => {
    const calls: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "move_in_text") calls.push(args);
      return null;
    });
    const state = switchedOntology();
    const keys = new ViewKeys(state, { run: async () => true, openMenu() {}, toggleFold() {}, keyContexts: () => [] });
    const moves = new RowMoves(state, keys, () => {});
    moves.moveRow("p:bfo", -1);
    await tick();
    expect(calls).toEqual([]);
  });

  it("out_of_order_patches_keep_both_replacements", async () => {
    const first = expr(row(86, [entity("Gear", "https://w3id.org/acme/mfg#Gear")]));
    const second = expr(row(187, [entity("Motor", "https://w3id.org/acme/mfg#Motor")]));
    const five = withRow(machineView(5), 86, first);
    const six = withRow({ ...five, revision: 6 }, 187, second);
    let release!: () => void;
    const delayed = new Promise<void>((resolve) => (release = resolve));
    mockIPC(async (cmd, args) => {
      if (cmd === "view_entity") return six;
      if (cmd !== "view_entity_patch") return null;
      const { ids } = args as { ids: Row["id"][] };
      if (ids.length === 1 && ids[0].key === 86) {
        await delayed;
        return patchOf(five, ids);
      }
      return patchOf(six, ids);
    });
    const state = machineState(machineView());
    const earlier = state.patch(changed(5, [first.id]), performance.now());
    const later = state.patch(changed(6, [second.id]), performance.now());
    await sleep(0);
    release();
    await Promise.all([earlier, later]);
    expect(state.view?.revision).toBe(6);
    expect(state.view?.rows.get("3:187")).toEqual(second);
    expect(state.view?.rows.get("3:86")).toEqual(first);
  });

  it("the_last_of_two_changes_of_a_row_stays_whatever_the_order_of_the_answers", async () => {
    const first = expr(row(86, [entity("Gear", "https://w3id.org/acme/mfg#Gear")]));
    const second = expr(row(86, [entity("Motor", "https://w3id.org/acme/mfg#Motor")]));
    const views = [withRow(machineView(5), 86, first), withRow(machineView(6), 86, second)];
    const answers: ((view: EntityView) => void)[] = [];
    mockIPC((cmd, args) =>
      cmd === "view_entity_patch" ? new Promise((resolve) => answers.push((view) => resolve(patchOf(view, (args as { ids: Row["id"][] }).ids)))) : null,
    );
    const state = machineState(machineView());
    const patches = [state.patch(changed(5, [first.id]), 0), state.patch(changed(6, [first.id]), 0)];
    answers[1](views[1]);
    answers[0](views[0]);
    await Promise.all(patches);
    expect(state.view?.revision).toBe(6);
    expect(state.view?.rows.get("3:86")).toEqual(second);
  });

  it("an_answer_beyond_the_changes_told_waits_for_them_or_loads_anew", async () => {
    const gear = expr(row(86, [entity("Gear", "https://w3id.org/acme/mfg#Gear")]));
    const now = withRow(machineView(6), 86, gear);
    let loads = 0;
    mockIPC((cmd, args) => {
      if (cmd === "view_entity") return loads++, now;
      // The core is at 6 already; the event of 6, which replaced row 86, is not here.
      if (cmd === "view_entity_patch") return patchOf(now, (args as { ids: Row["id"][] }).ids);
      return null;
    });
    const state = machineState(machineView());
    await state.patch(changed(5, [{ doc: 3, key: 187 }]), 0);
    expect(state.view?.revision).toBe(4);
    expect(loads).toBe(0);
    // It never comes: the view loads anew.
    await until(() => state.view?.revision === 6);
    expect(loads).toBe(1);
    expect(state.view?.rows.get("3:86")).toEqual(gear);
  });

  it("an_answer_without_the_rows_of_a_change_told_since_is_left_to_the_next_one", async () => {
    const first = expr(row(86, [entity("Gear", "https://w3id.org/acme/mfg#Gear")]));
    const second = expr(row(187, [entity("Motor", "https://w3id.org/acme/mfg#Motor")]));
    const six = withRow(withRow(machineView(6), 86, first), 187, second);
    const answers: (() => void)[] = [];
    mockIPC((cmd, args) =>
      cmd === "view_entity_patch" ? new Promise((resolve) => answers.push(() => resolve(patchOf(six, (args as { ids: Row["id"][] }).ids)))) : null,
    );
    const state = machineState(machineView());
    const earlier = state.patch(changed(5, [first.id]), 0);
    const later = state.patch(changed(6, [second.id]), 0);
    // Asked for 5, read at 6: its row 187 would be the old one under the new revision.
    answers[0]();
    await earlier;
    expect(state.view?.revision).toBe(4);
    answers[1]();
    await later;
    expect(state.view?.revision).toBe(6);
    expect(state.view?.rows.get("3:86")).toEqual(first);
    expect(state.view?.rows.get("3:187")).toEqual(second);
  });

  it("a_deleted_row_stays_away_until_the_view_has_its_deletion", async () => {
    const without = (view: EntityView, ...keys: number[]) =>
      withIds({ ...view, sections: view.sections.map((s) => ({ ...s, groups: s.groups.map((g) => ({ ...g, rows: g.rows.filter((r) => !keys.includes(r.id.key)) })) })) });
    const six = without(machineView(6), 86, 187);
    const answers: (() => void)[] = [];
    mockIPC((cmd, args) =>
      cmd === "view_entity_patch" ? new Promise((resolve) => answers.push(() => resolve(patchOf(six, (args as { ids: Row["id"][] }).ids)))) : null,
    );
    const state = machineState(machineView());
    const removed = (revision: number, key: number): ModelChanged => ({ ...changed(revision, []), axioms: { added: [], removed: [{ doc: 3, key }], replaced: [] } });
    state.removing.add("3:86");
    const earlier = state.patch(removed(5, 86), 0);
    state.removing.add("3:187");
    const later = state.patch(removed(6, 187), 0);
    // The answer for the first deletion knows the second already and is left to the next one.
    answers[0]();
    await earlier;
    expect(state.view?.revision).toBe(4);
    expect(state.indexOf("r:3:86")).toBe(-1);
    answers[1]();
    await later;
    expect(state.view?.revision).toBe(6);
    expect(state.indexOf("r:3:86")).toBe(-1);
    // Done: undone, the rows would show again.
    expect(state.removing.size).toBe(0);
  });

  it("a_change_told_during_a_load_is_not_lost", async () => {
    const gear = expr(row(86, [entity("Gear", "https://w3id.org/acme/mfg#Gear")]));
    let answer!: (view: EntityView) => void;
    let loads = 0;
    mockIPC((cmd) => {
      if (cmd !== "view_entity") return null;
      return ++loads === 1 ? new Promise((resolve) => (answer = resolve)) : withRow(machineView(5), 86, gear);
    });
    const state = machineState(machineView());
    // The view of the target before still shows.
    state.shown = "entity:other";
    const loading = state.load();
    void state.patch({ ...changed(5, [gear.id]) }, 0);
    answer(machineView(4));
    await loading;
    const shown = () => state.view;
    await until(() => shown()?.revision === 5);
    expect(shown()?.rows.get("3:86")).toEqual(gear);
  });

  it("long_declarations_are_filled_page_by_page_and_once", async () => {
    const view = machineView();
    const declarations = view.sections[0].groups[0];
    const rows = Array.from({ length: 1001 }, (_, i) => row(1, [], true, i + 10));
    declarations.ids = rows.map((r) => r.id);
    declarations.rows = rows.slice(0, 100);
    const requested: string[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "view_rows") return null;
      const ids = (args as { ids: Row["id"][] }).ids;
      requested.push(...ids.map((id) => String(id.doc)));
      return { revision: view.revision, rows: ids.map((id) => rows.find((r) => r.id.doc === id.doc)!) };
    });
    const state = machineState(view);
    state.inSight = { start: 0, end: state.items.length };
    state.fillSoon();
    await until(() => requested.length >= 901);
    await sleep(80);
    expect(requested).toHaveLength(901);
    expect(new Set(requested).size).toBe(901);
  });

  it("a_selection_takes_in_the_rows_whose_content_is_still_to_come", async () => {
    const view = machineView();
    const group = view.sections[1].groups[1];
    const rows = Array.from({ length: 450 }, (_, i) => expr(row(1000 + i, [entity(`P${i}`, `http://e/P${i}`)])));
    group.rows = rows.slice(0, 100);
    group.ids = rows.map((r) => r.id);
    const asked: number[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "view_rows") return null;
      const ids = (args as { ids: Row["id"][] }).ids;
      asked.push(ids.length);
      return { revision: view.revision, rows: ids.map((id) => rows[id.key - 1000]) };
    });
    const state = machineState(view);
    const ran: [string, number][] = [];
    const keys = new ViewKeys(state, { run: async (label, list) => (ran.push([worded(label), list.length]), true), openMenu() {}, toggleFold() {}, keyContexts: () => [] });
    const at = (i: number) => state.items.find((it) => it.type === "entry" && it.key.endsWith(`:${1000 + i}`)) as Item;
    const cell = document.createElement("div");
    const press = (i: number, init: MouseEventInit = {}) => {
      cell.onclick = (event) => keys.onpress(event, at(i));
      cell.dispatchEvent(new MouseEvent("click", { cancelable: true, ...init }));
    };
    // From a row that is there to one far below that is not.
    press(5);
    press(440, { shiftKey: true });
    expect(keys.movableIds()).toEqual(rows.slice(5, 441).map((r) => r.id));
    // The focus went on to a row outside the selection, as Tab leads: that row alone.
    state.focusOn(at(3).key);
    expect(keys.movableIds()).toEqual([rows[3].id]);
    press(5);
    press(440, { shiftKey: true });
    expect(keys.selectionTarget()).toMatchObject({ type: "selection", count: 436, editable: 436 });
    // Copied with their texts, which come a page at a time.
    const copied = stubClipboard();
    runMenu({ type: "copySelected" }, { ws: state.ws, view: state.view, selectedText: keys.selectedText } as MenuHost);
    await until(() => copied.length === 1);
    expect(copied[0].split("\n")).toEqual(rows.slice(5, 441).map((r) => r.tokens.map((t) => t.text).join("")));
    expect(asked).toEqual([200, 141]);
    keys.deleteSelected();
    expect(ran).toEqual([["Delete 436 Rows", 436]]);
    // One alone, which has no text yet to name it by.
    press(300);
    keys.deleteSelected();
    expect(ran[1]).toEqual(["Delete Row", 1]);
    // Rows that are all there are on the clipboard before the key or click is over.
    press(5);
    press(8, { shiftKey: true });
    runMenu({ type: "copySelected" }, { ws: state.ws, view: state.view, selectedText: keys.selectedText } as MenuHost);
    expect(copied[1].split("\n")).toHaveLength(4);
  });

  it("newer_page_does_not_change_rows_under_an_older_revision", async () => {
    const view = machineView();
    view.sections[1].groups[1].rows.pop();
    const next = expr(row(187, [entity("Motor", "https://w3id.org/acme/mfg#Motor")]));
    let requested = false;
    mockIPC((cmd) => {
      if (cmd !== "view_rows") return null;
      requested = true;
      return { revision: 5, rows: [next] };
    });
    const state = machineState(view);
    state.fill(0, state.items.length);
    await until(() => requested);
    await sleep(0);
    if (state.view?.revision === 4) expect(state.view.rows.get("3:187")).toBeUndefined();
  });

  it("plus_stays_when_all_declarations_are_gone", async () => {
    const view = machineView();
    view.sections[0].groups[0].rows = [];
    await mountMachine({ current: withIds(view) });
    // An empty section does not open and has no caret, but its plus is beside the title.
    expect(document.querySelector('[data-key="s:declarations"] .sec-t .car')?.classList.contains("ghost")).toBe(true);
    expect(document.querySelector('[data-key="s:declarations"] [aria-label="Declare in Another Ontology"]')).not.toBeNull();
  });

  it("axiom_filter_shows_a_chip_with_the_number_of_hidden_axioms", async () => {
    const view = machineView();
    view.sections[0].groups[0].rows = [...view.sections[0].groups[0].rows, row(138, [entity("Machine", MACHINE)], false, 0)];
    await mountMachine({ current: withIds(view) });
    const tab = ws?.tab(ws.active);
    if (!ws || !tab) throw new Error("no tab");
    expect(document.querySelector(".vtools .fchip")).toBeNull();
    ws.tabScopes[tab.id] = { mode: "Current", chosen: [] };
    await until(() => document.querySelector(".vtools .fchip") !== null);
    const chip = document.querySelector(".vtools .fchip");
    expect(chip?.textContent).toContain("Working Ontology");
    expect(chip?.textContent).toMatch(/[1-9]\d* Hidden/);
    // Only the tag of the current ontology is left.
    expect([...document.querySelectorAll(".decl .ont")].map((t) => t.textContent?.trim())).toEqual(["mfg"]);
  });

  it("declarations_list_ontologies_and_plus_offers_the_others", async () => {
    const view = machineView();
    // A second editable ontology that does not declare Machine yet.
    view.documents = [...view.documents, { id: 4, name: "extra", path: shownAt("/p/ontologies/extra.ttl"), editable: true, dirty: false, gone: false }];
    const calls = await mountMachine({ current: withIds(view) }, (cmd) => (cmd === "declare_entity" ? { revision: 5, label: foreign(""), effect: false, changed_docs: [], created: [], renamed: [] } : undefined));
    // The declarations are tags in one line, with a × for an editable ontology.
    const tags = [...document.querySelectorAll(".decl .ont")];
    expect(tags.map((t) => t.textContent?.trim())).toEqual(["mfg"]);
    expect(document.querySelector(".decl")?.textContent).not.toContain("Declaration(");
    expect(document.querySelector('.decl [aria-label="Remove Declaration from mfg"]')).not.toBeNull();
    if (!ws?.project) throw new Error("no project");
    const info = (id: number, name: string) => ({ id, path: shownAt(`/p/${name}.ttl`), key: `${name}.ttl`, name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } as const });
    ws.project = { ...ws.project, documents: [info(0, "bfo-2020"), info(3, "mfg"), info(4, "extra")] };
    document.querySelector<HTMLButtonElement>('[aria-label="Declare in Another Ontology"]')?.click();
    flushSync();
    // All ontologies are listed; the read-only one and the one that declares it already are greyed out.
    const listed = [...document.querySelectorAll(".menu-pop .mi")];
    expect(listed.map((e) => e.textContent?.replace("✓", "").trim())).toEqual(["bfo-2020", "mfg", "extra"]);
    expect(listed.map((e) => e.getAttribute("aria-disabled"))).toEqual(["true", "true", null]);
    (listed[2] as HTMLElement).click();
    await until(() => calls.names.includes("declare_entity"));
  });

  it("virtual_list_renders_only_visible_rows", async () => {
    const view = machineView();
    const rows: Row[] = Array.from({ length: 10_000 }, (_, i) =>
      expr(row(1000 + i, [entity(`Part${i}`, `https://w3id.org/acme/mfg#Part${i}`)])),
    );
    view.sections[1].groups[1].rows = [...view.sections[1].groups[1].rows, ...rows];
    await mountMachine({ current: withIds(view) });
    const rendered = document.querySelectorAll('[data-row^="r:"]').length;
    expect(rendered).toBeGreaterThan(10);
    expect(rendered).toBeLessThan(200);
  });

  it("lock_of_a_web_ontology_offers_the_local_copy", async () => {
    const view = machineView();
    // Machine is also declared by the read-only web ontology of document 0.
    view.sections[0].groups[0].rows = [...view.sections[0].groups[0].rows, row(138, [entity("Machine", MACHINE)], false, 0)];
    const calls = await mountMachine({ current: withIds(view) }, (cmd) =>
      cmd === "make_local_copy" ? { revision: 5, label: foreign(""), effect: true, changed_docs: [], created: [], renamed: [] } : undefined,
    );
    if (!ws?.project) throw new Error("no project");
    ws.project = { ...ws.project, documents: [{ id: 0, path: shownAt("/cache/bfo.owl"), key: "/cache/bfo.owl", name: "", format: "RDF/XML", keeps_text: true, origin: { type: "Web", iri: "http://e/bfo", fetched: 0 } }] };
    flushSync();
    await until(() => document.querySelector('[aria-label="Read-Only, Quick Fix"]') !== null);
    document.querySelector<HTMLButtonElement>('[aria-label="Read-Only, Quick Fix"]')?.click();
    flushSync();
    const fix = [...document.querySelectorAll(".menu-pop .mi")].find((e) => e.textContent?.includes("Create Local Copy and Edit"));
    expect(fix).toBeDefined();
    (fix as HTMLElement).click();
    await until(() => calls.names.includes("make_local_copy"));
  });

  it("row_actions_mount_only_on_pointer_or_focus", async () => {
    await mountMachine({ current: machineView(4) });
    const asset = () => {
      const node = document.querySelector<HTMLElement>('[data-row="r:3:86"]');
      if (!node) throw new Error("no row");
      return node;
    };
    // Only their room is there, so that showing them does not narrow the value.
    expect(asset().querySelector(".acts button")).toBeNull();
    expect(asset().querySelector<HTMLElement>(".acts")?.style.width).toBe("45px");
    asset().dispatchEvent(new Event("pointerenter"));
    flushSync();
    expect(asset().querySelector('[aria-label="Delete"]')).not.toBeNull();
    asset().dispatchEvent(new Event("pointerleave"));
    flushSync();
    expect(asset().querySelector(".acts button")).toBeNull();
    // Keyboard focus on the row's cell shows them too.
    document.querySelector<HTMLElement>('[data-focus="r:3:86"]')?.focus();
    await until(() => asset().querySelector('[aria-label="Delete"]') !== null);
    // So does the focus inside the row, e.g. while editing.
    document.querySelector<HTMLElement>('[data-focus="r:3:187"]')?.focus();
    await until(() => asset().querySelector(".acts button") === null);
    field("r:3:86").click();
    flushSync();
    editor().focus();
    await until(() => asset().querySelector('[aria-label="Delete"]') !== null);
  });

  it("deleted_row_goes_at_once_and_returns_when_refused", async () => {
    let refuse: (err: unknown) => void = () => {};
    await mountMachine({ current: machineView(4) }, (cmd) =>
      cmd === "execute" ? new Promise((_, reject) => (refuse = reject)) : undefined,
    );
    const row = () => document.querySelector<HTMLElement>('[data-row="r:3:86"]');
    row()?.dispatchEvent(new Event("pointerenter"));
    flushSync();
    row()?.querySelector<HTMLButtonElement>('[aria-label="Delete"]')?.click();
    // Gone before the core answers.
    await until(() => row() === null);
    refuse({ code: "Rejected", message: foreign("Refused"), rejection: null, field: null, unsaved: null });
    await until(() => row() !== null);
    expect(ws?.error).toBe("Refused");
  });

  it("a_deleted_row_hands_the_focus_to_its_neighbor_which_the_keys_act_on", async () => {
    const calls = await mountMachine({ current: machineView(4) });
    const keys = () => [...document.querySelectorAll<HTMLElement>("[data-focus]")].map((node) => node.dataset.focus);
    const at = keys().indexOf("r:3:86");
    const [before, after] = [keys()[at - 1], keys()[at + 1]];
    document.querySelector<HTMLElement>('[data-focus="r:3:86"]')?.focus();
    key(document.activeElement!, "Delete");
    await until(() => !keys().includes("r:3:86"));
    await sleep(20);
    const focused = document.activeElement?.getAttribute("data-focus");
    expect(focused).toBe(after?.startsWith("r:") ? after : before);
    expect(calls.names.filter((c) => c === "execute")).toHaveLength(1);
    key(document.activeElement!, "ArrowUp");
    await sleep(20);
    expect(document.activeElement?.getAttribute("data-focus")).toBe(keys()[keys().indexOf(focused!) - 1]);
  });

  it("patch_keeps_unchanged_rows_focus_and_scroll", async () => {
    const views = { current: machineView(4) };
    const calls = await mountMachine(views);
    const asset = document.querySelector<HTMLElement>('[data-focus="r:3:86"]');
    asset?.focus();
    const viewport = document.querySelector<HTMLElement>(".viewport");
    if (viewport) viewport.scrollTop = 7;
    const before = calls.names.filter((c) => c === "view_entity").length;
    // Row 187 changes elsewhere; row 86 does not.
    views.current = withRow(machineView(5), 187, expr(row(187, [entity("Controller", "https://w3id.org/acme/mfg#Controller")])));
    await emitCore("ModelChanged", changed(5, [{ doc: 3, key: 187 }]));
    await until(() => (document.querySelector('[data-row="r:3:187"]')?.textContent ?? "").trim().startsWith("Controller"));
    expect(calls.names.filter((c) => c === "view_entity").length).toBe(before);
    expect(calls.names).toContain("view_entity_patch");
    // The same element, still focused, same scroll position.
    expect(document.querySelector('[data-focus="r:3:86"]')).toBe(asset);
    expect(document.activeElement).toBe(asset);
    expect(asset?.classList.contains("focused")).toBe(true);
    expect(viewport?.scrollTop).toBe(7);
  });

  it("edited_row_shows_hint_on_external_change", async () => {
    const views = { current: machineView(4) };
    await mountMachine(views);
    field("r:3:86").click();
    flushSync();
    editor().textContent = "Asset and Thing";
    views.current = withRow(machineView(5), 86, expr(row(86, [entity("Equipment", "https://w3id.org/acme/mfg#Equipment")])));
    await emitCore("ModelChanged", changed(5, [{ doc: 3, key: 86 }]));
    await until(() => (document.querySelector(".edhint")?.textContent ?? "").includes("Changed elsewhere"));
    expect(editor().textContent).toBe("Asset and Thing");
  });

  it("external_patch_keeps_unchanged_rows_focus_and_scroll", async () => {
    const views = { current: machineView(4) };
    const calls = await mountMachine(views);
    const asset = document.querySelector<HTMLElement>('[data-focus="r:3:86"]');
    asset?.focus();
    const viewport = document.querySelector<HTMLElement>(".viewport");
    if (viewport) viewport.scrollTop = 7;
    const before = calls.names.filter((c) => c === "view_entity").length;
    // On disk row 187 became row 900 (removed and added: the diff matches by structure and logical equality only).
    const next = machineView(5);
    views.current = withRow(next, 187, expr(row(900, [entity("Controller", "https://w3id.org/acme/mfg#Controller")])));
    await emitCore("ModelChanged", external(5, [{ doc: 3, key: 187 }], [{ doc: 3, key: 900 }]));
    await until(() => document.querySelector('[data-row="r:3:900"]') !== null);
    expect(document.querySelector('[data-row="r:3:187"]')).toBeNull();
    expect(calls.names.filter((c) => c === "view_entity").length).toBe(before);
    expect(document.querySelector('[data-focus="r:3:86"]')).toBe(asset);
    expect(document.activeElement).toBe(asset);
    expect(viewport?.scrollTop).toBe(7);
  });

  it("row_being_edited_shows_hint_instead_of_new_text", async () => {
    const views = { current: machineView(4) };
    const calls = await mountMachine(views);
    field("r:3:86").click();
    flushSync();
    editor().textContent = "Asset and Thing";
    const before = calls.names.filter((c) => c === "view_entity" || c === "view_entity_patch").length;
    // The row being edited changed on disk: it is removed, another one added.
    views.current = withRow(machineView(5), 86, expr(row(901, [entity("Equipment", "https://w3id.org/acme/mfg#Equipment")])));
    await emitCore("ModelChanged", external(5, [{ doc: 3, key: 86 }], [{ doc: 3, key: 901 }]));
    await until(() => (document.querySelector(".edhint")?.textContent ?? "").includes("Changed on Disk"));
    expect(editor().textContent).toBe("Asset and Thing");
    expect(calls.names.filter((c) => c === "view_entity" || c === "view_entity_patch").length).toBe(before);
    // Esc takes the file: the view shows what is on disk now.
    key(editor(), "Escape");
    await until(() => document.querySelector('[data-row="r:3:901"]') !== null);
    expect(document.querySelector('[data-row="r:3:86"]')).toBeNull();
  });

  it("a_text_being_typed_stays_when_a_name_changes_on_disk", async () => {
    const views = { current: machineView(4) };
    await mountMachine(views);
    field("r:3:86").click();
    flushSync();
    editor().textContent = "Asset and Thing";
    views.current = withRow(machineView(5), 86, expr(row(901, [entity("Equipment", "https://w3id.org/acme/mfg#Equipment")])));
    await emitCore("ModelChanged", external(5, [{ doc: 3, key: 86 }], [{ doc: 3, key: 901 }]));
    await until(() => (document.querySelector(".edhint")?.textContent ?? "").includes("Changed on Disk"));
    expect(editor().textContent).toBe("Asset and Thing");
    // The change brings a name too: the index of the names is made anew and told of.
    await emitCore("EntityIndexReady", { revision: 5 });
    await sleep(20);
    expect(document.querySelector('[contenteditable="plaintext-only"]')?.textContent).toBe("Asset and Thing");
    key(editor(), "Escape");
    await until(() => document.querySelector('[data-row="r:3:901"]') !== null);
    expect(document.querySelector('[data-row="r:3:86"]')).toBeNull();
  });

  it("a_new_annotation_being_typed_stays_when_its_row_changes_on_disk", async () => {
    const views = { current: machineView(4) };
    await mountMachine(views);
    document.querySelector<HTMLElement>('[data-focus="r:3:86"]')?.focus();
    flushSync();
    document.querySelector<HTMLElement>('[data-row="r:3:86"] [aria-label="Add Annotation"]')?.click();
    await until(() => document.querySelector('[contenteditable="plaintext-only"]') !== null);
    editor().textContent = "rdfs:comment";
    views.current = withRow(machineView(5), 86, expr(row(901, [entity("Equipment", "https://w3id.org/acme/mfg#Equipment")])));
    await emitCore("ModelChanged", external(5, [{ doc: 3, key: 86 }], [{ doc: 3, key: 901 }]));
    await sleep(20);
    expect(document.querySelector('[contenteditable="plaintext-only"]')?.textContent).toBe("rdfs:comment");
  });

  it("a_text_being_typed_stays_when_a_view_knows_of_the_change_before_it_is_told", async () => {
    const views = { current: machineView(4) };
    await mountMachine(views);
    field("r:3:86").click();
    flushSync();
    editor().textContent = "Asset and Thing";
    views.current = withRow(machineView(5), 86, expr(row(901, [entity("Equipment", "https://w3id.org/acme/mfg#Equipment")])));
    // Names shown in another way load the view anew.
    await emitCore("NamesChanged", { revision: 5 });
    await sleep(20);
    expect(document.querySelector('[contenteditable="plaintext-only"]')?.textContent).toBe("Asset and Thing");
    await emitCore("ModelChanged", external(5, [{ doc: 3, key: 86 }], [{ doc: 3, key: 901 }]));
    await until(() => (document.querySelector(".edhint")?.textContent ?? "").includes("Changed on Disk"));
    expect(editor().textContent).toBe("Asset and Thing");
    key(editor(), "Escape");
    await until(() => document.querySelector('[data-row="r:3:901"]') !== null);
  });

  it.each(["Enter", "Escape"])("after_%s_in_a_field_the_focus_is_on_the_row_again", async (name) => {
    await mountMachine({ current: machineView(4) });
    document.querySelector<HTMLElement>('[data-focus="r:3:86"]')?.focus();
    key(document.activeElement!, "Enter");
    await until(() => document.activeElement?.getAttribute("contenteditable") === "plaintext-only");
    key(document.activeElement!, name);
    await until(() => document.querySelector('[contenteditable="plaintext-only"]') === null);
    await sleep(20);
    expect(document.activeElement?.getAttribute("data-focus")).toBe("r:3:86");
  });

  /** An annotation of an axiom: its text, its language and its property. */
  type Said = string | [text: string, language: string, property?: string];
  const markOf = (said: Said): string => `mark of ${typeof said === "string" ? said : said.join(" ")}`;
  const note = (said: Said, at: number): NestedAnnotation => {
    const [text, language = null, property = "rdfs:comment"] = typeof said === "string" ? [said] : said;
    return {
      path: [at],
      mark: markOf(said),
      cell: {
        property: { type: "Entity", kind: "AnnotationProperty", iri: `http://example.org/${property}`, text: property },
        value: { text, value_type: language === null ? { type: "Plain" } : { type: "Language", tag: language }, type_label: language === null ? "" : `@${language}`, display: { markdown: false, blocks: [] } },
      },
      fields: [{ kind: "Annotation", text }],
      annotations: [],
    };
  };
  const noted = (revision: number, ...list: Said[]): EntityView =>
    withRow(machineView(revision), 86, { ...expr(row(86, [entity("Asset", "https://w3id.org/acme/mfg#Asset")])), annotations: list.map(note) });
  const annotatedHere = (revision: number): ModelChanged => changed(revision, [{ doc: 3, key: 86 }]);
  /** Lets each edit wait for `answers[i]`, which says what it made of which annotation. */
  function slowEdits() {
    const sent: FieldEditDto[] = [];
    const answers: ((revision: number, before?: Said, after?: Said, created?: { doc: number; key: number }[]) => void)[] = [];
    const answer = (cmd: string, args: unknown): unknown => {
      if (cmd !== "edit_field") return undefined;
      sent.push((args as { edit: FieldEditDto }).edit);
      return new Promise((resolve) =>
        answers.push((revision, before, after, created = []) => {
          const renamed = before && after ? [{ axiom: { doc: 3, key: 86 }, before: markOf(before), after: markOf(after) }] : [];
          resolve({ revision, label: foreign(""), effect: true, changed_docs: [3], created, renamed });
        }),
      );
    };
    return { sent, answers, answer };
  }
  /** The row of the annotation of the axiom that is the one `at` from the top. */
  const noteAt = (at: number): HTMLElement | undefined => [...document.querySelectorAll<HTMLElement>('[data-row^="n:3:86:"]')][at];
  /** Opens the field `part` of the annotation of the axiom at the place `at`. */
  async function openNote(at: number, part: "vf" | "pcell") {
    if (noteAt(at) === undefined) document.querySelector<HTMLElement>('[data-row="r:3:86"] .kids')!.click();
    await until(() => noteAt(at) !== undefined);
    noteAt(at)?.querySelector<HTMLElement>(`.${part} .fb`)!.click();
    await until(() => (noteAt(at)?.querySelector(`.${part} [contenteditable]`) ?? null) !== null);
  }
  const told = () => ws!.notifications.list.map((n) => worded(n.text));
  const annotatedOnDisk = (revision: number): ModelChanged => ({ ...external(revision, [], []), axioms: { added: [], removed: [], replaced: [{ doc: 3, key: 86 }] } });

  it.each([
    ["before_it_went", ["second"], false],
    ["before_it_came", ["another", "first", "second"], false],
    ["itself_went", ["first"], true],
    ["itself_became_another", ["first", "third"], true],
  ])("a_text_typed_for_an_annotation_never_goes_to_another_one: %s", async (_name, after, hint) => {
    const views = { current: noted(4, "first", "second") };
    const calls = await mountMachine(views);
    document.querySelector<HTMLElement>('[data-row="r:3:86"] .kids')!.click();
    await until(() => noteAt(1) !== undefined);
    noteAt(1)?.querySelector<HTMLElement>('.vf .fb')!.click();
    await until(() => document.querySelector('[contenteditable="plaintext-only"]') !== null);
    editor().textContent = "typed for the second";

    views.current = noted(5, ...after);
    await emitCore("ModelChanged", annotatedOnDisk(5));
    await sleep(20);
    expect(editor().textContent).toBe("typed for the second");
    // Told only if the annotation itself changed.
    expect(document.querySelector(".edhint")?.textContent?.includes("Changed on Disk")).toBe(hint);
    // Sent all the same, it is for the annotation it was typed for: the core finds that one or refuses.
    key(editor(), "Enter");
    await until(() => calls.edits.length === 1);
    expect(calls.edits[0].target).toEqual({ type: "Row", id: { doc: 3, key: 86 }, annotation: "mark of second", subject: null });
  });

  const FIRST: Said = ["first", "de"];
  const SECOND: Said = ["second", "en", "rdfs:label"];

  it.each([
    ["at_its_place", 1, true],
    ["at_another_place", 0, true],
    ["before_the_view_shows_it", 1, false],
  ])("a_text_typed_on_while_waiting_goes_to_the_annotation_as_it_became: %s", async (_name, place, shown) => {
    const views = { current: noted(4, FIRST, SECOND) };
    const { sent, answers, answer } = slowEdits();
    await mountMachine(views, answer);
    await openNote(1, "vf");
    const became: Said = ["third", "en", "rdfs:label"];
    editor().textContent = "third";
    key(editor(), "Enter");
    await until(() => sent.length === 1);
    editor().textContent = "third and more";
    answers[0](5, SECOND, became);
    if (shown) {
      views.current = noted(5, ...(place === 1 ? [FIRST, became] : [became, FIRST]));
      await emitCore("ModelChanged", annotatedHere(5));
      await sleep(20);
      expect(noteAt(1)?.querySelector('.pcell')?.textContent).toContain("rdfs:label");
      expect(noteAt(1)?.querySelector('.tcell')?.textContent).toContain("@en");
    } else await sleep(450);
    expect(document.querySelector(".edhint")?.textContent).not.toContain("Changed");
    key(editor(), "Enter");
    await until(() => sent.length === 2);
    expect(sent.map((edit) => edit.target)).toEqual(
      [SECOND, became].map((of) => ({ type: "Row", id: { doc: 3, key: 86 }, annotation: markOf(of), subject: null })),
    );
    // The core has the property and the language: none of a neighbour can come with the text.
    expect(sent.map((edit) => edit.value)).toEqual(
      ["third", "third and more"].map((value) => ({ type: "Annotation", property: null, value, value_type: null })),
    );
    expect(sent[1].expected).toBe(5);
    answers[1](6);
  });

  it("a_property_typed_on_while_waiting_brings_no_value_of_a_neighbour", async () => {
    const views = { current: noted(4, FIRST, SECOND) };
    const { sent, answers, answer } = slowEdits();
    await mountMachine(views, answer);
    await openNote(1, "pcell");
    editor().textContent = "dc:sourc";
    key(editor(), "Enter");
    await until(() => sent.length === 1);
    editor().textContent = "dc:source";
    const became: Said = ["second", "en", "dc:sourc"];
    answers[0](5, SECOND, became);
    views.current = noted(5, became, FIRST);
    await emitCore("ModelChanged", annotatedHere(5));
    await sleep(20);
    key(editor(), "Enter");
    await until(() => sent.length === 2);
    expect(sent[1].target).toMatchObject({ annotation: markOf(became) });
    expect(sent[1].value).toEqual({ type: "Annotation", property: "dc:source", value: null, value_type: null });
    answers[1](6);
  });

  it("a_value_opened_before_the_change_of_its_property_is_answered_is_of_the_same_annotation", async () => {
    const views = { current: noted(4, FIRST, SECOND) };
    const { sent, answers, answer } = slowEdits();
    await mountMachine(views, answer);
    await openNote(1, "pcell");
    editor().textContent = "dc:source";
    editor().dispatchEvent(new FocusEvent("blur"));
    await until(() => sent.length === 1);
    await openNote(1, "vf");
    expect(editor().textContent).toBe("second");
    editor().textContent = "second, better";
    key(editor(), "Enter");
    await sleep(10);
    // The core would not know the annotation: its mark changes with the property.
    expect(sent).toHaveLength(1);
    const became: Said = ["second", "en", "dc:source"];
    answers[0](5, SECOND, became);
    views.current = noted(5, became, FIRST);
    await emitCore("ModelChanged", annotatedHere(5));
    await until(() => sent.length === 2);
    expect(sent[1].target).toMatchObject({ annotation: markOf(became) });
    expect(sent[1].value).toEqual({ type: "Annotation", property: null, value: "second, better", value_type: null });
    answers[1](6);
  });

  it.each([true, false])("a_field_opened_while_its_neighbour_is_changed_is_not_compared_with_it: typed %s", async (typed) => {
    const [a, b]: Said[] = [["a", "de"], ["b", "en"]];
    const views = { current: noted(4, a, b) };
    const { sent, answers, answer } = slowEdits();
    await mountMachine(views, answer);
    await openNote(0, "vf");
    editor().textContent = "z";
    editor().dispatchEvent(new FocusEvent("blur"));
    await until(() => sent.length === 1);
    await openNote(1, "vf");
    answers[0](5, a, ["z", "de"]);
    views.current = noted(5, b, ["z", "de"]);
    await emitCore("ModelChanged", annotatedHere(5));
    await sleep(20);
    expect(editor().textContent).toBe("b");
    // Each once: the changed one beside the field, which stays where it was opened.
    const rows = [0, 1].map((at) => noteAt(at)?.getAttribute("aria-label"));
    expect(rows).toEqual(["rdfs:comment z", "rdfs:comment b"]);
    expect(document.querySelector(".edhint")?.textContent).not.toContain("Changed");
    if (typed) editor().textContent = "b, better";
    editor().dispatchEvent(new FocusEvent("blur"));
    await sleep(20);
    expect(sent.slice(1).map((edit) => edit.value)).toEqual(typed ? [{ type: "Annotation", property: null, value: "b, better", value_type: null }] : []);
    if (typed) expect(sent[1].target).toMatchObject({ annotation: markOf(b) });
    else expect(document.querySelector("[contenteditable]")).toBeNull();
    answers[1]?.(6);
  });

  /** The row of the annotation that says `text` now. */
  const noteOf = (text: string) => document.querySelector<HTMLElement>(`[role="group"][aria-label="rdfs:comment ${text}"]`)!;
  const ALPHA: Said = ["alpha", "de"];
  const BETA: Said = ["beta", "en"];
  const ZETA: Said = ["zeta", "de"];
  /** The first of two annotations was changed so that it goes behind the second: `answered` brings the answer and the
   *  view. `leave`: how its field is left. */
  async function changeFirst(leave: "blur" | "Enter") {
    const views = { current: noted(4, ALPHA, BETA) };
    const { sent, answers, answer } = slowEdits();
    await mountMachine(views, (cmd, args) => (cmd === "value_types" ? { revision: 4, languages: ["de", "en", "fr"], datatypes: [] } : answer(cmd, args)));
    await openNote(0, "vf");
    editor().textContent = "zeta";
    if (leave === "Enter") key(editor(), "Enter");
    else editor().dispatchEvent(new FocusEvent("blur"));
    await until(() => sent.length === 1);
    return {
      sent,
      async answered() {
        answers[0](5, ALPHA, ZETA);
        views.current = noted(5, BETA, ZETA);
        await emitCore("ModelChanged", annotatedHere(5));
        await until(() => document.querySelector("[contenteditable]") === null);
        await sleep(20);
        const rows = [...document.querySelectorAll<HTMLElement>('[role="group"][aria-label^="rdfs:comment"]')];
        expect(rows.map((row) => row.getAttribute("aria-label"))).toEqual(["rdfs:comment beta", "rdfs:comment zeta"]);
      },
    };
  }
  /** Chooses French in the open popup of a value type. */
  async function chooseFrench() {
    const french = () => [...document.querySelectorAll<HTMLElement>(".topt")].find((option) => option.textContent?.startsWith("fr"));
    await until(() => french() !== undefined);
    french()!.click();
  }
  const FRENCH = { type: "Annotation", property: null, value: null, value_type: { type: "Language", tag: "fr" } };

  it.each([
    ["of_the_changed_one, opened before the answer", "alpha", "before", ZETA],
    ["of_the_changed_one, pressed before the answer", "alpha", "after", ZETA],
    ["of_its_neighbour, opened before the answer", "beta", "before", BETA],
    ["of_its_neighbour, pressed before the answer", "beta", "after", BETA],
  ])("a_value_type_goes_to_the_annotation_its_popup_was_opened_for: %s", async (_name, row, opened, of) => {
    const { sent, answered } = await changeFirst("blur");
    const tag = noteOf(row).querySelector<HTMLElement>(".tcell button")!;
    if (opened === "before") tag.click();
    await answered();
    if (opened === "after") tag.click();
    await chooseFrench();
    await until(() => sent.length === 2);
    expect(sent[1].target).toMatchObject({ annotation: markOf(of) });
    expect(sent[1].value).toEqual(FRENCH);
  });

  it.each([
    ["beta", BETA],
    ["alpha", ZETA],
  ])("a_context_menu_acts_on_the_annotation_it_was_opened_for: %s", async (row, of) => {
    const { sent, answered } = await changeFirst("blur");
    noteOf(row).querySelector(".pcell")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 5, clientY: 5 }));
    await until(() => document.querySelector('[role="menuitem"]') !== null);
    await answered();
    [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((entry) => entry.textContent?.includes("Delete"))!.click();
    await until(() => sent.length === 2);
    expect(sent[1].target).toMatchObject({ annotation: markOf(of) });
    expect(sent[1].value).toEqual({ type: "Delete" });
  });

  it.each([
    ["beta", BETA],
    ["alpha", ZETA],
  ])("a_button_of_a_row_acts_on_the_annotation_it_was_pressed_for: %s", async (row, of) => {
    const { sent, answered } = await changeFirst("blur");
    noteOf(row).dispatchEvent(new PointerEvent("pointerenter"));
    flushSync();
    const trash = noteOf(row).querySelector<HTMLElement>('[aria-label="Delete"]')!;
    await answered();
    trash.click();
    await until(() => sent.length === 2);
    expect(sent[1].target).toMatchObject({ annotation: markOf(of) });
  });

  it("after_enter_the_focus_stays_with_the_annotation_and_delete_is_for_it", async () => {
    const { sent, answered } = await changeFirst("Enter");
    await answered();
    await until(() => document.activeElement?.contains(noteOf("zeta")) ?? false);
    key(document.activeElement!, "Delete");
    await until(() => sent.length === 2);
    expect(sent[1].target).toMatchObject({ annotation: markOf(ZETA) });
    expect(sent[1].value).toEqual({ type: "Delete" });
  });

  it("a_view_that_comes_before_the_answer_to_its_change_keeps_the_popup_open", async () => {
    const views = { current: noted(4, ALPHA, BETA) };
    const { sent, answers, answer } = slowEdits();
    await mountMachine(views, (cmd, args) => (cmd === "value_types" ? { revision: 4, languages: ["de", "en", "fr"], datatypes: [] } : answer(cmd, args)));
    await openNote(0, "vf");
    editor().textContent = "zeta";
    editor().dispatchEvent(new FocusEvent("blur"));
    await until(() => sent.length === 1);
    noteOf("alpha").querySelector<HTMLElement>(".tcell button")!.click();
    views.current = noted(5, BETA, ZETA);
    await emitCore("ModelChanged", annotatedHere(5));
    await sleep(20);
    answers[0](5, ALPHA, ZETA);
    await until(() => noteAt(1)?.getAttribute("aria-label") === "rdfs:comment zeta");
    await chooseFrench();
    await until(() => sent.length === 2);
    expect(sent[1].target).toMatchObject({ annotation: markOf(ZETA) });
  });

  it.each(["let go", "held for long"])("no_row_moves_under_a_pressed_button: %s", async (end) => {
    const { answered } = await changeFirst("blur");
    // The time a press may hold the rows runs out only when the test says so.
    let overdue = null as (() => void) | null;
    const real = globalThis.setTimeout;
    const spied = vi.spyOn(globalThis, "setTimeout").mockImplementation(((run: () => void, ms?: number, ...rest: unknown[]) => {
      if (ms !== 500) return real(run, ms, ...rest);
      overdue = run;
      return 0;
    }) as typeof setTimeout);
    const tag = noteOf("beta").querySelector<HTMLElement>(".tcell button")!;
    tag.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    let done = false;
    const coming = answered().then(() => (done = true));
    await sleep(60);
    expect(done).toBe(false);
    expect(noteAt(1)?.getAttribute("aria-label")).toBe("rdfs:comment beta");
    // Another field that loses the focus is no release.
    tag.dispatchEvent(new FocusEvent("blur"));
    await sleep(20);
    expect(noteAt(1)?.getAttribute("aria-label")).toBe("rdfs:comment beta");
    if (end === "let go") tag.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
    else overdue?.();
    await coming;
    spied.mockRestore();
  });

  it("a_deleted_annotation_hands_the_focus_to_the_next_and_an_undo_keeps_what_was_open", async () => {
    const inner = (one: NestedAnnotation): NestedAnnotation => ({ ...one, annotations: [note(["inside", "en"], 0)] });
    const opened = (revision: number, ...list: [Said, boolean][]): EntityView =>
      withRow(machineView(revision), 86, {
        ...expr(row(86, [entity("Asset", "https://w3id.org/acme/mfg#Asset")])),
        annotations: list.map(([said, more], at) => (more ? inner(note(said, at)) : note(said, at))),
      });
    const views = { current: opened(4, [ALPHA, true], [BETA, false]) };
    const { sent, answers, answer } = slowEdits();
    const named = (before: Said, after: Said) => [{ axiom: { doc: 3, key: 86 }, before: markOf(before), after: markOf(after) }];
    await mountMachine(views, (cmd, args) =>
      cmd === "undo" ? { revision: 6, label: foreign(""), effect: true, changed_docs: [3], created: [], renamed: named(ZETA, ALPHA) } : answer(cmd, args),
    );
    await openNote(0, "vf");
    key(editor(), "Escape");
    noteOf("alpha").querySelector<HTMLElement>(".kids")!.click();
    await until(() => noteOf("inside") !== null);
    noteOf("alpha").querySelector<HTMLElement>(".vf .fb")!.click();
    await until(() => document.querySelector("[contenteditable]") !== null);
    editor().textContent = "zeta";
    key(editor(), "Enter");
    await until(() => sent.length === 1);
    answers[0](5, ALPHA, ZETA);
    views.current = opened(5, [BETA, false], [ZETA, true]);
    await emitCore("ModelChanged", annotatedHere(5));
    await until(() => noteAt(1)?.getAttribute("aria-label") === "rdfs:comment zeta");
    expect(noteAt(2)?.getAttribute("aria-label")).toBe("rdfs:comment inside");
    // Undone, the row is the same again, with what was open in it.
    views.current = opened(6, [ALPHA, true], [BETA, false]);
    const undone = ws!.step("undo");
    await emitCore("ModelChanged", annotatedHere(6));
    await undone;
    await until(() => noteAt(0)?.getAttribute("aria-label") === "rdfs:comment alpha");
    expect([1, 2].map((at) => noteAt(at)?.getAttribute("aria-label"))).toEqual(["rdfs:comment inside", "rdfs:comment beta"]);
    // Deleted: the next one has the focus, not whatever stands at its place in the group.
    noteOf("alpha").closest<HTMLElement>("[data-focus]")!.focus();
    key(document.activeElement!, "Delete");
    await until(() => sent.length === 2);
    answers[1](7);
    views.current = opened(7, [BETA, false]);
    await emitCore("ModelChanged", annotatedHere(7));
    await until(() => document.activeElement?.contains(noteOf("beta")) ?? false);
  });

  it("an_annotation_that_goes_while_its_field_is_open_is_told_at_the_field", async () => {
    const views = { current: noted(4, FIRST, SECOND) };
    await mountMachine(views);
    await openNote(1, "vf");
    // As after an undo: no change on disk.
    views.current = noted(5, FIRST, ["third", "en"]);
    await emitCore("ModelChanged", annotatedHere(5));
    await until(() => (document.querySelector(".edhint")?.textContent ?? "").includes("Changed"));
    expect(editor().textContent).toBe("second");
  });

  it("a_view_waits_only_so_long_for_the_answer_to_an_edit", async () => {
    const { sent, answer } = slowEdits();
    const views = { current: noted(4, FIRST, SECOND) };
    await mountMachine(views, answer);
    await openNote(0, "vf");
    editor().textContent = "zeta";
    key(editor(), "Enter");
    await until(() => sent.length === 1);
    views.current = noted(5, SECOND, ["zeta", "de"]);
    const zeta = () => document.querySelector('[data-row^="n:3:86:"][aria-label="rdfs:comment zeta"]');
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      await emitCore("ModelChanged", annotatedHere(5));
      await vi.advanceTimersByTimeAsync(1900);
      expect(zeta()).toBeNull();
      // The answer never comes.
      await vi.advanceTimersByTimeAsync(1000);
    } finally {
      vi.useRealTimers();
    }
    await until(() => zeta() !== null);
  });

  it("a_value_type_the_core_refuses_is_told_though_its_row_is_gone", async () => {
    let refuse: (() => void) | undefined;
    const views = { current: noted(4, FIRST, SECOND) };
    await mountMachine(views, (cmd) => {
      if (cmd === "value_types") return { revision: 4, languages: [], datatypes: [] };
      return cmd === "edit_field" ? new Promise((_, no) => (refuse = () => no({ code: "Rejected", message: foreign("the row changed meanwhile") }))) : undefined;
    });
    document.querySelector<HTMLElement>('[data-row="r:3:86"] .kids')!.click();
    await until(() => noteAt(1) !== undefined);
    noteAt(1)!.querySelector<HTMLElement>(".vtt button")!.click();
    await until(() => document.querySelectorAll(".seg button").length === 4);
    document.querySelectorAll<HTMLElement>(".seg button")[3].click();
    await until(() => refuse !== undefined);
    views.current = noted(5, FIRST);
    await emitCore("ModelChanged", annotatedHere(5));
    await sleep(20);
    refuse!();
    await until(() => told().length === 1);
    expect(told()[0]).toBe("Value Type not changed to “None”: the row changed meanwhile");
  });

  const ASSET = "https://w3id.org/acme/mfg#Asset";
  const withAdd = (view: EntityView): EntityView => ({
    ...view,
    sections: view.sections.map((x) => ({ ...x, groups: x.groups.map((g) => (g.id === "class.subClassOf" ? { ...g, add: "Expression" as const } : g)) })),
  });
  /** Machine with the field of the axiom 86 or of a new one open. */
  async function openAxiom(mode: string, answer: (cmd: string, args: unknown) => unknown) {
    const views = { current: withAdd(machineView(4)) };
    const asset: EntityView = { ...withAdd(machineView(9)), iri: ASSET, name: "Asset" };
    await mountMachine(views, (cmd, args) => (cmd === "view_entity" && (args as { iri: string }).iri === ASSET ? asset : answer(cmd, args)));
    if (mode === "row") field("r:3:86").click();
    else document.querySelector<HTMLElement>('[data-key="g:class.subClassOf"] [aria-label^="Add"]')!.click();
    await until(() => document.querySelector("[contenteditable]") !== null);
    return views;
  }
  async function showAsset() {
    const tab = ws!.tab(ws!.active)!;
    tab.target = { type: "entity", iri: ASSET };
    tab.key = `iri:${ASSET}`;
    flushSync();
    await until(() => tab.title === "Asset" || document.querySelector("[contenteditable]") === null);
    await sleep(20);
  }
  const forMachine = (mode: string) =>
    mode === "row"
      ? { type: "Row", id: { doc: 3, key: 86 }, annotation: null, subject: MACHINE }
      : { type: "AddToEntity", doc: 3, iri: MACHINE, group: "class.subClassOf" };

  it.each(["add", "row"])("a_text_typed_on_goes_to_the_entity_it_was_typed_for_when_the_tab_shows_another_one: %s", async (mode) => {
    const { sent, answers, answer } = slowEdits();
    await openAxiom(mode, answer);
    editor().textContent = "Gear";
    key(editor(), "Enter");
    await until(() => sent.length === 1);
    editor().textContent = "Gear and Motor";
    editor().dispatchEvent(new FocusEvent("blur"));
    ws!.current = 1;
    await showAsset();
    const made = { doc: 3, key: 500 };
    answers[0](10, undefined, undefined, mode === "add" ? [made] : []);
    await until(() => sent.length === 2);
    // What is typed on in a new row changes the axiom it made, which is no second one.
    const then = mode === "add" ? { type: "Row", id: made, annotation: null, subject: MACHINE } : forMachine(mode);
    expect(sent.map((edit) => edit.target)).toEqual([forMachine(mode), then]);
    expect(sent[1].value).toEqual({ type: "Text", text: "Gear and Motor" });
    expect(sent[1].expected).toBe(10);
    answers[1](11);
    await sleep(5);
    expect(told()).toEqual([]);
  });

  it.each(["add", "row"])("a_text_not_sent_yet_goes_to_what_it_was_typed_for_when_the_tab_shows_another_entity: %s", async (mode) => {
    const { sent, answers, answer } = slowEdits();
    await openAxiom(mode, answer);
    editor().textContent = "Gear";
    // No click left the field: the target of the tab changed by itself.
    await showAsset();
    await until(() => sent.length === 1);
    expect(sent[0].target).toEqual(forMachine(mode));
    answers[0](10);
    await sleep(5);
    expect(told()).toEqual([]);
  });

  it("a_text_goes_out_when_its_tab_closes_and_a_refusal_is_told", async () => {
    let refuse: (() => void) | undefined;
    await openAxiom("row", (cmd) => (cmd === "edit_field" ? new Promise((_, no) => (refuse = () => no({ code: "Rejected", message: foreign("no such class") }))) : undefined));
    editor().textContent = "Gear";
    ws!.closeTab(ws!.active!);
    await unmountTest(shown!);
    await until(() => refuse !== undefined);
    refuse!();
    await sleep(5);
    expect(told()).toEqual([expect.stringContaining("“Gear”: no such class")]);
  });

  it("saving_and_closing_send_what_is_typed_in_a_field_first", async () => {
    const { sent, answers, answer } = slowEdits();
    const calls: string[] = [];
    await openAxiom("row", (cmd, args) => {
      calls.push(cmd);
      if (cmd === "save_all") return { saved: [3], failed: [] };
      return answer(cmd, args);
    });
    editor().textContent = "Gear";
    const saved = ws!.saving.saveAll();
    await until(() => sent.length === 1);
    expect(calls).not.toContain("save_all");
    answers[0](4);
    expect(await saved).toBe(true);
    expect(calls.lastIndexOf("save_all")).toBeGreaterThan(calls.indexOf("edit_field"));
    await until(() => document.querySelector("[contenteditable]") === null);

    field("r:3:187").click();
    await until(() => document.querySelector("[contenteditable]") !== null);
    editor().textContent = "Motor";
    const settled = ws!.saving.settleRequested(7);
    await until(() => sent.length === 2);
    expect(calls).not.toContain("answer_settle");
    answers[1](5);
    await settled;
    expect(calls).toContain("answer_settle");
  });

  it("a_refused_text_in_a_field_counts_as_unsaved_and_is_told_by_a_save", async () => {
    await openAxiom("row", (cmd) => {
      if (cmd === "edit_field") throw { code: "Rejected", message: foreign("no such class") };
      return cmd === "save_all" ? { saved: [], failed: [] } : undefined;
    });
    ws!.infos = () => [{ id: 3, path: shownAt("/p/mfg.ttl") }] as never;
    editor().textContent = "Gear";
    expect(await ws!.saving.saveAll()).toBe(false);
    expect(editor().textContent).toBe("Gear");
    expect(told()).toHaveLength(1);
    expect(ws!.untakenPaths()).toEqual([shownAt("/p/mfg.ttl").path]);
    key(editor(), "Escape");
    flushSync();
    expect(ws!.untakenPaths()).toEqual([]);
  });

  it("a_closed_tab_does_not_load_again", async () => {
    let loads = 0;
    const waiting = machineView(4);
    const far = { ...waiting, sections: waiting.sections.map((x) => ({ ...x, groups: x.groups.map((g) => ({ ...g, rows: g.id === "class.subClassOf" ? [] : g.rows })) })) };
    mockIPC((cmd) => {
      if (cmd === "view_entity") {
        loads++;
        return far;
      }
      // Of another revision than the view each time: that one cannot be shown.
      return cmd === "view_rows" ? { revision: 99, rows: [] } : null;
    });
    const state = machineState(waiting);
    state.editing.set("r:3:86", "value", true);
    const loading = state.load();
    state.dispose();
    await loading;
    expect(loads).toBe(1);
    await sleep(450);
    expect(loads).toBe(1);
  });

  it.each(["in another order", "patched"])("a_view_that_comes_after_its_tab_closed_changes_nothing: %s", async (how) => {
    let answer: (view: EntityView) => void = () => {};
    mockIPC((cmd) =>
      cmd === "view_entity"
        ? new Promise((resolve) => (answer = resolve))
        : cmd === "view_entity_patch"
          ? new Promise((resolve) => (answer = (view) => resolve(patchOf(view, []))))
          : null,
    );
    const state = machineState(machineView(4));
    const before = state.view;
    if (how === "patched") void state.renamed();
    else state.reorder();
    state.dispose();
    answer(machineView(4));
    await sleep(20);
    expect(state.view).toBe(before);
    // The next project can have another document with the same id.
    expect([...ws!.documents.keys()]).toEqual([]);
  });

  it("a_text_put_back_after_a_refusal_is_told_no_more", async () => {
    await mountMachine({ current: machineView(4) }, (cmd) => {
      if (cmd === "edit_field") throw { code: "Rejected", message: foreign("no such class") };
      return undefined;
    });
    field("r:3:86").click();
    flushSync();
    const was = editor().textContent;
    editor().textContent = "Nope";
    key(editor(), "Enter");
    await until(() => document.querySelector('[data-row="r:3:86"]')?.textContent?.includes("no such class") ?? false);
    editor().textContent = was;
    editor().dispatchEvent(new FocusEvent("blur"));
    flushSync();
    await sleep(5);
    expect(document.querySelector("[contenteditable]")).toBeNull();
    expect(told()).toEqual([]);
  });

  it("a_refused_value_type_goes_with_its_field", async () => {
    const sent: FieldEditDto[] = [];
    await mountMachine({ current: noted(4, FIRST, SECOND) }, (cmd, args) => {
      if (cmd === "value_types") return { revision: 4, languages: ["fr"], datatypes: [] };
      if (cmd !== "edit_field") return undefined;
      const { edit } = args as { edit: FieldEditDto };
      sent.push(edit);
      if (edit.value.type === "Annotation" && edit.value.value_type !== null) {
        const message = foreign("does not suit");
        throw { code: "Field", message, rejection: null, field: { message, range: null, part: "Text" }, unsaved: null };
      }
      return { revision: 4, label: foreign(""), effect: false, changed_docs: [], created: [], renamed: [] };
    });
    await openNote(1, "vf");
    key(editor(), "Escape");
    flushSync();
    noteAt(1)?.querySelector<HTMLElement>('.tcell button')!.click();
    await until(() => document.querySelector(".topt") !== null);
    document.querySelector<HTMLElement>(".topt")!.click();
    await until(() => document.querySelector(".edhint")?.textContent?.includes("does not suit") ?? false);
    // Another field takes the editing: the type is given up with the value it waited for.
    field("r:3:187").click();
    flushSync();
    await sleep(5);
    key(editor(), "Escape");
    // The focus goes back to the row first.
    await sleep(20);
    const before = sent.length;
    await openNote(1, "vf");
    editor().textContent = "second, better";
    key(editor(), "Enter");
    await until(() => sent.length === before + 1);
    expect(sent.at(-1)?.value).toEqual({ type: "Annotation", property: null, value: "second, better", value_type: null });
  });

  it("a_new_annotation_of_an_annotation_never_goes_to_another_one", async () => {
    const views = { current: noted(4, "first", "second") };
    const calls = await mountMachine(views);
    document.querySelector<HTMLElement>('[data-row="r:3:86"] .kids')!.click();
    await until(() => noteAt(1) !== undefined);
    noteAt(1)?.closest<HTMLElement>("[data-focus]")?.focus();
    flushSync();
    noteAt(1)?.querySelector<HTMLElement>('[aria-label="Add Annotation"]')!.click();
    await until(() => document.querySelector('[data-row^="an:n:3:86:"] [contenteditable]') !== null);
    editor().textContent = "rdfs:comment";
    key(editor(), "Enter");
    await sleep(5);
    editor().textContent = "typed for the second";
    views.current = noted(5, "second");
    await emitCore("ModelChanged", annotatedOnDisk(5));
    await sleep(20);
    expect(editor().textContent).toBe("typed for the second");
    expect(document.querySelector(".edhint")?.textContent).not.toContain("Changed on Disk");
    key(editor(), "Enter");
    await until(() => calls.edits.length === 1);
    expect(calls.edits[0].target).toEqual({ type: "AddAnnotation", id: { doc: 3, key: 86 }, annotation: "mark of second" });
  });

  it("the_next_field_after_one_whose_row_went_on_disk_is_of_the_view_as_it_is_now", async () => {
    const views = { current: machineView(4) };
    await mountMachine(views, (cmd) => {
      if (cmd === "edit_field") throw { code: "Rejected", message: foreign("the row changed meanwhile") };
      return undefined;
    });
    field("r:3:86").click();
    flushSync();
    editor().textContent = "Asset and Thing";
    views.current = withRow(machineView(5), 86, expr(row(901, [entity("Equipment", "https://w3id.org/acme/mfg#Equipment")])));
    await emitCore("ModelChanged", external(5, [{ doc: 3, key: 86 }], [{ doc: 3, key: 901 }]));
    await until(() => (document.querySelector(".edhint")?.textContent ?? "").includes("Changed on Disk"));

    // A click into the next field leaves the first.
    editor().dispatchEvent(new FocusEvent("blur"));
    field("r:3:187").click();
    flushSync();
    await until(() => document.querySelector('[data-row="r:3:901"]') !== null);
    expect(document.querySelector('[data-row="r:3:86"]'), "the stale row").toBeNull();
    expect(document.querySelector('[data-row="r:3:187"] [contenteditable]'), "the next field stays open").not.toBeNull();
    expect(document.querySelector(".edhint")?.textContent).not.toContain("Changed on Disk");
    // What was typed for the row that went is told, with the reason.
    const told = ws!.notifications.list.map((n) => worded(n.text)).filter((text) => text.includes("not changed to"));
    expect(told).toHaveLength(1);
    expect(told[0]).toContain("Asset and Thing");
    expect(told[0]).toContain("the row changed meanwhile");
  });

  it.each(["another_field", "escape"])("a_text_refused_before_the_click_that_leaves_its_field_ends_is_told: %s", async (left) => {
    await mountMachine({ current: machineView(4) }, (cmd) => {
      if (cmd === "edit_field") throw { code: "Rejected", message: foreign("no such class") };
      return undefined;
    });
    field("r:3:86").click();
    flushSync();
    editor().textContent = "Asset and Thing";
    // The button of the mouse goes down on the next field: the refusal is back in this one before it goes up.
    editor().dispatchEvent(new FocusEvent("blur"));
    await until(() => document.querySelector('[data-row="r:3:86"]')?.textContent?.includes("no such class") ?? false);
    if (left === "escape") key(editor(), "Escape");
    else field("r:3:187").click();
    flushSync();
    await sleep(5);
    expect(document.querySelector('[data-row="r:3:86"] [contenteditable]')).toBeNull();
    const told = ws!.notifications.list.map((n) => worded(n.text));
    expect(told).toEqual(left === "escape" ? [] : [expect.stringContaining("“Asset and Thing”: no such class")]);
  });

  it("a_text_typed_while_waiting_goes_out_when_another_field_closed_this_one", async () => {
    const sent: string[] = [];
    let answer: (() => void) | undefined;
    await mountMachine({ current: machineView(4) }, (cmd, args) => {
      if (cmd !== "edit_field") return undefined;
      const { value } = (args as { edit: FieldEditDto }).edit;
      sent.push(value.type === "Text" ? value.text : "");
      const applied = { revision: 4, label: foreign(""), effect: false, changed_docs: [], created: [], renamed: [] };
      return sent.length > 1 ? applied : new Promise((resolve) => (answer = () => resolve(applied)));
    });
    field("r:3:86").click();
    flushSync();
    const box = editor();
    box.textContent = "first";
    key(box, "Enter");
    await until(() => sent.length === 1);
    box.textContent = "first and more";
    box.dispatchEvent(new FocusEvent("blur"));
    field("r:3:187").click();
    flushSync();
    expect(document.querySelector('[data-row="r:3:86"] [contenteditable]')).toBeNull();
    answer!();
    await until(() => sent.length === 2);
    expect(sent).toEqual(["first", "first and more"]);
    expect(ws!.notifications.list).toHaveLength(0);
  });

  it("an_error_in_the_source_of_a_row_has_the_sign_of_an_error", async () => {
    const view = machineView(4);
    const stale = view.sections.flatMap((section) => section.groups).flatMap((group) => group.rows).find((one) => one.stale !== null)!;
    view.sections.find((section) => section.id === "usages")!.groups[0].rows[0].stale = stale.stale;
    await mountMachine({ current: withIds(view) });
    sectionButton("usages")?.click();
    await until(() => document.querySelector(".ur .warn") !== null);
    const box = document.createElement("div");
    box.innerHTML = icons.xCircle;
    for (const sign of [".stl svg", ".ur .warn svg"]) expect(document.querySelector(sign)?.innerHTML, sign).toBe(box.querySelector("svg")!.innerHTML);
  });

  it("ctrl_s_reaches_the_app_from_a_field", async () => {
    await mountMachine({ current: machineView(4) });
    field("r:3:86").click();
    flushSync();
    const heard: string[] = [];
    const listen = (event: KeyboardEvent) => heard.push(event.key);
    window.addEventListener("keydown", listen);
    restore.push(() => window.removeEventListener("keydown", listen));
    editor().dispatchEvent(new KeyboardEvent("keydown", { key: "s", code: "KeyS", ctrlKey: true, bubbles: true, cancelable: true }));
    expect(heard, "the keys the app hears").toEqual(["s"]);
  });

  it("field_sends_command_only_on_enter_or_blur", async () => {
    const calls = await mountMachine({ current: machineView(4) });
    field("r:3:86").click();
    flushSync();
    const box = editor();
    box.textContent = "Asset and Thing";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    await tick();
    expect(calls.edits).toEqual([]);
    key(box, "Enter");
    await until(() => calls.edits.length === 1);
    expect(calls.edits[0]).toEqual({
      target: { type: "Row", id: { doc: 3, key: 86 }, annotation: null, subject: MACHINE },
      value: { type: "Text", text: "Asset and Thing" },
      expected: 4,
    });
    // Leaving the field sends too.
    await until(() => document.querySelector('[contenteditable="plaintext-only"]') === null);
    field("r:3:86").click();
    flushSync();
    editor().textContent = "Thing";
    editor().dispatchEvent(new FocusEvent("blur"));
    await until(() => calls.edits.length === 2);
    expect(calls.edits[1].value).toEqual({ type: "Text", text: "Thing" });
  });

  it("escape_cancels_edit", async () => {
    const calls = await mountMachine({ current: machineView(4) });
    field("r:3:86").click();
    flushSync();
    editor().textContent = "Something else";
    key(editor(), "Escape");
    await tick();
    expect(document.querySelector('[contenteditable="plaintext-only"]')).toBeNull();
    expect(field("r:3:86").textContent?.trim()).toBe("Asset");
    expect(calls.edits).toEqual([]);
  });

  it("arrows_move_between_rows_skipping_collapsed", async () => {
    const view = machineView(4);
    await mountMachine({ current: view });
    const start = document.querySelector<HTMLElement>('[data-focus="d"]');
    start?.focus();
    const visited: string[] = [];
    for (let i = 0; i < 10; i++) {
      key(document.activeElement ?? document.body, "ArrowDown");
      await tick();
      await tick();
      visited.push((document.activeElement as HTMLElement | null)?.dataset.focus ?? "");
    }
    // Over sections and groups; the usages are collapsed, their row is skipped.
    expect(visited.slice(0, 6)).toEqual(["s:description", "g:class.equivalentTo", "g:class.subClassOf", "r:3:86", "r:3:187", "s:usages"]);
    expect(visited).not.toContain("r:0:12");
  });

  it("view_keeps_old_content_until_new_target_loaded", async () => {
    const ASSET = "https://w3id.org/acme/mfg#Asset";
    const asset: EntityView = { ...machineView(4), iri: ASSET, name: "Asset", shown: { text: "Asset", source: msg("name-from-fragment"), ambiguous: null }, sections: machineView(4).sections.slice(0, 1) };
    let release = null as (() => void) | null;
    const views = { current: machineView(4) };
    await mountMachine(views, (cmd, args) => {
      if (cmd !== "view_entity" || (args as { iri: string }).iri !== ASSET) return undefined;
      return new Promise<EntityView>((resolve) => (release = () => resolve(asset)));
    });
    const tab = ws?.tab(ws.active);
    if (!ws || !tab) throw new Error("no tab");
    // The tab shows another target, as the preview tab does after a new selection.
    tab.target = { type: "entity", iri: ASSET };
    tab.key = `iri:${ASSET}`;
    flushSync();
    await until(() => release !== null);
    // The old rows stay while the new view loads, no skeleton in between.
    expect(document.querySelector('[data-row="r:3:86"]')).not.toBeNull();
    expect(document.querySelector(".skeleton")).toBeNull();
    release?.();
    await until(() => document.querySelector('[data-row="r:3:86"]') === null);
    expect(tab.title).toBe("Asset");
    // Back to Machine, slower than 300 ms: then the skeleton shows until it is there.
    release = null;
    let back = null as (() => void) | null;
    mockIPC(
      (cmd, args) =>
        cmd === "view_entity" && (args as { iri: string }).iri === MACHINE
          ? new Promise<EntityView>((resolve) => (back = () => resolve(machineView(4))))
          : null,
      { shouldMockEvents: true },
    );
    tab.target = { type: "entity", iri: MACHINE };
    tab.key = `iri:${MACHINE}`;
    flushSync();
    await until(() => back !== null);
    expect(document.querySelector(".skeleton")).toBeNull();
    await new Promise((resolve) => setTimeout(resolve, 350));
    await until(() => document.querySelector(".skeleton") !== null);
    back?.();
    await until(() => document.querySelector('[data-row="r:3:86"]') !== null);
    expect(document.querySelector(".skeleton")).toBeNull();
  });

  it("view_tools_always_shown", async () => {
    await mountMachine({ current: machineView(4) });
    const tab = ws?.tab(ws.active);
    if (!ws || !tab) throw new Error("no tab");
    const tools = () => document.querySelector('[role="toolbar"][aria-label="View Tools"]');
    // At the very top.
    expect(tools()?.querySelector('[aria-label="Expand All"]')).not.toBeNull();
    // Scrolled down.
    tab.scrollTop = 400;
    flushSync();
    expect(tools()).not.toBeNull();
    // Everything collapsed, the IRI line still there: no bar floats, the toolbar stays.
    ws.views.get(tab.id)?.foldAll(false);
    flushSync();
    expect(document.querySelector('[data-row="r:3:86"]')).toBeNull();
    expect(document.querySelector(".float")).toBeNull();
    expect(tools()).not.toBeNull();
    // In the focus mode, beside its bar.
    ws.focusMode = true;
    flushSync();
    expect(tools()).not.toBeNull();
  });

  it("view_progress_while_partial", async () => {
    const views = { current: { ...machineView(4), partial: true } };
    await mountMachine(views);
    if (!ws) throw new Error("no workspace");
    const bar = () => document.querySelector<HTMLElement>('[role="progressbar"]');
    // Partial, but no task names the document yet: a part of the bar wanders.
    expect(bar()?.classList.contains("indet")).toBe(true);
    const task = (id: number, parent: number | null, docs: number[], progress: number | null): TaskStatusDto => ({
      id,
      parent,
      title: foreign(parent === null ? "Map Source Texts" : "Map mfg.ttl"),
      kind: "Load",
      priority: "Medium",
      cancellable: false,
      state: "Running",
      progress,
      step: null,
      eta_ms: null,
      docs,
      fetches: null,
    });
    // The group tells its progress, its task does not; a task of another document does not count.
    ws.tasks = [task(1, null, [3, 7], 0.4), task(2, 1, [3], null), task(3, null, [9], 0.9)];
    flushSync();
    expect(bar()?.classList.contains("indet")).toBe(false);
    expect(bar()?.getAttribute("aria-valuenow")).toBe("40");
    // The text is there: the view loads anew, complete, and the bar goes.
    views.current = { ...machineView(5), partial: false };
    await emitCore("ModelChanged", { ...changed(5, []), label: foreign("Map Source Text"), rerender: true });
    await until(() => bar() === null);
  });

  it("tab_title_and_tooltip_from_label", async () => {
    const shown = { text: "Machine Tool", source: foreign("From rdfs:label@en"), ambiguous: null };
    const views: { current: EntityView } = { current: { ...machineView(4), shown } };
    await mountMachine(views);
    const tab = ws?.tab(ws.active);
    if (!ws || !tab) throw new Error("no tab");
    expect(tab.title).toBe("Machine Tool");
    // Out of sight in its bar: the bar above the content names it, the tooltip says where the name comes from.
    ws.offBar.add(tab.id);
    flushSync();
    const title = document.querySelector<HTMLElement>(".float .ft");
    expect(title?.textContent).toBe("Machine Tool");
    expect(title?.title).toBe(`${MACHINE}\nFrom rdfs:label@en`);
    // The label changes: the next patch brings the new title.
    views.current = { ...machineView(5), shown: { ...shown, text: "Lathe" } };
    await emitCore("ModelChanged", changed(5, [{ doc: 3, key: 86 }]));
    await until(() => tab.title === "Lathe");
    // Without a label the fragment; told apart from another entity, the shared name in the tooltip.
    views.current = machineView(6);
    await emitCore("ModelChanged", changed(6, [{ doc: 3, key: 86 }]));
    await until(() => tab.title === "Machine");
    expect(document.querySelector<HTMLElement>(".float .ft")?.title).toBe(`${MACHINE}\nFrom the IRI Fragment`);
    views.current = { ...machineView(7), shown: { text: "mfg:Machine (Machine)", source: foreign("From the Short Name with Prefix mfg:"), ambiguous: "Machine" } };
    await emitCore("ModelChanged", changed(7, [{ doc: 3, key: 86 }]));
    await until(() => tab.title === "mfg:Machine (Machine)");
    expect(document.querySelector<HTMLElement>(".float .ft")?.title).toBe(`${MACHINE}\nFrom the Short Name with Prefix mfg:\nShared Name: Machine`);
  });

  it("tab_of_entity_gone_after_undo_closes", async () => {
    const views = { current: machineView(4) };
    let gone = false;
    await mountMachine(views, (cmd) => {
      if (!gone || (cmd !== "view_entity_patch" && cmd !== "view_entity")) return undefined;
      throw { code: "UnknownEntity", message: foreign(`no loaded document mentions <${MACHINE}>`), rejection: null, field: null, unsaved: [] };
    });
    const tab = ws?.tab(ws.active);
    if (!ws || !tab) throw new Error("no tab");
    // Undoing the axiom that brought the entity in: no document mentions it any more.
    gone = true;
    await emitCore("ModelChanged", { ...changed(5, []), label: foreign("Undo"), axioms: { added: [], removed: [{ doc: 3, key: 86 }], replaced: [] } });
    await until(() => ws?.tab(tab.id) === null || ws?.tab(tab.id) === undefined);
    expect(document.querySelector('[role="alert"]')).toBeNull();
    // Reopen Closed Tab can bring it back.
    expect(ws.reopenable).toBe(true);
  });

  it("kap9_fold_animates_height", async () => {
    motionOn();
    await mountMachine({ current: machineView(4) });
    const row = () => document.querySelector('[data-row="r:3:86"]');
    // The animation's time on a clock of the test, its frames as they come: it stays under way until the test moves
    // the clock on, however busy the machine.
    vi.useFakeTimers({ toFake: ["performance"] });
    try {
      // Shutting: the arrow turns at once, the rows shrink and go at the end.
      sectionButton("description")?.click();
      flushSync();
      expect(sectionButton("description")?.querySelector(".car")?.classList.contains("rot")).toBe(false);
      expect(row()).not.toBeNull();
      vi.advanceTimersByTime(80);
      await until(() => folding());
      vi.advanceTimersByTime(200);
      await until(() => row() === null);
      await until(() => ws?.tab(ws.active)?.folding.collapsed.has("description") === true);
      expect(folding()).toBe(false);
      // Opening: the rows are there once the animation has begun, and grow.
      sectionButton("description")?.click();
      // A few milliseconds at a time: the rows show while the animation is still under way.
      await until(() => {
        vi.advanceTimersByTime(2);
        return row() !== null && folding();
      });
      vi.advanceTimersByTime(200);
      await until(() => !folding());
      expect(ws?.tab(ws.active)?.folding.collapsed.has("description")).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  /** Mounts the ontology tab of mfg with `count` general class axioms. */
  async function mountGcas(count: number) {
    const view = mfgView();
    view.general_class_axioms = Array.from({ length: count }, (_, i) =>
      row(1000 + i, [entity(`A${i}`, `http://e/A${i}`), { type: "Space", text: " " }, entity(`B${i}`, `http://e/B${i}`)]),
    );
    view.general_class_axiom_ids = view.general_class_axioms.map((r) => r.id);
    mockIPC((cmd) => (cmd === "view_ontology" ? view : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    mountTest(ViewTab, { target: document.body, props: { ws, tab } });
    await until(() => sectionButton("gca") !== null);
  }

  it("shutting_part_keeps_cut_rows_out_of_the_dom", async () => {
    motionOn();
    await mountGcas(900);
    const shown = document.querySelectorAll(".item").length;
    // The animation stays under way until the test moves the clock on.
    vi.useFakeTimers({ toFake: ["performance"] });
    try {
      sectionButton("gca")?.click();
      flushSync();
      vi.advanceTimersByTime(80);
      await until(() => folding());
      // The rows below the shutting part move up; those it cuts off do not come into the DOM.
      expect(document.querySelectorAll(".item").length).toBeLessThanOrEqual(shown + 2);
      vi.advanceTimersByTime(200);
      await until(() => !folding());
    } finally {
      vi.useRealTimers();
    }
  });

  it("long_list_rows_come_as_they_come_into_sight", async () => {
    const view = mfgView();
    const gca = (i: number) => row(1000 + i, [entity(`A${i}`, `http://e/A${i}`), { type: "Space", text: " " }, entity(`B${i}`, `http://e/B${i}`)]);
    view.general_class_axiom_ids = Array.from({ length: 1100 }, (_, i) => ({ doc: 3, key: 1000 + i }));
    // The core sends the order of all and the content of the first 100.
    view.general_class_axioms = Array.from({ length: 100 }, (_, i) => gca(i));
    const asked: number[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "view_ontology") return view;
        if (cmd === "view_rows") {
          const ids = (args as { ids: { doc: number; key: number }[] }).ids;
          asked.push(...ids.map((id) => id.key));
          return { revision: view.revision, rows: ids.map((id) => gca(id.key - 1000)) };
        }
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    mountTest(ViewTab, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector('[data-row="r:3:1000"]') !== null);
    await sleep(80);
    expect(asked).toEqual([]);
    // Far down: placeholders first, then their rows; only those near the viewport were asked for.
    const viewport = document.querySelector<HTMLElement>(".viewport");
    if (!viewport) throw new Error("no list");
    viewport.scrollTop = 700 * 27;
    viewport.dispatchEvent(new Event("scroll"));
    await until(() => document.querySelector('[data-row="r:3:1690"]') !== null);
    expect(asked.length).toBeGreaterThan(0);
    expect(asked.length).toBeLessThan(300);
    expect(asked.every((key) => key >= 1100)).toBe(true);

    // A new view (here: after the index) has the content of the first rows only again: those in sight come again.
    view.revision = 5;
    const before = asked.length;
    await emitCore("ModelChanged", { ...changed(5, []), label: foreign("Index"), rerender: true });
    await until(() => asked.length > before);
    await until(() => document.querySelector('[data-row="r:3:1690"]') !== null);
    expect(document.querySelector(".pend")).toBeNull();
  });

  it("a_text_being_typed_far_down_stays_when_a_new_view_comes", async () => {
    const view = mfgView();
    const gca = (i: number, name = "A") => expr(row(1000 + i, [entity(`${name}${i}`, `http://e/A${i}`)]));
    view.general_class_axiom_ids = Array.from({ length: 300 }, (_, i) => ({ doc: 3, key: 1000 + i }));
    view.general_class_axioms = Array.from({ length: 100 }, (_, i) => gca(i));
    let name = "A";
    mockIPC(
      (cmd, args) => {
        if (cmd === "view_ontology") return view;
        if (cmd === "view_rows") return { revision: view.revision, rows: (args as { ids: { key: number }[] }).ids.map((id) => gca(id.key - 1000, name)) };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active)!;
    mountTest(ViewTab, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector('[data-row="r:3:1000"]') !== null);
    view.revision = 5;
    await emitCore("ModelChanged", { ...changed(5, []), rerender: true });
    await sleep(20);
    const viewport = document.querySelector<HTMLElement>(".viewport")!;
    viewport.scrollTop = 220 * 27;
    viewport.dispatchEvent(new Event("scroll"));
    await until(() => document.querySelector('[data-row="r:3:1210"]') !== null);
    field("r:3:1210").click();
    flushSync();
    editor().textContent = "typed";

    // Names shown in another way load the view anew, which holds the content of its first rows only.
    name = "B";
    await emitCore("NamesChanged", { revision: 5 });
    await until(() => document.querySelector('[data-row="r:3:1209"]')?.textContent?.includes("B209") === true);
    expect(document.querySelector('[contenteditable="plaintext-only"]')?.textContent).toBe("typed");
    key(editor(), "Escape");
    await until(() => document.querySelector('[data-row="r:3:1210"]')?.textContent?.includes("B210") === true);
  });

  it.each(["another_revision", "an_error"])("a_text_being_typed_stays_when_the_content_of_its_row_comes_with_%s", async (answer) => {
    const view = mfgView();
    const gca = (i: number) => expr(row(1000 + i, [entity(`A${i}`, `http://e/A${i}`)]));
    view.general_class_axiom_ids = Array.from({ length: 300 }, (_, i) => ({ doc: 3, key: 1000 + i }));
    view.general_class_axioms = Array.from({ length: 100 }, (_, i) => gca(i));
    let late = false;
    let refused = 0;
    mockIPC(
      (cmd, args) => {
        if (cmd === "view_ontology") return view;
        if (cmd !== "view_rows") return null;
        const ids = (args as { ids: { key: number }[] }).ids;
        if (late && ids.length === 1 && refused++ === 0) {
          if (answer === "an_error") throw { code: "Internal", message: foreign("no") };
          return { revision: view.revision + 1, rows: [] };
        }
        return { revision: view.revision, rows: ids.map((id) => gca(id.key - 1000)) };
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    mountTest(ViewTab, { target: document.body, props: { ws, tab: ws.tab(ws.active)! } });
    await until(() => document.querySelector('[data-row="r:3:1000"]') !== null);
    const viewport = document.querySelector<HTMLElement>(".viewport")!;
    viewport.scrollTop = 220 * 27;
    viewport.dispatchEvent(new Event("scroll"));
    await until(() => document.querySelector('[data-row="r:3:1210"] .fb') !== null);
    field("r:3:1210").click();
    flushSync();
    editor().textContent = "typed";
    late = true;
    await emitCore("NamesChanged", { revision: view.revision });
    await until(() => refused > 0);
    await sleep(20);
    expect(document.querySelector('[contenteditable="plaintext-only"]')?.textContent).toBe("typed");
    // The view is asked for again.
    await until(() => refused > 1);
    await sleep(20);
    expect(document.querySelector('[contenteditable="plaintext-only"]')?.textContent).toBe("typed");
  });

  it("a_field_scrolled_away_stays_with_its_text", async () => {
    const view = mfgView();
    const gca = (i: number) => expr(row(1000 + i, [entity(`A${i}`, `http://e/A${i}`)]));
    view.general_class_axiom_ids = Array.from({ length: 300 }, (_, i) => ({ doc: 3, key: 1000 + i }));
    view.general_class_axioms = Array.from({ length: 300 }, (_, i) => gca(i));
    mockIPC((cmd) => (cmd === "view_ontology" ? view : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    mountTest(ViewTab, { target: document.body, props: { ws, tab: ws.tab(ws.active)! } });
    await until(() => document.querySelector('[data-row="r:3:1002"] .fb') !== null);
    field("r:3:1002").click();
    flushSync();
    const box = editor();
    box.textContent = "typed";
    const viewport = document.querySelector<HTMLElement>(".viewport")!;
    const scroll = (top: number) => {
      viewport.scrollTop = top;
      viewport.dispatchEvent(new Event("scroll"));
      flushSync();
    };
    scroll(250 * 27);
    await until(() => document.querySelector('[data-row="r:3:1240"]') !== null);
    expect(document.querySelector('[data-row="r:3:1004"]')).toBeNull();
    expect(editor()).toBe(box);
    expect(document.activeElement).toBe(box);
    scroll(0);
    await until(() => document.querySelector('[data-row="r:3:1004"]') !== null);
    expect(editor()).toBe(box);
    expect(document.activeElement).toBe(box);
    expect(box.textContent).toBe("typed");
    key(box, "Escape");
    scroll(250 * 27);
    await until(() => document.querySelector('[data-row="r:3:1002"]') === null);
  });

  it("entity_group_rows_come_as_they_come_into_sight", async () => {
    // A long group of usages: the ids of all, the content of the first 100.
    const usage = (i: number) => ({
      ...row(2000 + i, [entity(`Part${i}`, `https://w3id.org/acme/mfg#Part${i}`), { type: "Space" as const, text: " " }, entity("Machine", MACHINE)]),
      owners: [],
    });
    const view = machineView();
    const usages = view.sections[2].groups[0];
    usages.ids = Array.from({ length: 1100 }, (_, i) => ({ doc: 3, key: 2000 + i }));
    usages.rows = Array.from({ length: 100 }, (_, i) => usage(i));
    const asked: unknown[] = [];
    await mountMachine({ current: view }, (cmd, args) => {
      if (cmd !== "view_rows") return undefined;
      const { view: ref, ids } = args as { view: unknown; ids: { doc: number; key: number }[] };
      asked.push(ref, ...ids.map((id) => id.key));
      return { revision: view.revision, rows: ids.map((id) => usage(id.key - 2000)) };
    });
    // Usages are folded at first.
    sectionButton("usages")?.click();
    await until(() => document.querySelector('[data-row="r:3:2000"]') !== null);
    await sleep(80);
    expect(asked).toEqual([]);
    const viewport = document.querySelector<HTMLElement>(".viewport");
    if (!viewport) throw new Error("no list");
    viewport.scrollTop = 700 * 27;
    viewport.dispatchEvent(new Event("scroll"));
    await until(() => asked.length > 0);
    expect(asked[0]).toEqual({ type: "Entity", iri: MACHINE });
    const keys = asked.filter((k): k is number => typeof k === "number");
    expect(keys.every((key) => key >= 2100)).toBe(true);
    await until(() => keys.some((key) => document.querySelector(`[data-row="r:3:${key}"]`) !== null));
    await until(() => document.querySelector(".pend") === null);
  });

  it("index_ready_event_refreshes_names", async () => {
    const views = { current: machineView(4) };
    const calls = await mountMachine(views);
    expect(ws?.tab(ws.active)?.title).toBe("Machine");
    // The index tells the name apart from another one.
    views.current = { ...machineView(4), shown: { text: "mfg:Machine (Machine)", source: foreign("From the Short Name with Prefix mfg:"), ambiguous: "Machine" } };
    const before = calls.names.length;
    await emitCore("EntityIndexReady", { revision: 4 });
    await until(() => ws?.tab(ws.active)?.title === "mfg:Machine (Machine)");
    expect(calls.names.slice(before)).toEqual(["view_entity_patch"]);
    // The rows stay as they were.
    expect(document.querySelector('[data-row="r:3:86"]')).not.toBeNull();
  });

  it("other_rules_for_names_bring_the_names_of_the_view_and_its_rows", async () => {
    const views = { current: machineView(4) };
    await mountMachine(views);
    views.current = withRow({ ...machineView(4), shown: { text: "machine", source: foreign("From rdfs:label"), ambiguous: null } }, 86, expr(row(86, [entity("gear", "https://w3id.org/acme/mfg#Gear")])));
    await emitCore("NamesChanged", { revision: 4 });
    await until(() => ws?.tab(ws.active)?.title === "machine");
    expect(document.querySelector('[data-row="r:3:86"]')?.textContent).toContain("gear");
  });

  const rowsShown = () => [...document.querySelectorAll<HTMLElement>('[data-row^="r:3:"]')].map((r) => r.dataset.row);
  /** The machine with a second superclass, before the first one or after it. */
  const twoSupers = (revision: number, first: boolean): EntityView => {
    const view = noted(revision, "first", "second");
    const group = view.sections.flatMap((s) => s.groups).find((g) => g.id === "class.subClassOf")!;
    const other = expr(row(990, [entity("Tool", "https://w3id.org/acme/mfg#Tool")]));
    group.rows = first ? [other, ...group.rows] : [...group.rows, other];
    return withIds(view);
  };

  it.each([
    ["switched", "OrderChanged"],
    ["the_text_arrives", "ModelChanged"],
  ] as const)("another_order_keeps_the_focus_and_the_open_rows: %s", async (_name, told) => {
    const views = { current: twoSupers(4, false) };
    await mountMachine(views);
    document.querySelector<HTMLElement>('[data-row="r:3:86"] .kids')!.click();
    await until(() => noteAt(1) !== undefined);
    document.querySelector<HTMLElement>('[data-focus="r:3:86"]')!.focus();
    const before = rowsShown();
    expect(before.indexOf("r:3:990")).toBeGreaterThan(before.indexOf("r:3:86"));
    views.current = twoSupers(told === "ModelChanged" ? 5 : 4, true);
    if (told === "OrderChanged") await emitCore("OrderChanged", { revision: 4 });
    else await emitCore("ModelChanged", { ...changed(5, []), rerender: true });
    await until(() => rowsShown().indexOf("r:3:990") < rowsShown().indexOf("r:3:86"));
    await sleep(20);
    expect(document.activeElement?.getAttribute("data-focus")).toBe("r:3:86");
    expect(noteAt(1)).toBeDefined();
  });

  it("another_order_waits_for_the_end_of_an_edit", async () => {
    const views = { current: twoSupers(4, false) };
    await mountMachine(views);
    const before = rowsShown();
    document.querySelector<HTMLElement>('[data-focus="r:3:86"]')?.focus();
    key(document.activeElement!, "Enter");
    await until(() => document.activeElement?.getAttribute("contenteditable") === "plaintext-only");
    editor().textContent = "typed";
    views.current = twoSupers(4, true);
    await emitCore("OrderChanged", { revision: 4 });
    await sleep(20);
    expect(rowsShown()).toEqual(before);
    expect(editor().textContent).toBe("typed");
    key(editor(), "Escape");
    await until(() => rowsShown().indexOf("r:3:990") < rowsShown().indexOf("r:3:86"));
    await sleep(20);
    expect(document.activeElement?.getAttribute("data-focus")).toBe("r:3:86");
  });

  it.each(["after the view in the new order", "before it"])("a_patch_asked_before_another_order_does_not_bring_the_order_before: %s", async (when) => {
    let patched: (patch: unknown) => void = () => {};
    let loaded: (view: EntityView) => void = () => {};
    mockIPC((cmd) =>
      cmd === "view_entity_patch" ? new Promise((resolve) => (patched = resolve)) : cmd === "view_entity" ? new Promise((resolve) => (loaded = resolve)) : null,
    );
    const state = machineState(twoSupers(4, false));
    const supers = () => state.view!.sections.flatMap((s) => s.groups).find((g) => g.id === "class.subClassOf")!.entries.flatMap((e) => rowsOf(e).map((r) => r.id.key));
    const before = supers();
    const patch = state.patch(changed(5, [{ doc: 3, key: 86 }]), 0);
    state.reorder();
    const answers = [() => loaded(twoSupers(5, true)), () => patched(patchOf(twoSupers(5, false), [{ doc: 3, key: 86 }]))];
    for (const answer of when === "before it" ? answers.reverse() : answers) {
      answer();
      await sleep(20);
    }
    await patch;
    expect(state.view?.revision).toBe(5);
    expect(supers()).toEqual([990, ...before.filter((key) => key !== 990)]);
  });

  it("an_older_load_of_the_same_revision_does_not_bring_the_names_before", async () => {
    const answers: ((view: EntityView) => void)[] = [];
    mockIPC((cmd) => (cmd === "view_entity" ? new Promise((resolve) => answers.push(resolve)) : null));
    const state = machineState(machineView(4));
    const loads = [state.load(), state.load()];
    const named = (text: string) => ({ ...machineView(4), shown: { text, source: foreign(""), ambiguous: null } });
    answers[1](named("machine"));
    await loads[1];
    answers[0](named("Machine"));
    await loads[0];
    expect(state.view?.head.title).toBe("machine");
  });

  it("long_part_folds_at_once", async () => {
    motionOn();
    await mountGcas(1500);
    sectionButton("gca")?.click();
    flushSync();
    expect(folding()).toBe(false);
    expect(ws?.tab(ws.active)?.folding.collapsed.has("gca")).toBe(true);
    expect(document.querySelector('[data-row="r:3:1000"]')).toBeNull();
    sectionButton("gca")?.click();
    flushSync();
    expect(folding()).toBe(false);
    await until(() => document.querySelector('[data-row="r:3:1000"]') !== null);
  });

  it("kap9_fold_reversed_midway", async () => {
    motionOn();
    await mountMachine({ current: machineView(4) });
    sectionButton("description")?.click();
    await sleep(80);
    // A click while it shuts turns it around: it opens again from where it was, the rows stay.
    sectionButton("description")?.click();
    flushSync();
    expect(sectionButton("description")?.querySelector(".car")?.classList.contains("rot")).toBe(true);
    await until(() => !folding());
    await sleep(50);
    expect(document.querySelector('[data-row="r:3:86"]')).not.toBeNull();
    expect(ws?.tab(ws.active)?.folding.collapsed.has("description")).toBe(false);
  });

  it("kap9_fold_instant_with_reduced_motion", async () => {
    motionOn(true);
    await mountMachine({ current: machineView(4) });
    sectionButton("description")?.click();
    flushSync();
    expect(document.querySelector('[data-row="r:3:86"]')).toBeNull();
    expect(folding()).toBe(false);
  });

  it("kap9_patch_does_not_animate", async () => {
    motionOn();
    const views = { current: machineView(4) };
    await mountMachine(views);
    // The patch removes a row of Description: it goes at once.
    views.current = withIds({
      ...machineView(5),
      sections: machineView(5).sections.map((s) => ({ ...s, groups: s.groups.map((g) => ({ ...g, rows: g.rows.filter((r) => r.id.key !== 86) })) })),
    });
    await emitCore("ModelChanged", { ...changed(5, []), axioms: { added: [], removed: [{ doc: 3, key: 86 }], replaced: [] } });
    await until(() => document.querySelector('[data-row="r:3:86"]') === null);
    expect(folding()).toBe(false);
  });

  it("older_answers_are_dropped", () => {
    expect(newer(null, machineView(4))).toBe(true);
    expect(newer(machineView(5), machineView(4))).toBe(false);
    expect(newer(machineView(5), machineView(5))).toBe(true);
    expect(newer(machineView(5), machineView(6))).toBe(true);
  });

  const problem = (id: string, key: number, over: object = {}) => ({
    id,
    rule: "owl.undeclared-entity",
    severity: "Warning",
    anchor: { type: "Row", axiom: { doc: 3, key }, iri: null, literal: null },
    value_type_path: null,
    counted: true,
    ...over,
  });
  const withProblems = (list: object[]) => (cmd: string) =>
    cmd === "view_problems" ? { revision: 4, partial: false, problems: list } : undefined;

  async function mountPagedProblems(delay: boolean) {
    let release!: () => void;
    const waiting = new Promise<void>((resolve) => { release = resolve; });
    let requested = false;
    const view = mfgView();
    const axiom = { doc: 3, key: 1690 };
    const anchor = { type: "Row" as const, axiom, iri: null, literal: "nested" };
    view.general_class_axiom_ids = Array.from({ length: 1100 }, (_, i) => ({ doc: 3, key: 1000 + i }));
    const gca = (key: number) => ({
      ...row(key, [entity(`A${key}`, `http://e/A${key}`)]),
      annotations: key === axiom.key ? [note("nested", 0)] : [],
    });
    view.general_class_axioms = Array.from({ length: 100 }, (_, i) => gca(1000 + i));
    mockIPC((cmd, args) => {
      if (cmd === "view_ontology") return view;
      if (cmd === "view_problems") return {
        revision: view.revision, partial: false,
        problems: [
          problem("missing", 1690, { rule: "literal.no-language", anchor, value_type_path: [0] }),
          ...(delay ? [problem("near", 1001)] : []),
        ],
      };
      if (cmd === "view_rows") {
        const { ids } = args as { ids: { key: number }[] };
        const answer = { revision: view.revision, rows: ids.map(({ key }) => gca(key)) };
        if (delay && ids.some(({ key }) => key === 1690)) {
          requested = true;
          return waiting.then(() => answer);
        }
        return answer;
      }
      return null;
    }, { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active)!;
    mountTest(ViewTab, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector(".pp .pill .w") !== null);
    return { tab, release, requested: () => requested };
  }

  it("a_late_annotation_jump_cannot_take_focus_back", async () => {
    const { tab, release, requested } = await mountPagedProblems(true);
    ws!.stepProblem(true);
    await until(requested);
    ws!.stepProblem(false);
    await until(() => tab.focus === "r:3:1001");
    release();
    await sleep(0);
    expect(tab.focus).toBe("r:3:1001");
  });

  it("moving_by_arrow_cancels_a_pending_annotation_jump", async () => {
    const { tab, release, requested } = await mountPagedProblems(true);
    ws!.stepProblem(true);
    await until(requested);
    const start = document.querySelector<HTMLElement>('[data-focus="r:3:1000"]')!;
    start.focus();
    key(start, "ArrowDown");
    await until(() => tab.focus === "r:3:1001");
    release();
    await sleep(0);
    expect(tab.focus).toBe("r:3:1001");
  });

  it("a_click_or_key_elsewhere_cancels_a_pending_annotation_jump", async () => {
    const { release, requested } = await mountPagedProblems(true);
    const field = document.body.appendChild(document.createElement("input"));
    try {
      ws!.stepProblem(true);
      await until(requested);
      field.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      field.focus();
      release();
      await sleep(0);
      await tick();
      expect(document.activeElement).toBe(field);
      expect(document.querySelector('[data-row="r:3:1690"]')).toBeNull();
    } finally {
      field.remove();
    }
  });

  it("a_modifier_key_keeps_a_pending_annotation_jump", async () => {
    const { release, requested } = await mountPagedProblems(true);
    ws!.stepProblem(true);
    await until(requested);
    key(document.body, "Shift");
    release();
    await until(() => document.querySelector('[data-row="r:3:1690"]') !== null);
  });

  it("a_jump_loads_the_row_before_opening_its_annotation", async () => {
    await mountPagedProblems(false);
    ws!.stepProblem(true);
    await until(() => document.querySelector('[data-row="r:3:1690"]') !== null);
    await tick();
    expect(document.querySelector('[data-row^="n:3:1690:"] .tag[data-problems="missing"]')).not.toBeNull();
  });

  it("a_jump_waits_for_the_nested_annotation_path", async () => {
    let answer!: (result: object) => void;
    const pending = new Promise<object>((resolve) => { answer = resolve; });
    const anchor = { type: "Row" as const, axiom: { doc: 3, key: 86 }, iri: null, literal: "same" };
    await mountMachine({ current: noted(4, "same", ["same", "de"]) }, (cmd) => cmd === "view_problems" ? pending : undefined);
    ws?.revealProblem({ view: { type: "Entity", iri: MACHINE }, anchor, ids: ["missing"], file: null, text: null });
    await tick();
    answer({ revision: 4, partial: false, problems: [problem("missing", 86, {
      rule: "literal.no-language", anchor, value_type_path: [0],
    })] });
    await until(() => document.querySelector(".pp .pill .w") !== null);
    await tick();
    expect(noteAt(0)?.querySelector(".tag")?.getAttribute("data-problems")).toBe("missing");
  });

  it("a_place_waiting_for_the_view_leaves_the_focus_where_the_user_went", async () => {
    let answer!: (result: object) => void;
    const pending = new Promise<object>((resolve) => { answer = resolve; });
    const anchor = { type: "Row" as const, axiom: { doc: 3, key: 86 }, iri: null, literal: "same" };
    await mountMachine({ current: noted(4, "same", ["same", "de"]) }, (cmd) => cmd === "view_problems" ? pending : undefined);
    const field = document.body.appendChild(document.createElement("input"));
    ws?.revealProblem({ view: { type: "Entity", iri: MACHINE }, anchor, ids: ["missing"], file: null, text: null });
    await tick();
    field.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    field.focus();
    answer({ revision: 4, partial: false, problems: [problem("missing", 86, { rule: "literal.no-language", anchor, value_type_path: [0] })] });
    await until(() => document.querySelector(".pp .pill .w") !== null);
    await sleep(20);
    expect(document.activeElement).toBe(field);
    expect(noteAt(0)).toBeUndefined();
  });

  it("text_without_a_language_is_marked_at_its_type", async () => {
    await mountMachine({ current: noted(4, "same", ["same", "de"]) }, withProblems([problem("missing", 86, {
      rule: "literal.no-language",
      anchor: { type: "Row", axiom: { doc: 3, key: 86 }, iri: null, literal: "same" },
      value_type_path: [0],
    })]));
    await until(() => document.querySelector(".pp .pill .w") !== null);
    ws?.stepProblem(true);
    await until(() => noteAt(0) !== undefined);
    expect(noteAt(0)?.querySelector(".tag")?.getAttribute("data-problems")).toBe("missing");
    expect(noteAt(0)?.querySelector(".vf [data-problems]")).toBeNull();
    expect(noteAt(1)?.querySelector("[data-problems]")).toBeNull();
    expect(document.activeElement?.closest(".cell")?.getAttribute("data-key")).toBe(noteAt(0)?.dataset.row);
  });

  it("pills_sit_left_of_folding", async () => {
    await mountMachine({ current: machineView(4) }, withProblems([problem("a", 86), problem("b", 86, { severity: "Info" })]));
    await until(() => document.querySelector(".pp .pill .w") !== null);
    const toolbar = document.querySelector('[role="toolbar"]');
    const parts = [...(toolbar?.children ?? [])].map((c) => c.getAttribute("aria-label") ?? c.className);
    expect(parts.indexOf("Problems")).toBeGreaterThanOrEqual(0);
    expect(parts.indexOf("Problems")).toBeLessThan(parts.indexOf("Folding"));
    // One pill for all, information too.
    expect(document.querySelectorAll(".pp .pill")).toHaveLength(1);
    expect(document.querySelector(".pp .pill .w")?.textContent?.trim()).toBe("1");
    expect(document.querySelector(".pp .pill .h")?.textContent?.trim()).toBe("1");
  });

  it("the_row_in_focus_shows_the_bulb_of_its_fix", async () => {
    const fixable = { id: "a", rule: "r", severity: "Info", locations: [], message: foreign("a"), detail: null, related: [], suppressible: true, fixes: [{ title: foreign("Fix"), kind: { type: "Change", components: 1 }, key: "k" }] };
    await mountMachine({ current: machineView(4) }, (cmd) =>
      cmd === "diagnostics_by_id" ? [fixable] : withProblems([problem("a", 86, { severity: "Info" })])(cmd));
    await until(() => document.querySelector(".pp .pill") !== null);
    expect(document.querySelector(".fix-bulb")).toBeNull();
    const row = document.querySelector<HTMLElement>('[data-focus="r:3:86"]')!;
    row.focus();
    await until(() => row.querySelector(".fix-bulb") !== null);
    // For the pointer only: the keys have Alt+Enter.
    expect(row.querySelector(".fix-bulb")?.getAttribute("tabindex")).toBeNull();
    // Its tooltip is no part of the name of the row.
    expect(row.querySelector(".fix-bulb")?.getAttribute("aria-hidden")).toBe("true");
    const other = [...document.querySelectorAll<HTMLElement>("[data-focus]")].find((cell) => cell !== row && !cell.querySelector("[data-problems]"))!;
    other.focus();
    await until(() => document.querySelector(".fix-bulb") === null);
    await sleep(200);
    expect(document.querySelector(".fix-bulb")).toBeNull();
  });

  it("no_buttons_without_problems", async () => {
    await mountMachine({ current: machineView(4) }, withProblems([]));
    await until(() => document.querySelector('[role="toolbar"]') !== null);
    await new Promise((resolve) => setTimeout(resolve, 100));
    // A view without problems has no pills and no previous/next buttons.
    expect(document.querySelector(".pp")).toBeNull();
    expect(document.querySelector('[aria-label="Next Problem"]')).toBeNull();
  });

  it("f2_does_not_edit", async () => {
    await mountMachine({ current: machineView(4) }, withProblems([]));
    const cell = document.querySelector<HTMLElement>('[data-focus="r:3:86"]');
    cell?.focus();
    cell?.dispatchEvent(new KeyboardEvent("keydown", { key: "F2", bubbles: true }));
    await tick();
    expect(document.querySelector('[contenteditable="plaintext-only"]')).toBeNull();
  });

  it("jump_to_entity_problem_moves_keyboard_focus_to_the_iri", async () => {
    await mountMachine({ current: machineView() }, withProblems([problem("iri", 86, { anchor: { type: "Entity", iri: MACHINE, doc: 3 } })]));
    await until(() => document.querySelector(".pp .pill .w") !== null);
    const row = document.querySelector<HTMLElement>('[data-focus="r:3:86"]');
    const head = document.querySelector<HTMLElement>('.cell[data-key="head"]');
    if (!row || !head) throw new Error("missing view");
    row.focus();
    expect(document.activeElement).toBe(row);
    ws?.stepProblem(true);
    await until(() => head.classList.contains("focused"));
    await sleep(0);
    expect(document.activeElement?.closest(".cell")?.getAttribute("data-key")).toBe("head");
  });

  it("a_problem_in_a_filtered_row_lifts_the_filter", async () => {
    // Row 86 lies outside the import closure; the tab's filter hides it. Its problem still leads there: the filter
    // goes.
    const view = machineView(4);
    const outside = withIds({
      ...view,
      sections: view.sections.map((s) => ({
        ...s,
        groups: s.groups.map((g) => ({ ...g, rows: g.rows.map((r) => (r.id.key === 86 ? { ...r, provenance: { ...r.provenance, outside: true } } : r)) })),
      })),
    });
    await mountMachine({ current: outside }, withProblems([problem("a", 86)]));
    const tab = ws!.tab(ws!.active)!;
    ws!.tabScopes[tab.id] = { mode: "Closure", chosen: [] };
    await until(() => document.querySelector('[data-row="r:3:86"]') === null);
    expect(document.querySelector(".fchip")?.textContent).toContain("1 Hidden");
    await until(() => document.querySelector(".pp .pill .w") !== null);
    ws?.stepProblem(true);
    await until(() => document.querySelector('[data-focus="r:3:86"]')?.classList.contains("focused") === true);
    expect(ws!.axiomsScope(tab.id).mode).toBe("All");
  });

  it("alt_shift_enter_looks_up_the_first_fix_of_the_row_in_focus", async () => {
    const calls = await mountMachine({ current: machineView(4) }, (cmd) => (cmd === "diagnostics_by_id" ? [] : withProblems([problem("a", 86)])(cmd)));
    windowKeys(ws!);
    await until(() => document.querySelector(".pp .pill .w") !== null);
    // Without a row in focus the key stays with the page.
    const early = pressAt(document.querySelector(".pp"), { key: "Enter", code: "Enter", altKey: true, shiftKey: true });
    expect(early.defaultPrevented).toBe(false);
    const row = document.querySelector('[data-focus="r:3:86"]');
    const applied = pressAt(row, { key: "Enter", code: "Enter", altKey: true, shiftKey: true });
    expect(applied.defaultPrevented).toBe(true);
    await until(() => calls.names.includes("diagnostics_by_id"));
  });

  it("a_failing_fix_lookup_is_reported", async () => {
    await mountMachine({ current: machineView(4) }, (cmd) => {
      if (cmd === "diagnostics_by_id") throw new Error("Problem Gone");
      return withProblems([problem("a", 86)])(cmd);
    });
    windowKeys(ws!);
    await until(() => document.querySelector(".pp .pill .w") !== null);
    pressAt(document.querySelector('[data-focus="r:3:86"]'), { key: "Enter", code: "Enter", altKey: true, shiftKey: true });
    await until(() => ws!.error === "Problem Gone");
  });

  it("f2_jumps_to_the_next_problem", async () => {
    await mountMachine({ current: machineView(4) }, withProblems([problem("a", 86)]));
    await until(() => document.querySelector(".pp .pill .w") !== null);
    ws?.stepProblem(true);
    await until(() => document.querySelector('[data-focus="r:3:86"]')?.classList.contains("focused") === true);
  });
});

describe("folding from outside and across targets", () => {
  it("folding_replaced_from_outside_folds_the_view", async () => {
    await mountMachine({ current: machineView(4) });
    const tab = ws?.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.folding = { ...tab.folding, collapsed: new Set([...tab.folding.collapsed, "description"]) };
    await until(() => document.querySelector('[data-row="r:3:86"]') === null);
  });

  it("a_fold_under_way_does_not_fold_the_next_target", async () => {
    motionOn();
    const views = { current: machineView(4) };
    await mountMachine(views);
    const tab = ws?.tab(ws.active);
    if (!tab) throw new Error("no tab");
    sectionButton("description")?.click();
    flushSync();
    // The tab shows Asset now, while Machine's description still shuts.
    const asset = "http://e/Asset";
    views.current = { ...machineView(5), iri: asset, name: "Asset", shown: { text: "Asset", source: foreign("IRI"), ambiguous: null } };
    tab.target = { type: "entity", iri: asset };
    tab.key = `iri:${asset}`;
    tab.folding = freshFolding();
    flushSync();
    await until(() => tab.title === "Asset");
    await sleep(400);
    expect(tab.folding.collapsed.has("description")).toBe(false);
  });
});

describe("answers and selection across targets", () => {
  it("a_late_patch_error_of_the_target_before_leaves_the_tab_open", async () => {
    let rejectOld: (reason: unknown) => void = () => {};
    const views = { current: machineView(4) };
    await mountMachine(views, (cmd) => (cmd === "view_entity_patch" ? new Promise((_, reject) => (rejectOld = reject)) : undefined));
    await emitCore("ModelChanged", changed(5, [{ doc: 3, key: 86 }]));
    await tick();
    const tab = ws?.tab(ws.active);
    if (!tab) throw new Error("no tab");
    const asset = "http://e/Asset";
    views.current = { ...machineView(6), iri: asset, name: "Asset", shown: { text: "Asset", source: foreign("IRI"), ambiguous: null } };
    tab.target = { type: "entity", iri: asset };
    tab.key = `iri:${asset}`;
    flushSync();
    await until(() => tab.title === "Asset");
    rejectOld({ code: "UnknownEntity", message: foreign("the entity before is gone"), rejection: null, field: null, unsaved: [] });
    await sleep(50);
    expect(ws?.tab(tab.id)).toBeDefined();
  });

  it("another_target_starts_without_a_selection", async () => {
    const views = { current: machineView(4) };
    await mountMachine(views);
    document.querySelector<HTMLElement>('[data-focus="r:3:86"]')?.click();
    flushSync();
    const tab = ws?.tab(ws.active);
    if (!tab) throw new Error("no tab");
    const asset = "http://e/Asset";
    views.current = { ...machineView(5), iri: asset, name: "Asset", shown: { text: "Asset", source: foreign("IRI"), ambiguous: null } };
    tab.target = { type: "entity", iri: asset };
    tab.key = `iri:${asset}`;
    flushSync();
    await until(() => tab.title === "Asset");
    // The same axiom shows in the view of Asset: it is not selected there.
    expect(document.querySelector('[data-focus="r:3:86"]')?.getAttribute("aria-selected")).toBe("false");
  });
});
