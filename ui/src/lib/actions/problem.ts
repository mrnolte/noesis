// The actions on a problem: its fixes, its place in the source text, suppressing it, disabling its rule or changing its
// settings, the page of its rule, and copying its message, as the menu of a problem in the Problems tool window and in
// a text lists them. The popup of a problem shows the fixes in its own form, and what to do about the rule as here.

import { commands, type Diagnostic, type UiSettingChange } from "../api/bindings";
import { call } from "../api/core";
import { rulePage } from "../docs";
import { msg, t, withIris, worded } from "../i18n/i18n.svelte";
import { icons } from "../icons";
import { labelsOf } from "../names.svelte";
import { hasSource, openSource } from "../problems/navigate";
import { NO_QUICK_FIXES, runFix, visibleFixCount, suppress, switchRuleOff } from "../problems/quickfix";
import { changeUiSetting, uiSettings } from "../settings.svelte";
import type { MenuEntry } from "../shell/menu";
import type { Workspace } from "../shell/workspace.svelte";
import { defineAction } from "./action";
import { hasProjectSettings } from "./context";
import { type MenuLayout, entries, sectionsOf } from "./menus";

/** A problem and the window that shows it. */
export interface ProblemContext {
  ws: Workspace;
  d: Diagnostic;
  /** The source text itself shows it. */
  inSource?: boolean;
}

/** Settings of the project keep suppressions and rules; a single file has none. */
const hasSettings = (c: ProblemContext) => hasProjectSettings(c.ws);

export const fixesList = defineAction<ProblemContext>({
  id: "problem.fixes",
  name: msg("action-fixes-list"),
  group: msg("menu-problems"),
  scope: "app",
  // A problem without a fix says so, greyed out.
  items: (c) => {
    if (c.d.fixes.length === 0) return [{ kind: "item", label: worded(NO_QUICK_FIXES), disabled: true, run: () => {} }];
    const labels = labelsOf(c.d.fixes.map((fix) => fix.title));
    const fixes = labels.map((label, i): MenuEntry => ({ kind: "item", ...label, cut: label.title !== undefined, icon: icons.lightbulb, tone: c.d.severity === "Error" ? "Error" : "Warning", run: () => void runFix(c.ws, c.d, i) }));
    const count = visibleFixCount(fixes.length);
    const more = fixes.slice(count);
    return more.length === 0 ? fixes : [...fixes.slice(0, count), { kind: "submenu", label: t("problems-more-fixes", { count: more.length }), icon: icons.lightbulb, items: more }];
  },
});

export const goToSource = defineAction<ProblemContext>({
  id: "problem.goToSource",
  name: msg("action-go-to-source"),
  group: msg("menu-problems"),
  scope: "app",
  icon: icons.code,
  shown: (c) => !c.inSource,
  enabled: (c) => (hasSource(c.d) ? true : msg("why-no-place-in-text")),
  run: (c) => openSource(c.ws, c.d),
});

export const suppressHere = defineAction<ProblemContext>({
  id: "problem.suppressHere",
  icon: icons.eyeSlash,
  name: msg("action-suppress-here"),
  group: msg("menu-problems"),
  scope: "app",
  shown: hasSettings,
  enabled: (c) => (c.d.suppressible ? true : msg("why-only-in-file")),
  run: (c) => void suppress(c.ws, c.d, "Here"),
});

export const suppressInFile = defineAction<ProblemContext>({
  id: "problem.suppressInFile",
  icon: icons.fileX,
  name: msg("action-suppress-in-file"),
  group: msg("menu-problems"),
  scope: "app",
  shown: hasSettings,
  run: (c) => void suppress(c.ws, c.d, "File"),
});

export const disableRule = defineAction<ProblemContext>({
  id: "problem.disableRule",
  icon: icons.prohibit,
  name: msg("action-disable-rule"),
  title: (c) => msg("action-disable-this-rule", { rule: c.d.rule }),
  group: msg("menu-problems"),
  scope: "app",
  shown: hasSettings,
  run: (c) => void switchRuleOff(c.ws, c.d),
});

export const editRule = defineAction<ProblemContext>({
  id: "problem.editRule",
  icon: icons.gear,
  name: msg("action-edit-rule"),
  group: msg("menu-problems"),
  scope: "app",
  shown: hasSettings,
  run: (c) => c.ws.editRule(c.d.rule),
});

export const learnMore = defineAction<ProblemContext>({
  id: "problem.learnMore",
  icon: icons.question,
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
  icon: icons.copy,
  name: msg("action-copy-message"),
  group: msg("menu-problems"),
  scope: "app",
  run: (c) => void c.ws.copyText(withIris(c.d.message)),
});

/** What to do about the rule of a problem. */
export const RULE_MENU: MenuLayout<ProblemContext> = {
  keys: [],
  items: [suppressHere, suppressInFile, disableRule, "-", editRule],
};

export const configureRule = defineAction<ProblemContext>({
  id: "problem.configureRule",
  name: msg("action-configure-rule"),
  group: msg("menu-problems"),
  scope: "app",
  icon: icons.pencil,
  shown: hasSettings,
  items: (c) => entries(RULE_MENU, c),
});

/** The menu of one problem. */
export const PROBLEM_MENU: MenuLayout<ProblemContext> = {
  keys: [],
  items: [{ inline: fixesList }, "-", goToSource, configureRule, "-", learnMore, copyMessage],
};

/** The entries of `layout` for each of `diagnostics`, under a heading of its message where there are several. They do
 *  nothing once the project has left the window. */
function menuOfEach(layout: MenuLayout<ProblemContext>, ws: Workspace, diagnostics: Diagnostic[], { inSource = false, before }: { inSource?: boolean; before?: () => void } = {}): MenuEntry[] {
  const session = ws.session;
  const guarded = (entry: MenuEntry): MenuEntry => {
    if (entry.kind === "submenu") return { ...entry, items: entry.items.map(guarded) };
    if (entry.kind !== "item") return entry;
    const { run } = entry;
    return { ...entry, run: () => { before?.(); if (session.alive) run(); } };
  };
  const headings = labelsOf(diagnostics.map((d) => d.message));
  return sectionsOf(
    diagnostics
      .map((d, i) => ({ heading: headings[i], entries: entries(layout, { ws, d, inSource }).map(guarded) }))
      .filter((section) => section.entries.length > 0),
  );
}

/** The context menu of the problems `diagnostics`. */
export const problemMenu = (ws: Workspace, diagnostics: Diagnostic[], inSource = false) => menuOfEach(PROBLEM_MENU, ws, diagnostics, { inSource });

/** What to do about the rule of the problem `d`, after `before`; nothing without settings of a project. */
export const ruleMenu = (ws: Workspace, d: Diagnostic, before: () => void) => menuOfEach(RULE_MENU, ws, [d], { before });

/** What the popups of all problems show, settings of the user; `onfixes` hears once it is saved that the quick
 *  fixes are to show or not. The menu stays open. */
export function shownMenu(ws: Workspace, onfixes: () => void): MenuEntry[] {
  const { problemTitle = true, problemExplanation = true, problemFixes = true } = uiSettings.current ?? {};
  const option = (label: string, on: boolean, change: UiSettingChange, after?: () => void): MenuEntry => ({
    kind: "item",
    label,
    checked: on ? "✓" : "",
    toggle: true,
    keepOpen: true,
    run: () => void changeUiSetting(change).then(after, (err) => ws.report(err)),
  });
  return [
    option(t("problems-show-title"), problemTitle, { problemTitle: !problemTitle }),
    option(t("problems-show-explanation"), problemExplanation, { problemExplanation: !problemExplanation }),
    option(t("problems-show-fixes"), problemFixes, { problemFixes: !problemFixes }, onfixes),
  ];
}
