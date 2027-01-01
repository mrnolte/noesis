// The place of what floats over the top right of a text: it makes way for the caret and for what is selected, such as a
// place found, so that nothing the user works on stays beneath it.

import type { Extension } from "@codemirror/state";
import { type EditorView, type Rect, ViewPlugin } from "@codemirror/view";
import { LINE_HEIGHT } from "./theme";

/** From the top of the editor to what floats: with its height it covers the first line alone. */
const TOP = 3;
/** Free beside the caret, for what is typed next. */
const BESIDE = 8;
/** From the top of the editor to a line beneath what floats. */
export const BENEATH = 32;

export interface OverText {
  /** Goes into the editor of the text, also into each that takes its place. */
  extension: Extension;
  /** Attached to the element that floats. */
  floating: (element: HTMLElement) => () => void;
}

/** One for each editor component. Scrolling alone moves nothing; the text never moves. */
export function overText(): OverText {
  let view: EditorView | null = null;
  let element: HTMLElement | null = null;
  let frame = 0;

  function place() {
    frame = 0;
    // Hidden, there is nothing to measure.
    if (!view || !element?.offsetHeight) return;
    element.style.top = `${topFor(view, element)}px`;
  }

  // In a frame of its own: an editor scrolls to a new selection only after it told of it.
  const later = () => {
    if (frame === 0) frame = requestAnimationFrame(place);
  };
  const resized = typeof ResizeObserver === "function" ? new ResizeObserver(later) : null;

  return {
    extension: ViewPlugin.define((made) => {
      view = made;
      resized?.observe(made.dom);
      later();
      return {
        update(update) {
          if (update.docChanged || update.selectionSet) later();
        },
        destroy() {
          resized?.unobserve(made.dom);
          if (view === made) view = null;
        },
      };
    }),
    floating(made) {
      element = made;
      // Its first place before it is painted.
      place();
      resized?.observe(made);
      return () => {
        resized?.unobserve(made);
        if (element === made) element = null;
        if (frame !== 0) cancelAnimationFrame(frame);
        frame = 0;
      };
    },
  };
}

/** Where `element` starts beneath the top of the editor: at its own place, or beneath the last row there with an end
 *  of the selection that reaches it. */
function topFor(view: EditorView, element: HTMLElement): number {
  const editor = view.dom.getBoundingClientRect();
  const home = { top: editor.top + TOP, bottom: editor.top + TOP + element.offsetHeight };
  const { left, right } = element.getBoundingClientRect();
  const { from, to, empty } = view.state.selection.main;
  const [start, end] = [view.coordsAtPos(from), view.coordsAtPos(to, empty ? 1 : -1)];
  let top = TOP;
  for (const at of [start, end]) {
    if (!at) continue;
    const middle = (at.top + at.bottom) / 2;
    const row = { top: middle - LINE_HEIGHT / 2, bottom: middle + LINE_HEIGHT / 2 };
    if (row.top >= home.bottom - 1 || row.bottom <= home.top + 1) continue;
    const inRow = (other: Rect | null): other is Rect => other !== null && Math.abs((other.top + other.bottom) / 2 - middle) < LINE_HEIGHT / 2;
    // A selection over several rows goes on to the edge of the text in this one.
    const first = inRow(start) ? start.left : -Infinity;
    const last = inRow(end) ? end.right : Infinity;
    if (last + BESIDE > left && first < right) top = Math.max(top, row.bottom - editor.top);
  }
  return Math.round(top);
}
