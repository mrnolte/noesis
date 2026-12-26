// Tab destinations from measured CSS-pixel geometry: bar insertion, center move, edge split or a new window.
// Local application delegates group invariants (including pinned ordering) to EditorGroups.

import type { Message } from "../api/bindings";
import { outside, type DropTarget, type Point, type Rect } from "../drag/drag.svelte";
import type { EditorGroups, Side } from "./groups.svelte";
import { gapIndex, TAB_GAP } from "./tabbar";
import { msg, t, worded } from "../i18n/i18n.svelte";

export type TabDrop =
  /** Into `group` before `index` of its tabs without the dragged one; `bar` on its tab bar, where a gap shows. */
  | { type: "move"; group: string; index: number; bar?: boolean }
  | { type: "split"; group: string; side: Side }
  | { type: "window"; x: number; y: number }
  /** Over another window of the project (`label`), which shows the preview. */
  | { type: "remote"; label: string; x: number; y: number };

/** A group as it shows: its island, tab bar, the strip of tabs with their widths in order (without the dragged one
 *  and without the gap) and how far it is scrolled, and its content; in window coordinates. */
export interface GroupGeometry {
  id: string;
  whole: Rect;
  bar: Rect;
  strip: Rect;
  widths: number[];
  scroll: number;
  content: Rect;
}

/** Half the size of the box in the middle of another group that moves the tab into it, as a share of its content;
 *  the rest splits, by the side the pointer is nearest to. */
const MOVE_BOX = 0.1;
const SPLIT_LABEL: Record<Side, Message> = { left: msg("action-split-left"), right: msg("action-split-right"), top: msg("action-split-up"), bottom: msg("action-split-down") };

function inside(rect: Rect, p: { x: number; y: number }): boolean {
  return p.x >= rect.x && p.x < rect.x + rect.w && p.y >= rect.y && p.y < rect.y + rect.h;
}

/** The half of `rect` at `side`. */
function half(rect: Rect, side: Side): Rect {
  switch (side) {
    case "left":
      return { ...rect, w: rect.w / 2 };
    case "right":
      return { ...rect, x: rect.x + rect.w / 2, w: rect.w / 2 };
    case "top":
      return { ...rect, h: rect.h / 2 };
    case "bottom":
      return { ...rect, y: rect.y + rect.h / 2, h: rect.h / 2 };
  }
}

/** The destination for tab `tab` at `point`; `null` outside eligible groups or where a split is forbidden. With
 *  `windows` false, outside the window is no target. */
export function tabTarget(
  point: Point,
  groups: GroupGeometry[],
  editors: EditorGroups,
  tab: string,
  size: { width: number; height: number },
  windows = true,
): DropTarget<TabDrop> | null {
  if (outside(point, size.width, size.height)) {
    return windows ? { value: { type: "window", x: point.screenX, y: point.screenY }, label: t("drop-new-window"), preview: null } : null;
  }
  for (const g of groups) {
    if (inside(g.bar, point)) {
      const index = gapIndex(g.widths, point.x - g.strip.x, TAB_GAP, g.scroll);
      return { value: { type: "move", group: g.id, index, bar: true }, label: "", preview: null };
    }
    if (!inside(g.whole, point)) continue;
    const rx = (point.x - g.content.x) / g.content.w;
    const ry = (point.y - g.content.y) / g.content.h;
    const dx = rx - 0.5;
    const dy = ry - 0.5;
    const own = editors.groupOf(tab)?.id === g.id;
    // An empty group (no bar): into it, wherever the pointer is.
    if (!own && g.widths.length === 0 && g.bar.h === 0) {
      return { value: { type: "move", group: g.id, index: 0 }, label: t("move-here"), preview: g.whole };
    }
    if (!own && Math.abs(dx) < MOVE_BOX && Math.abs(dy) < MOVE_BOX) {
      return { value: { type: "move", group: g.id, index: g.widths.length }, label: t("move-here"), preview: g.whole };
    }
    const side: Side = Math.abs(dx) >= Math.abs(dy) ? (dx < 0 ? "left" : "right") : dy < 0 ? "top" : "bottom";
    if (!editors.canSplit(tab, g.id)) return null;
    return { value: { type: "split", group: g.id, side }, label: worded(SPLIT_LABEL[side]), preview: half(g.whole, side) };
  }
  return null;
}

/** Applies a drop inside the window to the groups; a drop outside opens a window (the caller's). */
export function applyTabDrop(editors: EditorGroups, tab: string, drop: TabDrop) {
  if (drop.type === "move") {
    // The index counts the tabs without this one; in its own group `move` counts it.
    const tabs = editors.group(drop.group)?.tabs ?? [];
    const old = tabs.indexOf(tab);
    editors.move(tab, drop.group, old >= 0 && drop.index >= old ? drop.index + 1 : drop.index);
  }
  else if (drop.type === "split") editors.split(tab, drop.group, drop.side);
}
