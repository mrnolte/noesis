// What stands beside a list or a popup for the row the pointer or the keyboard is on, and what such popups share: the
// window's revision, the colors of its ontologies and the pin/show actions.

import { getContext, setContext } from "svelte";
import { Requests } from "../async/requests";
import type { HoverTarget } from "./hover.svelte";
import { uiSettings } from "../settings.svelte";
import { shown, whileShown } from "../shell/shown";

/** What a preview beside a popup shows: what a reference stands for, or what the quick fix `key` of the problem `id`
 *  changes; `fix` names the fix over the revisions, whose keys differ. */
export type Beside = HoverTarget | { type: "change"; id: string; key: string; fix: string };

interface PopupContext {
  revision(): number;
  tagClass(doc: number): string;
  /** Shows the context popup of `target` at `element` at once („Show Import Paths“). */
  showAt(element: HTMLElement, target: HoverTarget): void;
  /** Pins the popup of `element` until Esc or a click elsewhere; `ids`: show only these problems. */
  pin(element: HTMLElement, ids: string[] | null, position: { n: number; of: number } | null): void;
}

const KEY = Symbol("popup");

export function setPopupContext(context: PopupContext) {
  setContext(KEY, context);
}

export function popupContext(): PopupContext {
  return getContext<PopupContext | undefined>(KEY) ?? { revision: () => 0, tagClass: () => "", showAt: () => undefined, pin: () => undefined };
}

/** Which row of a list or popup shows what it stands for beside it: the one the pointer rested on as long as the user's
 *  settings say, or the one the keyboard is on at once. */
export class Dwell<T = HoverTarget> {
  target: T | null = $state.raw(null);
  row: HTMLElement | null = $state.raw(null);
  /** The time until it shows or goes. */
  private timer: ReturnType<typeof setTimeout> | null = null;
  /** What `row` stands for, being looked up. */
  private readonly lookups = new Requests();
  /** Stops watching the row: its popup ends with it (removed, or hidden with its tab). */
  private unwatch: (() => void) | null = null;

  /** The pointer is on `row`, which stands for `target`, or for what `target` finds. */
  over(target: T | (() => Promise<T | null>), row: HTMLElement) {
    this.stop();
    if (this.row === row) return;
    // Without the user's settings no popup opens on hover.
    const delay = uiSettings.current?.hoverOpenMs;
    if (delay === undefined) return;
    this.timer = setTimeout(() => this.focus(target, row), delay);
  }

  /** The keyboard is on `row`. */
  focus(target: T | (() => Promise<T | null>), row: HTMLElement) {
    this.stop();
    if (!(target instanceof Function)) return this.show(target, row);
    const ticket = this.lookups.next();
    void target().then(
      (found) => {
        if (!ticket.current) return;
        if (found) this.show(found, row);
        else this.leave();
      },
      () => ticket.current && this.leave(),
    );
  }

  private show(target: T, row: HTMLElement) {
    // Gone or hidden while the pointer rested on it: nothing opens.
    if (!shown(row)) return;
    this.target = target;
    this.row = row;
    this.unwatch?.();
    this.unwatch = whileShown(row, () => this.leave());
  }

  /** The pointer is in what shows: it stays. */
  stay() {
    this.stop();
  }

  /** The pointer left the row: what shows goes unless the pointer reaches it or comes back in time. */
  leaving() {
    this.stop();
    if (this.row !== null) this.timer = setTimeout(() => this.leave(), uiSettings.current?.hoverCloseMs ?? 0);
  }

  /** The pointer left the list, or it closed. */
  leave() {
    this.stop();
    this.unwatch?.();
    this.unwatch = null;
    this.target = null;
    this.row = null;
  }

  private stop() {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.lookups.drop();
  }
}
