// The suppressions of the project in the settings dialog: which there are and which of them go with the next Apply.

import { commands, type Message, type SuppressionDto } from "../api/bindings";
import { call, messageOf } from "../api/core";
import { Requests } from "../async/requests";
import { SvelteSet } from "svelte/reactivity";

/** A suppression and what names it while the list is read again. */
export interface Suppression {
  id: string;
  of: SuppressionDto;
}

/** What tells one suppression from those not alike. */
const whatOf = (of: SuppressionDto) => JSON.stringify([of.rule, of.file, of.at]);

/** How many there are of each. */
function countOf(rows: Suppression[]): Map<string, number> {
  const count = new Map<string, number>();
  for (const { of } of rows) count.set(whatOf(of), (count.get(whatOf(of)) ?? 0) + 1);
  return count;
}

export class Suppressed {
  /** The suppressions of the project; `null` until the first answer. */
  rows = $state.raw<Suppression[] | null>(null);
  /** Why they could not be read. */
  error = $state.raw<Message | null>(null);
  private marked = new SvelteSet<string>();
  /** Those marked together as orphaned: none that is not orphaned any more goes for that. */
  private together = new Set<string>();
  private requests = new Requests();

  /** Those to remove. */
  pending = $derived((this.rows ?? []).filter(({ id }) => this.marked.has(id)).map(({ of }) => of));

  /** Reads them again. One marked that is gone needs no removing any more; of several alike, whichever went, the marked
   *  ones count as gone first, so that none goes that was to stay, and of these those marked together. */
  async load(): Promise<void> {
    const ticket = this.requests.next();
    try {
      const listed = await call(commands.suppressions());
      if (!ticket.current) return;
      const before = countOf(this.rows ?? []);
      const seen = new Map<string, number>();
      const rows = listed.map((of) => {
        const nth = seen.get(whatOf(of)) ?? 0;
        seen.set(whatOf(of), nth + 1);
        return { id: `${nth} ${whatOf(of)}`, of };
      });
      for (const [what, count] of before) {
        const gone = count - (seen.get(what) ?? 0);
        if (gone <= 0) continue;
        const marked = (this.rows ?? []).flatMap(({ id, of }) => (whatOf(of) === what && this.marked.has(id) ? [id] : []));
        const alone = marked.filter((id) => !this.together.has(id)).length;
        this.unmark(marked);
        for (let nth = 0; nth < marked.length - gone; nth++) {
          this.marked.add(`${nth} ${what}`);
          if (nth >= alone) this.together.add(`${nth} ${what}`);
        }
      }
      this.rows = rows;
      this.error = null;
      this.unmark(rows.filter(({ id, of }) => of.stale === null && this.together.has(id)).map(({ id }) => id));
    } catch (err) {
      if (ticket.current) this.error = messageOf(err);
    }
  }

  isMarked(id: string): boolean {
    return this.marked.has(id);
  }

  toggle(id: string) {
    if (this.marked.has(id)) this.unmark([id]);
    else this.marked.add(id);
  }

  private unmark(ids: string[]) {
    for (const id of ids) {
      this.marked.delete(id);
      this.together.delete(id);
    }
  }

  /** Those `pending` are in the files now as asked: their marks are done with. */
  done() {
    this.marked.clear();
    this.together.clear();
  }

  /** Whether one is orphaned and not marked yet. */
  get orphaned(): boolean {
    return (this.rows ?? []).some(({ id, of }) => of.stale !== null && !this.marked.has(id));
  }

  markOrphaned() {
    for (const { id, of } of this.rows ?? []) {
      if (of.stale === null || this.marked.has(id)) continue;
      this.marked.add(id);
      this.together.add(id);
    }
  }

  /** Another project: nothing of the one before counts. */
  clear() {
    this.requests.drop();
    this.rows = null;
    this.error = null;
    this.done();
  }

  /** The dialog closed: no answer counts any more. */
  end() {
    this.requests.end();
  }
}
