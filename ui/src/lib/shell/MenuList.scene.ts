// The menu: every kind of entry, in both themes and languages.

import { expect, test } from "vitest";
import { page } from "vitest/browser";
import MenuList from "./MenuList.svelte";
import { recentEntries, type MenuEntry } from "./menu";
import { t } from "../i18n/i18n.svelte";
import { LOOKS, made, mounted, setLook, settled, shoot } from "../scene";

const entries = (): MenuEntry[] => [
  { kind: "heading", label: t("tool-project") },
  { kind: "item", label: t("action-new-entity"), shortcut: `${t("key-ctrl")}+N`, run: () => {} },
  { kind: "item", label: t("action-save-all"), shortcut: `${t("key-ctrl")}+S`, disabled: true, run: () => {} },
  { kind: "separator" },
  { kind: "item", label: t("action-focus-mode"), checked: "✓", toggle: true, run: () => {} },
  { kind: "item", label: made("Dark", "Dunkel"), checked: "●", run: () => {} },
  { kind: "item", label: "Machine", badge: { letter: "C", kind: "Class" }, run: () => {} },
  { kind: "item", label: "Acme Manufacturing", avatar: "Acme Manufacturing", remove: { title: t("welcome-remove"), run: () => {} }, run: () => {} },
  { kind: "submenu", label: t("menu-recent-projects"), items: [{ kind: "item", label: "pizza", run: () => {} }] },
];

for (const look of LOOKS) {
  test(`scene_menu_${look.name}`, async () => {
    setLook(look);
    await mounted(MenuList, { entries: entries(), left: 16, top: 16, label: t("menu-file"), onclose: () => {} }, async () => {
      await settled();
      await shoot(page.getByRole("menu"), `menu-${look.name}`);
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

test("paths_of_recent_projects_line_up_with_and_without_remove", async () => {
  const projects = ["current", "other"].map((name) => ({ name, path: `/work/${name}`, folder: true, opened_ms: 0, missing: false }));
  const entries = recentEntries(projects, projects[0].path, () => {}, () => {});
  await mounted(MenuList, { entries, left: 16, top: 16, label: "Recent", onclose: () => {} }, async () => {
    await settled();
    const [current, other] = [...document.querySelectorAll(".mi .kbd")];
    expect(current.getBoundingClientRect().right).toBe(other.getBoundingClientRect().right);
    expect(document.querySelectorAll("button.mx")).toHaveLength(1);
  });
});
