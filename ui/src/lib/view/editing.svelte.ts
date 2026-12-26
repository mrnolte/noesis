// Which field of a view is edited, and where the focus goes when what had it goes: one rule for every way there. The
// element with the focus leaves the page when a field closes, its row changes its key, a row is deleted or folded
// away, or a new row is done; the keys of the view then have nothing to act on.

import { tick } from "svelte";
import { reachable, type Item } from "./flatten";

/** The field being edited. A row that opens for a new entry is asked to open its first field once; after
 *  that, only its own fields and the user change what is edited. */
export class Editing {
  /** `<item key>#<field>`; without a field while the row of the item is still to open its first one. */
  key: string | null = $state(null);
  /** The row (its item key) that a change on disk took while it was edited: its field keeps its text and says so, and
   *  the view waits until it is left. */
  taken: string | null = $state(null);

  /** The row a field was opened in last, and the edit of it. */
  private last = $state.raw<{ row: string; edit: { readonly mark: string | null } } | null>(null);

  /** The field of `row` that opens is the one of `edit`. */
  begin(row: string, edit: { readonly mark: string | null }) {
    this.last = { row, edit };
  }

  /** The mark of the annotation being edited, or to which one is added. */
  get mark(): string | null {
    return this.last !== null && this.last.row === this.row ? this.last.edit.mark : null;
  }

  /** The item key of the row being edited. */
  get row(): string | null {
    return this.key === null ? null : this.key.slice(0, this.key.lastIndexOf("#"));
  }

  is(row: string, field: string): boolean {
    return this.key === `${row}#${field}`;
  }

  /** The field of the row begins or ends; one that ends leaves another one alone. */
  set(row: string, field: string, on: boolean) {
    if (on) this.key = `${row}#${field}`;
    else if (this.is(row, field)) this.key = null;
  }

  /** Whether a change on disk took `row` while it was edited. */
  outside(row: string): boolean {
    return this.taken === row;
  }

  /** The new row `row` opens its first field, which it alone knows. */
  open(row: string) {
    this.key = `${row}#`;
  }

  /** Whether `row` was asked to open its first field. */
  opening(row: string): boolean {
    return this.is(row, "");
  }
}

const sameGroup = (a: Item, b: Item): boolean => "group" in a && "group" in b && a.group.id === b.group.id;

/** The item that takes the place of the item `key`, which `before` had and `after` may not: the item itself, else the
 *  one that `came` for it, else the next of its group, else the one before it, else the next one. */
export function successor(key: string, before: Item[], after: Item[], came: string | null): string | null {
  const there = new Set(after.filter(reachable).map((it) => it.key));
  if (there.has(key)) return key;
  if (came !== null && there.has(came)) return came;
  const at = before.findIndex((it) => it.key === key);
  if (at < 0) return null;
  const known = new Set(before.map((it) => it.key));
  const instead = after.find((it) => reachable(it) && !known.has(it.key) && sameGroup(it, before[at]));
  if (instead) return instead.key;
  const next = before.slice(at + 1).filter((it) => there.has(it.key));
  if (next.length > 0 && sameGroup(next[0], before[at])) return next[0].key;
  return before.slice(0, at).findLast((it) => there.has(it.key))?.key ?? next[0]?.key ?? null;
}

const adds = (item: Item): boolean => item.type === "add" || item.type === "addNested";

/** Keeps the focus of a view in it while its rows and fields change. */
export class FocusKeeper {
  private before: Item[] = [];
  private target: string | null = null;
  /** The row that came while one to add was open: what was added. */
  private came: string | null = null;

  constructor(
    private readonly editing: Editing,
    private readonly view: {
      list(): HTMLElement | null | undefined;
      /** Shows the item `key` with the focus. */
      focus(key: string): void;
    },
  ) {}

  /** The view shows `items` of `target` from now on, or another field is edited; called before the page changes. The
   *  focus is given on only if it was in the view and nothing took it. */
  readonly changing = (items: Item[], target: string | null) => {
    const { before } = this;
    const same = target !== null && target === this.target;
    this.before = items;
    this.target = target;
    if (!same) {
      this.came = null;
      return;
    }
    if (items !== before) {
      const open = before.find(adds);
      if (!open) this.came = null;
      else {
        const known = new Set(before.map((it) => it.key));
        this.came = items.find((it) => !known.has(it.key) && reachable(it) && !adds(it) && sameGroup(it, open))?.key ?? this.came;
      }
      // The row being edited is no more: nothing is edited.
      const { row } = this.editing;
      if (row !== null && before.some((it) => it.key === row) && !items.some((it) => it.key === row)) this.editing.key = null;
    }
    const active = document.activeElement;
    const key = active && this.view.list()?.contains(active) ? active.closest<HTMLElement>("[data-key]")?.dataset.key : undefined;
    if (key === undefined) return;
    void tick().then(() => {
      if (this.target !== target || (document.activeElement !== null && document.activeElement !== document.body)) return;
      const next = successor(key, before, this.before, this.came);
      if (next !== null) this.view.focus(next);
    });
  };
}
