import { describe, expect, it } from "vitest";
import { Selection } from "./selection.svelte";

const order = ["a", "b", "c", "d", "e"];

describe("multiple selection", () => {
  it("click_ctrl_click_shift_click", () => {
    const s = new Selection();
    s.press("b", { ctrl: false, shift: false }, order);
    expect(s.keys).toEqual(["b"]);
    // Ctrl adds and takes away.
    s.press("d", { ctrl: true, shift: false }, order);
    expect(s.ordered(order)).toEqual(["b", "d"]);
    s.press("b", { ctrl: true, shift: false }, order);
    expect(s.keys).toEqual(["d"]);
    // Shift selects from the anchor (the last click, here b, taken away) to here.
    s.press("e", { ctrl: false, shift: true }, order);
    expect(s.ordered(order)).toEqual(["b", "c", "d", "e"]);
    s.press("d", { ctrl: false, shift: false }, order);
    s.press("a", { ctrl: false, shift: true }, order);
    expect(s.ordered(order)).toEqual(["a", "b", "c", "d"]);
    // Ctrl+Shift keeps what was there.
    s.press("e", { ctrl: false, shift: false }, order);
    s.press("a", { ctrl: true, shift: false }, order);
    s.press("b", { ctrl: true, shift: true }, order);
    expect(s.ordered(order)).toEqual(["a", "b", "e"]);
  });

  it("shift_arrows_extend", () => {
    const s = new Selection();
    s.only("c");
    expect(s.extend(1, order)).toBe("d");
    expect(s.extend(1, order)).toBe("e");
    expect(s.ordered(order)).toEqual(["c", "d", "e"]);
    // Back over the anchor: the range turns.
    s.extend(-1, order);
    s.extend(-1, order);
    s.extend(-1, order);
    expect(s.ordered(order)).toEqual(["b", "c"]);
    // At the end it stays.
    s.extend(-5, order);
    expect(s.focus).toBe("a");
  });

  it("select_all_escape_retain", () => {
    const s = new Selection();
    s.only("b");
    s.all(order);
    expect(s.size).toBe(5);
    expect(s.many).toBe(true);
    s.collapse();
    expect(s.keys).toEqual(["b"]);
    s.all(order);
    // Folded away or deleted: out of the selection.
    s.retain(["a", "b"]);
    expect(s.ordered(order)).toEqual(["a", "b"]);
    s.retain(["c"]);
    expect(s.keys).toEqual([]);
    expect(s.anchor).toBe(null);
  });
});
