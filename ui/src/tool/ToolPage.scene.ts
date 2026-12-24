// Tool windows in windows of their own (mode „Window“): Classes and Project with their title bar, in both themes and languages.
// That Problems and Language show their content there, the flow `tool-window` checks.

import { test } from "vitest";
import { page } from "vitest/browser";
import ToolPage from "./ToolPage.svelte";
import { msg, oneOf, t, worded } from "../lib/i18n/i18n.svelte";
import { coreMock, LOOKS, mockApp, mounted, settled, shoot, until } from "../lib/scene";

// Classes lists the top of the kind (owl:Thing), Project the folders and files of the project folder.
const TOOLS = [
  { id: "classes", title: msg("kind-plural-title", { kind: oneOf("Class") }), rows: 1 },
  { id: "project", title: msg("tool-project"), rows: 3 },
];

for (const look of LOOKS) {
  for (const tool of TOOLS) {
    test(`scene_tool_window_${tool.id}_${look.name}`, async () => {
      mockApp(look, (cmd, args) => (cmd === "tool_startup" ? { id: tool.id, slot: "lt", owner: "main", active: null } : coreMock(cmd, args)), `tool-${tool.id}`);
      const title = worded(tool.title);
      await mounted(ToolPage, {}, async () => {
        const rows = () => document.querySelectorAll(`[role="tree"][aria-label="${title}"] [role="treeitem"]`).length;
        await until(() => rows() >= tool.rows, `the rows of ${title}`);
        // The first row opened: the subclasses of owl:Thing, the files below `imports`.
        const first = rows();
        document.querySelector<HTMLElement>(`[role="tree"][aria-label="${title}"] [aria-label="${t("action-expand")}"]`)?.click();
        await until(() => rows() > first, `the children of the first row of ${title}`);
        await settled();
        await shoot(page, `tool-window-${tool.id}-${look.name}`);
      });
    });
  }
}
