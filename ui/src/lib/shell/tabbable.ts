// What Tab reaches, and where the focus goes back to when what took it closes.

import { shown } from "./shown";

const TABBABLE = "button, [href], input:not([type='hidden']), select, textarea, [tabindex]:not([tabindex='-1'])";

/** Whether Tab can reach `element`: enabled and shown (where the browser can tell). */
function reachable(element: HTMLElement): boolean {
  if ((element as HTMLButtonElement).disabled || element.getAttribute("aria-disabled") === "true") return false;
  return shown(element);
}

/** The elements in `box` that Tab reaches. */
export function tabbable(box: HTMLElement): HTMLElement[] {
  return [...box.querySelectorAll<HTMLElement>(TABBABLE)].filter(reachable);
}

/** Remembers the element with the focus; the function returned gives the focus back to it, without scrolling. Is it
 *  gone by then (the row deleted in the dialog it opened), the nearest part of the page around its place takes it, so that
 *  the keys go on there. One that is only hidden, with its tab, gets nothing. */
export function rememberFocus(): () => void {
  const from = document.activeElement;
  if (!(from instanceof HTMLElement) || from === document.body) return () => {};
  const around: HTMLElement[] = [];
  for (let node = from.parentElement; node; node = node.parentElement) around.push(node);
  return () => {
    if (from.isConnected) {
      if (shown(from)) from.focus({ preventScroll: true });
      return;
    }
    for (const element of around) {
      if (!element.isConnected) continue;
      const to = element.tabIndex >= 0 && reachable(element) ? element : tabbable(element).find((one) => one.tabIndex >= 0 && !one.closest("[inert]"));
      if (!to) continue;
      to.focus({ preventScroll: true });
      return;
    }
  };
}
