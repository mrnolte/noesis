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
  pin(element: HTMLElement, ids: string[] | null, position: { n: number; of: number } | null, origin?: HTMLElement): void;
}

const KEY = Symbol("popup");

export function setPopupContext(context: PopupContext) {
  setContext(KEY, context);
}

export function popupContext(): PopupContext {
  return getContext<PopupContext | undefined>(KEY) ?? { revision: () => 0, tagClass: () => "", showAt: () => undefined, pin: () => undefined };
}

/** The pointer event looked at last, where it was, and whether the pointer came there with it. */
let last: { event: PointerEvent | null; x: number; y: number; moved: boolean } = { event: null, x: NaN, y: NaN, moved: true };

/** Whether the pointer moved with `event`, a `pointermove`. A browser may send one also when something scrolls under the
 *  resting pointer (WebKit), at the place it was: that chooses nothing. */
export function moved(event: PointerEvent): boolean {
  if (event !== last.event) {
    const { clientX: x, clientY: y } = event;
    last = { event, x, y, moved: x !== last.x || y !== last.y };
  }
  return last.moved;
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
  /** The row the pointer rests on, until what it stands for shows. */
  private waiting: HTMLElement | null = null;
  /** The keyboard chose what shows or is looked up. */
  private keyed = false;
  /** Stops watching the row: its popup ends with it (removed, or hidden with its tab). */
  private unwatch: (() => void) | null = null;

  /** The pointer moves on `row`, which stands for `target`, or for what `target` finds. To be called when the pointer
   *  {@link moved}, not when `row` came under it: that also happens while a list scrolls to what the keyboard chose. */
  over(target: T | (() => Promise<T | null>), row: HTMLElement) {
    if (this.waiting === row) return;
    this.stop();
    if (this.row === row) return;
    // Without the user's settings no popup opens on hover.
    const delay = uiSettings.current?.hoverOpenMs;
    if (delay === undefined) return;
    this.waiting = row;
    this.keyed = false;
    this.timer = setTimeout(() => this.open(target, row), delay);
  }

  /** The keyboard is on `row`. */
  focus(target: T | (() => Promise<T | null>), row: HTMLElement) {
    this.keyed = true;
    this.open(target, row);
  }

  private open(target: T | (() => Promise<T | null>), row: HTMLElement) {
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

  /** The pointer left `row`, or without one what shows: it goes unless the pointer reaches it or comes back in time.
   *  What the keyboard chose on another row stays. */
  leaving(row?: HTMLElement) {
    if (row && this.keyed && this.row !== row) return;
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
    this.waiting = null;
    this.lookups.drop();
  }
}
