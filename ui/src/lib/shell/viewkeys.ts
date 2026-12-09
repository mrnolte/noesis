// The keys of every window with views (project, editor and tool windows); a window adds its own before these.

import { shortcutLetter } from "./keys";
import type { Workspace } from "./workspace.svelte";

/** Handles `event` if it is a key of the views; `true` then. Without `tabs` (a tool window, which only mirrors the
 *  active tab of its project window), the keys of the tabs are not its own. */
export function viewKeys(ws: Workspace, event: KeyboardEvent, { tabs = true }: { tabs?: boolean } = {}): boolean {
  return (tabs && tabKeys(ws, event)) || otherKeys(ws, event);
}

/** The keys that act on the tabs of the window: reopen, editor or source, next tab, close. */
function tabKeys(ws: Workspace, event: KeyboardEvent): boolean {
  const mod = event.ctrlKey || event.metaKey;
  const letter = shortcutLetter(event);
  if (mod && event.shiftKey && !event.altKey && letter === "t") {
    event.preventDefault();
    ws.reopenClosed();
  } else if (mod && event.altKey && letter === "e") {
    event.preventDefault();
    ws.toggleMode();
  } else if (event.ctrlKey && event.key === "Tab") {
    event.preventDefault();
    ws.cycleTab(event.shiftKey ? -1 : 1);
  } else if (mod && event.key === "F4" && ws.active) {
    event.preventDefault();
    ws.closeTab(ws.active);
  } else {
    return false;
  }
  return true;
}

/** Save All, the next problem, undo and redo. */
function otherKeys(ws: Workspace, event: KeyboardEvent): boolean {
  const mod = event.ctrlKey || event.metaKey;
  const target = event.target as HTMLElement | null;
  const letter = shortcutLetter(event);
  if (mod && !event.altKey && letter === "s" && ws.project !== null) {
    // Save All, as in the File menu.
    event.preventDefault();
    void ws.saving.saveAll();
  } else if (event.key === "F2" && !mod && !event.altKey && ws.project !== null) {
    // The next problem (Shift+F2 the previous).
    if (target?.closest?.("[contenteditable], input, textarea") || !ws.stepProblem(!event.shiftKey)) return false;
    event.preventDefault();
  } else if (mod && !event.altKey && (letter === "z" || letter === "y")) {
    if (target?.closest?.("[contenteditable], input, textarea, .cm-editor")) return false;
    event.preventDefault();
    // Ctrl+Shift+Z is redo as well.
    void ws.step(letter === "z" && !event.shiftKey ? "undo" : "redo");
  } else {
    return false;
  }
  return true;
}
