import { describe, expect, it } from "vitest";
import { fitted, DEFAULT_SIZES, MIN_SIDE, ToolLayout, type StripeEntry } from "./layout.svelte";

/** The tool windows of one kind, hidden left top by default. */
const KINDS = ["classes", "objectProperties", "dataProperties", "annotationProperties", "individuals", "datatypes"];

function buttons(entries: StripeEntry[]): string[] {
  return entries.map((e) => (e.kind === "button" ? `${e.id}${e.on ? "*" : ""}` : e.kind === "separator" ? "|" : "~"));
}

describe("tool window layout", () => {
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
    const again = new ToolLayout();
    again.restore(layout.snapshot());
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
