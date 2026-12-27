// The stops of the keyboard in a view: Tab goes from row to row, → and ← through the parts of one (what it refers to,
// paths, buttons), so a long view has no more stops than rows. A row whose text is edited has the arrow keys for that:
// there Tab reaches its buttons.

import { inText } from "../actions/keymap";
import { shown } from "../shell/shown";

/** A row with a stop of its own. */
const ROW = "[data-focus]";
/** What opens with Ctrl/Cmd+click, or has a menu of its own. */
const REFERENCES = "[data-ref],[data-doc],[data-import],[data-ns],[data-href],[data-file],[data-menu]";
/** The title of a section or group folds, as Enter on its row does. */
const PARTS = `button:not(:disabled,.sec-t,.grp-t),${REFERENCES}`;

const parts = (row: HTMLElement) => [...row.querySelectorAll<HTMLElement>(PARTS)].filter((part) => shown(part) && !part.closest('[aria-hidden="true"]'));

/** Follows the reference `element` as Ctrl/Cmd+click does. */
export function follow(element: HTMLElement, keys: { ctrlKey: boolean; metaKey: boolean } = { ctrlKey: true, metaKey: false }) {
  const { ctrlKey, metaKey } = keys;
  element.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey, metaKey }));
}

function goTo(part: HTMLElement) {
  if (!part.matches("button")) {
    // Focusable from now on: a menu that closes gives the focus back.
    part.tabIndex = -1;
    if (!part.hasAttribute("role")) part.setAttribute("role", "link");
  }
  part.focus();
}

/** Handles the key at the part of a row, or at its row, that has the focus: → and ← go on, Enter opens a reference
 *  (`openMenu` where it leads nowhere). Whether the key is the part's, so not the row's. */
export function partKey(event: KeyboardEvent, openMenu: (part: HTMLElement) => void): boolean {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || !(event.target instanceof HTMLElement) || inText(event.target)) return false;
  const at = event.target;
  if (event.key === "Enter" || event.key === " ") {
    if (at.closest("button")) return true;
    if (event.key === " " || at.matches(ROW) || !at.matches(REFERENCES)) return false;
    event.preventDefault();
    if (at.matches("[data-menu]:not([data-file])")) openMenu(at);
    else follow(at);
    return true;
  }
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return false;
  const row = at.closest<HTMLElement>(ROW);
  if (!row) return false;
  event.preventDefault();
  const stops = [row, ...parts(row)];
  // A click leaves the focus on what lies in the row and is no part of it: as at the row.
  const here = Math.max(0, stops.indexOf(at));
  const next = stops[event.key === "ArrowRight" ? here + 1 : Math.max(0, here - 1)];
  if (next === row) row.focus();
  else if (next) goTo(next);
  return true;
}

/** Keeps the buttons in the rows of `list` out of the way of Tab, also those still to come; returns the end of that. */
export function oneStopPerRow(list: HTMLElement): () => void {
  const settle = (row: Element) => {
    const editing = row.querySelector("[contenteditable]") !== null;
    for (const button of row.querySelectorAll("button")) button.tabIndex = editing ? 0 : -1;
  };
  const all = (within: Element) => within.querySelectorAll(ROW).forEach(settle);
  all(list);
  const observer = new MutationObserver((records) => {
    const changed = new Set<Element>();
    for (const { target, addedNodes } of records) {
      const row = target instanceof Element ? target.closest(ROW) : null;
      if (row) changed.add(row);
      else for (const node of addedNodes) if (node instanceof Element) node.matches(ROW) ? changed.add(node) : all(node);
    }
    changed.forEach(settle);
  });
  // A row that is reused for another kind gets or loses its stop.
  observer.observe(list, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-focus"] });
  return () => observer.disconnect();
}
