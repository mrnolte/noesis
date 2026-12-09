// The keys of every tree of the tool windows: which row a key selects, opens, closes, activates or opens the menu of.
// The trees carry the intent out themselves (selecting, loading, opening).

/** What a key needs to know of a row. `parent`: the key of the row it hangs under, `null` at the top. */
export interface KeyRow {
  key: string;
  parent: string | null;
  open: boolean;
  expandable: boolean;
}

/** The row at `index` is to be selected, opened, closed, activated (Enter) or to show its menu. */
type TreeIntent = { type: "select" | "expand" | "collapse" | "activate" | "menu"; index: number };

type Keys = Pick<KeyboardEvent, "key" | "shiftKey" | "altKey" | "ctrlKey" | "metaKey">;

/** The intent of `event` in `rows` with the row at `at` selected (`-1`: none), or `null` for a key it leaves to the
 *  tree (Shift+↑/↓, Alt+Enter, letters). ↑/↓ stop at the ends; → opens a closed row and goes into an open one;
 *  ← closes an open row and goes from a closed one to its parent. */
export function treeKey(event: Keys, rows: readonly KeyRow[], at: number): TreeIntent | null {
  if (rows.length === 0 || event.ctrlKey || event.metaKey) return null;
  const row = at >= 0 ? rows[at] : undefined;
  const last = rows.length - 1;
  const select = (index: number): TreeIntent => ({ type: "select", index: Math.max(0, Math.min(last, index)) });
  if ((event.key === "F10" && event.shiftKey) || event.key === "ContextMenu") return row ? { type: "menu", index: at } : null;
  if (event.shiftKey || event.altKey) return null;
  switch (event.key) {
    case "ArrowDown":
      return select(at + 1);
    case "ArrowUp":
      return select(at < 0 ? 0 : at - 1);
    case "Home":
      return select(0);
    case "End":
      return select(last);
    case "ArrowRight":
      if (!row) return null;
      if (row.expandable && !row.open) return { type: "expand", index: at };
      return row.open && rows[at + 1]?.parent === row.key ? select(at + 1) : null;
    case "ArrowLeft": {
      if (!row) return null;
      if (row.open) return { type: "collapse", index: at };
      const parent = row.parent === null ? -1 : rows.findIndex((r) => r.key === row.parent);
      return parent >= 0 ? select(parent) : null;
    }
    case "Enter":
      return row ? { type: "activate", index: at } : null;
    default:
      return null;
  }
}
