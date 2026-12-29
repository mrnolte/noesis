import type { EditorView, KeyBinding } from "@codemirror/view";
import type { Place } from "../actions/context";
import { NO_PROBLEMS_HERE, applyFirstFixAt, problemIds, showFixesAt } from "../problems/quickfix";
import type { Workspace } from "../shell/workspace.svelte";

/** CodeMirror owns the keys in a text field. The Edit menu uses the same actions at the caret. */
export function editorFixes(workspace: () => Workspace, editor: () => EditorView | null, pin: (element: HTMLElement, ids: string[]) => void) {
  function marked(): HTMLElement[] {
    const view = editor();
    if (!view) return [];
    const head = view.state.selection.main.head;
    return [...view.dom.querySelectorAll<HTMLElement>("[data-problems]")].filter((m) => {
      const from = view.posAtDOM(m, 0);
      return from <= head && head <= from + (m.textContent?.length ?? 0);
    });
  }

  const place: Place = {
    quickFixes: {
      enabled: () => (problemIds(marked()).length > 0 ? true : NO_PROBLEMS_HERE),
      show: () => showFixesAt(marked(), pin),
      applyFirst: () => void applyFirstFixAt(workspace(), marked, pin),
    },
  };
  const keys: KeyBinding[] = [
    { key: "Alt-Enter", run: () => (place.quickFixes?.show(), true) },
    { key: "Alt-Shift-Enter", run: () => (place.quickFixes?.applyFirst(), true) },
  ];
  return { place, keys };
}
