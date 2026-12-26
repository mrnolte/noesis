// The actions of the View, Navigate and Window menus that are not about one tab: tool windows, layout, the options of
// the views, the filters, the theme and the problems.

import type { Message, Theme, UiSettingChange } from "../api/bindings";
import { changeUiSetting, uiSettings } from "../settings.svelte";
import { scopeMenu } from "../shell/scope";
import type { Workspace } from "../shell/workspace.svelte";
import { TOOLS, type ToolId } from "../tools/layout.svelte";
import { type Action, defineAction } from "./action";
import { type AppContext, hasProject, type TabContext } from "./context";
import { msg, t } from "../i18n/i18n.svelte";

/** Changes a setting of the user; a failure shows as a message of `ws`. */
function setting(ws: Workspace, change: UiSettingChange) {
  void changeUiSetting(change).catch((err) => ws.report(err));
}

/** One action per tool window, in the order of the tool windows: shows, focuses or hides it. */
export const toolActions: readonly Action<AppContext>[] = TOOLS.map((tool) =>
  defineAction<AppContext>({
    id: `view.tool.${tool.id}`,
    name: tool.title,
    group: msg("menu-tool-windows"),
    keys: tool.shortcut ? [tool.shortcut] : undefined,
    scope: "app",
    shown: (c) => c.projectWindow !== null,
    enabled: hasProject,
    checked: (c) => (c.projectWindow?.layout.tools[tool.id].visible ? "✓" : ""),
    run: (c) => c.projectWindow?.toggleTool(tool.id),
  }),
);

const toolActionsById = new Map(TOOLS.map((tool, i) => [tool.id, toolActions[i]]));

/** The action that shows, focuses or hides the tool window `id`. */
export function toolAction(id: ToolId): Action<AppContext> {
  // TOOLS lists every tool window, so each id has its action.
  return toolActionsById.get(id) as Action<AppContext>;
}

export const focusMode = defineAction<{ ws: Workspace }>({
  id: "view.focusMode",
  name: msg("action-focus-mode"),
  group: msg("menu-view"),
  keys: ["Mod+Shift+F11"],
  scope: "app",
  enabled: hasProject,
  checked: (c) => (c.ws.focusMode ? "✓" : ""),
  run: (c) => c.ws.toggleFocus(),
});

/** Tool windows, Maximize Editor and the focus mode as by default; tabs, groups and editor windows stay. */
export const restoreLayout = defineAction<AppContext>({
  id: "view.restoreLayout",
  name: msg("action-restore-default-layout"),
  group: msg("menu-view"),
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  enabled: hasProject,
  run: (c) => {
    c.projectWindow?.layout.restoreDefault();
    if (c.ws.focusMode) c.ws.toggleFocus();
  },
});

export const compactEmptySections = defineAction<{ ws: Workspace }>({
  id: "view.compactEmptySections",
  name: msg("action-compact-empty"),
  group: msg("menu-view"),
  scope: "app",
  tip: msg("tip-compact-empty"),
  checked: (c) => (c.ws.compactEmptySections ? "✓" : ""),
  run: (c) => setting(c.ws, { compactEmptySections: !c.ws.compactEmptySections }),
});

export const markDeclared = defineAction<{ ws: Workspace }>({
  id: "view.markDeclared",
  name: msg("action-mark-declared"),
  group: msg("menu-view"),
  scope: "app",
  tip: msg("tip-mark-declared"),
  checked: (c) => (c.ws.markDeclared ? "✓" : ""),
  run: (c) => setting(c.ws, { markDeclared: !c.ws.markDeclared }),
});

/** The taxonomy and axiom filters of all views at once. */
export const filterByOntology = defineAction<{ ws: Workspace }>({
  id: "view.filterByOntology",
  name: msg("action-filter-by-ontology"),
  group: msg("menu-view"),
  scope: "app",
  enabled: hasProject,
  items: (c) =>
    scopeMenu(
      t("heading-all-views"),
      c.ws.taxonomyScope,
      (next) => c.ws.setAllScopes(next),
      () => c.ws.chooseOntologies(t("heading-choose-all-views"), () => c.ws.taxonomyScope, (next) => c.ws.setAllScopes(next)),
      c.ws.infos().length === 0,
    ),
});

const NO_VIEW = msg("why-no-view");

function foldAll(id: string, name: Message, open: boolean) {
  return defineAction<TabContext>({
    id,
    name,
    group: msg("menu-view"),
    scope: "app",
    enabled: (c) => (c.on && c.ws.views.has(c.on.id) ? true : NO_VIEW),
    run: (c) => {
      if (c.on) c.ws.views.get(c.on.id)?.foldAll(open);
    },
  });
}

export const expandAll = foldAll("view.expandAll", msg("action-expand-all"), true);
export const collapseAll = foldAll("view.collapseAll", msg("action-collapse-all"), false);

/** The color theme: its choices stand in the menu under „Appearance“. */
export const theme = defineAction<{ ws: Workspace }>({
  id: "view.theme",
  name: msg("menu-appearance"),
  group: msg("menu-view"),
  scope: "app",
  items: (c) =>
    (
      [
        [t("theme-dark"), "Dark"],
        [t("theme-light"), "Light"],
        [t("theme-system"), "System"],
      ] as const
    ).map(([label, value]: readonly [string, Theme]) => ({
      kind: "item" as const,
      label,
      checked: (uiSettings.current?.theme ?? "System") === value ? "●" : "",
      run: () => setting(c.ws, { theme: value }),
    })),
});

export const nextProblem = defineAction<{ ws: Workspace }>({
  id: "nav.nextProblem",
  name: msg("action-next-problem"),
  group: msg("menu-navigate"),
  keys: ["F2"],
  scope: "app",
  inText: "skip",
  enabled: (c) => (c.ws.active !== null && c.ws.steppers.has(c.ws.active) ? true : NO_VIEW),
  run: (c) => c.ws.stepProblem(true),
});

export const previousProblem = defineAction<{ ws: Workspace }>({
  id: "nav.previousProblem",
  name: msg("action-previous-problem"),
  group: msg("menu-navigate"),
  keys: ["Shift+F2"],
  scope: "app",
  inText: "skip",
  enabled: (c) => (c.ws.active !== null && c.ws.steppers.has(c.ws.active) ? true : NO_VIEW),
  run: (c) => c.ws.stepProblem(false),
});

export const hideAllTools = defineAction<AppContext>({
  id: "window.hideAllTools",
  name: msg("action-hide-all-tools"),
  group: msg("menu-window"),
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  enabled: hasProject,
  run: (c) => c.projectWindow?.layout.hideAll(),
});

export const offline = defineAction<{ ws: Workspace }>({
  id: "cache.offline",
  name: msg("action-offline"),
  group: msg("menu-tools"),
  scope: "app",
  tip: msg("tip-offline"),
  checked: () => (uiSettings.current?.offline ? "✓" : ""),
  run: (c) => setting(c.ws, { offline: !uiSettings.current?.offline }),
});
