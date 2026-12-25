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

export class Suppressed {
  /** The suppressions of the project; `null` until the first answer. */
  rows = $state.raw<Suppression[] | null>(null);
  /** Why they could not be read. */
  error = $state.raw<Message | null>(null);
  private marked = new SvelteSet<string>();
  private requests = new Requests();

  /** Those to remove. */
  pending = $derived((this.rows ?? []).filter(({ id }) => this.marked.has(id)).map(({ of }) => of));

  /** Reads them again; one marked that is gone needs no removing any more. */
  async load(): Promise<void> {
    const ticket = this.requests.next();
    try {
      const listed = await call(commands.suppressions());
      if (!ticket.current) return;
      const seen = new Map<string, number>();
      this.rows = listed.map((of) => {
        const what = JSON.stringify([of.rule, of.file, of.at]);
        const nth = seen.get(what) ?? 0;
        seen.set(what, nth + 1);
        return { id: `${nth} ${what}`, of };
      });
      this.error = null;
      const ids = new Set(this.rows.map(({ id }) => id));
      for (const id of [...this.marked]) if (!ids.has(id)) this.marked.delete(id);
    } catch (err) {
      if (ticket.current) this.error = messageOf(err);
    }
  }

  isMarked(id: string): boolean {
    return this.marked.has(id);
  }

  toggle(id: string) {
    if (!this.marked.delete(id)) this.marked.add(id);
  }

  /** Whether one is orphaned and not marked yet. */
  get orphaned(): boolean {
    return (this.rows ?? []).some(({ id, of }) => of.stale !== null && !this.marked.has(id));
  }

  markOrphaned() {
    for (const { id, of } of this.rows ?? []) if (of.stale !== null) this.marked.add(id);
  }

  /** Another project: nothing of the one before counts. */
  clear() {
    this.requests.drop();
    this.rows = null;
    this.error = null;
    this.marked.clear();
  }

  /** The dialog closed: no answer counts any more. */
  end() {
    this.requests.end();
  }
}
