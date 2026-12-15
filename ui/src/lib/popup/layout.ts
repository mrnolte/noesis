// Placement of context popups and menus, and annotation grouping.

import type { LiteralText, ReferenceAnnotation } from "../api/bindings";

const MIN_WIDTH = 320;
const MAX_WIDTH = 560;
export const MAX_HEIGHT = 420;
/** The distance to the edge of the bounds and to the reference. */
const MARGIN = 8;
export const GAP = 4;

export type Box = { left: number; top: number; right: number; bottom: number };
export type Placed = { left: number; top: number; maxHeight: number; maxWidth: number; minWidth: number; minHeight?: number };
/** The size a popup may take, the side of its anchor it goes to while it fits there (else the side with more room;
 *  with `keep` always, so that content changing its height does not move it over the anchor), and whether it lines up
 *  with the right edge of its anchor instead of the left. */
type Limits = {
  minWidth: number;
  maxWidth: number;
  maxHeight: number;
  prefer?: "below" | "above";
  keep?: boolean;
  end?: boolean;
};
/** The limits of context popups. */
export const CONTEXT: Limits = { minWidth: MIN_WIDTH, maxWidth: MAX_WIDTH, maxHeight: MAX_HEIGHT };

/** The bounds a popup stays in: `bounds` (an editor group, a tool window) inside the window, minus a margin. */
export function inside(bounds: Box | null, width: number, height: number): Box {
  const window = { left: 0, top: 0, right: width, bottom: height };
  const area = bounds
    ? {
        left: Math.max(window.left, bounds.left),
        top: Math.max(window.top, bounds.top),
        right: Math.min(window.right, bounds.right),
        bottom: Math.min(window.bottom, bounds.bottom),
      }
    : window;
  return { left: area.left + MARGIN, top: area.top + MARGIN, right: area.right - MARGIN, bottom: area.bottom - MARGIN };
}

/** The widths a popup may take in `area`. */
export function widths(area: Box, limits: Limits = CONTEXT): { minWidth: number; maxWidth: number } {
  const room = Math.max(0, area.right - area.left);
  return { minWidth: Math.min(limits.minWidth, room), maxWidth: Math.min(limits.maxWidth, room) };
}

/** A popup of `width` × `height` (its natural size) at the reference `rect` in `area`: below or above it, on the
 *  preferred side while it fits there, else on the side with more room; never over the reference, never out of
 *  `area`; higher content scrolls. */
export function place(rect: Box, area: Box, width: number, height: number, limits: Limits = CONTEXT): Placed {
  const { minWidth, maxWidth } = widths(area, limits);
  const below = Math.max(0, area.bottom - (rect.bottom + GAP));
  const above = Math.max(0, rect.top - GAP - area.top);
  const fits = (room: number) => Math.min(height, limits.maxHeight) <= room;
  const down =
    limits.prefer === "below" && (limits.keep || fits(below))
      ? true
      : limits.prefer === "above" && (limits.keep || fits(above))
        ? false
        : below >= above;
  const maxHeight = Math.min(limits.maxHeight, down ? below : above);
  const shown = Math.min(height, maxHeight);
  const top = down ? rect.bottom + GAP : rect.top - GAP - shown;
  const w = Math.min(Math.max(width, minWidth), maxWidth);
  const left = Math.max(area.left, Math.min(limits.end ? rect.right - w : rect.left, area.right - w));
  return { left, top, maxHeight, maxWidth, minWidth };
}

/** The distance of a menu to the edge of the window. */
const MENU_MARGIN = 4;

/** A menu of `size` asked for at `at` in a window of `window`: there while it fits; past the right edge a submenu
 *  goes left of its parent (`flipLeft`, the parent's left edge), another menu moves left; past the bottom it moves
 *  up. Never past the left or top edge: a menu bigger than the window shows its start. */
export function placeMenu(
  at: { left: number; top: number; flipLeft: number | null },
  size: { width: number; height: number },
  window: { width: number; height: number },
): { left: number; top: number } {
  const right = window.width - MENU_MARGIN;
  const bottom = window.height - MENU_MARGIN;
  const left = at.left + size.width > right ? Math.max(MENU_MARGIN, (at.flipLeft ?? right) - size.width) : at.left;
  const top = at.top + size.height > bottom ? Math.max(MENU_MARGIN, bottom - size.height) : at.top;
  return { left, top };
}

/** A popup that shows a target clicked in it: at the place of the one before and exactly as big. Bigger content
 *  scrolls, smaller leaves room, so that the pointer that clicked stays inside. */
export function placeSwapped(
  swapped: { left: number; top: number; bottom: number; width: number; height: number; above: boolean },
): Placed {
  return {
    left: swapped.left,
    top: swapped.top,
    maxHeight: swapped.height,
    minHeight: swapped.height,
    maxWidth: swapped.width,
    minWidth: swapped.width,
  };
}

/** One line of a popup: the values of the annotations with the same property and value type. */
type AnnotationLine = { key: string; property: string; type: string; values: LiteralText[] };

/** From this many values on, a line shows one less and „+n More“. */
export const MANY = 8;

/** The annotations as lines, in the order of their first value. A line is one property (its IRI) and one value type,
 *  however they are written; it shows them as its first annotation writes them. */
export function annotationLines(annotations: ReferenceAnnotation[]): AnnotationLine[] {
  const lines = new Map<string, AnnotationLine>();
  for (const annotation of annotations) {
    const { property, value } = annotation.cell;
    const identity = "iri" in property ? property.iri : property.text;
    const key = JSON.stringify([identity, value.value_type]);
    const line = lines.get(key);
    if (line) line.values.push(value.display);
    else lines.set(key, { key, property: property.text, type: value.type_label, values: [value.display] });
  }
  return [...lines.values()];
}

/** A popup of `width` × `height` beside the list `list`, its top at `rowTop` (the row it belongs to): on the side with
 *  more room, never over the list, within `area`. */
export function placeSide(
  list: Box,
  rowTop: number,
  area: Box,
  width: number,
  height: number,
  limits: Limits = CONTEXT,
): Placed & { right: boolean } {
  const rightRoom = Math.max(0, area.right - (list.right + GAP));
  const leftRoom = Math.max(0, list.left - GAP - area.left);
  const right = rightRoom >= leftRoom;
  const room = right ? rightRoom : leftRoom;
  const maxWidth = Math.min(limits.maxWidth, room);
  const minWidth = Math.min(limits.minWidth, room);
  const w = Math.min(Math.max(width, minWidth), maxWidth);
  const maxHeight = Math.min(limits.maxHeight, Math.max(0, area.bottom - area.top));
  const shown = Math.min(height, maxHeight);
  const top = Math.max(area.top, Math.min(rowTop, area.bottom - shown));
  const left = right ? list.right + GAP : list.left - GAP - w;
  return { left, top, maxHeight, maxWidth, minWidth, right };
}
