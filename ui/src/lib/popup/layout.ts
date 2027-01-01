// Placement of context popups and menus, and annotation grouping.

import type { LiteralText, ReferenceAnnotation } from "../api/bindings";
import { shownToken } from "../names.svelte";

const MIN_WIDTH = 320;
const MAX_WIDTH = 560;
export const MAX_HEIGHT = 420;
/** The distance to the edge of the bounds and to the reference. */
const MARGIN = 8;
export const GAP = 4;

export type Box = { left: number; top: number; right: number; bottom: number };
export type Placed = { left: number; top: number; maxHeight: number; maxWidth: number; minWidth: number };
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

/** A popup of `width` × `height` (its natural size) at `reference` in `area`: below or above it, on the
 *  preferred side while it fits there, else on the side with more room; never over the reference, never out of
 *  `area`, at its edge for a reference scrolled out of it; higher content scrolls. */
export function place(reference: Box, area: Box, width: number, height: number, limits: Limits = CONTEXT): Placed {
  const within = (y: number) => Math.max(area.top, Math.min(y, area.bottom));
  const rect = { left: reference.left, right: reference.right, top: within(reference.top), bottom: within(reference.bottom) };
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

/** How far inside a popup the pointer stays when its content changes size. */
const INSET = 12;

/** `placed` for a popup of `size` at the reference `rect`, moved so that the pointer in it stays in it: away from the
 *  reference and never out of `area`. */
export function holding(placed: Placed, size: { width: number; height: number }, pointer: { x: number; y: number }, rect: Box, area: Box): Placed {
  const width = Math.min(Math.max(size.width, placed.minWidth), placed.maxWidth);
  const height = Math.min(size.height, placed.maxHeight);
  const below = placed.top >= rect.bottom;
  const inset = (length: number) => Math.min(INSET, length / 2);
  /** The start nearest to `start` with `at` within the length, between `least` and `most`. */
  const around = (start: number, length: number, at: number, least: number, most: number) =>
    Math.max(least, Math.min(most, Math.min(at - inset(length), Math.max(at + inset(length) - length, start))));
  return {
    ...placed,
    left: around(placed.left, width, pointer.x, area.left, area.right - width),
    top: below ? around(placed.top, height, pointer.y, placed.top, area.bottom - height) : around(placed.top, height, pointer.y, area.top, placed.top),
  };
}

/** One line of a popup: the values of the annotations with the same property and value type. */
type AnnotationLine = { key: string; property: string; type: string; values: LiteralText[] };

/** From this many values on, a line shows one less and „+n More“. */
export const MANY = 8;

/** The annotations as lines, in the order of their first value. A line is one property (its IRI) and one value type,
 *  however they are written; it shows the name of the property. */
export function annotationLines(annotations: ReferenceAnnotation[]): AnnotationLine[] {
  const lines = new Map<string, AnnotationLine>();
  for (const annotation of annotations) {
    const { property, value } = annotation.cell;
    const identity = "iri" in property ? property.iri : property.text;
    const key = JSON.stringify([identity, value.value_type]);
    const line = lines.get(key);
    if (line) line.values.push(value.display);
    else lines.set(key, { key, property: shownToken(property), type: value.type_label, values: [value.display] });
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

/** The least width a preview beside a popup needs to be read. */
const BESIDE_MIN = 240;

/** The preview of `row` of the popup `popup`: beside the popup, on the side with more room, its top at the row. Without
 *  room there it goes over the popup (`over`), below or above the row and never over it. */
export function placeBeside(popup: Box, row: Box, area: Box, width: number, height: number): Placed & { over: boolean } {
  const room = Math.max(area.right - (popup.right + GAP), popup.left - GAP - area.left);
  return room >= BESIDE_MIN ? { ...placeSide(popup, row.top, area, width, height), over: false } : { ...place(row, area, width, height), over: true };
}
