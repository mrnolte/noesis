// Every action of the app, the main menu as layouts of them, and the actions whose keys work in every window with
// views.

import type { Message } from "../api/bindings";
import type { Menu } from "../shell/menu";
import { modalOpen } from "../shell/modal";
import type { Workspace } from "../shell/workspace.svelte";
import { type Action, type AnyAction, type Platform, defineAction, inThisBuild, keyText, nameOf } from "./action";
import type { AppContext, Moving, ProjectWindow } from "./context";
import * as draft from "./draft";
import * as edit from "./edit";
import * as file from "./file";
import * as help from "./help";
import { dispatch } from "./keymap";
import { type LayoutItem, type MenuLayout, entries, layoutActions } from "./menus";
import * as problem from "./problem";
import * as row from "./row";
import * as tab from "./tab";
import { type ShowsContext, tabContext } from "./tab";
import * as tree from "./tree";
import * as view from "./view";
import { msg, worded } from "../i18n/i18n.svelte";

/** What the main menu and the keys of a window act on: the window, its active tab and what it shows, the rows a move
 *  would take, and the folder new files go to. */
export type MainContext = AppContext & ShowsContext & { folder: string };

/** The context of the main menu and the keys of the window of `ws`, with the project window's own part where it is
 *  one. */
export function windowContext(ws: Workspace, projectWindow: ProjectWindow | null): MainContext {
  const open = projectWindow ? () => void projectWindow.opening.choose() : null;
  return { ...tabContext(ws, ws.tab(ws.active)), projectWindow, open, moving: movingOf(ws), folder: "" };
}

/** Runs the action whose key `event` is in the window of `ws` (see `windowContext`); without tabs of its own (`tabs`)
 *  the keys on tabs are not its own, and a modal dialog has the keys. */
export function windowKeydown(event: KeyboardEvent, ws: Workspace, tabs: boolean, projectWindow: ProjectWindow | null): void {
  if (modalOpen()) return;
  dispatch(event, "app", () => windowContext(ws, projectWindow), appActions(tabs));
}

/** The rows of axioms the active view of `ws` would move: its selection, or the row in focus; a move takes those it
 *  has when it runs. */
function movingOf(ws: Workspace): Moving {
  const rows = () => {
    const id = ws.active;
    return id === null ? [] : (ws.movable.get(id)?.() ?? []);
  };
  return {
    get count() {
      return rows().length;
    },
    noun: "axiom",
    run: () => ws.requestMove(rows()),
  };
}

/** The entries of File ▸ New. */
export const NEW_ITEMS: readonly LayoutItem<MainContext>[] = [file.newEntity, "-", file.newOntology, file.newFolder, file.newTextFile, file.newCatalog];

/** File ▸ New. */
export const newMenu = defineAction<MainContext>({
  id: "file.new",
  name: msg("action-new"),
  group: msg("menu-file"),
  scope: "app",
  items: (c) => entries({ keys: [], items: NEW_ITEMS }, c),
});

type Item = LayoutItem<MainContext>;

/** The menus of the menu bar, in order. */
export const MAIN_MENU: readonly { label: Message; items: readonly Item[] }[] = [
  {
    label: msg("menu-file"),
    items: [
      newMenu,
      "-",
      file.open,
      file.recent,
      file.renameProject,
      file.closeProject,
      "-",
      file.save,
      file.saveAll,
      "-",
      file.settings,
      "-",
      file.exit,
    ],
  },
  {
    label: msg("menu-edit"),
    items: [edit.undo, edit.redo, "-", edit.quickFixes, edit.applyFirstFix, "-", edit.find],
  },
  {
    label: msg("menu-view"),
    items: [
      { heading: msg("menu-tool-windows") },
      ...view.toolActions,
      "-",
      tab.toggleSource,
      view.focusMode,
      view.restoreLayout,
      "-",
      tab.wideTables,
      view.compactEmptySections,
      view.markDeclared,
      view.filterByOntology,
      "-",
      view.expandAll,
      view.collapseAll,
      "-",
      { inline: view.theme, heading: msg("menu-appearance") },
    ],
  },
  {
    label: msg("menu-navigate"),
    items: [view.nextProblem, view.previousProblem, "-", tab.selectInProject, tab.selectInEntities],
  },
  { label: msg("menu-refactor"), items: [edit.moveAxioms] },
  { label: msg("menu-tools"), items: [view.offline, help.dataViewBench] },
  {
    label: msg("menu-window"),
    items: [
      view.hideAllTools,
      tab.maximizeEditor,
      "-",
      tab.nextTab,
      tab.previousTab,
      tab.closeTab,
      tab.reopenClosedTab,
      tab.openPreviewTab,
      tab.keepTabOpen,
    ],
  },
  {
    label: msg("menu-help"),
    items: [help.documentation, help.shortcuts, help.showLog, "-", help.about],
  },
];

/** The project switcher of the title bar: the recent projects, opening another and closing this one. */
export const PROJECT_SWITCHER: MenuLayout<MainContext> = {
  keys: ["app"],
  items: [{ inline: file.recent, heading: msg("menu-recent-projects") }, "-", file.open, "-", file.closeProject],
};

/** The main menu at `ctx`: each menu with the keys of the whole window; a menu with no entry is left out. */
export function mainMenu(ctx: MainContext): Menu[] {
  return MAIN_MENU.map((menu) => ({ label: worded(menu.label), items: entries<MainContext>({ items: menu.items, keys: ["app"] }, ctx) })).filter(
    (menu) => menu.items.length > 0,
  );
}

/** The actions whose keys need tabs of the window's own: a tool window only mirrors the active tab of its project
 *  window, so it neither switches, opens nor closes tabs, nor shows one in the focus mode. */
export const TAB_KEY_ACTIONS: readonly Action<MainContext>[] = [
  tab.reopenClosedTab,
  tab.toggleSource,
  tab.nextTab,
  tab.previousTab,
  tab.closeTab,
  view.focusMode,
  file.settings,
];

/** The action of a part of a menu; none for a separator or heading. */
function actionOf(item: Item): Action<MainContext> | null {
  if (item === "-") return null;
  if ("inline" in item) return item.inline;
  return "heading" in item ? null : item;
}

/** The actions of the main menu, those of File ▸ New included. */
function menuActions(): Action<MainContext>[] {
  const out: Action<MainContext>[] = [];
  const add = (item: Item) => {
    const action = actionOf(item);
    if (action && !out.includes(action)) out.push(action);
  };
  for (const menu of MAIN_MENU) menu.items.forEach(add);
  NEW_ITEMS.forEach(add);
  return out;
}

/** The actions whose keys work in every window with views. */
export const APP_ACTIONS: readonly Action<MainContext>[] = menuActions().filter((a) => a.scope === "app" && a.keys !== undefined);

/** The actions of the keys of a window: without its own tabs, those on tabs are not its keys. */
export function appActions(tabs: boolean): readonly Action<MainContext>[] {
  return tabs ? APP_ACTIONS : APP_ACTIONS.filter((a) => !TAB_KEY_ACTIONS.includes(a));
}

/** Every action of the app: those of the main menu, then those of the other menus. */
export const ALL_ACTIONS: readonly AnyAction[] = [
  ...new Set([
    ...menuActions(),
    ...layoutActions(tab.TAB_MENU),
    ...layoutActions(tab.FOCUS_MENU),
    ...layoutActions(PROJECT_SWITCHER),
    ...Object.values(row.VIEW_MENUS).flatMap((layout) => layoutActions(layout)),
    ...layoutActions(tree.ENTITY_MENU),
    ...layoutActions(tree.KIND_MENU),
    ...layoutActions(tree.FILE_MENU),
    ...layoutActions(tree.NEW_FILE_MENU),
    ...layoutActions(tree.TOOL_MENU),
    ...layoutActions(problem.PROBLEM_MENU),
    ...layoutActions(problem.RULE_MENU),
    ...layoutActions(draft.DRAFT_MENU),
  ]),
] as AnyAction[];

/** An action with keys, as the list of shortcuts shows it. */
export interface ShortcutRow {
  id: string;
  name: string;
  keys: string[];
}

/** The actions with keys of `actions` on `platform`, under the heading of their group, in the order of the groups'
 *  first actions; only those whose name or the text of a key contains `filter` (case ignored), and only those of this
 *  build. A list of what exists: an action shows here also where a window does not offer it. */
export function shortcutList(actions: readonly AnyAction[], platform: Platform, filter = ""): { group: string; rows: ShortcutRow[] }[] {
  const needle = filter.trim().toLowerCase();
  const groups = new Map<string, { group: string; rows: ShortcutRow[] }>();
  for (const action of actions) {
    if (!action.keys || !inThisBuild(action)) continue;
    const row = { id: action.id, name: nameOf(action, platform), keys: action.keys.map((k) => keyText(k, platform)) };
    if (needle && ![row.name, ...row.keys].some((t) => t.toLowerCase().includes(needle))) continue;
    const group = groups.get(action.group.id) ?? { group: worded(action.group), rows: [] };
    group.rows.push(row);
    groups.set(action.group.id, group);
  }
  return [...groups.values()];
}
