// The tables of a view: Usages, Imports, Indirect and Prefixes. Every row of a table is a grid of its own in the virtual
// list, so the columns are fixed per table: each has a least width and a share of the rest. How a table wider than the
// view shows is a choice per window (`WideTables`): each table scrolls sideways on its own, with one offset for all its
// rows; cells wrap and the table takes the view's width, down to a least one below which it scrolls like the first; or
// the whole list gets the width of the widest table and scrolls as a whole. A column the user dragged has that width
// (`Widths`).

import type { Message, WideTables } from "../api/bindings";
import { offsetOf, thumbOf } from "../scroll/thumb";
import { followPress } from "../drag/drag.svelte";
import { annotationColumns } from "./columns";
import type { Item } from "./flatten";
import { typeColumn, type VGroup } from "./model";
import { msg } from "../i18n/i18n.svelte";

/** A column of a table. */
export interface Column {
  /** The title in the header row; none for the status and action columns. */
  title: Message | null;
  /** The least width, in px. */
  min: number;
  /** The share of the room left over; 0 for a column of fixed width. */
  share: number;
  /** A number, right-aligned. */
  num?: boolean;
}

/** The status column at the left (Loaded, Not Loaded, a stale row): inside the indent of the rows. */
const STATUS: Column = { title: null, min: 16, share: 0 };
/** Actions or the lock at the right. */
const ACTIONS: Column = { title: null, min: 92, share: 0 };
/** The ontology tag. */
const ONTOLOGY: Column = { title: msg("kind-ontology"), min: 96, share: 0 };

/** The columns of each table, by the id of its group. */
export const TABLES: Record<string, Column[]> = {
  usages: [STATUS, { title: msg("column-axiom"), min: 320, share: 1 }, ONTOLOGY, ACTIONS],
  "imports.direct": [
    // The grip scrolls with the status. Both need their own space.
    { ...STATUS, min: 34 },
    { title: msg("kind-ontology"), min: 260, share: 1.5 },
    { title: msg("column-source"), min: 96, share: 0 },
    { title: msg("column-resolved"), min: 160, share: 1 },
    { title: msg("column-referenced"), min: 80, share: 0, num: true },
    { title: null, min: 48, share: 0 },
  ],
  "imports.indirect": [
    STATUS,
    { title: msg("kind-ontology"), min: 260, share: 1.5 },
    { title: msg("column-imported-via"), min: 160, share: 1 },
    { title: msg("column-resolved"), min: 160, share: 1 },
    { title: msg("column-referenced"), min: 80, share: 0, num: true },
    { title: null, min: 48, share: 0 },
  ],
  prefixes: [
    STATUS,
    { title: msg("section-prefix"), min: 110, share: 0 },
    { title: msg("namespace"), min: 280, share: 1 },
    { title: msg("column-usages"), min: 64, share: 0, num: true },
    { title: null, min: 48, share: 0 },
  ],
};

/** The widths of columns the user set, in px, by `columnKey`. */
type Widths = Record<string, number>;

/** The key of column `index` of table `id` in `Widths`. */
export function columnKey(id: string, index: number): string {
  // Stored widths of the usages table start at 2 for the axiom column.
  return `${id}:${id === "usages" && index > 0 ? index + 1 : index}`;
}

/** The narrowest a dragged column gets, in px. */
export const COLUMN_MIN = 48;

/** The width of column `index` of table `id` the user set, if any. */
function setWidth(id: string, index: number, widths: Widths): number | undefined {
  const width = widths[columnKey(id, index)];
  return typeof width === "number" && width >= COLUMN_MIN ? width : undefined;
}

/** The room between columns, in px. */
export const GAP = 10;
/** The room left of the status column: the status column and a gap end where the rows' content starts. */
export const LEAD = 5;
/** The room right of the last column, clear of the overlay scroll bar: `--scroll-guard` in pixels. */
export const GUARD = 12;

/** Whether the group `id` is a table. */
export function isTable(id: string): boolean {
  return id in TABLES;
}

/** The least width of a column whose cells wrap, in px: words of the usual length stay whole. */
const WRAP_MIN = 120;

/** Whether each table scrolls sideways on its own in `mode`. */
export const scrollsAlone = (mode: WideTables): boolean => mode !== "Whole";

/** The least width of the column `c`: one with a share of the room can be narrower where its cells wrap. */
const least = (c: Column, mode: WideTables): number => (mode === "Wrap" && c.share > 0 ? Math.min(c.min, WRAP_MIN) : c.min);

/** The least width of the rows of table `id`, in px; 0 for no table. */
export function minWidth(id: string, widths: Widths = {}, mode: WideTables = "Scroll"): number {
  const columns = TABLES[id];
  if (!columns) return 0;
  return LEAD + GUARD + columns.reduce((n, c, i) => n + (setWidth(id, i, widths) ?? least(c, mode)), 0) + GAP * (columns.length - 1);
}

/** The `grid-template-columns` of table `id`. A column the user set keeps its width. */
export function gridColumns(id: string, mode: WideTables, widths: Widths = {}): string {
  return (TABLES[id] ?? [])
    .map((c, i) => {
      const set = setWidth(id, i, widths);
      if (set !== undefined) return `${set}px`;
      return c.share === 0 ? `${c.min}px` : `minmax(${least(c, mode)}px, ${c.share}fr)`;
    })
    .join(" ");
}

/** The widest of the tables `ids`: the width of the list in „Scroll Whole View“. */
export function widest(ids: Iterable<string>, widths: Widths = {}): number {
  let max = 0;
  for (const id of ids) max = Math.max(max, minWidth(id, widths));
  return max;
}

/** How far table `id` scrolls sideways at most in rows `width` px wide. */
export function maxOffset(id: string, width: number, widths: Widths = {}, mode: WideTables = "Scroll"): number {
  return Math.max(0, minWidth(id, widths, mode) - width);
}

/** The sideways offsets of the tables of one view that scroll on their own: one value per table, which all its rows
 *  share, kept in bounds of the width of the rows. */
export class TableScroll {
  offsets: Record<string, number> = $state({});
  /** The width of the rows, in px; 0 until measured. */
  width = $state(0);

  /** `widths` gives the widths of columns the user set, `mode` how wide tables show. */
  constructor(
    readonly widths: () => Widths = () => ({}),
    readonly mode: () => WideTables = () => "Scroll",
  ) {}

  /** The offset of table `id`. */
  of(id: string): number {
    return Math.min(this.offsets[id] ?? 0, maxOffset(id, this.width, this.widths(), this.mode()));
  }

  /** Scrolls table `id` to `x`, in bounds; whether it moved. */
  set(id: string, x: number): boolean {
    const next = Math.round(Math.max(0, Math.min(maxOffset(id, this.width, this.widths(), this.mode()), x)));
    if (next === this.of(id)) return false;
    this.offsets[id] = next;
    return true;
  }

  /** Scrolls table `id` by `dx`; whether it moved. */
  by(id: string, dx: number): boolean {
    return this.set(id, this.of(id) + dx);
  }
}

/** The part of the list a table takes: from its header row to its last row, in px from the top of the list. */
export interface TableSpan {
  id: string;
  top: number;
  bottom: number;
}

/** The sideways scroll bar of a table, in the content of the list: it spans the table from top to bottom and its rail
 *  sticks to the bottom of what shows of it, so it scrolls with the content without being placed anew. */
export interface TableBar {
  id: string;
  /** Where the table starts and how high it is, in px of the content. */
  top: number;
  height: number;
  /** The length of the rail: the rows' width, without the end the up and down bar takes. */
  track: number;
  /** The thumb. */
  from: number;
  size: number;
}

/** The breadth of a rail: slimmer than the bars of the list. */
export const RAIL = 8;

/** The bars of the tables `spans` (in px of the content) that are wider than the rows. */
export function tableBars(spans: TableSpan[], scroll: TableScroll): TableBar[] {
  const out: TableBar[] = [];
  const width = scroll.width;
  const track = width - RAIL;
  if (track <= 0) return out;
  for (const span of spans) {
    const thumb = thumbOf(track, width, minWidth(span.id, scroll.widths(), scroll.mode()), scroll.of(span.id));
    if (thumb) out.push({ id: span.id, top: span.top, height: span.bottom - span.top, track, ...thumb });
  }
  return out;
}

/** The offset of the table of `bar` with its thumb at `from` on the rail. */
function offsetAt(scroll: TableScroll, bar: TableBar, from: number): number {
  const { width } = scroll;
  return offsetOf(bar.track, width, Math.max(width, minWidth(bar.id, scroll.widths(), scroll.mode())), from, bar.size);
}

/** The sideways move, in px, of a wheel move `by` px over a table: Shift turns the wheel sideways, a touchpad moves
 *  sideways itself; 0 for an up or down move. */
export function sideways(by: { x: number; y: number }, shift: boolean): number {
  if (shift) return by.x !== 0 ? by.x : by.y;
  return Math.abs(by.x) > Math.abs(by.y) ? by.x : 0;
}

/** The tables of the list by their items: from the header row to the last item of the group. */
export function tableRangesOf(items: Item[]): { id: string; start: number; end: number }[] {
  const out: { id: string; start: number; end: number }[] = [];
  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    if (it.type !== "thead") continue;
    let end = i + 1;
    while (end < items.length && "group" in items[end] && (items[end] as { group: { id: string } }).group.id === it.group.id) end++;
    out.push({ id: it.group.id, start: i, end });
    i = end - 1;
  }
  return out;
}

/** The widths of the annotation columns of `group` as CSS variables; `undefined` without any. */
export function columnStyle(widths: Widths, group: VGroup): string | undefined {
  const vars = annotationColumns(widths, typeColumn(group));
  const text = Object.entries(vars)
    .map(([name, value]) => `${name}: ${value}`)
    .join("; ");
  return text === "" ? undefined : text;
}

/** Dragging the thumb of a table's bar scrolls the table. */
export function grabBar(event: PointerEvent, bar: TableBar, scroll: TableScroll) {
  if (event.button !== 0) return;
  event.preventDefault();
  const thumb = event.currentTarget as HTMLElement;
  thumb.classList.add("held");
  const start = event.clientX;
  const from = bar.from;
  const move = (e: PointerEvent) => scroll.set(bar.id, offsetAt(scroll, bar, from + e.clientX - start));
  followPress(event, move, () => thumb.classList.remove("held"));
}
