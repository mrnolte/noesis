/**
 * Keeps the keyboard focus on a tree whose rows are rendered only while in sight: a click on a row's button would
 * focus the button, and once the keys move the row out of sight it leaves the DOM and takes the focus with it. The
 * next arrow key then scrolls instead of selecting. Buttons inside give the focus back to the tree; fields keep it.
 */
export function holdFocus(node: HTMLElement) {
  function onfocusin(event: FocusEvent) {
    const target = event.target;
    if (target === node || !(target instanceof HTMLElement)) return;
    if (target.closest("input, textarea, select, [contenteditable]")) return;
    node.focus({ preventScroll: true });
  }
  node.addEventListener("focusin", onfocusin);
  return {
    destroy() {
      node.removeEventListener("focusin", onfocusin);
    },
  };
}
