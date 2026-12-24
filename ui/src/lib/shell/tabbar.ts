// Tab-strip geometry, animation and menu policies. TabBar.svelte owns DOM measurements and effects.

import { cubicOut } from "svelte/easing";
import { flip } from "svelte/animate";
import { badgeLetter } from "../kinds";
import type { MenuEntry } from "./menu";
import type { TabKind } from "./workspace.svelte";
import { t } from "../i18n/i18n.svelte";

/** The px between two tabs: none, the room between them belongs to the tabs, so a click there opens one. */
export const TAB_GAP = 0;
/** The width of the shade at an end of a strip whose tabs run over; the active tab is shown clear of it. */
export const SHADE = 16;
/** How long the tabs move, open and close. */
export const ANIMATION_MS = 150;
/** The width of the gap for a tab from another window, whose width this window does not know. */
export const FOREIGN_WIDTH = 120;
/** The px at the ends of the strip in which a dragged tab scrolls it. */
export const EDGE = 24;

/** The duration of an animation: none where the system asks for reduced motion or nothing can animate (tests). */
export function motion(): number {
  if (typeof Element === "undefined" || typeof Element.prototype.animate !== "function") return 0;
  if (typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches) return 0;
  return ANIMATION_MS;
}

/** A new tab grows from width 0 and fades in; a closed one shrinks. */
export function grow(node: HTMLElement, { quiet = false }: { quiet?: boolean } = {}) {
  const duration = quiet ? 0 : motion();
  if (duration === 0) return { duration: 0 };
  const width = node.offsetWidth;
  return {
    duration,
    easing: cubicOut,
    css: (t: number) => `width:${t * width}px;margin-right:${t * TAB_GAP}px;opacity:${t};overflow:hidden`,
  };
}

/** Tabs whose order changed glide to their places, unless a drop placed them already (`quiet`). */
export function glide(node: HTMLElement, rects: { from: DOMRect; to: DOMRect }, { quiet = false }: { quiet?: boolean } = {}) {
  const duration = quiet ? 0 : motion();
  if (duration === 0) return { duration: 0 };
  return flip(node, rects, { duration, easing: cubicOut });
}

/**
 * Where a tab dragged over a strip goes, as an index into its tabs without the dragged one: past the middle of a tab
 * it goes behind it. `widths` are the tabs without the dragged one and without the gap, so that the place does not
 * change while the tabs make room; `x` is the pointer from the start of the strip as it
 * shows, `scroll` how far the strip is scrolled.
 */
export function gapIndex(widths: number[], x: number, gap: number, scroll: number): number {
  const at = x + scroll;
  let left = 0;
  let index = 0;
  for (const width of widths) {
    if (at < left + width / 2) break;
    index += 1;
    left += width + gap;
  }
  return index;
}

/** A tab in the strip: from its start, in px. */
interface Span {
  x: number;
  w: number;
}

/** The tabs (indices) not wholly in `viewport` (the strip's scrolled part), left and right of it. */
export function hiddenTabs(rects: Span[], viewport: Span): { left: number[]; right: number[] } {
  const left: number[] = [];
  const right: number[] = [];
  rects.forEach((r, i) => {
    if (r.w <= 0) return;
    if (r.x < viewport.x - 0.5) left.push(i);
    else if (r.x + r.w > viewport.x + viewport.w + 0.5) right.push(i);
  });
  return { left, right };
}

/** The scroll position that shows `tab` wholly and moves the strip as little as it can. */
export function revealScroll(tab: Span, viewport: Span): number {
  if (tab.x < viewport.x) return tab.x;
  if (tab.x + tab.w > viewport.x + viewport.w) return Math.max(0, Math.min(tab.x, tab.x + tab.w - viewport.w));
  return viewport.x;
}

/** The tab that takes the focus in a tablist with `count` tabs at `at` on `key` (ARIA tabs), or `null`. */
export function focusStep(count: number, at: number, key: string): number | null {
  if (count === 0) return null;
  switch (key) {
    case "ArrowRight":
      return (at + 1) % count;
    case "ArrowLeft":
      return (at - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/** A tab of a bar as the menu sees it. */
export interface BarTab {
  id: string;
  pinned: boolean;
  dirty: boolean;
  readOnly: boolean;
}

export type CloseWhich = "others" | "left" | "right" | "unmodified" | "readOnly" | "all";

/** The tabs of the bar `tabs` that „Close …“ closes for `tab`: only in this bar, pinned ones only with „all“. */
export function tabsToClose(tabs: BarTab[], tab: string, which: CloseWhich): string[] {
  const at = tabs.findIndex((t) => t.id === tab);
  const pick = (keep: (t: BarTab, i: number) => boolean) => tabs.filter((t, i) => !t.pinned && keep(t, i)).map((t) => t.id);
  switch (which) {
    case "others":
      return pick((t) => t.id !== tab);
    case "left":
      return at < 0 ? [] : pick((_, i) => i < at);
    case "right":
      return at < 0 ? [] : pick((_, i) => i > at);
    case "unmodified":
      return pick((t) => !t.dirty);
    case "readOnly":
      return pick((t) => t.readOnly);
    case "all":
      return tabs.map((t) => t.id);
  }
}

/** A tab as the list of hidden tabs shows it. */
interface ListedTab {
  id: string;
  title: string;
  kind: TabKind;
}

/** The list behind „⌄ n“: the hidden tabs under „Left“ and „Right“, each with badge and title. */
export function overflowMenu(left: ListedTab[], right: ListedTab[], activate: (id: string) => void): MenuEntry[] {
  const entry = (tab: ListedTab): MenuEntry => ({
    kind: "item",
    label: tab.title,
    badge: tab.kind === "File" ? undefined : { letter: badgeLetter(tab.kind), kind: tab.kind },
    run: () => activate(tab.id),
  });
  return [
    ...(left.length > 0 ? [{ kind: "heading", label: t("tab-left") } as MenuEntry, ...left.map(entry)] : []),
    ...(right.length > 0 ? [{ kind: "heading", label: t("tab-right") } as MenuEntry, ...right.map(entry)] : []),
  ];
}

/** The corners of the gliding background of the switch between editor and source:
 *  round on the outer side only, square where the two buttons meet. Order: top left, top right, bottom right, bottom
 *  left, as in `border-radius`. */
export function toggleCorners(mode: "editor" | "source", radius = "var(--radius-control)"): string {
  return segmentCorners(mode === "editor" ? 0 : 1, 2, radius);
}

/** The corners of the gliding background at option `at` of `count` (SegmentToggle): round on the outer side only. */
export function segmentCorners(at: number, count: number, radius = "var(--radius-control)"): string {
  if (count <= 1) return radius;
  if (at === 0) return `${radius} 0 0 ${radius}`;
  if (at === count - 1) return `0 ${radius} ${radius} 0`;
  return "0";
}
