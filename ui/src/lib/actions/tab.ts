// The actions on tabs and on what a tab shows: the Window menu, the ⋮ and context menu of a tab and the ⋮ menu of the
// focus mode.

import type { Message } from "../api/bindings";
import { icons, placeIcons } from "../icons";
import { isAbsolute } from "../paths";
import { changeUiSetting } from "../settings.svelte";
import { rowOrderMenu, wideTablesMenu } from "../shell/menu";
import { type BarTab, type CloseWhich, tabsToClose } from "../shell/tabbar";
import { hasViews, showsMarkdown, type Tab, type Workspace } from "../shell/workspace.svelte";
import { focusMode } from "./view";
import { defineAction } from "./action";
import { hasProject, type TabContext } from "./context";
import type { MenuLayout } from "./menus";
import { msg } from "../i18n/i18n.svelte";

/** A file a place shows: absolute, its document if it is an ontology of the project, and relative to the project
 *  folder if it lies in it. */
export interface ShownFile {
  path: string;
  doc: number | null;
  relative: string | null;
}

/** A place that shows a file and an entity, either or both: Select in Project/Entities Window, Copy Path. */
export interface ShowsContext {
  ws: Workspace;
  file: ShownFile | null;
  /** The IRI of the entity it shows. */
  entity: string | null;
  /** The absolute paths of several selected files, where there are several. */
  paths?: string[];
}

/** The file tab `tab` shows. */
export function shownFile(ws: Workspace, tab: Tab | undefined): ShownFile | null {
  const target = tab?.target;
  if (target?.type === "file") {
    return { path: ws.absolute(target.path), doc: null, relative: isAbsolute(target.path) ? null : target.path };
  }
  if (target?.type === "ontology") {
    const info = ws.infos().find((d) => d.id === target.doc)?.path ?? ws.documents.get(target.doc)?.path;
    return info ? { path: info.path, doc: target.doc, relative: info.relative } : null;
  }
  return null;
}

/** The context of the tab `tab` of `ws`. */
export function tabContext(ws: Workspace, tab: Tab | undefined): TabContext & ShowsContext {
  return { ws, on: tab, file: shownFile(ws, tab), entity: tab?.target.type === "entity" ? tab.target.iri : null };
}

/** The context of the ⋮ menu of the tab `tab` of `ws`, or of the focus mode showing it. */
export function barContext(ws: Workspace, tab: Tab | undefined): BarContext {
  return { ...tabContext(ws, tab), tables: tab !== undefined && tab.target.type !== "file" };
}

/** A menu about one tab: Wide Tables only where it shows tables. */
export interface BarContext extends TabContext, ShowsContext {
  tables: boolean;
}

const NOT_IN_PROJECT = msg("why-not-in-project");

/** Shows the Project tool window with the file selected. */
export const selectInProject = defineAction<ShowsContext>({
  id: "file.selectInProject",
  name: msg("action-select-in-project"),
  icon: icons.locate,
  group: msg("menu-navigate"),
  scope: "app",
  shown: (c) => c.ws.lists !== null && c.file !== null,
  enabled: (c) => (c.file?.relative !== null ? true : NOT_IN_PROJECT),
  run: (c) => {
    if (!c.file) return;
    if (c.file.doc !== null) c.ws.lists?.selectInProject(c.file.doc);
    else c.ws.lists?.selectFileInProject(c.file.path);
  },
});

/** Shows the Entities tool window with the entity selected. */
export const selectInEntities = defineAction<ShowsContext>({
  id: "entity.selectInEntities",
  name: msg("action-select-in-entities"),
  icon: icons.locate,
  group: msg("menu-navigate"),
  scope: "app",
  shown: (c) => c.ws.lists !== null && c.entity !== null,
  run: (c) => {
    if (c.entity !== null) c.ws.lists?.selectInEntities(c.entity);
  },
});

/** Copies the absolute path of the file, or of the selected files one per line. */
export const copyPath = defineAction<ShowsContext>({
  id: "file.copyPath",
  name: msg("action-copy-path"),
  title: (c) => (c.paths && c.paths.length > 1 ? msg("action-copy-paths", { count: c.paths.length }) : msg("action-copy-path")),
  group: msg("menu-edit"),
  scope: "app",
  shown: (c) => c.file !== null || (c.paths?.length ?? 0) > 0,
  run: (c) => {
    const paths = c.paths ?? (c.file ? [c.file.path] : []);
    if (paths.length > 0) void c.ws.copyText(paths.join("\n"));
  },
});

/** Copies the path of the file relative to the project folder. */
export const copyRelativePath = defineAction<ShowsContext>({
  id: "file.copyRelativePath",
  name: msg("action-copy-relative-path"),
  group: msg("menu-edit"),
  scope: "app",
  shown: (c) => c.file !== null,
  enabled: (c) => (c.file?.relative !== null ? true : NOT_IN_PROJECT),
  run: (c) => {
    if (c.file?.relative) void c.ws.copyText(c.file.relative);
  },
});

/** Copies the IRI of the entity or ontology the tab shows. */
export const copyTabIri = defineAction<TabContext>({
  id: "tab.copyIri",
  name: msg("action-copy-iri"),
  icon: icons.copy,
  group: msg("menu-edit"),
  scope: "app",
  shown: (c) => c.on !== undefined && c.on.target.type !== "file",
  run: (c) => {
    if (c.on) void c.ws.copyIri(c.on.id);
  },
});

export const closeTab = defineAction<TabContext>({
  id: "tab.close",
  name: msg("action-close-tab"),
  icon: icons.x,
  group: msg("menu-window"),
  keys: ["Mod+F4"],
  scope: "app",
  enabled: (c) => (c.on ? true : msg("why-no-tab")),
  run: (c) => {
    if (c.on) c.ws.closeTab(c.on.id);
  },
});

export const reopenClosedTab = defineAction<TabContext>({
  id: "tab.reopenClosed",
  name: msg("action-reopen-tab"),
  icon: icons.clockBack,
  group: msg("menu-window"),
  keys: ["Mod+Shift+T"],
  scope: "app",
  enabled: (c) => (c.ws.reopenable ? true : msg("why-no-closed-tab")),
  run: (c) => void c.ws.reopenClosed(),
});

export const nextTab = defineAction<TabContext>({
  id: "tab.next",
  name: msg("action-next-tab"),
  group: msg("menu-window"),
  keys: ["Ctrl+Tab"],
  scope: "app",
  enabled: (c) => (c.ws.tabs.length > 0 ? true : msg("why-no-tab")),
  run: (c) => c.ws.cycleTab(1),
});

export const previousTab = defineAction<TabContext>({
  id: "tab.previous",
  name: msg("action-previous-tab"),
  group: msg("menu-window"),
  keys: ["Ctrl+Shift+Tab"],
  scope: "app",
  enabled: (c) => (c.ws.tabs.length > 0 ? true : msg("why-no-tab")),
  run: (c) => c.ws.cycleTab(-1),
});

export const openPreviewTab = defineAction<TabContext>({
  id: "tab.openPreview",
  name: msg("action-open-preview"),
  group: msg("menu-window"),
  scope: "app",
  shown: (c) => !c.on?.preview,
  enabled: hasProject,
  run: (c) => void c.ws.openPreview(),
});

export const keepTabOpen = defineAction<TabContext>({
  id: "tab.keepOpen",
  name: msg("action-keep-tab"),
  group: msg("menu-window"),
  scope: "app",
  shown: (c) => c.on?.preview === true,
  run: (c) => {
    if (c.on) c.ws.keepOpen(c.on.id);
  },
});

export const toggleSource = defineAction<TabContext>({
  id: "tab.toggleSource",
  name: msg("action-toggle-source"),
  title: (c) => {
    if (c.on && showsMarkdown(c.on.target)) return c.on.fileView === "rendered" ? msg("action-show-source") : msg("action-show-rendered");
    return c.on?.mode === "source" ? msg("action-show-editor") : msg("action-show-source");
  },
  group: msg("menu-view"),
  keys: ["Mod+Alt+E"],
  scope: "app",
  enabled: (c) => (!c.on ? msg("why-no-view") : hasViews(c.on.target) ? true : msg("why-one-view")),
  run: (c) => c.ws.toggleMode(),
});

export const maximizeEditor = defineAction<TabContext>({
  id: "window.maximizeEditor",
  name: msg("action-toggle-maximized"),
  icon: (c) => (c.ws.shell?.maximized() ? icons.cornersIn : icons.cornersOut),
  title: (c) => (c.ws.shell?.maximized() ? msg("action-restore-layout") : msg("action-maximize-editor")),
  group: msg("menu-window"),
  keys: ["Mod+Shift+F12"],
  scope: "app",
  shown: (c) => c.ws.shell !== null,
  enabled: hasProject,
  run: (c) => c.ws.shell?.toggleMaximized(),
});

/** The tab menu's context: the tab it acts on, and the tabs of its bar. */
export interface TabMenuContext extends BarContext {
  /** The tabs of its bar, in order. */
  tabs: BarTab[];
  /** The id of its group. */
  group: string;
}

/** Whether the tab of `c` is pinned in its bar. */
function pinned(c: TabMenuContext): boolean {
  return c.tabs.find((t) => t.id === c.on?.id)?.pinned ?? false;
}

function closeSome(id: string, name: Message, which: CloseWhich) {
  return defineAction<TabMenuContext>({
    id,
    name,
    group: msg("menu-tabs"),
    scope: "app",
    enabled: (c) => (c.on && tabsToClose(c.tabs, c.on.id, which).length > 0 ? true : msg("why-no-such-tab")),
    run: (c) => {
      if (c.on) c.ws.closeTabs(tabsToClose(c.tabs, c.on.id, which));
    },
  });
}

export const closeOthers = closeSome("tab.closeOthers", msg("action-close-others"), "others");
export const closeLeft = closeSome("tab.closeLeft", msg("action-close-left"), "left");
export const closeRight = closeSome("tab.closeRight", msg("action-close-right"), "right");
export const closeUnmodified = closeSome("tab.closeUnmodified", msg("action-close-unmodified"), "unmodified");
export const closeReadOnly = closeSome("tab.closeReadOnly", msg("action-close-read-only"), "readOnly");
export const closeAll = closeSome("tab.closeAll", msg("action-close-all"), "all");

export const pinTab = defineAction<TabMenuContext>({
  id: "tab.pin",
  name: msg("action-toggle-pinned"),
  icon: icons.pin,
  title: (c) => (pinned(c) ? msg("action-unpin-tab") : msg("action-pin-tab")),
  group: msg("menu-tabs"),
  scope: "app",
  run: (c) => {
    if (c.on) c.ws.editors.pin(c.on.id, !pinned(c));
  },
});

export const splitRight = defineAction<TabMenuContext>({
  id: "tab.splitRight",
  name: msg("action-split-right"),
  icon: placeIcons.right,
  group: msg("menu-tabs"),
  scope: "app",
  run: (c) => {
    if (c.on) c.ws.duplicateSplit(c.on.id, "right");
  },
});

export const splitDown = defineAction<TabMenuContext>({
  id: "tab.splitDown",
  name: msg("action-split-down"),
  icon: placeIcons.below,
  group: msg("menu-tabs"),
  scope: "app",
  run: (c) => {
    if (c.on) c.ws.duplicateSplit(c.on.id, "bottom");
  },
});

export const moveToOpposite = defineAction<TabMenuContext>({
  id: "tab.moveToOpposite",
  name: msg("action-move-to-opposite"),
  icon: (c) => {
    const side = c.ws.editors.oppositeSide(c.group);
    return side ? placeIcons[side] : undefined;
  },
  group: msg("menu-tabs"),
  scope: "app",
  shown: (c) => c.ws.editors.opposite(c.group) !== null,
  run: (c) => {
    const to = c.ws.editors.opposite(c.group);
    if (to !== null && c.on) c.ws.dropTabHere(c.on.id, { type: "move", group: to, index: Number.MAX_SAFE_INTEGER });
  },
});

export const moveToNewWindow = defineAction<TabMenuContext>({
  id: "tab.moveToNewWindow",
  name: msg("action-move-to-new-window"),
  icon: icons.arrowSquareOut,
  group: msg("menu-tabs"),
  scope: "app",
  run: (c) => {
    if (c.on) void c.ws.detach(c.on);
  },
});

/** How tables wider than the view show: one setting for every window. A menu about one tab offers it only where
 *  the tab shows tables; the main menu always. */
export const wideTables = defineAction<{ ws: Workspace; tables?: boolean }>({
  id: "view.wideTables",
  name: msg("action-wide-tables"),
  icon: icons.table,
  group: msg("menu-view"),
  scope: "app",
  shown: (c) => c.tables !== false,
  items: (c) => wideTablesMenu(c.ws.wideTables, (mode) => void changeUiSetting({ wideTables: mode }).catch((err) => c.ws.report(err))),
});

/** The order in which the views show rows, for every window and offered where `wideTables` is. */
export const rowOrder = defineAction<{ ws: Workspace; tables?: boolean }>({
  id: "view.rowOrder",
  name: msg("action-row-order"),
  icon: icons.sortAscending,
  group: msg("menu-view"),
  scope: "app",
  shown: (c) => c.tables !== false,
  items: (c) => rowOrderMenu(c.ws.rowOrder, (order) => void changeUiSetting({ rowOrder: order }).catch((err) => c.ws.report(err))),
});

/** The ⋮ and context menu of a tab. */
export const TAB_MENU: MenuLayout<TabMenuContext> = {
  keys: ["app"],
  items: [
    closeTab,
    closeOthers,
    closeLeft,
    closeRight,
    closeUnmodified,
    closeReadOnly,
    closeAll,
    "-",
    reopenClosedTab,
    pinTab,
    keepTabOpen,
    openPreviewTab,
    "-",
    splitRight,
    splitDown,
    moveToOpposite,
    moveToNewWindow,
    "-",
    copyTabIri,
    copyPath,
    selectInProject,
    selectInEntities,
    "-",
    rowOrder,
    wideTables,
    "-",
    maximizeEditor,
    focusMode,
  ],
};

/** The ⋮ menu of the focus mode: what the tab shows, no tab commands. */
export const FOCUS_MENU: MenuLayout<BarContext> = {
  keys: ["app"],
  items: [copyTabIri, copyPath, selectInProject, selectInEntities, "-", rowOrder, wideTables, "-", maximizeEditor, focusMode],
};
