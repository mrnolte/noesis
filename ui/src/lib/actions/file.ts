// The actions of the File menu: new files and entities, projects, saving, settings and the end of the app.

import { commands, type NewFileKind } from "../api/bindings";
import { call } from "../api/core";
import { type MenuEntry, recentEntries } from "../shell/menu";
import type { Workspace } from "../shell/workspace.svelte";
import { type Platform, defineAction } from "./action";
import { type AppContext, hasProject, hasProjectSettings, type OpenContext, type ProjectWindow } from "./context";
import type { ShowsContext } from "./tab";

/** A place that makes new files: the folder they go to, relative to the project folder (`""` for the project
 *  folder itself). */
export interface NewFileContext {
  ws: Workspace;
  folder: string;
}

function newFile(kind: NewFileKind, title: string) {
  return defineAction<NewFileContext>({
    id: `file.new${kind === "Text" ? "TextFile" : kind}`,
    name: `New ${title}`,
    title: () => title,
    group: "File",
    scope: "app",
    enabled: hasProject,
    run: (c) => c.ws.dialog.replace({ type: "newFile", value: { kind, folder: c.folder } }),
  });
}

export const newOntology = newFile("Ontology", "Ontology…");
export const newFolder = newFile("Folder", "Folder…");
export const newTextFile = newFile("Text", "Text File…");
export const newCatalog = newFile("Catalog", "Catalog…");

export const newEntity = defineAction<{ ws: Workspace }>({
  id: "file.newEntity",
  name: "New Entity…",
  title: () => "Entity…",
  group: "File",
  scope: "app",
  enabled: hasProject,
  run: (c) => c.ws.requestNewEntity({ type: "any", kind: c.ws.lastKind }),
});

export const open = defineAction<OpenContext>({
  id: "file.open",
  name: "Open…",
  group: "File",
  keys: ["Mod+O"],
  scope: "app",
  shown: (c) => c.open !== null,
  run: (c) => c.open?.(),
});

export const recent = defineAction<AppContext>({
  id: "file.recent",
  name: "Recent Projects",
  group: "File",
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  enabled: (c) => ((c.projectWindow?.recent.length ?? 0) > 0 ? true : "No Recent Projects"),
  items: (c) => (c.projectWindow ? recentProjects(c.projectWindow, (err) => c.ws.report(err)) : []),
});

/** The recent projects of `own`, to open or to forget; a failure goes to `report`. */
function recentProjects(own: ProjectWindow, report: (err: unknown) => void): MenuEntry[] {
  return recentEntries(
    own.recent,
    own.current,
    (project) => void own.opening.pick(project.path, project.name),
    (project) => void commands.forgetRecent(project.path).catch(report),
  );
}

/** Renames the project: from the main menu, and with Shift+F6 or the menu at the root of the Project tool window. */
export const renameProject = defineAction<{ ws: Workspace; root?: boolean }>({
  id: "file.renameProject",
  name: "Rename Project…",
  group: "File",
  keys: ["Shift+F6"],
  scope: "tree",
  shown: (c) => c.root !== false,
  enabled: (c) => (c.ws.project === null ? hasProject(c) : hasProjectSettings(c.ws) ? true : "A Single File Has No Project Settings"),
  run: (c) => c.ws.dialog.replace({ type: "renameProject" }),
});

export const closeProject = defineAction<AppContext>({
  id: "file.closeProject",
  name: "Close Project",
  group: "File",
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  // Also while it opens: closing gives up the opening.
  enabled: (c) => (c.ws.opening ? true : hasProject(c)),
  run: (c) => void c.projectWindow?.opening.closeProject(),
});

export const save = defineAction<AppContext>({
  id: "file.save",
  name: "Save",
  group: "File",
  scope: "app",
  enabled: (c) => (c.on?.target.type === "ontology" || c.on?.target.type === "file" ? true : "No Ontology or Text Tab"),
  run: (c) => {
    const target = c.on?.target;
    if (target?.type === "ontology") void c.ws.saving.save([target.doc]);
    else if (target?.type === "file") void c.ws.texts.save(target.path);
  },
});

export const saveAll = defineAction<{ ws: Workspace }>({
  id: "file.saveAll",
  name: "Save All",
  group: "File",
  keys: ["Mod+S"],
  scope: "app",
  enabled: hasProject,
  run: (c) => void c.ws.saving.saveAll(),
});

export const settings = defineAction<{ ws: Workspace }>({
  id: "file.settings",
  name: "Settings…",
  group: "File",
  keys: ["Mod+Alt+S"],
  scope: "app",
  tip: "Opens the file of your settings",
  run: (c) =>
    void call(commands.userSettingsFile())
      .then((path) => c.ws.openFile(path))
      .catch((err) => c.ws.report(err)),
});

export const exit = defineAction<AppContext>({
  id: "file.exit",
  name: "Exit",
  group: "File",
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  run: (c) => void commands.exit().catch((err) => c.ws.report(err)),
});

/** The file manager of `platform`. */
export function fileManager(platform: Platform): string {
  return platform === "windows" ? "Explorer" : platform === "macos" ? "Finder" : "File Manager";
}

/** Shows the file in the file manager of the system. */
export const reveal = defineAction<ShowsContext>({
  id: "file.reveal",
  name: (p) => `Reveal in ${fileManager(p)}`,
  group: "File",
  scope: "app",
  shown: (c) => c.file !== null,
  run: (c) => {
    if (c.file) void call(commands.revealInExplorer(c.file.path)).catch((err) => c.ws.report(err));
  },
});
