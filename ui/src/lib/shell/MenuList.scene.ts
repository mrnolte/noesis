// The menu: every kind of entry, in both themes.

import { test } from "vitest";
import { page } from "vitest/browser";
import MenuList from "./MenuList.svelte";
import type { MenuEntry } from "./menu";
import { mounted, setTheme, settled, shoot, THEMES } from "../scene";

const entries: MenuEntry[] = [
  { kind: "heading", label: "Project" },
  { kind: "item", label: "New Entity…", shortcut: "Ctrl+N", run: () => {} },
  { kind: "item", label: "Save All", shortcut: "Ctrl+S", disabled: true, run: () => {} },
  { kind: "separator" },
  { kind: "item", label: "Focus Mode", checked: "✓", run: () => {} },
  { kind: "item", label: "Dark", checked: "●", run: () => {} },
  { kind: "item", label: "Machine", badge: { letter: "C", kind: "Class" }, run: () => {} },
  { kind: "item", label: "Acme Manufacturing", avatar: "Acme Manufacturing", remove: { title: "Remove from Recent Projects", run: () => {} }, run: () => {} },
  { kind: "submenu", label: "Recent Projects", items: [{ kind: "item", label: "pizza", run: () => {} }] },
];

for (const theme of THEMES) {
  test(`scene_menu_${theme}`, async () => {
    setTheme(theme);
    await mounted(MenuList, { entries, left: 16, top: 16, label: "File", onclose: () => {} }, async () => {
      await settled();
      await shoot(page.getByRole("menu"), `menu-${theme}`);
    });
  });
}
