// Tool windows in windows of their own (mode „Window“): Classes and Project with their title bar, in both themes.
// That Problems and Language show their content there, the flow `tool-window` checks.

import { test } from "vitest";
import { page } from "vitest/browser";
import ToolPage from "./ToolPage.svelte";
import { coreMock, mockApp, mounted, setTheme, settled, shoot, THEMES, until } from "../lib/scene";

// Classes lists the top of the kind (owl:Thing), Project the folders and files of the project folder.
const TOOLS = [
  { id: "classes", title: "Classes", rows: 1 },
  { id: "project", title: "Project", rows: 3 },
];

for (const theme of THEMES) {
  for (const tool of TOOLS) {
    test(`scene_tool_window_${tool.id}_${theme}`, async () => {
      setTheme(theme);
      mockApp(theme, (cmd, args) => (cmd === "tool_startup" ? { id: tool.id, slot: "lt", owner: "main", active: null } : coreMock(cmd, args)), `tool-${tool.id}`);
      await mounted(ToolPage, {}, async () => {
        const rows = () => document.querySelectorAll(`[role="tree"][aria-label="${tool.title}"] [role="treeitem"]`).length;
        await until(() => rows() >= tool.rows, `the rows of ${tool.title}`);
        // The first row opened: the subclasses of owl:Thing, the files below `imports`.
        const first = rows();
        document.querySelector<HTMLElement>(`[role="tree"][aria-label="${tool.title}"] [aria-label="Expand"]`)?.click();
        await until(() => rows() > first, `the children of the first row of ${tool.title}`);
        await settled();
        await shoot(page, `tool-window-${tool.id}-${theme}`);
      });
    });
  }
}
