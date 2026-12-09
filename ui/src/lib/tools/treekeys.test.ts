// The keys of the trees: which row a key selects, opens, closes, activates or opens the menu of.

import { describe, expect, it } from "vitest";
import { treeKey, type KeyRow } from "./treekeys";

const key = (name: string, mods: { shiftKey?: boolean; altKey?: boolean } = {}) => ({ key: name, shiftKey: false, altKey: false, ctrlKey: false, metaKey: false, ...mods });

// A group open with two entries, a closed group, an entry without a parent.
const rows: KeyRow[] = [
  { key: "g1", parent: null, open: true, expandable: true },
  { key: "a", parent: "g1", open: false, expandable: false },
  { key: "b", parent: "g1", open: false, expandable: false },
  { key: "g2", parent: null, open: false, expandable: true },
  { key: "loose", parent: null, open: false, expandable: false },
];

describe("tree keys", () => {
  it("up_and_down_move_the_selection_and_stop_at_the_ends", () => {
    expect(treeKey(key("ArrowDown"), rows, 1)).toEqual({ type: "select", index: 2 });
    expect(treeKey(key("ArrowUp"), rows, 1)).toEqual({ type: "select", index: 0 });
    expect(treeKey(key("ArrowDown"), rows, 4)).toEqual({ type: "select", index: 4 });
    expect(treeKey(key("ArrowUp"), rows, 0)).toEqual({ type: "select", index: 0 });
  });

  it("without_a_selection_the_keys_start_at_the_first_row", () => {
    expect(treeKey(key("ArrowDown"), rows, -1)).toEqual({ type: "select", index: 0 });
    expect(treeKey(key("ArrowUp"), rows, -1)).toEqual({ type: "select", index: 0 });
    expect(treeKey(key("ArrowRight"), rows, -1)).toBeNull();
    expect(treeKey(key("Enter"), rows, -1)).toBeNull();
  });

  it("home_and_end_go_to_the_first_and_the_last_row", () => {
    expect(treeKey(key("Home"), rows, 3)).toEqual({ type: "select", index: 0 });
    expect(treeKey(key("End"), rows, 0)).toEqual({ type: "select", index: 4 });
  });

  it("right_opens_a_closed_group_and_goes_into_an_open_one", () => {
    expect(treeKey(key("ArrowRight"), rows, 3)).toEqual({ type: "expand", index: 3 });
    expect(treeKey(key("ArrowRight"), rows, 0)).toEqual({ type: "select", index: 1 });
    expect(treeKey(key("ArrowRight"), rows, 1)).toBeNull();
    // An open row without children: nowhere to go into, not on to the next row.
    const empty: KeyRow[] = [{ key: "e", parent: null, open: true, expandable: true }, rows[3]];
    expect(treeKey(key("ArrowRight"), empty, 0)).toBeNull();
  });

  it("left_closes_an_open_group_and_goes_from_an_entry_to_its_group", () => {
    expect(treeKey(key("ArrowLeft"), rows, 0)).toEqual({ type: "collapse", index: 0 });
    expect(treeKey(key("ArrowLeft"), rows, 2)).toEqual({ type: "select", index: 0 });
    expect(treeKey(key("ArrowLeft"), rows, 3)).toBeNull();
    expect(treeKey(key("ArrowLeft"), rows, 4)).toBeNull();
  });

  it("enter_activates_and_shift_f10_or_the_menu_key_open_the_menu", () => {
    expect(treeKey(key("Enter"), rows, 2)).toEqual({ type: "activate", index: 2 });
    expect(treeKey(key("F10", { shiftKey: true }), rows, 2)).toEqual({ type: "menu", index: 2 });
    expect(treeKey(key("ContextMenu"), rows, 2)).toEqual({ type: "menu", index: 2 });
    expect(treeKey(key("F10"), rows, 2)).toBeNull();
  });

  it("keys_the_caller_keeps_are_no_intent", () => {
    // Several rows (Shift+↑/↓) and the fixes (Alt+Enter) belong to the tree that has them.
    expect(treeKey(key("ArrowDown", { shiftKey: true }), rows, 1)).toBeNull();
    expect(treeKey(key("Enter", { altKey: true }), rows, 1)).toBeNull();
    expect(treeKey(key("a"), rows, 1)).toBeNull();
  });

  it("an_empty_tree_takes_no_key", () => {
    for (const name of ["ArrowDown", "ArrowUp", "Home", "End", "Enter"]) expect(treeKey(key(name), [], -1)).toBeNull();
  });
});
