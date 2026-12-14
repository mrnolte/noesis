// The actions on tabs and on what a tab shows: the Window menu, the ⋮ and context menu of a tab and the ⋮ menu of the
// focus mode.

import { commands } from "../api/bindings";
import { call } from "../api/core";
import { isAbsolute } from "../paths";
import { changeUiSetting } from "../settings.svelte";
import { wideTablesMenu } from "../shell/menu";
import { type BarTab, type CloseWhich, tabsToClose } from "../shell/tabbar";
import type { Tab, Workspace } from "../shell/workspace.svelte";
import { defineAction } from "./action";
import { hasProject, type TabContext } from "./context";
import type { MenuLayout } from "./menus";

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

const NOT_IN_PROJECT = "Not in the Project Folder";

/** Shows the Project tool window with the file selected. */
export const selectInProject = defineAction<ShowsContext>({
  id: "file.selectInProject",
  name: "Select in Project Window",
  group: "Navigate",
  scope: "app",
  shown: (c) => c.ws.shell !== null && c.file !== null,
  enabled: (c) => (c.file?.relative !== null ? true : NOT_IN_PROJECT),
  run: (c) => {
    if (!c.file) return;
    if (c.file.doc !== null) c.ws.shell?.selectInProject(c.file.doc);
    else c.ws.shell?.selectFileInProject(c.file.path);
  },
});

/** Shows the Entities tool window with the entity selected. */
export const selectInEntities = defineAction<ShowsContext>({
  id: "entity.selectInEntities",
  name: "Select in Entities Window",
  group: "Navigate",
  scope: "app",
  shown: (c) => c.ws.shell !== null && c.entity !== null,
  run: (c) => {
    if (c.entity !== null) c.ws.shell?.selectInEntities(c.entity);
  },
});

/** Copies the absolute path of the file, or of the selected files one per line. */
export const copyPath = defineAction<ShowsContext>({
  id: "file.copyPath",
  name: "Copy Path",
  title: (c) => ((c.paths?.length ?? 0) > 1 ? `Copy ${c.paths?.length} Paths` : "Copy Path"),
  group: "Edit",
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
  name: "Copy Relative Path",
  group: "Edit",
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
  name: "Copy IRI",
  group: "Edit",
  scope: "app",
  shown: (c) => c.on !== undefined && c.on.target.type !== "file",
  run: (c) => {
    if (c.on) void c.ws.copyIri(c.on.id);
  },
});

export const closeTab = defineAction<TabContext>({
  id: "tab.close",
  name: "Close Tab",
  group: "Window",
  keys: ["Mod+F4"],
  scope: "app",
  enabled: (c) => (c.on ? true : "No Tab"),
  run: (c) => {
    if (c.on) c.ws.closeTab(c.on.id);
  },
});

export const reopenClosedTab = defineAction<TabContext>({
  id: "tab.reopenClosed",
  name: "Reopen Closed Tab",
  group: "Window",
  keys: ["Mod+Shift+T"],
  scope: "app",
  enabled: (c) => (c.ws.reopenable ? true : "No Closed Tab"),
  run: (c) => void c.ws.reopenClosed(),
});

export const nextTab = defineAction<TabContext>({
  id: "tab.next",
  name: "Next Editor Tab",
  group: "Window",
  keys: ["Ctrl+Tab"],
  scope: "app",
  enabled: (c) => (c.ws.tabs.length > 0 ? true : "No Tab"),
  run: (c) => c.ws.cycleTab(1),
});

export const previousTab = defineAction<TabContext>({
  id: "tab.previous",
  name: "Previous Editor Tab",
  group: "Window",
  keys: ["Ctrl+Shift+Tab"],
  scope: "app",
  enabled: (c) => (c.ws.tabs.length > 0 ? true : "No Tab"),
  run: (c) => c.ws.cycleTab(-1),
});

export const openPreviewTab = defineAction<TabContext>({
  id: "tab.openPreview",
  name: "Open Preview Tab",
  group: "Window",
  scope: "app",
  shown: (c) => !c.on?.preview,
  enabled: hasProject,
  run: (c) => void c.ws.openPreview(),
});

export const keepTabOpen = defineAction<TabContext>({
  id: "tab.keepOpen",
  name: "Keep Tab Open",
  group: "Window",
  scope: "app",
  shown: (c) => c.on?.preview === true,
  run: (c) => {
    if (c.on) c.ws.keepOpen(c.on.id);
  },
});

export const toggleSource = defineAction<TabContext>({
  id: "tab.toggleSource",
  name: "Show Source / Show Editor",
  title: (c) => (c.on?.mode === "source" ? "Show Editor" : "Show Source"),
  group: "View",
  keys: ["Mod+Alt+E"],
  scope: "app",
  enabled: (c) => (c.on && c.on.target.type !== "file" ? true : "No Ontology or Entity Tab"),
  run: (c) => c.ws.toggleMode(),
});

export const maximizeEditor = defineAction<TabContext>({
  id: "window.maximizeEditor",
  name: "Maximize Editor / Restore Layout",
  title: (c) => (c.ws.shell?.maximized() ? "Restore Layout" : "Maximize Editor"),
  group: "Window",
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

function closeSome(id: string, name: string, which: CloseWhich) {
  return defineAction<TabMenuContext>({
    id,
    name,
    group: "Tabs",
    scope: "app",
    enabled: (c) => (c.on && tabsToClose(c.tabs, c.on.id, which).length > 0 ? true : "No Such Tab"),
    run: (c) => {
      if (c.on) c.ws.closeTabs(tabsToClose(c.tabs, c.on.id, which));
    },
  });
}

export const closeOthers = closeSome("tab.closeOthers", "Close Other Tabs", "others");
export const closeLeft = closeSome("tab.closeLeft", "Close Tabs to the Left", "left");
export const closeRight = closeSome("tab.closeRight", "Close Tabs to the Right", "right");
export const closeUnmodified = closeSome("tab.closeUnmodified", "Close Unmodified Tabs", "unmodified");
export const closeReadOnly = closeSome("tab.closeReadOnly", "Close Read-Only Tabs", "readOnly");
export const closeAll = closeSome("tab.closeAll", "Close All Tabs", "all");

export const pinTab = defineAction<TabMenuContext>({
  id: "tab.pin",
  name: "Pin Tab / Unpin Tab",
  title: (c) => (pinned(c) ? "Unpin Tab" : "Pin Tab"),
  group: "Tabs",
  scope: "app",
  run: (c) => {
    if (c.on) c.ws.editors.pin(c.on.id, !pinned(c));
  },
});

export const splitRight = defineAction<TabMenuContext>({
  id: "tab.splitRight",
  name: "Split Right",
  group: "Tabs",
  scope: "app",
  run: (c) => {
    if (c.on) c.ws.duplicateSplit(c.on.id, "right");
  },
});

export const splitDown = defineAction<TabMenuContext>({
  id: "tab.splitDown",
  name: "Split Down",
  group: "Tabs",
  scope: "app",
  run: (c) => {
    if (c.on) c.ws.duplicateSplit(c.on.id, "bottom");
  },
});

export const moveToOpposite = defineAction<TabMenuContext>({
  id: "tab.moveToOpposite",
  name: "Move to Opposite Group",
  group: "Tabs",
  scope: "app",
  shown: (c) => c.ws.editors.opposite(c.group) !== null,
  run: (c) => {
    const to = c.ws.editors.opposite(c.group);
    if (to !== null && c.on) c.ws.dropTabHere(c.on.id, { type: "move", group: to, index: Number.MAX_SAFE_INTEGER });
  },
});

export const moveToNewWindow = defineAction<TabMenuContext>({
  id: "tab.moveToNewWindow",
  name: "Move to New Window",
  group: "Tabs",
  scope: "app",
  run: (c) => {
    if (c.on) void c.ws.transfer(c.on, (sent) => call(commands.openEditorWindow([sent], null)));
  },
});

/** How tables wider than the view show: one setting for every window. A menu about one tab offers it only where
 *  the tab shows tables; the main menu always. */
export const wideTables = defineAction<{ ws: Workspace; tables?: boolean }>({
  id: "view.wideTables",
  name: "Wide Tables",
  group: "View",
  scope: "app",
  shown: (c) => c.tables !== false,
  items: (c) => {
    const menu = wideTablesMenu(c.ws.wideTables, (mode) => void changeUiSetting({ wideTables: mode }).catch((err) => c.ws.report(err)));
    return menu.kind === "submenu" ? menu.items : [];
  },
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
    wideTables,
    "-",
    maximizeEditor,
  ],
};

/** The ⋮ menu of the focus mode: what the tab shows, no tab commands. */
export const FOCUS_MENU: MenuLayout<BarContext> = {
  keys: ["app"],
  items: [copyTabIri, copyPath, "-", wideTables, "-", maximizeEditor],
};
