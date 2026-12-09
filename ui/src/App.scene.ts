// The project window: title bar with menu, the tool windows Entities, Project and
// Problems, the tab of the current ontology with its view and the status bar, as a whole, in both themes.

import { test } from "vitest";
import { page } from "vitest/browser";
import App from "./App.svelte";
import { coreMock, mockApp, mounted, setTheme, settled, shoot, THEMES, until } from "./lib/scene";

for (const theme of THEMES) {
  test(`scene_project_window_${theme}`, async () => {
    setTheme(theme);
    mockApp(theme, coreMock);
    await mounted(App, {}, async () => {
      await until(() => document.querySelector('[role="tab"]') !== null, "a tab");
      await until(() => (document.querySelector(".status")?.textContent ?? "").includes("mfg"), "the status bar names the ontology");
      await until(() => document.querySelectorAll('[role="tree"][aria-label="Entities"] [role="treeitem"]').length > 1, "the entity tree");
      await until(() => document.querySelectorAll('[role="tree"][aria-label="Project"] [role="treeitem"]').length > 1, "the file tree");
      await settled();
      await shoot(page, `project-window-${theme}`);
    });
  });
}
