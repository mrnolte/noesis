// Where the keyboard focus is, for what components derive from it. The browser reports the focus moving also while
// Svelte changes the page (an element with the focus leaves it), and no state may change then; so a focus event only
// counts a move a microtask later, and the focused element is read from the document. An element removed with the
// focus counts only where the browser reports the focus leaving (Chromium does). The listeners live as long as the page.

let moves = $state(0);
let listening = false;

function listen() {
  if (listening || typeof document === "undefined") return;
  listening = true;
  const moved = () => queueMicrotask(() => moves++);
  for (const type of ["focusin", "focusout"]) document.addEventListener(type, moved, true);
  // Another application took or gave back the focus.
  for (const type of ["focus", "blur"]) window.addEventListener(type, moved);
}

/** The element with the keyboard focus, `null` while the window has none; read in an effect or derived value, it
 *  follows the focus. */
export function focusedElement(): Element | null {
  listen();
  void moves;
  if (!document.hasFocus()) return null;
  const active = document.activeElement;
  return active === document.body ? null : active;
}

/** `handler` for a focus event, run after the update the event may come in: what it changes is no part of it. */
export function afterFocusEvent<E extends Event>(handler: (event: E) => void): (event: E) => void {
  return (event) => queueMicrotask(() => handler(event));
}
