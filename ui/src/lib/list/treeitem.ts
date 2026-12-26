// What a tree tells screen readers of its rows. The tree keeps the focus and names the row the keys are at
// (`aria-activedescendant`): rows leave the DOM while scrolling and would take the focus with them. The rows there are
// a part of the tree, and flat, so each says its level and its place among its siblings.

/** The place of a row among the rows under the same one, from 1, and how many these are. */
export interface Place {
  at: number;
  of: number;
}

/** The places of `rows`, by key; `parent` is the key of the row above, `null` at the top. */
export function placesOf(rows: readonly { key: string; parent: string | null }[]): Map<string, Place> {
  const siblings = new Map<string | null, Place[]>();
  const places = new Map<string, Place>();
  for (const { key, parent } of rows) {
    let list = siblings.get(parent);
    if (!list) siblings.set(parent, (list = []));
    const place = { at: list.length + 1, of: 0 };
    list.push(place);
    places.set(key, place);
  }
  for (const list of siblings.values()) for (const place of list) place.of = list.length;
  return places;
}

/** The id of the element of row `key` in the tree `tree` (an id of its own on the page): without spaces, which would
 *  end a reference to it. */
export function rowId(tree: string, key: string): string {
  return `${tree}-${encodeURIComponent(key)}`;
}

/** The attributes of the element of row `key` in the tree `tree`. */
export function treeItem(
  tree: string,
  key: string,
  row: { level: number; place?: Place; selected: boolean; /** Whether it is open; `undefined` for one that does not open. */ open?: boolean },
) {
  return {
    role: "treeitem",
    id: rowId(tree, key),
    "data-key": key,
    "aria-level": row.level,
    "aria-posinset": row.place?.at,
    "aria-setsize": row.place?.of,
    "aria-expanded": row.open,
    "aria-selected": row.selected,
  } as const;
}
