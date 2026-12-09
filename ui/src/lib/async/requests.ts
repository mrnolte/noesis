// Tickets for the requests of one owner: an answer counts only while its ticket is current. A ticket says only that
// no newer request of the same owner came and the owner has not ended; whether an answer is of the current content
// (its revision) stays the caller's check.

/** One request asked. */
export interface Ticket {
  /** No newer request of its owner came, and the owner has not ended. */
  readonly current: boolean;
}

/** The requests of one owner, in the order asked. */
export class Requests {
  private latest = 0;
  private over = false;

  /** A new request: the tickets given out before are no longer current. */
  next(): Ticket {
    const n = ++this.latest;
    const requests = this;
    return {
      get current() {
        return !requests.over && n === requests.latest;
      },
    };
  }

  /** What was asked so far no longer counts (the owner stopped waiting for it); later tickets are current again. */
  drop(): void {
    this.latest++;
  }

  /** The owner ends: no ticket is current any more, nor any given out later. */
  end(): void {
    this.over = true;
  }

  /** Whether the owner has not ended. */
  get alive(): boolean {
    return !this.over;
  }
}

/** The requests of one owner for several things at once (pages, groups): each key has its own order. */
export class KeyedRequests<K> {
  private latest = new Map<K, number>();
  private count = 0;
  private over = false;

  /** A new request for `key`: the tickets given out before for `key` are no longer current. */
  next(key: K): Ticket {
    const n = ++this.count;
    this.latest.set(key, n);
    const requests = this;
    return {
      get current() {
        return !requests.over && requests.latest.get(key) === n;
      },
    };
  }

  /** What was asked for `key` so far no longer counts. */
  drop(key: K): void {
    this.latest.delete(key);
  }

  /** What was asked for any key so far no longer counts. */
  clear(): void {
    this.latest.clear();
  }

  /** The owner ends: no ticket is current any more, nor any given out later. */
  end(): void {
    this.over = true;
    this.latest.clear();
  }
}
