// The actions on a problem: its fixes, suppressing it, disabling its rule or changing its settings, the page of
// its rule, and copying its message, as the menu of a problem in the Problems tool window and in the source text lists them. The pinned popup of a
// view or the source shows the same fixes and suppressions in its own form.

import { commands, type Diagnostic } from "../api/bindings";
import { call } from "../api/core";
import { rulePage } from "../docs";
import { msg, worded } from "../i18n/i18n.svelte";
import { NO_QUICK_FIXES, runFix, suppress, switchRuleOff } from "../problems/quickfix";
import type { MenuEntry } from "../shell/menu";
import type { Workspace } from "../shell/workspace.svelte";
import { defineAction } from "./action";
import { hasProjectSettings } from "./context";
import { type MenuLayout, entries, sectionsOf } from "./menus";

/** A problem and the window that shows it. */
export interface ProblemContext {
  ws: Workspace;
  d: Diagnostic;
}

/** Settings of the project keep suppressions and rules; a single file has none. */
const hasSettings = (c: ProblemContext) => hasProjectSettings(c.ws);

export const fixesList = defineAction<ProblemContext>({
  id: "problem.fixes",
  name: msg("action-fixes-list"),
  group: msg("menu-problems"),
  scope: "app",
  // A problem without a fix says so, greyed out.
  items: (c) =>
    c.d.fixes.length === 0
      ? [{ kind: "item", label: worded(NO_QUICK_FIXES), disabled: true, run: () => {} }]
      : c.d.fixes.map((fix, i): MenuEntry => ({ kind: "item", label: worded(fix.title), run: () => void runFix(c.ws, c.d, i) })),
});

export const suppressHere = defineAction<ProblemContext>({
  id: "problem.suppressHere",
  name: msg("action-suppress-here"),
  group: msg("menu-problems"),
  scope: "app",
  shown: hasSettings,
  enabled: (c) => (c.d.suppressible ? true : msg("why-only-in-file")),
  run: (c) => void suppress(c.ws, c.d, "Here"),
});

export const suppressInFile = defineAction<ProblemContext>({
  id: "problem.suppressInFile",
  name: msg("action-suppress-in-file"),
  group: msg("menu-problems"),
  scope: "app",
  shown: hasSettings,
  run: (c) => void suppress(c.ws, c.d, "File"),
});

export const disableRule = defineAction<ProblemContext>({
  id: "problem.disableRule",
  name: msg("action-disable-rule"),
  title: (c) => msg("action-disable-this-rule", { rule: c.d.rule }),
  group: msg("menu-problems"),
  scope: "app",
  shown: hasSettings,
  run: (c) => void switchRuleOff(c.ws, c.d),
});

export const editRule = defineAction<ProblemContext>({
  id: "problem.editRule",
  name: msg("action-edit-rule"),
  group: msg("menu-problems"),
  scope: "app",
  shown: hasSettings,
  run: (c) => c.ws.editRule(c.d.rule),
});

export const learnMore = defineAction<ProblemContext>({
  id: "problem.learnMore",
  name: msg("learn-more"),
  group: msg("menu-problems"),
  scope: "app",
  shown: (c) => rulePage(c.d.rule) !== null,
  tip: msg("tip-learn-more"),
  run: (c) => {
    const page = rulePage(c.d.rule);
    if (page !== null) void call(commands.openLink(page)).catch((err) => c.ws.report(err));
  },
});

export const copyMessage = defineAction<ProblemContext>({
  id: "problem.copyMessage",
  name: msg("action-copy-message"),
  group: msg("menu-problems"),
  scope: "app",
  run: (c) => void c.ws.copyText(worded(c.d.message)),
});

/** The menu of one problem. */
export const PROBLEM_MENU: MenuLayout<ProblemContext> = {
  keys: [],
  items: [{ inline: fixesList }, "-", suppressHere, suppressInFile, disableRule, editRule, "-", learnMore, copyMessage],
};

/** The context menu of problems `diagnostics`: the menu of each, under a heading of its message where there are
 *  several. */
export function problemMenu(ws: Workspace, diagnostics: Diagnostic[]): MenuEntry[] {
  return sectionsOf(diagnostics.map((d) => ({ heading: worded(d.message), entries: entries(PROBLEM_MENU, { ws, d }) })));
}
