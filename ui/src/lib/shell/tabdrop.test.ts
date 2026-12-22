import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { dragging, type Point } from "../drag/drag.svelte";
import { cleanUp, mountTest } from "../../test/helpers";
import EditorArea from "./EditorArea.svelte";
import { EditorGroups } from "./groups.svelte";
import { gapIndex } from "./tabbar";
import { applyTabDrop, tabTarget, type GroupGeometry } from "./tabdrop";
import { Workspace } from "./workspace.svelte";

// jsdom has no Web Animations; tabs ask for theirs when they open.
if (typeof Element.prototype.getAnimations !== "function") Element.prototype.getAnimations = () => [];

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      dragging.item = null;
      dragging.target = null;
      ws?.stop();
      ws = null;
      vi.restoreAllMocks();
    },
  }),
);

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
  it("the_gap_is_before_the_first_tab_whose_middle_is_right_of_the_pointer", () => {
    // Three tabs of 100 px, 2 px apart (the dragged one is not among them).
    const widths = [100, 100, 100];
    expect(gapIndex(widths, 0, 2, 0)).toBe(0);
    expect(gapIndex(widths, 49, 2, 0)).toBe(0);
    expect(gapIndex(widths, 50, 2, 0)).toBe(1);
    expect(gapIndex(widths, 160, 2, 0)).toBe(2);
    expect(gapIndex(widths, 1000, 2, 0)).toBe(3);
    // Scrolled by 100 px: the pointer at 60 is at 160 in the strip.
    expect(gapIndex(widths, 60, 2, 100)).toBe(2);
  });

  it("the_measured_place_stays_while_the_gap_opens_under_a_resting_pointer", () => {
    mockIPC(() => null);
    mockWindows("main");
    ws = new Workspace();
    for (const id of ["a", "b", "c"]) ws.openTab({ type: "entity", iri: `http://e/${id}` }, id, "Class");
    // jsdom lays nothing out: the group is where `ONE` says, and a tab or the gap is as wide as it is drawn.
    const [one] = ONE;
    const places: [string, { x: number; y: number; w: number; h: number }][] = [
      [".tstrip", one.strip],
      [".etabs", one.bar],
      [".content", one.content],
      ["[data-group]", one.whole],
    ];
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const place = places.find(([selector]) => this.matches(selector))?.[1] ?? { x: 0, y: 0, w: 0, h: 0 };
      return new DOMRect(place.x, place.y, place.w, place.h);
    });
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (this: HTMLElement) {
      return this.matches(".etab") ? 98 : parseFloat(this.style.width) || 0;
    });
    vi.spyOn(window, "innerWidth", "get").mockReturnValue(SIZE.width);
    vi.spyOn(window, "innerHeight", "get").mockReturnValue(SIZE.height);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    flushSync();
    const strip = document.querySelector<HTMLElement>(".tstrip")!;
    let scroll = 0;
    Object.defineProperty(strip, "scrollLeft", { configurable: true, get: () => scroll, set: () => {} });
    const pointer = (type: string, target: EventTarget, x: number) => {
      const event = new MouseEvent(type, { button: 0, buttons: 1, bubbles: true, cancelable: true, clientX: x, clientY: 60, screenX: x, screenY: 60 });
      Object.defineProperty(event, "pointerId", { value: 1 });
      target.dispatchEvent(event);
      flushSync();
    };
    // Dragging „a“ over „b“ and „c“: in front of both, behind „b“, behind both, and with the strip scrolled by a tab.
    for (const [x, scrolled, index] of [[330, 0, 0], [360, 0, 1], [460, 0, 2], [620, 0, 2], [330, 98, 1]]) {
      scroll = scrolled;
      pointer("pointerdown", document.querySelector('[data-tab="iri:http://e/a"]')!, 340);
      pointer("pointermove", window, x);
      const place = { type: "move", group: "g1", index, bar: true };
      expect(dragging.target?.value, `at ${x}`).toEqual(place);
      expect(document.querySelector<HTMLElement>(".tstrip > .gap-tab")?.offsetWidth, `gap at ${x}`).toBe(98);
      // Measured anew with the gap there.
      pointer("pointermove", window, x);
      expect(dragging.target?.value, `still at ${x}`).toEqual(place);
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      flushSync();
      expect(document.querySelector(".gap-tab")).toBeNull();
    }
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
