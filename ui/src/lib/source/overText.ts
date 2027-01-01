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

/** How long the text stands still before the place counts anew after scrolling. */
const SCROLLED_MS = 100;

/** One for each editor component. The text never moves. What floats stands still while the text scrolls, and only makes
 *  way downwards while a selection is dragged with the mouse. */
export function overText(): OverText {
  let view: EditorView | null = null;
  let element: HTMLElement | null = null;
  let frame = 0;
  let scrolled: ReturnType<typeof setTimeout> | undefined;
  /** The mouse button went down in the text and is not up yet. */
  let dragging = false;
  /** From the top of the editor to the element. */
  let top = TOP;

  function place() {
    frame = 0;
    // Hidden, there is nothing to measure.
    if (!view || !element?.offsetHeight) return;
    top = topFor(view, element, dragging ? top : TOP);
    element.style.top = `${top}px`;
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
      const listeners = new AbortController();
      const { signal } = listeners;
      const released = () => {
        if (!dragging) return;
        dragging = false;
        later();
      };
      made.dom.addEventListener("pointerdown", (event) => { if (event.button === 0) dragging = true; }, { signal });
      window.addEventListener("pointerup", released, { signal, capture: true });
      window.addEventListener("pointercancel", released, { signal, capture: true });
      made.scrollDOM.addEventListener("scroll", () => {
        clearTimeout(scrolled);
        scrolled = setTimeout(later, SCROLLED_MS);
      }, { signal, passive: true });
      return {
        update(update) {
          if (update.docChanged || update.selectionSet) later();
        },
        destroy() {
          resized?.unobserve(made.dom);
          listeners.abort();
          clearTimeout(scrolled);
          dragging = false;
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

/** Where `element` starts beneath the top of the editor: at `top`, or further down, beneath each row with an end of the
 *  selection that reaches it there. */
function topFor(view: EditorView, element: HTMLElement, top: number): number {
  const editor = view.dom.getBoundingClientRect();
  const { left, right } = element.getBoundingClientRect();
  const { from, to, empty } = view.state.selection.main;
  const [start, end] = [view.coordsAtPos(from), view.coordsAtPos(to, empty ? 1 : -1)];
  // From the upper to the lower end: making way for one can lead onto the other.
  for (const at of [start, end]) {
    if (!at) continue;
    const middle = (at.top + at.bottom) / 2;
    const row = { top: middle - LINE_HEIGHT / 2, bottom: middle + LINE_HEIGHT / 2 };
    const above = editor.top + top;
    if (row.top >= above + element.offsetHeight - 1 || row.bottom <= above + 1) continue;
    const inRow = (other: Rect | null): other is Rect => other !== null && Math.abs((other.top + other.bottom) / 2 - middle) < LINE_HEIGHT / 2;
    // A selection over several rows goes on to the edge of the text in this one.
    const first = inRow(start) ? start.left : -Infinity;
    const last = inRow(end) ? end.right : Infinity;
    if (last + BESIDE > left && first < right) top = Math.round(row.bottom - editor.top);
  }
  return top;
}
