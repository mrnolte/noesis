import { describe, expect, it } from "vitest";
import { mfgView } from "../fixtures";
import { Selection } from "../select/selection.svelte";
import type { Workspace } from "../shell/workspace.svelte";
import { flatten, folding, type Item } from "./flatten";
import { prefixSelectable, selectable } from "./keys.svelte";
import { NOUNS, nounOf, rowNoun, type MenuAction, type MenuTarget } from "./menus";
import { arrangeOntology } from "./model";
import { menuTargets, referenceOf, runMenu, tabTarget, type MenuHost, type MenuView } from "./targets";

const ws = { current: 3, documents: new Map([[3, { name: "mfg", editable: true }]]), compactEmptySections: false, pinIri: true, wideTables: "Scroll" } as unknown as Workspace;

function viewOf(items: Item[], selection = new Selection()): MenuView {
  const view = arrangeOntology(mfgView());
  return {
    ws,
    view,
    target: { type: "ontology", doc: 3 },
    items,
    rowInfo: () => undefined,
    orderFor: () => null,
    selection,
    selectionTarget: (): MenuTarget => ({ type: "selection", keys: [...selection.keys], count: selection.size, editable: 0, noun: NOUNS.axiom }),
  };
}

/** A cell of the list for `item`, with `inner` inside. */
function cell(item: Item, inner = ""): HTMLElement {
  const node = document.createElement("div");
  node.className = "cell";
  node.dataset.key = item.key;
  node.innerHTML = inner;
  document.body.replaceChildren(node);
  return node;
}

describe("targets of the context menu", () => {
  const items = flatten(arrangeOntology(mfgView()), folding(), false);
  const prefix = items.find(prefixSelectable);
  if (!prefix) throw new Error("no prefix row");

  it("a_path_in_a_row_offers_its_project_entries_only_with_a_relative_path", () => {
    const node = cell(prefix, '<span data-menu="path" data-path="/elsewhere/x.ttl"></span><span data-menu="path" data-path="/p/a.ttl" data-relative="a.ttl"></span>');
    const [outside, inside] = [...node.querySelectorAll("span")];
    expect(menuTargets(outside, viewOf(items))[0]).toEqual({ type: "path", path: "/elsewhere/x.ttl", relative: null, doc: 3 });
    expect(menuTargets(inside, viewOf(items))[0]).toEqual({ type: "path", path: "/p/a.ttl", relative: "a.ttl", doc: 3 });
  });

  it("a_row_outside_the_selection_is_selected_alone_one_of_several_acts_on_all", () => {
    const others = items.filter(prefixSelectable).filter((it) => it.key !== prefix.key);
    const selection = new Selection();
    selection.only(others[0].key);
    const alone = menuTargets(cell(prefix), viewOf(items, selection));
    expect(selection.keys).toEqual([prefix.key]);
    expect(alone.at(-1)?.type).toBe("prefix");
    selection.press(others[0].key, { ctrl: true, shift: false }, items.filter(prefixSelectable).map((it) => it.key));
    expect(selection.many).toBe(true);
    expect(menuTargets(cell(prefix), viewOf(items, selection)).at(-1)?.type).toBe("selection");
  });

  it("references_name_entities_and_documents", () => {
    const entity = document.createElement("span");
    entity.dataset.ref = "http://e/A";
    entity.dataset.kind = "Class";
    entity.textContent = " A ";
    expect(referenceOf(entity, ws)).toEqual({ type: "reference", target: { type: "entity", iri: "http://e/A" }, iri: "http://e/A", name: "A", kind: "Class" });
    const doc = document.createElement("span");
    doc.dataset.doc = "3";
    expect(referenceOf(doc, ws)).toEqual({ type: "reference", target: { type: "doc", doc: 3 }, iri: null, name: "mfg" });
    expect(referenceOf(document.createElement("span"), ws)).toBeNull();
    expect(tabTarget({ type: "doc", doc: 3 })).toEqual({ type: "ontology", doc: 3 });
    expect(tabTarget({ type: "entity", iri: "http://e/A" })).toEqual({ type: "entity", iri: "http://e/A" });
  });

  it("menu_actions_reach_the_row_the_fold_and_the_move", () => {
    const done: string[] = [];
    const host: MenuHost = {
      ws,
      view: null,
      target: { type: "ontology", doc: 3 },
      items,
      act: (key, what) => done.push(`act ${key} ${what}`),
      deleteSelected: () => done.push("delete"),
      selectedRows: () => [],
      selectedText: async () => "",
      moveRow: (key, step) => done.push(`move ${key} ${step}`),
      addTo: (id) => done.push(`add ${id}`),
      toggleFold: (id) => done.push(`fold ${id}`),
      popupAt: () => done.push("popup"),
      listElement: () => undefined,
    };
    const actions: MenuAction[] = [
      { type: "edit", key: "k", part: "version" },
      { type: "delete", key: "k" },
      { type: "deleteRows" },
      { type: "move", key: "k", step: -1 },
      { type: "add", id: "prefixes" },
      { type: "fold", id: "header", open: true },
    ];
    for (const action of actions) runMenu(action, host);
    expect(done).toEqual(["act k version", "act k delete", "delete", "move k -1", "add prefixes", "fold header"]);
  });
});

describe("selectable rows", () => {
  it("rows_of_axioms_and_prefixes_select_each_among_their_own", () => {
    const items = flatten(arrangeOntology(mfgView()), folding(), false);
    const rows = items.filter(selectable);
    const prefixes = items.filter(prefixSelectable);
    expect(rows.length).toBeGreaterThan(0);
    expect(prefixes.length).toBeGreaterThan(0);
    expect(rows.some((it) => prefixSelectable(it))).toBe(false);
    expect(items.filter((it) => it.type !== "entry").some((it) => selectable(it) || prefixSelectable(it))).toBe(false);
  });
});

describe("names of rows", () => {
  it("rows_are_named_by_their_kind", () => {
    const axiom = { gca: false, annotation: false };
    const annotation = { gca: false, annotation: true };
    const gca = { gca: true, annotation: false };
    expect(nounOf([gca, gca])).toBe(NOUNS.gca);
    expect(nounOf([annotation, annotation])).toBe(NOUNS.annotation);
    expect(nounOf([gca, annotation])).toBe(NOUNS.axiom);
    expect(nounOf([axiom])).toBe(NOUNS.axiom);
    expect(nounOf([])).toBe(NOUNS.axiom);
    expect(rowNoun(gca)).toBe(NOUNS.gca);
  });
});
