import { describe, expect, it } from "vitest";
import type { Point } from "../drag/drag.svelte";
import { ToolLayout } from "./layout.svelte";
import { applyToolDrop, slotRect, toolTarget, type WorkGeometry } from "./drop";

/** A 1000 × 700 window: stripes of 40 px left and right, the work area between them from y 40 to 680. */
const GEO: WorkGeometry = {
  width: 1000,
  height: 700,
  left: { x: 0, y: 40, w: 40, h: 640 },
  right: { x: 960, y: 40, w: 40, h: 640 },
  center: { x: 40, y: 40, w: 920, h: 640 },
};

function at(x: number, y: number): Point {
  return { x, y, screenX: x + 200, screenY: y + 100 };
}

describe("dropping tool windows", () => {
  it("the_preview_is_no_larger_than_the_area_will_be", () => {
    const layout = new ToolLayout();
    layout.resize("left", 5000);
    layout.resize("bottom", 5000);
    const { w, h } = slotRect("lt", GEO.center, layout, "entities");
    expect(w).toBeLessThan(GEO.center.w - 100);
    expect(h).toBeGreaterThan(50);
  });

  it("tool_slot_targets_and_preview_rect", () => {
    const layout = new ToolLayout();
    // Default: Entities left top, Project left bottom. Dragging Project to the right edge, upper half.
    const right = toolTarget(at(900, 100), GEO, layout, "project");
    expect(right?.value).toEqual({ type: "slot", slot: "rt" });
    expect(right?.label).toBe("Right Top");
    // Alone on the right: the height above the Problems window (bottom, 190 px), 280 px wide.
    expect(right?.preview).toEqual({ x: 680, y: 40, w: 280, h: 444 });
    // Back to left bottom: below Entities, at the split.
    const leftBottom = toolTarget(at(60, 600), GEO, layout, "project");
    expect(leftBottom?.value).toEqual({ type: "slot", slot: "lb" });
    expect(leftBottom?.preview).toEqual({ x: 40, y: 265, w: 260, h: 219 });
    // Bottom edge, right half (the corners belong to the sides).
    const bottom = toolTarget(at(650, 660), GEO, layout, "project");
    expect(bottom?.value).toEqual({ type: "slot", slot: "br" });
    expect(bottom?.preview).toEqual({ x: 503, y: 680 - 190, w: 457, h: 190 });
  });

  it("drop_on_stripe_sets_slot", () => {
    const layout = new ToolLayout();
    // The left stripe: top 40 % left top, then left bottom, the rest Bottom left.
    expect(toolTarget(at(20, 100), GEO, layout, "entities")?.value).toEqual({ type: "slot", slot: "lt", before: null });
    expect(toolTarget(at(20, 400), GEO, layout, "entities")?.value).toEqual({ type: "slot", slot: "lb", before: null });
    expect(toolTarget(at(20, 650), GEO, layout, "entities")?.value).toEqual({ type: "slot", slot: "bl", before: null });
    expect(toolTarget(at(980, 650), GEO, layout, "entities")?.value).toEqual({ type: "slot", slot: "br", before: null });
    applyToolDrop(layout, "entities", { type: "slot", slot: "rb" });
    expect(layout.tools.entities).toEqual({ slot: "rb", mode: "pinned", visible: true });
    // The title bar is no target.
    expect(toolTarget(at(500, 20), GEO, layout, "entities")).toBeNull();
  });

  it("drop_on_stripe_between_buttons_marks_the_place", () => {
    const layout = new ToolLayout();
    // Two buttons left top at y 50 and 80 (24 high), Project left bottom at 300.
    const geo = {
      ...GEO,
      buttons: [
        { id: "entities" as const, rect: { x: 6, y: 50, w: 28, h: 24 } },
        { id: "classes" as const, rect: { x: 6, y: 80, w: 28, h: 24 } },
        { id: "project" as const, rect: { x: 6, y: 300, w: 28, h: 24 } },
      ],
    };
    // Above the middle of Classes: before it, the mark right above it.
    const target = toolTarget(at(20, 82), geo, layout, "datatypes");
    expect(target?.value).toEqual({ type: "slot", slot: "lt", before: "classes" });
    expect(target?.preview).toMatchObject({ y: 78, h: 2 });
    // Over Project, below its middle: after it, at the end of left bottom.
    expect(toolTarget(at(20, 320), geo, layout, "datatypes")?.value).toEqual({ type: "slot", slot: "lb", before: null });
    if (target) applyToolDrop(layout, "datatypes", target.value);
    expect(layout.inSlot("lt").slice(0, 3)).toEqual(["entities", "datatypes", "classes"]);
    expect(layout.tools.datatypes.visible).toBe(true);
  });

  it("drop_in_editor_center_floats", () => {
    const layout = new ToolLayout();
    // Its head under the pointer.
    const target = toolTarget(at(500, 150), GEO, layout, "entities");
    expect(target?.label).toBe("Float");
    expect(target?.value).toEqual({ type: "float", box: { x: 420, y: 98, w: 340, h: 440 } });
    expect(target?.preview).toEqual({ x: 460, y: 138, w: 340, h: 440 });
    // Lower down it stays inside the work area.
    expect(toolTarget(at(500, 400), GEO, layout, "entities")?.value).toEqual({ type: "float", box: { x: 420, y: 200, w: 340, h: 440 } });
    if (target) applyToolDrop(layout, "entities", target.value);
    expect(layout.tools.entities.mode).toBe("float");
    expect(layout.floats.entities).toEqual({ x: 420, y: 98, w: 340, h: 440 });
  });

  it("drop_outside_opens_window", () => {
    const layout = new ToolLayout();
    const target = toolTarget(at(1200, 300), GEO, layout, "project");
    expect(target).toEqual({ value: { type: "window", x: 1400, y: 400 }, label: "Open in Window", preview: null });
    if (target) applyToolDrop(layout, "project", target.value);
    expect(layout.tools.project.mode).toBe("window");
    expect(layout.windowAt.project).toEqual({ x: 1400, y: 400 });
  });

  it("slot_preview_leaves_room_for_bottom", () => {
    const layout = new ToolLayout();
    layout.moveTo("project", "bl");
    // Entities to the right: above the bottom row Project takes.
    expect(slotRect("rt", GEO.center, layout, "entities")).toEqual({ x: 680, y: 40, w: 280, h: 640 - 196 });
  });
});
