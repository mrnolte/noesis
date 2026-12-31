import { describe, expect, it } from "vitest";
import type { ReferenceAnnotation, TextBlock } from "../api/bindings";
import { annotationLines, holding, inside, MAX_HEIGHT, place, placeBeside, placeMenu, placeSide, type Box } from "./layout";

/** The text of the first run of a paragraph value. */
const firstText = (blocks: TextBlock[]) => { const b = blocks[0]; return b?.type === "Paragraph" && b.runs[0]?.type === "Text" && b.runs[0].text; };

const box = (left: number, top: number, right: number, bottom: number) => ({ left, top, right, bottom });

describe("size and place of context popups", () => {
  it("popup_size_and_side", () => {
    // An editor group from y = 40 to 840 in a window of 1200 × 900.
    const area = inside(box(300, 40, 1200, 840), 1200, 900);
    expect(area).toEqual(box(308, 48, 1192, 832));
    // Room below: below, at most 420 high.
    let placed = place(box(400, 100, 480, 118), area, 500, 600);
    expect(placed.top).toBe(122);
    expect(placed.maxHeight).toBe(MAX_HEIGHT);
    expect(placed.maxWidth).toBe(560);
    expect(placed.left).toBe(400);
    // Near the bottom: above, the side with more room, its bottom at the reference.
    placed = place(box(400, 700, 480, 718), area, 400, 200);
    expect(placed.top + 200).toBe(696);
    // A small group: never higher than the room on its side, never wider than the group.
    const small = inside(box(300, 40, 600, 300), 1200, 900);
    placed = place(box(320, 60, 380, 78), small, 500, 600);
    expect(placed.maxHeight).toBe(small.bottom - 82);
    expect(placed.maxWidth).toBe(284);
    expect(placed.minWidth).toBe(284);
    // Shifted into the area at the right edge.
    placed = place(box(1150, 100, 1190, 118), area, 400, 100);
    expect(placed.left).toBe(1192 - 400);
  });

  it("popup_never_covers_element", () => {
    const area = inside(null, 1000, 600);
    for (const top of [10, 100, 290, 450, 580]) {
      const rect = box(200, top, 260, top + 18);
      const placed = place(rect, area, 400, 900);
      const height = Math.min(900, placed.maxHeight);
      const bottom = placed.top + height;
      expect(bottom <= rect.top || placed.top >= rect.bottom).toBe(true);
      expect(placed.top).toBeGreaterThanOrEqual(area.top);
      expect(bottom).toBeLessThanOrEqual(area.bottom);
    }
  });

  it("a_popup_of_an_element_out_of_sight_stays_in_the_area", () => {
    const area = inside(box(300, 70, 600, 200), 640, 420);
    for (const rect of [box(420, 318, 470, 335), box(420, 10, 470, 27), box(900, 100, 960, 118), box(100, 100, 160, 118)]) {
      const placed = place(rect, area, 278, 130);
      expect(placed.maxHeight, JSON.stringify(rect)).toBeGreaterThan(30);
      expect(placed.top, JSON.stringify(rect)).toBeGreaterThanOrEqual(area.top);
      expect(placed.top + Math.min(130, placed.maxHeight), JSON.stringify(rect)).toBeLessThanOrEqual(area.bottom);
      expect(placed.left, JSON.stringify(rect)).toBeGreaterThanOrEqual(area.left);
      expect(placed.left + 278, JSON.stringify(rect)).toBeLessThanOrEqual(area.right);
    }
  });

  it("the_pointer_stays_inside_a_popup_whose_content_changed", () => {
    const area = inside(null, 1200, 800);
    const anchor = box(100, 100, 160, 118);
    /** A popup of this size at `at` with the pointer there, and where it is then. */
    const held = (at: Box, width: number, height: number, pointer: { x: number; y: number }) => {
      const placed = holding(place(at, area, width, height), { width, height }, pointer, at, area);
      const shown = { left: placed.left, top: placed.top, right: placed.left + width, bottom: placed.top + Math.min(height, placed.maxHeight) };
      expect(pointer.x > shown.left && pointer.x < shown.right && pointer.y > shown.top && pointer.y < shown.bottom, JSON.stringify(shown)).toBe(true);
      expect(shown.top >= at.bottom || shown.bottom <= at.top, "beside its element").toBe(true);
      expect(shown.left >= area.left && shown.right <= area.right && shown.top >= area.top && shown.bottom <= area.bottom, "in the window").toBe(true);
      return placed;
    };
    // The new content still reaches the pointer: the popup stands where any popup of its size would.
    expect(held(anchor, 400, 300, { x: 200, y: 200 })).toMatchObject({ left: 100, top: 122 });
    // Smaller than before: it moves under the pointer that clicked in the corner of the bigger one.
    held(anchor, 320, 80, { x: 600, y: 500 });
    // Above its element it grows and shrinks upward.
    held(box(100, 700, 160, 718), 320, 80, { x: 300, y: 320 });
    // At the edges of the window.
    held(box(1100, 100, 1160, 118), 560, 420, { x: 640, y: 130 });
    held(box(1100, 100, 1160, 118), 320, 60, { x: 640, y: 535 });
  });

  it("limits_of_a_popup_bound_its_size_and_choose_its_side", () => {
    const area = inside(null, 1200, 800);
    const limits = { minWidth: 240, maxWidth: 300, maxHeight: 320 };
    // Narrow content takes the least width, wide content the most; never higher than its limit.
    let placed = place(box(100, 100, 160, 118), area, 100, 600, limits);
    expect([placed.minWidth, placed.maxWidth, placed.maxHeight]).toEqual([240, 300, 320]);
    // At the right edge of the window: moved left by its measured width.
    placed = place(box(1150, 100, 1190, 118), area, 280, 100, limits);
    expect(placed.left).toBe(1192 - 280);
    // Aligned to the right edge of the anchor.
    placed = place(box(600, 100, 700, 118), area, 280, 100, { ...limits, end: true });
    expect(placed.left).toBe(700 - 280);
    // Above where it fits, though below has more room (the status bar opens upwards).
    placed = place(box(600, 300, 700, 318), area, 280, 200, { ...limits, prefer: "above" });
    expect(placed.top + 200).toBe(296);
    // Below where it fits, though above has more room.
    placed = place(box(600, 500, 700, 518), area, 280, 200, { ...limits, prefer: "below" });
    expect(placed.top).toBe(522);
    // Where it fits on neither side: the side with more room.
    placed = place(box(600, 500, 700, 518), area, 280, 300, { ...limits, prefer: "below" });
    expect(placed.top + 300).toBe(496);
    // A side kept stays, also where the content no longer fits there: it scrolls instead of jumping over the anchor.
    placed = place(box(600, 500, 700, 518), area, 280, 300, { ...limits, prefer: "below", keep: true });
    expect([placed.top, placed.maxHeight]).toEqual([522, 792 - 522]);
    // Beside a list, as wide as the content within the limits.
    const side = placeSide(box(100, 200, 400, 500), 260, area, 100, 200, limits);
    expect([side.left, side.minWidth, side.maxWidth]).toEqual([404, 240, 300]);
  });

  it("side_popup_side", () => {
    const area = inside(null, 1200, 800);
    // More room right of the list: right of it, its top at the row.
    let placed = placeSide(box(100, 200, 400, 500), 260, area, 360, 200);
    expect(placed.right).toBe(true);
    expect(placed.left).toBe(404);
    expect(placed.top).toBe(260);
    // More room left of the list: left of it.
    placed = placeSide(box(800, 200, 1100, 500), 260, area, 360, 200);
    expect(placed.right).toBe(false);
    expect(placed.left).toBe(796 - 360);
    // Near the bottom of the window: moved up into it.
    placed = placeSide(box(100, 500, 400, 790), 770, area, 360, 200);
    expect(placed.top).toBe(792 - 200);
  });

  it("a_preview_without_room_beside_goes_above_or_below_its_row", () => {
    const popup = box(100, 100, 500, 400);
    const row = box(110, 200, 490, 224);
    const wide = placeBeside(popup, row, inside(null, 1200, 800), 360, 200);
    expect(wide).toMatchObject({ left: 504, top: 200, over: false });
    // Room for less than can be read: over the popup, but never over the row.
    const area = inside(null, 640, 420);
    for (const [top, height] of [[110, 300], [200, 300], [360, 300]]) {
      const at = box(110, top, 490, top + 24);
      const placed = placeBeside(popup, at, area, 360, height);
      const bottom = placed.top + Math.min(height, placed.maxHeight);
      expect(placed.over).toBe(true);
      expect(placed.top >= at.bottom || bottom <= at.top).toBe(true);
      expect(placed.top >= area.top && bottom <= area.bottom && placed.left >= area.left && placed.left + 360 <= area.right).toBe(true);
    }
  });
});

/** An annotation as the core sends it: `type` is the label of its value type (`@en`, a datatype's short name). */
function annotation(property: string, type: string, text: string, iri = `http://e/${property}`): ReferenceAnnotation {
  return {
    id: { doc: 0, key: 0 },
    editable: false,
    cell: {
      property: { type: "Entity", kind: "AnnotationProperty", iri, text: property },
      value: {
        text,
        value_type: type.startsWith("@") ? { type: "Language", tag: type.slice(1) } : type === "" ? { type: "Plain" } : { type: "Datatype", iri: `http://e/${type}` },
        display: { markdown: false, blocks: [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text, bold: false, italic: false }] }] },
        type_label: type,
      },
    },
  };
}

describe("place of menus", () => {
  const window = { width: 900, height: 680 };

  it("a_menu_stays_where_it_fits", () => {
    expect(placeMenu({ left: 100, top: 50, flipLeft: null }, { width: 200, height: 300 }, window)).toEqual({ left: 100, top: 50 });
  });

  it("a_submenu_flips_to_the_left_of_its_parent_and_moves_up_at_the_edges", () => {
    // Right of a parent menu whose left edge is at 600, low in the window.
    expect(placeMenu({ left: 898, top: 650, flipLeft: 600 }, { width: 230, height: 100 }, window)).toEqual({ left: 370, top: 576 });
  });

  it("a_menu_without_a_parent_shifts_into_the_window_and_never_above_it", () => {
    expect(placeMenu({ left: 800, top: 10, flipLeft: null }, { width: 200, height: 900 }, window)).toEqual({ left: 696, top: 4 });
  });

  it("a_menu_never_goes_past_the_left_edge", () => {
    // Flipped left of a parent near the left edge, and wider than the window.
    expect(placeMenu({ left: 300, top: 10, flipLeft: 100 }, { width: 700, height: 100 }, window)).toEqual({ left: 4, top: 10 });
    expect(placeMenu({ left: 10, top: 10, flipLeft: null }, { width: 1000, height: 100 }, window)).toEqual({ left: 4, top: 10 });
  });
});

describe("annotations in a popup", () => {
  it("annotations_merged", () => {
    const lines = annotationLines([
      annotation("rdfs:label", "@en", "Machine"),
      annotation("skos:altLabel", "@en", "Device"),
      annotation("rdfs:label", "@de", "Maschine"),
      annotation("skos:altLabel", "@en", "Apparatus"),
      annotation("rdfs:label", "@en", "Machinery"),
    ]);
    expect(lines.map((l) => [l.property, l.type, l.values.map((v) => firstText(v.blocks))])).toEqual([
      ["rdfs:label", "@en", ["Machine", "Machinery"]],
      ["skos:altLabel", "@en", ["Device", "Apparatus"]],
      ["rdfs:label", "@de", ["Maschine"]],
    ]);
  });

  it("annotations_are_grouped_by_property_iri_not_by_how_it_is_written", () => {
    const lines = annotationLines([
      // One property, written with two prefixes (two documents).
      annotation("ex:note", "", "one", "urn:note"),
      annotation("alias:note", "", "two", "urn:note"),
      // Two properties written alike.
      annotation("ex:same", "", "three", "urn:first:same"),
      annotation("ex:same", "", "four", "urn:second:same"),
    ]);
    expect(lines.map((l) => [l.property, l.values.map((v) => firstText(v.blocks))])).toEqual([
      ["ex:note", ["one", "two"]],
      ["ex:same", ["three"]],
      ["ex:same", ["four"]],
    ]);
    expect(new Set(lines.map((l) => l.key)).size).toBe(3);
  });

  it("annotations_are_grouped_by_value_type_not_by_its_label", () => {
    const typed = (label: string, datatype: string, text: string): ReferenceAnnotation => {
      const a = annotation("rdfs:comment", label, text);
      return { ...a, cell: { ...a.cell, value: { ...a.cell.value, value_type: { type: "Datatype", iri: datatype } } } };
    };
    const lines = annotationLines([typed("ex:t", "urn:a:t", "a"), typed("ex:t", "urn:b:t", "b"), typed("other:t", "urn:a:t", "c")]);
    expect(lines.map((l) => [l.type, l.values.map((v) => firstText(v.blocks))])).toEqual([
      ["ex:t", ["a", "c"]],
      ["ex:t", ["b"]],
    ]);
  });

  it("many_values_of_one_property_stay_in_one_line_in_their_order", () => {
    const values = Array.from({ length: 12 }, (_, i) => annotation("rdfs:label", "@en", `v${i}`));
    const lines = annotationLines(values);
    expect(lines).toHaveLength(1);
    expect(lines[0].values.map((v) => firstText(v.blocks))).toEqual(values.map((_, i) => `v${i}`));
  });

  it("no_annotations_make_no_lines", () => {
    expect(annotationLines([])).toEqual([]);
  });
});
