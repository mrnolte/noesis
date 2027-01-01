import { describe, expect, it } from "vitest";
import { fitted, DEFAULT_SIZES, MIN_SIDE, ToolLayout, type StripeEntry } from "./layout.svelte";

/** The tool windows of one kind, hidden left top by default. */
const KINDS = ["classes", "objectProperties", "dataProperties", "annotationProperties", "individuals", "datatypes"];

function buttons(entries: StripeEntry[]): string[] {
  return entries.map((e) => (e.kind === "button" ? `${e.id}${e.on ? "*" : ""}` : e.kind === "separator" ? "|" : "~"));
}

describe("tool window layout", () => {
  /** A layout in a work area as large as a window. */
  function measured() {
    const layout = new ToolLayout();
    layout.room = { width: 1200, height: 900 };
    return layout;
  }

  it("a_header_restores_the_size_until_the_user_resizes_the_tool", () => {
    const layout = measured();
    const before = { ...layout.sizes };
    layout.toggleSize("entities");
    expect(layout.sizes.left).toBeGreaterThan(before.left);
    expect(layout.sizes.leftSplit).toBeGreaterThan(before.leftSplit);
    layout.toggleSize("entities");
    expect(layout.sizes).toEqual(before);
    layout.toggleSize("entities");
    layout.resize("left", 350);
    layout.toggleSize("entities");
    expect(layout.sizes.left).toBeGreaterThan(350);
    layout.toggleSize("entities");
    expect(layout.sizes.left).toBe(350);
  });

  it("tools_at_the_side_and_at_the_bottom_grow_and_shrink_each_for_itself", () => {
    const layout = measured();
    const before = { ...layout.sizes };
    layout.toggleSize("entities");
    const { left } = layout.sizes;
    layout.toggleSize("problems");
    expect(layout.sizes.left).toBe(left);
    expect(layout.sizes.bottom).toBeGreaterThan(before.bottom);
    // Another size changed by hand is none of theirs.
    layout.resize("rightSplit", 0.3);
    layout.toggleSize("entities");
    expect(layout.sizes.left).toBe(before.left);
    expect(layout.sizes.bottom).toBeGreaterThan(before.bottom);
    layout.toggleSize("problems");
    expect(layout.sizes).toEqual({ ...before, rightSplit: 0.3 });
  });

  it("a_tool_takes_the_room_of_a_grown_one_beside_it_and_gives_back_the_first_sizes", () => {
    const layout = measured();
    layout.show("notifications");
    const before = { ...layout.sizes };
    for (const other of ["project", "notifications"] as const) {
      layout.toggleSize("entities");
      layout.toggleSize(other);
      expect([layout.grown("entities"), layout.grown(other)]).toEqual([false, true]);
      layout.toggleSize(other);
      expect(layout.sizes).toEqual(before);
    }
  });

  it("a_side_held_at_its_size_grows_too", () => {
    const layout = measured();
    layout.show("notifications");
    const at = { room: layout.room, beside: { left: true, right: true } };
    layout.resize("right", 400, at);
    const { held } = layout;
    expect(held?.side).toBe("left");
    layout.toggleSize("entities");
    const shown = () => fitted(layout.sizes, at.room, at.beside, layout.held).sizes;
    expect(shown().left).toBeGreaterThan(500);
    layout.toggleSize("entities");
    expect(layout.held).toEqual(held);
    expect(shown().left).toBe(DEFAULT_SIZES.left);
  });

  it("floating_tools_grow_each_for_itself", () => {
    const layout = measured();
    const boxes = { entities: { x: 10, y: 10, w: 300, h: 300 }, project: { x: 50, y: 50, w: 400, h: 200 } };
    for (const id of ["entities", "project"] as const) {
      layout.setMode(id, "float");
      layout.setFloat(id, boxes[id]);
      layout.toggleSize(id);
      expect(layout.floats[id]).toEqual({ x: 0, y: 0, w: 1200, h: 900 });
    }
    layout.toggleSize("entities");
    layout.toggleSize("project");
    expect(layout.floats).toEqual(boxes);
  });

  it("restore_default_layout_keeps_tabs", () => {
    const layout = new ToolLayout();
    layout.moveTo("project", "br");
    layout.setMode("entities", "float");
    layout.resize("left", 400);
    layout.toggleMaximized();
    expect(layout.maximized).toBe(true);
    // Tabs and groups are not the layout's: only tool windows and Maximize Editor go back to the default.
    layout.restoreDefault();
    expect(layout.maximized).toBe(false);
    expect(buttons(layout.stripe("left"))).toEqual(["entities*", ...KINDS, "|", "project*", "~", "problems*"]);
    expect(layout.tools.entities.mode).toBe("pinned");
    expect(layout.sizes).toEqual(DEFAULT_SIZES);
  });

  it("stripes_follow_slots", () => {
    const layout = new ToolLayout();
    // Default: Entities left top, Project left bottom.
    expect(buttons(layout.stripe("left"))).toEqual(["entities*", ...KINDS, "|", "project*", "~", "problems*"]);
    // Notifications right bottom, hidden; Language bottom right, hidden.
    expect(buttons(layout.stripe("right"))).toEqual(["notifications", "~", "language"]);
    layout.moveTo("project", "br");
    expect(buttons(layout.stripe("left"))).toEqual(["entities*", ...KINDS, "~", "problems*"]);
    expect(buttons(layout.stripe("right"))).toEqual(["notifications", "~", "project*", "language"]);
    layout.hide("project");
    expect(buttons(layout.stripe("right"))).toEqual(["notifications", "~", "project", "language"]);
  });

  it("one_visible_per_slot", () => {
    const layout = new ToolLayout();
    layout.moveTo("project", "lt");
    expect(layout.tools.entities.visible).toBe(false);
    expect(layout.docked("lt")).toBe("project");
    layout.show("entities");
    expect(layout.tools.project.visible).toBe(false);
    expect(layout.docked("lt")).toBe("entities");
    // A floating one takes no slot: both show.
    layout.setMode("project", "float");
    expect(layout.tools.entities.visible).toBe(true);
    expect(layout.floating()).toEqual(["project"]);
  });

  it("move_to_slot_docks_pinned", () => {
    const layout = new ToolLayout();
    layout.setMode("entities", "window");
    expect(layout.windowed()).toEqual(["entities"]);
    layout.moveTo("entities", "rt");
    expect(layout.tools.entities).toEqual({ slot: "rt", mode: "pinned", visible: true });
    // Unpinned stays unpinned when it moves.
    layout.setMode("project", "unpinned");
    layout.moveTo("project", "bl");
    expect(layout.tools.project).toEqual({ slot: "bl", mode: "unpinned", visible: true });
  });

  it("unpinned_hides_on_focus_loss", () => {
    const layout = new ToolLayout();
    layout.focusLeft("entities");
    expect(layout.tools.entities.visible).toBe(true);
    layout.setMode("entities", "unpinned");
    expect(layout.docked("lt")).toBe("entities");
    layout.focusLeft("entities");
    expect(layout.tools.entities.visible).toBe(false);
  });

  it("undocked_overlays_and_hides_on_focus_loss", () => {
    const layout = new ToolLayout();
    layout.setMode("entities", "undock");
    expect(layout.docked("lt")).toBe(null);
    expect(layout.undocked("lt")).toBe("entities");
    layout.focusLeft("entities");
    expect(layout.undocked("lt")).toBe(null);
  });

  it("grid_without_hidden_slots", () => {
    const layout = new ToolLayout();
    expect([layout.docked("lt"), layout.docked("lb"), layout.docked("rt"), layout.docked("bl")]).toEqual(["entities", "project", null, "problems"]);
    layout.hide("entities");
    expect(layout.docked("lt")).toBe(null);
    layout.setMode("project", "float");
    expect(layout.docked("lb")).toBe(null);
  });

  it("hide_all_tool_windows", () => {
    const layout = new ToolLayout();
    layout.setMode("project", "window");
    layout.hideAll();
    expect(Object.values(layout.tools).every((t) => !t.visible)).toBe(true);
    expect(layout.windowed()).toEqual([]);
  });

  it("resize_respects_minimum", () => {
    const layout = new ToolLayout();
    layout.resize("left", 20);
    expect(layout.sizes.left).toBe(MIN_SIDE);
    layout.resize("leftSplit", 0.99);
    expect(layout.sizes.leftSplit).toBeLessThan(0.9);
    layout.resetSize("left");
    expect(layout.sizes.left).toBe(DEFAULT_SIZES.left);
  });

  it("a_size_set_in_a_larger_window_leaves_the_editor_its_room", () => {
    const set = { ...DEFAULT_SIZES, left: 3000, right: 900, bottom: 2000 };
    const { sizes, max } = fitted(set, { width: 1000, height: 600 }, { left: true, right: true });
    expect(1000 - sizes.left - sizes.right).toBeGreaterThanOrEqual(200);
    expect(sizes.right).toBeGreaterThanOrEqual(MIN_SIDE);
    expect(600 - sizes.bottom).toBeGreaterThanOrEqual(120);
    // No divider can take what is left to the editor.
    expect(max).toEqual({ left: sizes.left, right: sizes.right, bottom: sizes.bottom });
    // With room for all, and before it is known, they are as set.
    expect(fitted(DEFAULT_SIZES, { width: 1200, height: 700 }, { left: true, right: true }).sizes).toEqual(DEFAULT_SIZES);
    expect(fitted(set, null, { left: true, right: true }).sizes).toEqual(set);
  });

  it("a_side_made_narrower_gives_its_room_to_the_editor_and_gets_it_back", () => {
    const layout = new ToolLayout();
    layout.sizes = { ...DEFAULT_SIZES, left: 400, right: 900 };
    const small = { width: 1000, height: 600 };
    const both = { left: true, right: true };
    const shown = (width = 1000) => fitted(layout.sizes, { width, height: 600 }, both, layout.held).sizes;
    const before = shown();
    layout.resize("left", before.left - 100, { room: small, beside: both });
    expect(shown()).toMatchObject({ left: before.left - 100, right: before.right });
    layout.resize("left", before.left, { room: small, beside: both });
    expect(shown()).toMatchObject({ left: before.left, right: before.right });
    // What the window grows by goes to the side that has less than was set, up to that.
    expect(shown(1010).right).toBe(before.right + 10);
    expect(shown(3000).right).toBe(900);
    // The side that is changed itself is no longer held.
    layout.resize("left", before.left - 100, { room: small, beside: both });
    layout.resize("right", before.right + 50, { room: small, beside: both });
    expect(shown()).toMatchObject({ left: before.left - 100, right: before.right + 50 });
    // Alone, a side has all the room it was set to.
    expect(fitted({ ...layout.sizes, right: 700 }, small, { left: false, right: true }, layout.held).sizes.right).toBe(700);
  });

  it("a_key_that_moves_nothing_keeps_the_size_set_in_a_larger_window", () => {
    const layout = new ToolLayout();
    layout.sizes = { ...DEFAULT_SIZES, right: 900, bottom: 700 };
    const at = { room: { width: 1000, height: 600 }, beside: { left: true, right: true } };
    const { sizes } = fitted(layout.sizes, at.room, at.beside, layout.held);
    layout.resize("right", sizes.right + 10, at);
    layout.resize("bottom", sizes.bottom + 10, at);
    expect(layout.sizes).toMatchObject({ right: 900, bottom: 700 });
    layout.resize("right", sizes.right - 10, at);
    expect(layout.sizes.right).toBe(sizes.right - 10);
    layout.resetSize("bottom", at);
    expect(layout.sizes.bottom).toBe(DEFAULT_SIZES.bottom);
  });

  it("restore_takes_only_sizes_a_divider_could_set", () => {
    const layout = new ToolLayout();
    layout.restore({ sizes: { left: 1, right: 300, bottom: Number.POSITIVE_INFINITY, leftSplit: 2, rightSplit: 0.3, bottomSplit: 0.05 } });
    expect(layout.sizes).toEqual({ ...DEFAULT_SIZES, right: 300, rightSplit: 0.3 });
  });

  it("restore_drops_floating_boxes_without_a_size", () => {
    const layout = new ToolLayout();
    layout.restore({
      floats: {
        entities: { x: 0, y: 0, w: -5, h: 0 },
        project: { x: 10, y: Number.NaN, w: 200, h: 200 },
        problems: { x: 10, y: 20, w: 300, h: 200 },
      },
    });
    expect(layout.floats).toEqual({ problems: { x: 10, y: 20, w: 300, h: 200 } });
  });

  it("a_kept_layout_comes_back_as_it_was", () => {
    const layout = new ToolLayout();
    layout.resize("left", 320);
    layout.resize("bottomSplit", 0.7);
    layout.setFloat("entities", { x: 5, y: 6, w: 300, h: 240 });
    // The right side is held at what it showed as the left one was dragged.
    layout.held = { side: "right", size: 240, room: 1000 };
    const again = new ToolLayout();
    again.restore(layout.snapshot());
    expect(again.held).toEqual(layout.held);
    again.restore({ ...layout.snapshot(), held: { side: "top", size: 240, room: 1000 } });
    expect(again.held).toBeNull();
    again.restore({ ...layout.snapshot(), held: { side: "left", size: Number.NaN, room: 1000 } });
    expect(again.held).toBeNull();
    // Of a damaged file: a side would get no width, or less than none.
    for (const held of [{ size: 0, room: 1000 }, { size: -240, room: 1000 }, { size: 20, room: 1000 }, { size: 240, room: 0 }, { size: 240, room: -1000 }]) {
      again.restore({ ...layout.snapshot(), held: { side: "left", ...held } });
      expect(again.held, JSON.stringify(held)).toBeNull();
    }
    expect(again.sizes).toEqual(layout.sizes);
    expect(again.floats).toEqual(layout.floats);
  });

  it("maximize_editor_and_restore_layout", () => {
    const layout = new ToolLayout();
    layout.hide("project");
    layout.toggleMaximized();
    expect(layout.maximized).toBe(true);
    expect(layout.tools.entities.visible).toBe(false);
    // Again: what showed before shows again, and only that.
    layout.toggleMaximized();
    expect(layout.maximized).toBe(false);
    expect([layout.tools.entities.visible, layout.tools.project.visible]).toEqual([true, false]);
    // A tool window shown while maximized: the next press maximizes again.
    layout.toggleMaximized();
    layout.show("project");
    expect(layout.maximized).toBe(false);
    layout.toggleMaximized();
    expect([layout.tools.entities.visible, layout.tools.project.visible]).toEqual([false, false]);
    layout.toggleMaximized();
    expect(layout.tools.project.visible).toBe(true);
  });
});

describe("order on the stripes", () => {
  it("place_button_before_another", () => {
    const layout = new ToolLayout();
    layout.place("classes", "entities");
    expect(buttons(layout.stripe("left")).slice(0, 2)).toEqual(["classes", "entities*"]);
    // At the end of its slot.
    layout.place("classes", null);
    expect(buttons(layout.stripe("left"))).toEqual(["entities*", ...KINDS.slice(1), "classes", "|", "project*", "~", "problems*"]);
    // Another slot: before the one there.
    layout.moveTo("individuals", "lb");
    layout.place("individuals", "project");
    expect(buttons(layout.stripe("left")).slice(-4)).toEqual(["individuals*", "project", "~", "problems*"]);
  });

  it("order_is_kept_and_restored", () => {
    const layout = new ToolLayout();
    layout.place("datatypes", "entities");
    const kept = layout.snapshot();
    const again = new ToolLayout();
    again.restore({ ...kept, order: kept.order });
    expect(again.order).toEqual(layout.order);
    // Unknown ones go, missing ones come where the default has them.
    const partial = new ToolLayout();
    partial.restore({ order: ["project", "nonsense", "entities"] });
    expect(partial.order).toHaveLength(11);
    // The kept ones keep their order.
    expect(partial.order.indexOf("project")).toBeLessThan(partial.order.indexOf("entities"));
    layout.restoreDefault();
    expect(layout.order[0]).toBe("entities");
  });
});
