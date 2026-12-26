// Who hears of an event of the window. A view of a tab hears only while its tab is open: the tab closes a moment
// before its view leaves the page, and the view then has nothing left to show.

export class Listeners<Args extends unknown[]> {
  private readonly all = new Set<{ listener: (...args: Args) => void; tab: string | undefined }>();

  constructor(private readonly isOpen: (tab: string) => boolean) {}

  /** Calls `listener` from now on, for a view of the tab `tab` while that is open; returns the unsubscribe function. */
  add(listener: (...args: Args) => void, tab?: string): () => void {
    const entry = { listener, tab };
    this.all.add(entry);
    return () => this.all.delete(entry);
  }

  /** Calls every listener. An error of one is reported like any other of the page and keeps nothing else from
   *  happening. */
  tell(...args: Args) {
    for (const { listener, tab } of this.all) {
      if (tab !== undefined && !this.isOpen(tab)) continue;
      try {
        listener(...args);
      } catch (error) {
        reportError(error);
      }
    }
  }
}
