import { describe, expect, it } from "vitest";
import type { Point } from "../drag/drag.svelte";
import { EditorGroups } from "./groups.svelte";
import { gapIndex } from "./tabbar";
import { applyTabDrop, tabTarget, type GroupGeometry } from "./tabdrop";

const SIZE = { width: 1200, height: 800 };

/** One group from x 300 to 1100, y 40 to 760: tab bar 40 px with three tabs of 98 px, 2 px apart. */
const ONE: GroupGeometry[] = [
  {
    id: "g1",
    whole: { x: 300, y: 40, w: 800, h: 720 },
    bar: { x: 300, y: 40, w: 800, h: 40 },
    strip: { x: 300, y: 40, w: 700, h: 40 },
    widths: [98, 98, 98],
    scroll: 0,
    content: { x: 300, y: 80, w: 800, h: 680 },
  },
];

/** The geometry while `tab` is dragged: its width is not counted. */
function without(geometry: GroupGeometry[], index: number): GroupGeometry[] {
  return geometry.map((g, i) => (i === 0 ? { ...g, widths: g.widths.filter((_, w) => w !== index) } : g));
}

function at(x: number, y: number): Point {
  return { x, y, screenX: x + 10, screenY: y + 20 };
}

function three(): EditorGroups {
  const editors = new EditorGroups();
  for (const tab of ["a", "b", "c"]) editors.add(tab);
  return editors;
}

describe("dropping tabs", () => {
  it("gap_index_is_stable_while_tabs_make_room", () => {
    // Three tabs of 100 px, 2 px apart (the dragged one is not among them).
    const widths = [100, 100, 100];
    expect(gapIndex(widths, 0, 2, 0)).toBe(0);
    expect(gapIndex(widths, 49, 2, 0)).toBe(0);
    expect(gapIndex(widths, 50, 2, 0)).toBe(1);
    expect(gapIndex(widths, 160, 2, 0)).toBe(2);
    expect(gapIndex(widths, 1000, 2, 0)).toBe(3);
    // Scrolled by 100 px: the pointer at 60 is at 160 in the strip.
    expect(gapIndex(widths, 60, 2, 100)).toBe(2);
    // The same pointer gives the same place whether the gap is open there or not: the widths do not count it, so
    // the place does not jump while the tabs make room.
    const editors = three();
    const geometry = without(ONE, 0);
    const before = tabTarget(at(360, 60), geometry, editors, "a", SIZE);
    const after = tabTarget(at(360, 60), geometry, editors, "a", SIZE);
    expect(after?.value).toEqual(before?.value);
  });

  it("tab_bar_insertion_index", () => {
    const editors = three();
    // Dragging „a“: „b“ and „c“ are left (300..398, 400..498). Past the middle of „b“: behind it. No marker, the gap
    // in the bar is the preview.
    const target = tabTarget(at(360, 60), without(ONE, 0), editors, "a", SIZE);
    expect(target?.value).toEqual({ type: "move", group: "g1", index: 1, bar: true });
    expect(target?.preview).toBeNull();
    // Behind the last tab.
    expect(tabTarget(at(900, 60), without(ONE, 0), editors, "a", SIZE)?.value).toMatchObject({ index: 2 });
    if (target) applyTabDrop(editors, "a", target.value);
    expect(editors.groups[0].tabs).toEqual(["b", "a", "c"]);
    // To the front, and back behind „c“.
    applyTabDrop(editors, "c", { type: "move", group: "g1", index: 0 });
    expect(editors.groups[0].tabs).toEqual(["c", "b", "a"]);
    applyTabDrop(editors, "c", { type: "move", group: "g1", index: 2 });
    expect(editors.groups[0].tabs).toEqual(["b", "a", "c"]);
  });

  it("group_halves_split", () => {
    const editors = three();
    const right = tabTarget(at(1050, 400), ONE, editors, "c", SIZE);
    expect(right?.label).toBe("Split Right");
    expect(right?.preview).toEqual({ x: 700, y: 40, w: 400, h: 720 });
    expect(tabTarget(at(600, 100), ONE, editors, "c", SIZE)?.value).toEqual({ type: "split", group: "g1", side: "top" });
    expect(tabTarget(at(600, 740), ONE, editors, "c", SIZE)?.label).toBe("Split Down");
    // The middle is the threshold (content 300..1100 × 80..760, middle 700, 420): just past it splits already.
    expect(tabTarget(at(720, 420), ONE, editors, "c", SIZE)?.label).toBe("Split Right");
    expect(tabTarget(at(680, 420), ONE, editors, "c", SIZE)?.label).toBe("Split Left");
    expect(tabTarget(at(700, 440), ONE, editors, "c", SIZE)?.label).toBe("Split Down");
    // Along the diagonals: nearer to the top than to the right edge.
    expect(tabTarget(at(900, 150), ONE, editors, "c", SIZE)?.label).toBe("Split Up");
    if (right) applyTabDrop(editors, "c", right.value);
    expect(editors.group("g2")?.tabs).toEqual(["c"]);
  });

  it("tab_into_other_group", () => {
    const editors = three();
    editors.split("c", "g1", "right");
    const two: GroupGeometry[] = [
      { ...ONE[0], whole: { x: 300, y: 40, w: 400, h: 720 }, content: { x: 300, y: 80, w: 400, h: 680 }, bar: { x: 300, y: 40, w: 400, h: 40 } },
      {
        id: "g2",
        whole: { x: 706, y: 40, w: 394, h: 720 },
        bar: { x: 706, y: 40, w: 394, h: 40 },
        strip: { x: 706, y: 40, w: 300, h: 40 },
        widths: [98],
        scroll: 0,
        content: { x: 706, y: 80, w: 394, h: 680 },
      },
    ];
    // The small box in the middle of the other group (content 706..1100 × 80..760, middle 903, 420).
    const target = tabTarget(at(903, 420), two, editors, "a", SIZE);
    expect(target?.label).toBe("Move Here");
    expect(target?.value).toEqual({ type: "move", group: "g2", index: 1 });
    // Beside it the other group splits.
    expect(tabTarget(at(960, 420), two, editors, "a", SIZE)?.label).toBe("Split Right");
    // The only tab of a group does not split it.
    expect(tabTarget(at(1080, 400), two, editors, "c", SIZE)).toBeNull();
  });

  it("empty_group_takes_the_tab_anywhere", () => {
    const editors = new EditorGroups();
    const empty: GroupGeometry[] = [{ ...ONE[0], bar: { x: 0, y: 0, w: 0, h: 0 }, strip: { x: 0, y: 0, w: 0, h: 0 }, widths: [] }];
    // No bar and no tabs: into it, also near its edges (no split).
    for (const p of [at(320, 100), at(700, 420), at(1080, 740)]) {
      expect(tabTarget(p, empty, editors, "row", SIZE)).toMatchObject({ value: { type: "move", group: "g1", index: 0 }, preview: empty[0].whole });
    }
  });

  it("outside_window_is_new_window", () => {
    const editors = three();
    expect(tabTarget(at(-20, 300), ONE, editors, "a", SIZE)).toEqual({
      value: { type: "window", x: -10, y: 320 },
      label: "Open in New Window",
      preview: null,
    });
    expect(tabTarget(at(-20, 300), ONE, editors, "a", SIZE, false)).toBeNull();
  });
});
