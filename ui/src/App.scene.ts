// The project window: title bar with menu, the tool windows Entities, Project and
// Problems, the tab of the current ontology with its view and the status bar, as a whole, in both themes and languages.

import { test } from "vitest";
import { page } from "vitest/browser";
import App from "./App.svelte";
import { t } from "./lib/i18n/i18n.svelte";
import { coreMock, LOOKS, mockApp, mounted, settled, shoot, until } from "./lib/scene";

for (const look of LOOKS) {
  test(`scene_project_window_${look.name}`, async () => {
    mockApp(look, coreMock);
    await mounted(App, {}, async () => {
      await until(() => document.querySelector('[role="tab"]') !== null, "a tab");
      await until(() => (document.querySelector(".status")?.textContent ?? "").includes("mfg"), "the status bar names the ontology");
      await until(() => document.querySelectorAll(`[role="tree"][aria-label="${t("tool-entities")}"] [role="treeitem"]`).length > 1, "the entity tree");
      await until(() => document.querySelectorAll(`[role="tree"][aria-label="${t("tool-project")}"] [role="treeitem"]`).length > 1, "the file tree");
      await settled();
      await shoot(page, `project-window-${look.name}`);
    });
  });
}
