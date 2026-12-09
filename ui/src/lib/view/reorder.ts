// Pure text-reordering helpers for ontology groups. The view owns dragging and command dispatch; the core
// validates and applies the resulting TextItemDto move.

import type { TextItemDto } from "../api/bindings";
import type { Order } from "./menus";
import type { Entry, VGroup } from "./model";

/** The groups whose rows move in the text: ontology annotations, direct imports, prefixes, general class axioms. */
export const ORDERED_GROUPS = new Set(["header.annotations", "imports.direct", "prefixes", "gca"]);

/** Formats whose text keeps an order of its own. */
const KEEPS_ORDER = new Set(["Turtle", "RDF/XML"]);

/** Why rows of a document in `format` do not move; `null` if they do. */
export function reorderReason(format: string): string | null {
  return KEEPS_ORDER.has(format) ? null : `Reordering Needs Turtle or RDF/XML: ${format} Writes in Canonical Order`;
}

/** What the core calls the row of `entry`; `null` for rows that do not move (built-in prefixes, other kinds). */
export function textItem(entry: Entry): TextItemDto | null {
  switch (entry.type) {
    case "row":
      return { type: "Component", id: entry.row.id };
    case "import":
      return { type: "Component", id: entry.imp.row.id };
    case "prefix":
      return entry.prefix.built_in ? null : { type: "Prefix", name: entry.prefix.name };
    default:
      return null;
  }
}

/** The rows of `group` that move, with their index in `group.entries`. */
function movable(group: VGroup): { index: number; item: TextItemDto }[] {
  const out: { index: number; item: TextItemDto }[] = [];
  group.entries.forEach((entry, index) => {
    const item = textItem(entry);
    if (item) out.push({ index, item });
  });
  return out;
}

/** Whether the row `index` of `group` can move up or down; `null` if the group does not move or the document cannot
 *  change. `reason`: why not in this format. */
export function orderOf(group: VGroup, index: number, format: string, editable: boolean): Order | null {
  if (!ORDERED_GROUPS.has(group.id) || !editable) return null;
  const rows = movable(group);
  const at = rows.findIndex((r) => r.index === index);
  if (at < 0) return null;
  const reason = reorderReason(format);
  if (reason !== null) return { up: false, down: false, reason };
  return { up: at > 0, down: at < rows.length - 1, reason: null };
}

/** The move of row `index` of `group` to the gap `gap` among its movable rows (0: before the first, n: after the
 *  last): the item and the one it goes before (`null`: the end). `null` if it stays where it is. */
export function moveTo(group: VGroup, index: number, gap: number): { item: TextItemDto; before: TextItemDto | null } | null {
  const rows = movable(group);
  const at = rows.findIndex((r) => r.index === index);
  if (at < 0 || gap < 0 || gap > rows.length || gap === at || gap === at + 1) return null;
  return { item: rows[at].item, before: gap < rows.length ? rows[gap].item : null };
}

/** The move of row `index` one step up (`-1`) or down (`1`). */
export function moveStep(group: VGroup, index: number, step: -1 | 1): { item: TextItemDto; before: TextItemDto | null } | null {
  const rows = movable(group);
  const at = rows.findIndex((r) => r.index === index);
  if (at < 0) return null;
  return moveTo(group, index, step === -1 ? at - 1 : at + 2);
}

/** The gap among `rows` (their vertical extents, in order) that `y` falls into: before the row whose middle lies
 *  below it. */
export function gapAt(rows: { top: number; bottom: number }[], y: number): number {
  const i = rows.findIndex((r) => y < (r.top + r.bottom) / 2);
  return i < 0 ? rows.length : i;
}
