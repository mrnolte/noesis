// The menu: every kind of entry, in both themes and languages.

import { expect, onTestFinished, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { installTooltips } from "../popup/tooltip";
import { uiSettings } from "../settings.svelte";
import MenuList from "./MenuList.svelte";
import { recentEntries, type MenuEntry } from "./menu";
import { t } from "../i18n/i18n.svelte";
import { LOOKS, made, mounted, setLook, settled, shoot } from "../scene";
import { uiSettingsOf } from "../../test/helpers";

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

/** Tooltips for the page mounted now, which begins empty; they show at once. Returns the element they show in. */
function tooltips(): HTMLElement {
  installTooltips();
  uiSettings.current = uiSettingsOf({ tooltipMs: 0 });
  return [...document.querySelectorAll<HTMLElement>(".tip")].at(-1)!;
}

test("the_tooltip_of_a_cut_entry_chosen_with_a_key_covers_no_entry", async () => {
  const cut: MenuEntry[] = ["one", "two"].map((name) => ({ kind: "item", label: `Delete ${name}…`, title: `Delete ${name} ${"and more of its name ".repeat(12)}`, cut: true, run: () => {} }));
  const entries: MenuEntry[] = [{ kind: "submenu", label: "More Fixes", items: cut }, { kind: "item", label: "Go to Source Text", run: () => {} }];
  for (const left of [16, window.innerWidth - 60]) {
    await mounted(MenuList, { entries, left, top: 16, label: "Fixes", focusFirst: true, onclose: () => {} }, async () => {
      const tip = tooltips();
      await settled();
      await userEvent.keyboard("{ArrowRight}");
      for (const name of ["one", "two"]) {
        await expect.poll(() => (tip.hidden ? "" : tip.textContent)).toContain(`Delete ${name} and more`);
        const at = tip.getBoundingClientRect();
        expect(at.width).toBeGreaterThan(0);
        const menus = [...document.querySelectorAll(".menu-pop")].map((menu) => menu.getBoundingClientRect());
        expect(menus).toHaveLength(2);
        for (const menu of menus) expect(at.left >= menu.right || at.right <= menu.left || at.top >= menu.bottom || at.bottom <= menu.top).toBe(true);
        expect(at.left).toBeGreaterThanOrEqual(0);
        expect(at.right).toBeLessThanOrEqual(window.innerWidth);
        await userEvent.keyboard("{ArrowDown}");
      }
    });
  }
});

test("a_tooltip_after_one_at_the_right_edge_leaves_the_menu_free", async () => {
  const cut: MenuEntry = { kind: "item", label: "Delete one…", title: `Delete one ${"and more of its name ".repeat(12)}`, cut: true, run: () => {} };
  const entries: MenuEntry[] = [{ kind: "item", label: "Copy", run: () => {} }, cut];
  await mounted(MenuList, { entries, left: window.innerWidth - 200, top: 16, label: "Fixes", focusFirst: true, onclose: () => {} }, async () => {
    const tip = tooltips();
    await settled();
    // Its tooltip begins at the right end of the window, and the next one is measured there.
    const edge = document.body.appendChild(document.createElement("button"));
    edge.title = "x";
    edge.style.cssText = "position: fixed; right: 0; bottom: 0; width: 20px; height: 20px";
    edge.dispatchEvent(new PointerEvent("pointerover", { bubbles: true, clientX: window.innerWidth - 10 }));
    await expect.poll(() => (tip.hidden ? "" : tip.textContent)).toBe("x");
    await userEvent.keyboard("{ArrowDown}");
    await expect.poll(() => (tip.hidden ? "" : tip.textContent)).toContain("Delete one and more");
    const at = tip.getBoundingClientRect();
    expect(at.width).toBeGreaterThan(0);
    const menu = document.querySelector(".menu-pop")!.getBoundingClientRect();
    expect(at.right <= menu.left || at.top >= menu.bottom).toBe(true);
  });
});

test("a_long_tooltip_stays_inside_a_narrow_window", async () => {
  const entries: MenuEntry[] = ["Copy", "Delete"].map((label) => ({ kind: "item", label, title: `${label} ${"and more of its name ".repeat(12)}`, cut: true, run: () => {} }));
  onTestFinished(() => page.viewport(1280, 800));
  for (const width of [220, 360, 1280]) {
    await page.viewport(width, 800);
    await mounted(MenuList, { entries, left: 16, top: 16, label: "Fixes", focusFirst: true, onclose: () => {} }, async () => {
      const tip = tooltips();
      await settled();
      document.querySelector(".menu-pop button")!.dispatchEvent(new PointerEvent("pointerover", { bubbles: true, clientX: 30 }));
      await expect.poll(() => tip.hidden).toBe(false);
      const inside = () => {
        const at = tip.getBoundingClientRect();
        expect(at.left, `${width}`).toBeGreaterThanOrEqual(6);
        expect(at.right, `${width}`).toBeLessThanOrEqual(width - 6);
        if (width === 1280) expect(at.width).toBe(440);
        return at;
      };
      inside();
      // Chosen with a key, it leaves the menu free as well.
      await userEvent.keyboard("{ArrowDown}");
      await expect.poll(() => (tip.hidden ? "" : tip.textContent)).toContain("Delete and more");
      const at = inside();
      const menu = document.querySelector(".menu-pop")!.getBoundingClientRect();
      expect(at.left >= menu.right || at.top >= menu.bottom, `${width}`).toBe(true);
    });
  }
});

test("a_tooltip_longer_than_the_window_is_high_ends_inside_it", async () => {
  onTestFinished(() => page.viewport(1280, 800));
  await page.viewport(360, 200);
  const entries: MenuEntry[] = [{ kind: "item", label: "Delete", title: `Delete ${"and more of its name ".repeat(60)}`, cut: true, run: () => {} }];
  await mounted(MenuList, { entries, left: 16, top: 16, label: "Fixes", onclose: () => {} }, async () => {
    const tip = tooltips();
    await settled();
    document.querySelector(".menu-pop button")!.dispatchEvent(new PointerEvent("pointerover", { bubbles: true, clientX: 30 }));
    await expect.poll(() => tip.hidden).toBe(false);
    const at = tip.getBoundingClientRect();
    expect([at.top, at.bottom]).toEqual([6, 194]);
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
