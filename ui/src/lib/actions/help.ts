// The actions of the Tools and Help menus: measurements of the development build, the documentation, the list of
// shortcuts, the log and the version.

import { commands } from "../api/bindings";
import { call } from "../api/core";
import type { Workspace } from "../shell/workspace.svelte";
import { defineAction } from "./action";
import { type AppContext, hasProject } from "./context";
import { fileManager } from "./file";

/** The project page with the documentation of Noesis. */
const DOCUMENTATION_URL = "https://github.com/mrnolte/noesis";

export const dataViewBench = defineAction<AppContext>({
  id: "dev.dataViewBench",
  name: "Data View Benchmark",
  group: "Tools",
  scope: "app",
  developer: true,
  shown: (c) => c.projectWindow !== null,
  enabled: hasProject,
  run: (c) => c.projectWindow?.show("bench"),
});

export const documentation = defineAction<{ ws: Workspace }>({
  id: "help.documentation",
  name: "Documentation",
  group: "Help",
  scope: "app",
  tip: DOCUMENTATION_URL,
  run: (c) => void call(commands.openLink(DOCUMENTATION_URL)).catch((err) => c.ws.report(err)),
});

export const shortcuts = defineAction<AppContext>({
  id: "help.shortcuts",
  name: "Keyboard Shortcuts",
  group: "Help",
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  run: (c) => c.projectWindow?.show("shortcuts"),
});

export const showLog = defineAction<{ ws: Workspace }>({
  id: "help.showLog",
  name: (p) => `Show Log in ${fileManager(p)}`,
  group: "Help",
  scope: "app",
  run: (c) => void call(commands.revealLog()).catch((err) => c.ws.report(err)),
});

export const about = defineAction<AppContext>({
  id: "help.about",
  name: "About Noesis",
  group: "Help",
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  run: (c) => c.projectWindow?.show("about"),
});
