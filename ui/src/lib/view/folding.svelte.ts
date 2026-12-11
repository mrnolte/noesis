// Folding of a view tab: sections, groups and rows open and shut, gliding unless the system asks for reduced motion.

import { tick } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { motion } from "../shell/tabbar";
import { copyFolding, flatten, touch, type Folding, type Item } from "./flatten";
import type { ViewState } from "./state.svelte";

/** Duration of an animated fold. */
const FOLD_MS = 200;
/** Larger changes fold immediately to bound animation work. */
const GLIDE_MAX = 1000;

/** The runs of items of `more` that `fewer` lacks, by place in `more`. */
export function runs(fewer: Item[], more: Item[]): { start: number; count: number }[] {
  const out: { start: number; count: number }[] = [];
  let j = 0;
  for (let i = 0; i < more.length; i++) {
    if (j < fewer.length && fewer[j].key === more[i].key) {
      j++;
      continue;
    }
    const last = out.at(-1);
    if (last && last.start + last.count === i) last.count++;
    else out.push({ start: i, count: 1 });
  }
  return out;
}

export class ViewFolding {
  /** Sections, groups and rows that are shutting: their arrow turns at once, their rows go at the end. */
  readonly shutting = new SvelteSet<string>();

  constructor(private readonly s: ViewState) {}

  /** The folding changed in a way the items read: they are made again. */
  private changed() {
    this.s.foldVersion++;
  }

  /** After `expanded` or `addingNested` changed for `key`: rebuilds the items of its group only. */
  readonly touchRow = (key: string) => {
    const item = this.s.items.find((it) => it.key === key);
    touch(this.s.current.folding, item !== undefined && "group" in item ? item.group.id : undefined);
    this.changed();
  };

  /**
   * Changes the folding with `change`, gliding the parts it opens or shuts (`marks`: what turns its arrow). Shutting
   * glides first and folds at the end; a click on a part that is shutting (`back`) turns it around. Without motion
   * (reduced motion, tests) at once.
   */
  readonly glide = async (change: (f: Folding) => void, marks: string[], back = false, collapsedOnly = false) => {
    const s = this.s;
    const duration = motion() > 0 ? FOLD_MS : 0;
    // What a fold that ends later still belongs to: not to the next target of the tab, nor to a list that is gone.
    const key = s.current.key;
    const view = s.view;
    if (!s.list || !view || duration === 0) {
      change(s.current.folding);
      this.changed();
      return;
    }
    const future = copyFolding(s.current.folding, collapsedOnly);
    change(future);
    const next = flatten(s.shownView ?? view, future, s.ws.compactEmptySections);
    const before = s.items;
    // Long parts fold at once: ChEBI's 43 000 general class axioms.
    if (Math.abs(next.length - before.length) > GLIDE_MAX) {
      for (const mark of marks) this.shutting.delete(mark);
      s.list.fold([], true, 0);
      change(s.current.folding);
      this.changed();
      return;
    }
    if (back) {
      for (const mark of marks) this.shutting.delete(mark);
      await s.list.fold(runs(next, before), true, duration);
    } else if (next.length >= before.length) {
      change(s.current.folding);
      this.changed();
      await tick();
      if (s.list) await s.list.fold(runs(before, s.items), true, duration);
    } else {
      for (const mark of marks) this.shutting.add(mark);
      const open = await s.list.fold(runs(next, before), false, duration);
      if (open === null || s.current.key !== key) {
        for (const mark of marks) this.shutting.delete(mark);
        return;
      }
      if (open) return;
      for (const mark of marks) this.shutting.delete(mark);
      change(s.current.folding);
      this.changed();
    }
  };

  /** Opens or shuts the section or group `id`. */
  readonly toggleFold = (id: string) => {
    if (this.shutting.has(id)) {
      void this.glide((f) => f.collapsed.add(id), [id], true, true);
      return;
    }
    void this.glide(
      (f) => {
        if (f.collapsed.has(id)) f.collapsed.delete(id);
        else f.collapsed.add(id);
      },
      [id],
      false,
      true,
    );
  };

  /** Opens or shuts every section. */
  readonly foldAll = (open: boolean) => {
    const sections = this.s.view?.sections.map((s) => s.id) ?? [];
    void this.glide(
      (f) => {
        f.collapsed.clear();
        if (!open) for (const id of sections) f.collapsed.add(id);
      },
      open ? [] : sections,
      false,
      true,
    );
  };

  /** A click on a title row outside its buttons folds it too: the whole row is the switch. */
  readonly fromRow = (event: MouseEvent, id: string) => {
    if ((event.target as HTMLElement).closest("button")) return;
    this.toggleFold(id);
  };

  /** Opens the field to add a row to the group `id`. */
  readonly addTo = (id: string) => {
    this.s.editing.key = null;
    this.s.current.folding.adding.add(id);
    this.s.current.folding.collapsed.delete(id);
    this.changed();
  };

  /** Opens or shuts the nested rows of the row `key`; a second click while they close turns the closing back from
   *  where it is, as for titles. */
  readonly toggleRow = (key: string) => {
    const item = this.s.items.find((it) => it.key === key);
    const group = item !== undefined && "group" in item ? item.group.id : undefined;
    if (this.shutting.has(key)) {
      void this.glide(
        (f) => {
          f.expanded.delete(key);
          touch(f, group);
        },
        [key],
        true,
      );
      return;
    }
    void this.glide(
      (f) => {
        if (f.expanded.has(key)) f.expanded.delete(key);
        else f.expanded.add(key);
        touch(f, group);
      },
      [key],
    );
  };

  /** Opens or shuts the field to add a nested row to the row `key`. */
  readonly addNested = (key: string, open: boolean) => {
    const folding = this.s.current.folding;
    if (open) {
      folding.addingNested.add(key);
      folding.expanded.add(key);
    } else folding.addingNested.delete(key);
    this.touchRow(key);
  };

  /** Opens or shuts the field to add a row to the group `id`, keeping the editing as it is. */
  readonly adding = (id: string, open: boolean) => {
    const folding = this.s.current.folding;
    if (open) {
      folding.adding.add(id);
      folding.collapsed.delete(id);
    } else folding.adding.delete(id);
    this.changed();
  };

  /** The folding changed elsewhere: every group is made again. */
  readonly refold = () => {
    touch(this.s.current.folding);
    this.changed();
  };
}
