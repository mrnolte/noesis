// The place that has the focus in this window: „Find…“ and „Show Quick Fixes“ act on it, by key and from the main
// menu. The main menu takes the focus while it is open, so a focus in a menu keeps the place; a focus anywhere else
// ends it, and so does unmounting the place, so nothing acts on a place that is not in front.

import type { Place } from "./context";

/** Where a focus keeps the place: the menus (the main menu, its button, popups). */
const MENUS = '.menu-pop, [role="menu"], [data-menu-button="main"]';

/** Raw: compared by identity with the place that leaves. */
let last: { place: Place; element: Element } | null = $state.raw(null);
let listening = false;

/** The place that has the focus, or had it last before a menu opened. */
export function lastPlace(): Place | null {
  return last?.place ?? null;
}

/** `place` (shown in `element`) got the focus. */
export function enterPlace(place: Place, element: Element): void {
  last = { place, element };
  if (!listening && typeof document !== "undefined") {
    listening = true;
    document.addEventListener("focusin", (event) => {
      const target = event.target;
      if (!(target instanceof Element) || !last) return;
      if (!last.element.contains(target) && target.closest(MENUS) === null) last = null;
    });
  }
}

/** `place` is gone: it is no longer the last one. */
export function leavePlace(place: Place): void {
  if (last?.place === place) last = null;
}
