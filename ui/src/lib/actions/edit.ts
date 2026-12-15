// The actions of the Edit and Refactor menus: undo and redo, the quick fixes and the filter of the place that had the
// focus last, moving axioms.

import type { Workspace } from "../shell/workspace.svelte";
import { defineAction } from "./action";
import { type MoveContext, NOTHING_IN_FOCUS } from "./context";
import { lastPlace } from "./place.svelte";

export const undo = defineAction<{ ws: Workspace }>({
  id: "edit.undo",
  name: "Undo",
  group: "Edit",
  keys: ["Mod+Z"],
  scope: "app",
  inText: "skip",
  enabled: (c) => (c.ws.undoState?.undo ? true : "Nothing to Undo"),
  run: (c) => void c.ws.step("undo"),
});

export const redo = defineAction<{ ws: Workspace }>({
  id: "edit.redo",
  name: "Redo",
  group: "Edit",
  keys: ["Mod+Y", "Mod+Shift+Z"],
  scope: "app",
  inText: "skip",
  enabled: (c) => (c.ws.undoState?.redo ? true : "Nothing to Redo"),
  run: (c) => void c.ws.step("redo"),
});

/** Whether the place in focus has an item whose problems show; else why not. */
const fixable = () => lastPlace()?.quickFixes?.enabled() ?? NOTHING_IN_FOCUS;

export const quickFixes = defineAction<unknown>({
  id: "edit.quickFixes",
  name: "Show Quick Fixes",
  group: "Edit",
  keys: ["Alt+Enter"],
  scope: "app",
  inText: "skip",
  enabled: fixable,
  run: () => lastPlace()?.quickFixes?.run(false),
});

export const applyFirstFix = defineAction<unknown>({
  id: "edit.applyFirstFix",
  name: "Apply First Quick Fix",
  group: "Edit",
  keys: ["Alt+Shift+Enter"],
  scope: "app",
  inText: "skip",
  enabled: fixable,
  run: () => lastPlace()?.quickFixes?.run(true),
});

export const find = defineAction<unknown>({
  id: "edit.find",
  name: "Find…",
  group: "Edit",
  keys: ["Mod+F"],
  scope: "app",
  inText: "skip",
  tip: "Filters the tool window that had the focus last",
  enabled: () => (lastPlace()?.find ? true : "No Filterable Tool Window"),
  run: () => lastPlace()?.find?.(),
});

/** Moves rows of axioms to another ontology: the selection, or the row in focus. */
export const moveAxioms = defineAction<MoveContext>({
  id: "axioms.move",
  name: "Move Axioms to Ontology…",
  title: (c) => {
    const { count, noun } = c.moving;
    if (count === 1) return `Move ${noun.one} to Ontology…`;
    return count > 1 ? `Move ${count} ${noun.many} to Ontology…` : `Move ${noun.many} to Ontology…`;
  },
  group: "Refactor",
  scope: "app",
  shown: (c) => c.moving.shown !== false,
  enabled: (c) => (c.moving.count === 0 ? "Select Rows of Editable Axioms" : (c.moving.blocked ?? true)),
  run: (c) => c.moving.run(),
});
