// Answers of the core by key for the newest revision seen: older revisions go as soon as a newer one is asked, a
// request already coming is shared, and a failure is not kept.

import { Requests, type Ticket } from "../async/requests";

export class RevisionCache<V> {
  private revision = Number.NEGATIVE_INFINITY;
  private done = new Map<string, V>();
  private coming = new Map<string, Promise<V>>();
  /** The answers of one round count; `invalidate` starts the next one. */
  private rounds = new Requests();
  private round: Ticket = this.rounds.next();

  /** The answer for `key` at `revision`, if it is there. */
  get(key: string, revision: number): V | undefined {
    return revision === this.revision ? this.done.get(key) : undefined;
  }

  /** How many answers are kept. */
  get size(): number {
    return this.done.size;
  }

  /**
   * The answer for `key` at `revision`: kept, coming, or asked now with `ask`. An answer for an older revision than
   * the newest seen is given but not kept. A failure goes to the caller; the next fetch asks again.
   */
  fetch(key: string, revision: number, ask: () => Promise<V>): Promise<V> {
    if (revision < this.revision) return Promise.resolve().then(ask);
    if (revision > this.revision) {
      this.revision = revision;
      this.done.clear();
      this.coming.clear();
    }
    const kept = this.done.get(key);
    if (kept !== undefined) return Promise.resolve(kept);
    const pending = this.coming.get(key);
    if (pending !== undefined) return pending;
    const round = this.round;
    const owns = () => round.current && this.revision === revision && this.coming.get(key) === asked;
    let started: Promise<V>;
    try {
      started = ask();
    } catch (err) {
      started = Promise.reject(err);
    }
    const asked: Promise<V> = started.then(
      (value) => {
        if (owns()) {
          this.coming.delete(key);
          this.done.set(key, value);
        }
        return value;
      },
      (err: unknown) => {
        if (owns()) this.coming.delete(key);
        throw err;
      },
    );
    this.coming.set(key, asked);
    return asked;
  }

  /** What is kept or coming no longer counts: the next fetch asks anew. */
  invalidate(): void {
    this.round = this.rounds.next();
    this.done.clear();
    this.coming.clear();
  }
}
