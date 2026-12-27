import { describe, expect, it } from "vitest";
import { mfgView } from "../fixtures";
import { Selection } from "../select/selection.svelte";
import { Editing } from "./editing.svelte";
import { flatten, folding } from "./flatten";
import type { ViewMenuContext } from "../actions/row";
import { prefixSelectable, ViewKeys, type KeyActions } from "./keys.svelte";
import { type MenuAction, type MenuTarget } from "./menus";
import { arrangeOntology } from "./model";
import type { ViewState } from "./state.svelte";
import { worded } from "../i18n/i18n.svelte";

/** The keys of a view of mfg with the row `focus` in focus; `done` collects what they asked for. */
function keysAt(focus: (items: ReturnType<typeof flatten>) => string, targets?: MenuTarget[]) {
  const items = flatten(arrangeOntology(mfgView()), folding(), false);
  const current = { focus: focus(items) };
  const selection = new Selection();
  const done: string[] = [];
  const state = {
    items,
    indexOf: (key: string | null) => items.findIndex((it) => it.key === key),
    selection,
    current,
    editing: new Editing(),
    rows: new Map([[current.focus, { act: (what: string) => done.push(`act ${what}`) }]]),
    target: { type: "ontology", doc: 3 },
    live: true,
    ws: { rejected: [], documents: new Map([[3, { editable: true }]]) },
    list: undefined,
    focusAt: async (i: number) => void done.push(`focus ${items[i].key}`),
  } as unknown as ViewState;
  const act: KeyActions = {
    run: async (label) => (done.push(`run ${worded(label)}`), true),
    openMenu: () => done.push("menu"),
    toggleFold: (id) => done.push(`fold ${id}`),
    // The focused prefix as one that can move and change; a title has no action with a key.
    keyContexts: () =>
      targets?.map((target) => ({ target, act: (action: MenuAction) => done.push(`act ${action.type}`) }) as unknown as ViewMenuContext) ?? [
      items.find((it) => it.key === current.focus)?.type === "section"
        ? ({ target: { type: "title", id: current.focus, open: true, add: null }, act: () => {} } as unknown as ViewMenuContext)
        : ({
            target: { type: "prefix", key: current.focus, name: "x", namespace: "http://x#", editable: true, builtIn: false, order: { up: true, down: true, reason: null } },
            act: (action: MenuAction) => done.push(action.type === "move" ? `move ${action.key} ${action.step}` : `act ${action.type}`),
          } as unknown as ViewMenuContext),
    ],
  };
  // At a row of the view, as a key of the user reaches it.
  const row = document.createElement("div");
  const press = (key: string, more: KeyboardEventInit = {}) => {
    const event = new KeyboardEvent("keydown", { key, cancelable: true, ...more });
    row.addEventListener("keydown", new ViewKeys(state, act).onkeydown, { once: true });
    row.dispatchEvent(event);
    return event.defaultPrevented;
  };
  return { items, selection, done, press, keys: new ViewKeys(state, act), current };
}

describe("keys of a view", () => {
  it("alt_arrows_move_the_row_enter_edits_it_alt_enter_is_left_to_the_window", () => {
    const { done, press, current } = keysAt((items) => items.find(prefixSelectable)?.key ?? "");
    press("ArrowDown", { altKey: true });
    press("Enter");
    // Show Quick Fixes is a key of the window, which acts on the row in focus.
    press("Enter", { altKey: true });
    press("Enter", { altKey: true, shiftKey: true });
    press("F10", { shiftKey: true });
    expect(done).toEqual([`move ${current.focus} 1`, "act edit", "menu"]);
  });

  it("digits_of_the_keypad_with_alt_move_nothing_without_num_lock", () => {
    const { done, press } = keysAt((items) => items.find(prefixSelectable)?.key ?? "");
    for (const [key, code] of [["ArrowDown", "Numpad2"], ["ArrowUp", "Numpad8"], ["ArrowLeft", "Numpad4"], ["ArrowRight", "Numpad6"]]) {
      expect(press(key, { code, altKey: true }), code).toBe(false);
    }
    expect(done).toEqual([]);
  });

  it("enter_on_a_foldable_title_folds_it", () => {
    const { done, press } = keysAt((items) => items.find((it) => it.type === "section" && it.foldable)?.key ?? "");
    press("Enter");
    expect(done).toHaveLength(1);
    expect(done[0]).toMatch(/^fold /);
    // With a modifier it is no Enter of the view.
    press("Enter", { shiftKey: true });
    press("Enter", { ctrlKey: true });
    expect(done).toHaveLength(1);
  });

  it("a_selection_that_cannot_go_keeps_delete_from_the_row_in_focus", () => {
    const info = { canEdit: true, canAnnotate: false, canDelete: true, canCopyTo: false, canMove: true, text: "t", value: null, canChangeType: false };
    const row: MenuTarget = { type: "row", key: "r", info, order: { up: true, down: true, reason: null }, noun: "axiom" };
    const mixed: MenuTarget = { type: "selection", keys: ["r", "s"], count: 2, editable: 1, noun: "axiom" };
    const { done, press } = keysAt((items) => items.find(prefixSelectable)?.key ?? "", [mixed, row]);
    expect(press("Delete")).toBe(true);
    expect(done).toEqual([]);
    // A key the selection does not offer acts on the row in focus.
    press("ArrowDown", { altKey: true });
    expect(done).toEqual(["act move"]);
  });

  it("delete_of_selected_prefixes_runs_one_step_and_clears_the_selection", () => {
    const { items, selection, done, keys } = keysAt((items) => items.find(prefixSelectable)?.key ?? "");
    const prefixes = items.filter(prefixSelectable).filter((it) => !it.entry.prefix.built_in);
    expect(prefixes.length).toBeGreaterThan(1);
    selection.all(prefixes.slice(0, 2).map((it) => it.key));
    expect(keys.selectionTarget()).toMatchObject({ type: "prefixSelection", count: 2, editable: true });
    keys.deleteSelected();
    expect(done).toEqual(["run Delete 2 Prefixes"]);
    expect(selection.size).toBe(0);
  });
});
