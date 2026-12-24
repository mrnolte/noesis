// The actions of the Tools and Help menus: measurements of the development build, the documentation, the list of
// shortcuts, the log and the version.

import { commands } from "../api/bindings";
import { call } from "../api/core";
import type { Workspace } from "../shell/workspace.svelte";
import { defineAction } from "./action";
import { type AppContext, hasProject } from "./context";
import { fileManager } from "./file";
import { foreign, msg } from "../i18n/i18n.svelte";

/** The project page with the documentation of Noesis. */
const DOCUMENTATION_URL = "https://github.com/mrnolte/noesis";

export const dataViewBench = defineAction<AppContext>({
  id: "dev.dataViewBench",
  name: msg("action-benchmark"),
  group: msg("menu-tools"),
  scope: "app",
  developer: true,
  shown: (c) => c.projectWindow !== null,
  enabled: hasProject,
  run: (c) => c.projectWindow?.show("bench"),
});

export const documentation = defineAction<{ ws: Workspace }>({
  id: "help.documentation",
  name: msg("action-documentation"),
  group: msg("menu-help"),
  scope: "app",
  tip: foreign(DOCUMENTATION_URL),
  run: (c) => void call(commands.openLink(DOCUMENTATION_URL)).catch((err) => c.ws.report(err)),
});

export const shortcuts = defineAction<AppContext>({
  id: "help.shortcuts",
  name: msg("action-shortcuts"),
  group: msg("menu-help"),
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  run: (c) => c.projectWindow?.show("shortcuts"),
});

export const showLog = defineAction<{ ws: Workspace }>({
  id: "help.showLog",
  name: (p) => msg("action-show-log", { manager: fileManager(p) }),
  group: msg("menu-help"),
  scope: "app",
  run: (c) => void call(commands.revealLog()).catch((err) => c.ws.report(err)),
});

export const about = defineAction<AppContext>({
  id: "help.about",
  name: msg("action-about"),
  group: msg("menu-help"),
  scope: "app",
  shown: (c) => c.projectWindow !== null,
  run: (c) => c.projectWindow?.show("about"),
});
