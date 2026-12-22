// List-side context popups share the window revision, ontology colors and pin/show actions.

import { getContext, setContext } from "svelte";
import type { HoverTarget } from "./hover.svelte";
import { uiSettings } from "../settings.svelte";
import { shown, whileShown } from "../shell/shown";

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

/** Which entry of a list shows its popup: the one the pointer rested on as long as the user's settings say, or the one
 *  the keyboard is on at once. */
export class Dwell {
  target: HoverTarget | null = $state(null);
  row: HTMLElement | null = $state(null);
  private timer: ReturnType<typeof setTimeout> | null = null;
  /** Stops watching the row: its popup ends with it (removed, or hidden with its tab). */
  private unwatch: (() => void) | null = null;

  /** The pointer is on `row`, which stands for `target`. */
  over(target: HoverTarget, row: HTMLElement) {
    this.stop();
    if (this.row === row) return;
    // Without the user's settings no popup opens on hover.
    const delay = uiSettings.current?.hoverOpenMs;
    if (delay === undefined) return;
    this.timer = setTimeout(() => {
      this.timer = null;
      this.show(target, row);
    }, delay);
  }

  /** The keyboard is on `row`. */
  focus(target: HoverTarget, row: HTMLElement) {
    this.stop();
    this.show(target, row);
  }

  private show(target: HoverTarget, row: HTMLElement) {
    // Gone or hidden while the pointer rested on it: nothing opens.
    if (!shown(row)) return;
    this.target = target;
    this.row = row;
    this.unwatch?.();
    this.unwatch = whileShown(row, () => this.leave());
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
  }
}
