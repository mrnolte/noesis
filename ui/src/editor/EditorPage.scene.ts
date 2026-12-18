// An editor window: the view of a class in a window of its own, with its title
// bar and the tab, in both themes.

import { test } from "vitest";
import { page } from "vitest/browser";
import EditorPage from "./EditorPage.svelte";
import { coreMock, MFG, mockApp, mounted, setTheme, settled, shoot, THEMES, until } from "../lib/scene";

for (const theme of THEMES) {
  test(`scene_editor_window_${theme}`, async () => {
    setTheme(theme);
    mockApp(
      theme,
      (cmd, args) => {
        if (cmd === "claim_tab_drop") return 10_000;
        if (cmd === "answer_tab_drop") return true;
        if (cmd === "editor_startup") return {
          owner: "main", drop_id: 1, part: null,
          tabs: [{ target: { type: "Entity", iri: `${MFG}Machine`, name: "Machine", kind: "Class" }, mode: "editor", unsaved: null, view: null }],
        };
        return coreMock(cmd, args);
      },
      "editor-1",
    );
    await mounted(EditorPage, {}, async () => {
      await until(() => document.querySelectorAll('[role="tree"] [role="treeitem"]').length > 3, "the rows of the view");
      await settled();
      await shoot(page, `editor-window-${theme}`);
    });
  });
}
