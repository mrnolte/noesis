// Shared CodeMirror theme and overlay scrollbars for source and plain-text editors.

import { StateEffect, type Extension } from "@codemirror/state";
import { EditorView, ViewPlugin } from "@codemirror/view";
import { overlayScroll, type OverlayOptions } from "../scroll/overlay";

/** The marks of problems along the scroll bar and what a click on one does. */
export const setStripe = StateEffect.define<Pick<OverlayOptions, "marks" | "onmark">>();

const overlayBars = ViewPlugin.define((view) => {
  const bars = overlayScroll(view.scrollDOM);
  return {
    update(update) {
      for (const tr of update.transactions) for (const effect of tr.effects) if (effect.is(setStripe)) bars.update?.(effect.value);
    },
    destroy: () => bars.destroy?.(),
  };
});

/** The height of a line, which the skeleton of a text takes too. */
export const LINE_HEIGHT = 21;
/** The room above the first line. */
export const TOP_PADDING = 8;

export const editorTheme: Extension = [
  EditorView.theme({
    "&": { height: "100%", fontSize: "var(--size-mono)", backgroundColor: "var(--bg-editor)", color: "var(--text)" },
    ".cm-content": { fontFamily: "var(--font-mono)", padding: `${TOP_PADDING}px 0 28px`, caretColor: "var(--text)" },
    ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: `${LINE_HEIGHT}px` },
    ".cm-gutters": { backgroundColor: "var(--bg-editor)", color: "var(--text-faint)", border: "none" },
    // Reserve the bulb's 16px plus the line number's 5px and 3px padding even on short files.
    ".cm-lineNumbers .cm-gutterElement": { minWidth: "24px" },
    ".cm-activeLine": { backgroundColor: "var(--bg-hover)" },
    ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--text-muted)" },
    "&.cm-focused": { outline: "none" },
    ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": { backgroundColor: "var(--bg-select) !important" },
  }),
  overlayBars,
];
