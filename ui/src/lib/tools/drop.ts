// Map CSS pointer coordinates to stripe insertion, docking or floating geometry.
// Drops outside the viewport carry screen coordinates for a native window.

import { outside, type DropTarget, type Point, type Rect } from "../drag/drag.svelte";
import { fitted, GAP, SLOTS, type Box, type Slot, type ToolId, type ToolLayout } from "./layout.svelte";
import { t, worded } from "../i18n/i18n.svelte";

/** What a drop does to the tool window; on a stripe it goes right before the button `before` (`null`: at the end of
 *  its slot). */
type ToolDrop =
  | { type: "slot"; slot: Slot; before?: ToolId | null }
  | { type: "float"; box: Box }
  | { type: "window"; x: number; y: number };

/** The measured areas of the project window, in window coordinates. */
export interface WorkGeometry {
  width: number;
  height: number;
  left: Rect;
  right: Rect;
  /** The area between the stripes: docked tool windows and the editor. */
  center: Rect;
  /** The buttons on the stripes, for the insertion mark. */
  buttons?: { id: ToolId; rect: Rect }[];
}

/** The share of the work area at each edge that docks; the rest floats. */
export const EDGE = 0.22;
/** The size of a new floating tool window (as „View Mode ▸ Float“). */
const FLOAT_SIZE = { w: 340, h: 440 };

function inside(rect: Rect, p: { x: number; y: number }): boolean {
  return p.x >= rect.x && p.x < rect.x + rect.w && p.y >= rect.y && p.y < rect.y + rect.h;
}

function label(slot: Slot): string {
  const name = SLOTS.find(([s]) => s === slot)?.[1];
  return name ? worded(name) : slot;
}

/** Whether another tool window than `id` takes room in `slot`. */
function taken(layout: ToolLayout, slot: Slot, id: ToolId): boolean {
  const there = layout.docked(slot);
  return there !== null && there !== id;
}

/** The area tool window `id` takes when docked in `slot`, in the work area `center`. */
export function slotRect(slot: Slot, center: Rect, layout: ToolLayout, id: ToolId): Rect {
  const beside = (top: Slot, bottom: Slot) => slot === top || slot === bottom || taken(layout, top, id) || taken(layout, bottom, id);
  const s = fitted(layout.sizes, { width: center.w, height: center.h }, { left: beside("lt", "lb"), right: beside("rt", "rb") }, layout.held).sizes;
  if (slot === "bl" || slot === "br") {
    const other: Slot = slot === "bl" ? "br" : "bl";
    const y = center.y + center.h - s.bottom;
    if (!taken(layout, other, id)) return { x: center.x, y, w: center.w, h: s.bottom };
    const first = (center.w - GAP) * s.bottomSplit;
    return slot === "bl"
      ? { x: center.x, y, w: first, h: s.bottom }
      : { x: center.x + first + GAP, y, w: center.w - first - GAP, h: s.bottom };
  }
  const leftSide = slot === "lt" || slot === "lb";
  const w = leftSide ? s.left : s.right;
  const x = leftSide ? center.x : center.x + center.w - w;
  const bottom = taken(layout, "bl", id) || taken(layout, "br", id) ? s.bottom + GAP : 0;
  const h = center.h - bottom;
  const top = slot === "lt" || slot === "rt";
  const other: Slot = leftSide ? (top ? "lb" : "lt") : top ? "rb" : "rt";
  if (!taken(layout, other, id)) return { x, y: center.y, w, h };
  const first = (h - GAP) * (leftSide ? s.leftSplit : s.rightSplit);
  return top ? { x, y: center.y, w, h: first } : { x, y: center.y + first + GAP, w, h: h - first - GAP };
}

function slotTarget(slot: Slot, geo: WorkGeometry, layout: ToolLayout, id: ToolId): DropTarget<ToolDrop> {
  return { value: { type: "slot", slot }, label: label(slot), preview: slotRect(slot, geo.center, layout, id) };
}

/** A drop on a stripe: into the slot of the button under the pointer, else of the zone (top 40 %, bottom 30 %, Bottom);
 *  before the first button of the slot below the pointer. The preview is a mark between the buttons. */
function stripeTarget(point: Point, stripe: Rect, slots: Slot[], geo: WorkGeometry, layout: ToolLayout, id: ToolId): DropTarget<ToolDrop> {
  // The buttons on this stripe but the dragged one's.
  const buttons = (geo.buttons ?? []).filter((b) => b.id !== id && b.rect.x >= stripe.x && b.rect.x < stripe.x + stripe.w);
  const over = buttons.find((b) => point.y >= b.rect.y - 4 && point.y < b.rect.y + b.rect.h + 4);
  const at = (point.y - stripe.y) / stripe.h;
  const slot = over ? layout.tools[over.id].slot : at < 0.4 ? slots[0] : at < 0.7 ? slots[1] : slots[2];
  const mine = buttons.filter((b) => layout.tools[b.id].slot === slot).sort((a, b) => a.rect.y - b.rect.y);
  const next = mine.find((b) => b.rect.y + b.rect.h / 2 > point.y) ?? null;
  const last = mine[mine.length - 1];
  const y = next ? next.rect.y - 2 : last ? last.rect.y + last.rect.h + 1 : Math.max(stripe.y, Math.min(stripe.y + stripe.h - 2, point.y));
  return {
    value: { type: "slot", slot, before: next?.id ?? null },
    label: label(slot),
    preview: { x: stripe.x + 4, y, w: Math.max(0, stripe.w - 8), h: 2 },
  };
}

/** Where tool window `id` lands when released at `point`; `null` where it cannot (title bar, status bar). */
export function toolTarget(point: Point, geo: WorkGeometry, layout: ToolLayout, id: ToolId): DropTarget<ToolDrop> | null {
  if (outside(point, geo.width, geo.height)) {
    return { value: { type: "window", x: point.screenX, y: point.screenY }, label: t("drop-tool-window"), preview: null };
  }
  for (const [rect, slots] of [
    [geo.left, ["lt", "lb", "bl"]],
    [geo.right, ["rt", "rb", "br"]],
  ] as [Rect, Slot[]][]) {
    if (!inside(rect, point)) continue;
    return stripeTarget(point, rect, slots, geo, layout, id);
  }
  const c = geo.center;
  if (!inside(c, point)) return null;
  const rx = (point.x - c.x) / c.w;
  const ry = (point.y - c.y) / c.h;
  if (rx < EDGE) return slotTarget(ry < 0.5 ? "lt" : "lb", geo, layout, id);
  if (rx > 1 - EDGE) return slotTarget(ry < 0.5 ? "rt" : "rb", geo, layout, id);
  if (ry > 1 - EDGE) return slotTarget(rx < 0.5 ? "bl" : "br", geo, layout, id);
  // Float where it was released, its head under the pointer, inside the work area.
  const size = layout.floats[id] ?? FLOAT_SIZE;
  const x = Math.max(0, Math.min(c.w - size.w, point.x - c.x - 40));
  const y = Math.max(0, Math.min(c.h - size.h, point.y - c.y - 12));
  const box: Box = { x, y, w: size.w, h: size.h };
  return { value: { type: "float", box }, label: t("mode-float"), preview: { x: c.x + x, y: c.y + y, w: size.w, h: size.h } };
}

/** Applies a drop to the layout: docked pinned in a slot (as „Move To“), floating, or in a window of its own. */
export function applyToolDrop(layout: ToolLayout, id: ToolId, drop: ToolDrop) {
  if (drop.type === "slot") {
    layout.moveTo(id, drop.slot);
    if (drop.before !== undefined) layout.place(id, drop.before);
  } else if (drop.type === "float") {
    layout.setFloat(id, drop.box);
    layout.setMode(id, "float");
  } else {
    layout.placeWindow(id, { x: drop.x, y: drop.y });
    layout.setMode(id, "window");
  }
}
