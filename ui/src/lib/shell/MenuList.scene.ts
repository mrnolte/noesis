// The menu: every kind of entry, in both themes.

import { expect, test } from "vitest";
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

test("a_submenu_at_the_window_edge_stays_inside_after_a_click", async () => {
  const items: MenuEntry[] = ["Scroll Each Table", "Wrap to View Width", "Scroll Whole View"].map((label) => ({ kind: "item", label, run: () => {} }));
  const wide: MenuEntry[] = [{ kind: "submenu", label: "Wide Tables", items }];
  // The menu in the bottom right corner: its submenu would open right of the window and below it.
  await mounted(MenuList, { entries: wide, left: window.innerWidth - 240, top: window.innerHeight - 40, label: "Tab Actions", onclose: () => {} }, async () => {
    await settled();
    const parent = document.querySelector<HTMLButtonElement>('[aria-label="Tab Actions"] button.mi');
    if (!parent) throw new Error("no submenu entry");
    // The pointer comes over the entry, then clicks it.
    parent.dispatchEvent(new MouseEvent("mouseenter"));
    await settled();
    parent.click();
    await settled();
    const sub = document.querySelector('[aria-label="Wide Tables"]')?.getBoundingClientRect();
    if (!sub) throw new Error("no submenu");
    expect(sub.right).toBeLessThanOrEqual(window.innerWidth);
    expect(sub.bottom).toBeLessThanOrEqual(window.innerHeight);
  });
});
