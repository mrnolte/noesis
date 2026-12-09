import { describe, expect, it } from "vitest";
import { mfgView } from "../fixtures";
import { Selection } from "../select/selection.svelte";
import { flatten, folding } from "./flatten";
import { prefixSelectable, ViewKeys, type KeyActions } from "./keys.svelte";
import { arrangeOntology } from "./model";
import type { ViewState } from "./state.svelte";

/** The keys of a view of mfg with the row `focus` in focus; `done` collects what they asked for. */
function keysAt(focus: (items: ReturnType<typeof flatten>) => string) {
  const items = flatten(arrangeOntology(mfgView()), folding(), false);
  const current = { focus: focus(items) };
  const selection = new Selection();
  const done: string[] = [];
  const state = {
    items,
    selection,
    current,
    editing: { key: null, outside: false },
    rows: new Map([[current.focus, { act: (what: string) => done.push(`act ${what}`) }]]),
    target: { type: "ontology", doc: 3 },
    ws: { rejected: [], documents: new Map([[3, { editable: true }]]) },
    list: undefined,
    focusAt: async (i: number) => void done.push(`focus ${items[i].key}`),
  } as unknown as ViewState;
  const act: KeyActions = {
    run: async (label) => (done.push(`run ${label}`), true),
    openMenu: () => done.push("menu"),
    moveRow: (key, step) => done.push(`move ${key} ${step}`),
    problemsHere: (first) => done.push(`problems ${first}`),
    toggleFold: (id) => done.push(`fold ${id}`),
  };
  const press = (key: string, more: KeyboardEventInit = {}) => new ViewKeys(state, act).onkeydown(new KeyboardEvent("keydown", { key, ...more }));
  return { items, selection, done, press, keys: new ViewKeys(state, act), current };
}

describe("keys of a view", () => {
  it("alt_arrows_move_the_row_enter_edits_it_alt_enter_shows_its_problems", () => {
    const { done, press, current } = keysAt((items) => items.find(prefixSelectable)?.key ?? "");
    press("ArrowDown", { altKey: true });
    press("Enter");
    press("Enter", { altKey: true });
    press("Enter", { altKey: true, shiftKey: true });
    press("F10", { shiftKey: true });
    expect(done).toEqual([`move ${current.focus} 1`, "act edit", "problems false", "problems true", "menu"]);
  });

  it("enter_on_a_foldable_title_folds_it", () => {
    const { done, press } = keysAt((items) => items.find((it) => it.type === "section" && it.foldable)?.key ?? "");
    press("Enter");
    expect(done).toHaveLength(1);
    expect(done[0]).toMatch(/^fold /);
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
