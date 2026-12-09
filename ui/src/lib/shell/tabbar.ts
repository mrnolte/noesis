// Tab-strip geometry, animation and menu policies. TabBar.svelte owns DOM measurements and effects.

import { cubicOut } from "svelte/easing";
import { flip } from "svelte/animate";
import { badgeLetter } from "../view/model";
import type { WideTables } from "../api/bindings";
import { wideTablesMenu, type MenuEntry } from "./menu";
import type { TabKind } from "./workspace.svelte";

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

type CloseWhich = "others" | "left" | "right" | "unmodified" | "readOnly" | "all";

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

/** What the entries of the tab menu do, for the tab it acts on. */
interface TabMenuActions {
  close(ids: string[]): void;
  reopen(): void;
  pin(on: boolean): void;
  /** A copy of the tab in a new group. */
  split(side: "right" | "bottom"): void;
  moveToOpposite(): void;
  moveToNewWindow(): void;
  copyIri(): void;
  copyPath(): void;
  selectInProject(): void;
  /** „Select in Entities Window“. */
  selectInEntities(): void;
  maximize(): void;
  openPreview(): void;
  keepOpen(): void;
  /** Wide Tables. */
  setWideTables(mode: WideTables): void;
}

/** The state the tab menu shows. */
export interface TabMenuContext {
  /** The tab it acts on: the clicked one (context menu) or the active one (⋮). */
  tab: string;
  /** The tabs of its bar, in order. */
  tabs: BarTab[];
  /** Whether a closed tab can open again. */
  reopenable: boolean;
  /** Whether the tab is the preview tab (Keep Tab Open). */
  preview: boolean;
  /** Whether there are exactly two groups. */
  twoGroups: boolean;
  /** Whether it shows an ontology (Copy Path, Select in Project Window). */
  ontology: boolean;
  /** Whether it is a text tab (Copy Path, no Copy IRI). */
  file?: boolean;
  /** Whether it shows an entity (Select in Entities Window). */
  entity?: boolean;
  /** Whether this window has a Project tool window (and an Entities tool window). */
  projectWindow: boolean;
  /** Whether the editor is maximized (Restore Layout), or `null` where this window has no tool windows. */
  maximized: boolean | null;
  /** How tables wider than the view show, in this window. */
  wideTables: WideTables;
  actions: TabMenuActions;
}

const separator: MenuEntry = { kind: "separator" };

/** The entries of the ⋮ menu and the context menu of a tab; without effect, disabled. */
export function tabMenu(ctx: TabMenuContext): MenuEntry[] {
  const a = ctx.actions;
  const pinned = ctx.tabs.find((t) => t.id === ctx.tab)?.pinned ?? false;
  const close = (label: string, which: CloseWhich): MenuEntry => {
    const ids = tabsToClose(ctx.tabs, ctx.tab, which);
    return { kind: "item", label, disabled: ids.length === 0, run: () => a.close(ids) };
  };
  const entries: MenuEntry[] = [
    { kind: "item", label: "Close", shortcut: "Ctrl+F4", run: () => a.close([ctx.tab]) },
    close("Close Other Tabs", "others"),
    close("Close Tabs to the Left", "left"),
    close("Close Tabs to the Right", "right"),
    close("Close Unmodified Tabs", "unmodified"),
    close("Close Read-Only Tabs", "readOnly"),
    close("Close All Tabs", "all"),
    separator,
    { kind: "item", label: "Reopen Closed Tab", shortcut: "Ctrl+Shift+T", disabled: !ctx.reopenable, run: a.reopen },
    pinned ? { kind: "item", label: "Unpin Tab", run: () => a.pin(false) } : { kind: "item", label: "Pin Tab", run: () => a.pin(true) },
    ctx.preview
      ? { kind: "item", label: "Keep Tab Open", run: a.keepOpen }
      : { kind: "item", label: "Open Preview Tab", run: a.openPreview },
    separator,
    { kind: "item", label: "Split Right", run: () => a.split("right") },
    { kind: "item", label: "Split Down", run: () => a.split("bottom") },
    ...(ctx.twoGroups ? [{ kind: "item", label: "Move to Opposite Group", run: a.moveToOpposite } as MenuEntry] : []),
    { kind: "item", label: "Move to New Window", run: a.moveToNewWindow },
    separator,
  ];
  if (!ctx.file) entries.push({ kind: "item", label: "Copy IRI", run: a.copyIri });
  if (ctx.ontology || ctx.file) entries.push({ kind: "item", label: "Copy Path", run: a.copyPath });
  if (ctx.ontology && ctx.projectWindow) entries.push({ kind: "item", label: "Select in Project Window", run: a.selectInProject });
  if (ctx.entity && ctx.projectWindow) entries.push({ kind: "item", label: "Select in Entities Window", run: a.selectInEntities });
  if (ctx.ontology || ctx.entity) entries.push(separator, wideTablesMenu(ctx.wideTables, a.setWideTables));
  if (ctx.maximized !== null) {
    entries.push(separator, { kind: "item", label: ctx.maximized ? "Restore Layout" : "Maximize Editor", shortcut: "Ctrl+Shift+F12", run: a.maximize });
  }
  return entries;
}

/** What the ⋮ menu of the focus mode shows and does. */
interface FocusMenuContext {
  /** What the focus mode shows: an entity, an ontology, a text file, or nothing. */
  shows: "entity" | "ontology" | "file" | null;
  /** Whether the editor is maximized, or `null` where this window has no tool windows. */
  maximized: boolean | null;
  /** How tables wider than the view show, in this window. */
  wideTables: WideTables;
  actions: { copyIri(): void; copyPath(): void; maximize(): void; setWideTables(mode: WideTables): void };
}

/** The ⋮ menu of the focus mode: Copy IRI / Copy Path, Maximize Editor; no tab commands. The focus mode itself is in
 *  the main menu only (View ▸ Focus Mode). */
export function focusMenu(ctx: FocusMenuContext): MenuEntry[] {
  const a = ctx.actions;
  const entries: MenuEntry[] = [];
  if (ctx.shows === "entity" || ctx.shows === "ontology") entries.push({ kind: "item", label: "Copy IRI", run: a.copyIri });
  if (ctx.shows === "ontology" || ctx.shows === "file") entries.push({ kind: "item", label: "Copy Path", run: a.copyPath });
  if (ctx.shows === "entity" || ctx.shows === "ontology") entries.push(separator, wideTablesMenu(ctx.wideTables, a.setWideTables));
  if (ctx.maximized !== null) {
    if (entries.length > 0) entries.push(separator);
    entries.push({ kind: "item", label: ctx.maximized ? "Restore Layout" : "Maximize Editor", shortcut: "Ctrl+Shift+F12", run: a.maximize });
  }
  return entries;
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
    ...(left.length > 0 ? [{ kind: "heading", label: "Left" } as MenuEntry, ...left.map(entry)] : []),
    ...(right.length > 0 ? [{ kind: "heading", label: "Right" } as MenuEntry, ...right.map(entry)] : []),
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
