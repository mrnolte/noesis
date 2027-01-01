// The actions of the Edit and Refactor menus: undo and redo, the quick fixes and the filter of the place that had the
// focus last, moving axioms.

import type { Workspace } from "../shell/workspace.svelte";
import { defineAction } from "./action";
import { type MoveContext, NOTHING_IN_FOCUS } from "./context";
import { lastPlace } from "./place.svelte";
import { msg, oneOf } from "../i18n/i18n.svelte";

// While a file loads, neither action may fall back to the ontology.
function fileHistory(ws: Workspace) {
  const tab = ws.tab(ws.active);
  return tab?.target.type === "file" ? ws.fileHistories.get(tab.id) ?? null : undefined;
}

function step(ws: Workspace, which: "undo" | "redo") {
  const file = fileHistory(ws);
  if (file === undefined) void ws.step(which);
  else file?.[which]();
}

export const undo = defineAction<{ ws: Workspace }>({
  id: "edit.undo",
  name: msg("action-undo"),
  group: msg("menu-edit"),
  keys: ["Mod+Z"],
  scope: "app",
  inText: "skip",
  enabled: ({ ws }) => {
    const file = fileHistory(ws);
    return (file === undefined ? ws.undoState?.undo : file?.canUndo) ? true : msg("why-nothing-to-undo");
  },
  run: ({ ws }) => step(ws, "undo"),
});

export const redo = defineAction<{ ws: Workspace }>({
  id: "edit.redo",
  name: msg("action-redo"),
  group: msg("menu-edit"),
  keys: ["Mod+Y", "Mod+Shift+Z"],
  scope: "app",
  inText: "skip",
  enabled: ({ ws }) => {
    const file = fileHistory(ws);
    return (file === undefined ? ws.undoState?.redo : file?.canRedo) ? true : msg("why-nothing-to-redo");
  },
  run: ({ ws }) => step(ws, "redo"),
});

/** Whether the place in focus has problems where its focus is; else why not. */
const fixable = () => lastPlace()?.quickFixes?.enabled() ?? NOTHING_IN_FOCUS;

export const quickFixes = defineAction<unknown>({
  id: "edit.quickFixes",
  name: msg("action-quick-fixes"),
  group: msg("menu-edit"),
  keys: ["Alt+Enter"],
  scope: "app",
  inText: "skip",
  enabled: fixable,
  run: () => lastPlace()?.quickFixes?.show(),
});

export const applyFirstFix = defineAction<unknown>({
  id: "edit.applyFirstFix",
  name: msg("action-first-fix"),
  group: msg("menu-edit"),
  keys: ["Alt+Shift+Enter"],
  scope: "app",
  inText: "skip",
  enabled: fixable,
  run: () => lastPlace()?.quickFixes?.applyFirst(),
});

export const find = defineAction<unknown>({
  id: "edit.find",
  name: msg("action-find"),
  group: msg("menu-edit"),
  keys: ["Mod+F"],
  scope: "app",
  inText: "skip",
  tip: msg("tip-find"),
  enabled: () => (lastPlace()?.find ? true : msg("why-nothing-to-filter")),
  run: () => lastPlace()?.find?.(),
});

/** Moves rows of axioms to another ontology: the selection, or the row in focus. */
export const moveAxioms = defineAction<MoveContext>({
  id: "axioms.move",
  name: msg("action-move-axioms"),
  title: (c) => msg("action-move-rows", { count: c.moving.count, noun: oneOf(c.moving.noun) }),
  group: msg("menu-refactor"),
  scope: "app",
  shown: (c) => c.moving.shown !== false,
  enabled: (c) => (c.moving.count === 0 ? msg("why-no-rows") : (c.moving.blocked ?? true)),
  run: (c) => c.moving.run(),
});
