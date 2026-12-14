// The actions on a problem: its fixes, suppressing it, disabling its rule and copying its message. The Problems tool
// window and the source text offer the same.

import type { Diagnostic } from "../api/bindings";
import { disableRule, plain, runFix, suppress } from "../problems/quickfix";
import type { MenuEntry } from "../shell/menu";
import type { Workspace } from "../shell/workspace.svelte";
import { defineAction } from "./action";
import { type MenuLayout, entries } from "./menus";

/** A problem and the window that shows it. */
export interface ProblemContext {
  ws: Workspace;
  d: Diagnostic;
}

/** Settings of the project keep suppressions and rules; a single file has none. */
const hasSettings = (c: ProblemContext) => c.ws.project?.has_settings ?? false;

export const fixesList = defineAction<ProblemContext>({
  id: "problem.fixes",
  name: "Quick Fixes",
  group: "Problems",
  scope: "app",
  items: (c) => c.d.fixes.map((fix, i): MenuEntry => ({ kind: "item", label: plain(fix.title), run: () => void runFix(c.ws, c.d, i) })),
});

export const suppressHere = defineAction<ProblemContext>({
  id: "problem.suppressHere",
  name: "Suppress Here",
  group: "Problems",
  scope: "app",
  shown: hasSettings,
  enabled: (c) => (c.d.suppressible ? true : "Can Only Be Suppressed in the Whole File"),
  run: (c) => void suppress(c.ws, c.d, "Here"),
});

export const suppressInFile = defineAction<ProblemContext>({
  id: "problem.suppressInFile",
  name: "Suppress in File",
  group: "Problems",
  scope: "app",
  shown: hasSettings,
  run: (c) => void suppress(c.ws, c.d, "File"),
});

export const disableRuleAction = defineAction<ProblemContext>({
  id: "problem.disableRule",
  name: "Disable Rule",
  title: (c) => `Disable Rule ${c.d.rule}`,
  group: "Problems",
  scope: "app",
  shown: hasSettings,
  run: (c) => void disableRule(c.ws, c.d),
});

export const copyMessage = defineAction<ProblemContext>({
  id: "problem.copyMessage",
  name: "Copy Message",
  group: "Problems",
  scope: "app",
  run: (c) => void c.ws.copyText(plain(c.d.message)),
});

/** The quick fixes of one problem, as Alt+Enter shows them. */
export const FIXES_MENU: MenuLayout<ProblemContext> = { keys: [], items: [{ inline: fixesList }] };

/** The menu of one problem. */
export const PROBLEM_MENU: MenuLayout<ProblemContext> = {
  keys: [],
  items: [{ inline: fixesList }, "-", suppressHere, suppressInFile, disableRuleAction, "-", copyMessage],
};

/** The context menu of problems `diagnostics`: the menu of each, under a heading of its message where there are
 *  several. The Problems tool window and the source text show the same. */
export function problemMenu(ws: Workspace, diagnostics: Diagnostic[]): MenuEntry[] {
  const out: MenuEntry[] = [];
  for (const d of diagnostics) {
    if (out.length > 0) out.push({ kind: "separator" });
    if (diagnostics.length > 1) out.push({ kind: "heading", label: plain(d.message) });
    out.push(...entries(PROBLEM_MENU, { ws, d }));
  }
  return out;
}
