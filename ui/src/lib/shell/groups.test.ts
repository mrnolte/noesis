import { describe, expect, it } from "vitest";
import { EditorGroups } from "./groups.svelte";

/** Groups with the tabs `a`, `b`, `c` in the first group, `b` active. */
function three(): EditorGroups {
  const groups = new EditorGroups();
  for (const tab of ["a", "b", "c"]) groups.add(tab);
  groups.activate("b");
  return groups;
}

describe("editor groups", () => {
  it("new_tab_opens_in_focused_group_after_active", () => {
    const groups = three();
    groups.add("d");
    expect(groups.groups[0].tabs).toEqual(["a", "b", "d", "c"]);
    expect(groups.active).toBe("d");
    // Opening it again only activates it.
    groups.add("a");
    expect(groups.groups[0].tabs).toEqual(["a", "b", "d", "c"]);
    expect(groups.active).toBe("a");
  });

  it("reorder_tab", () => {
    const groups = three();
    groups.move("a", "g1", 3);
    expect(groups.groups[0].tabs).toEqual(["b", "c", "a"]);
    groups.move("c", "g1", 0);
    expect(groups.groups[0].tabs).toEqual(["c", "b", "a"]);
    expect(groups.active).toBe("c");
  });

  it("split_moves_tab_to_new_group", () => {
    const groups = three();
    const right = groups.split("c", "g1", "right");
    expect(right).toBe("g2");
    expect(groups.root).toEqual({ type: "split", dir: "row", share: 0.5, a: { type: "group", id: "g1" }, b: { type: "group", id: "g2" } });
    expect(groups.group("g1")?.tabs).toEqual(["a", "b"]);
    expect(groups.group("g2")).toEqual({ id: "g2", tabs: ["c"], active: "c" });
    expect(groups.focused).toBe("g2");
    // Above the right group.
    groups.split("b", "g2", "top");
    expect(groups.root).toEqual({
      type: "split",
      dir: "row",
      share: 0.5,
      a: { type: "group", id: "g1" },
      b: { type: "split", dir: "column", share: 0.5, a: { type: "group", id: "g3" }, b: { type: "group", id: "g2" } },
    });
    // A group's only tab cannot split off its own group.
    expect(groups.split("b", "g3", "left")).toBeNull();
  });

  it("empty_group_collapses", () => {
    const groups = three();
    groups.split("c", "g1", "right");
    groups.split("b", "g2", "bottom");
    // Moving the last tab of the right group into the first: the right column is the bottom group alone.
    groups.move("c", "g1", 0);
    expect(groups.root).toEqual({ type: "split", dir: "row", share: 0.5, a: { type: "group", id: "g1" }, b: { type: "group", id: "g3" } });
    groups.remove("b");
    expect(groups.root).toEqual({ type: "group", id: "g1" });
    expect(groups.groups.map((g) => g.id)).toEqual(["g1"]);
    expect(groups.focused).toBe("g1");
    // The last group stays, empty.
    groups.remove("c");
    groups.remove("a");
    expect(groups.groups).toEqual([{ id: "g1", tabs: [], active: null }]);
  });

  it("open_existing_target_activates_its_group", () => {
    const groups = three();
    groups.split("c", "g1", "right");
    groups.focus("g1");
    groups.add("c");
    expect(groups.focused).toBe("g2");
    expect(groups.active).toBe("c");
    groups.activate("a");
    expect(groups.focused).toBe("g1");
  });

  it("resize_split_keeps_minimum", () => {
    const groups = three();
    groups.split("c", "g1", "right");
    groups.resize([], 0.02);
    expect(groups.root.type === "split" && groups.root.share).toBe(0.1);
    groups.resize([], 0.7);
    expect(groups.root.type === "split" && groups.root.share).toBe(0.7);
  });

  it("tab_from_another_window_is_placed", () => {
    const groups = three();
    // Not in any group yet: it may split any group, also one with a single tab.
    groups.split("c", "g1", "right");
    expect(groups.canSplit("x", "g2")).toBe(true);
    groups.insert("x", "g1", 1);
    expect(groups.group("g1")?.tabs).toEqual(["a", "x", "b"]);
    expect(groups.focused).toBe("g1");
    expect(groups.active).toBe("x");
    // Already placed: nothing.
    groups.insert("x", "g2", 0);
    expect(groups.group("g2")?.tabs).toEqual(["c"]);
    groups.remove("x");
    groups.split("x", "g2", "bottom");
    expect(groups.group("g3")?.tabs).toEqual(["x"]);
  });
});
