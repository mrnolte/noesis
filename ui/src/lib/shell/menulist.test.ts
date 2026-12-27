import { createRawSnippet, flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MenuEntry } from "./menu";
import MenuList from "./MenuList.svelte";
import Popup from "./Popup.svelte";
import { cleanUp, mountTest } from "../../test/helpers";


afterEach(() => cleanUp());

describe("menu entries with ×", () => {
  it("recent_remove_button_beside_the_path", () => {
    const forget = vi.fn();
    const entries: MenuEntry[] = [
      {
        kind: "item",
        label: "acme-mfg",
        shortcut: "C:/projects/acme-mfg",
        remove: { title: "Remove from Recent Projects", run: forget },
        run: () => {},
      },
    ];
    mountTest(MenuList, { target: document.body, props: { entries, left: 0, top: 0, label: "Recent Projects", onclose: () => {} } });
    flushSync();
    const x = document.querySelector<HTMLButtonElement>(".mx");
    expect(x).not.toBeNull();
    // Its own button right of the entry with the path (its column is CSS; checked in the screenshot).
    const entry = x?.previousElementSibling;
    expect(entry?.querySelector(".kbd")?.textContent).toBe("C:/projects/acme-mfg");
    x?.click();
    expect(forget).toHaveBeenCalledOnce();
  });
});

describe("an entry that can be removed", () => {
  it("tells_its_key", () => {
    const entries: MenuEntry[] = [
      { kind: "item", label: "acme-mfg", remove: { title: "Remove from Recent Projects", run: () => {} }, run: () => {} },
      { kind: "item", label: "Open…", run: () => {} },
    ];
    mountTest(MenuList, { target: document.body, props: { entries, left: 0, top: 0, label: "Projects", onclose: () => {} } });
    flushSync();
    expect([...document.querySelectorAll('[role="menuitem"]')].map((entry) => entry.getAttribute("aria-keyshortcuts"))).toEqual(["Delete", null]);
  });
});

describe("a menu opened with the pointer", () => {
  it("arrows_reach_its_entries_only", async () => {
    const forget = vi.fn();
    const entries: MenuEntry[] = [
      { kind: "item", label: "First", run: () => {} },
      {
        kind: "submenu",
        label: "Recent Projects",
        items: [{ kind: "item", label: "acme-mfg", remove: { title: "Remove from Recent Projects", run: forget }, run: () => {} }],
      },
    ];
    const button = createRawSnippet((get: () => { trigger: { onclick: (event: MouseEvent) => void } }) => ({
      render: () => `<button type="button" id="opener">Menu</button>`,
      setup: (node) => node.addEventListener("click", (event) => get().trigger.onclick(event as MouseEvent)),
    }));
    mountTest(Popup, { target: document.body, props: { entries, label: "Main Menu", button: button as never } });
    const opener = document.querySelector<HTMLElement>("#opener")!;
    opener.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    flushSync();
    const recent = [...document.querySelectorAll<HTMLElement>("button.mi")].find((entry) => entry.textContent?.includes("Recent Projects"))!;
    recent.dispatchEvent(new MouseEvent("mouseenter"));
    flushSync();
    await tick();
    expect(document.querySelector(".mx")).not.toBeNull();
    expect(document.activeElement).toBe(opener);
    opener.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(recent);
  });
});

describe("submenus by keyboard", () => {
  it("right_on_a_hovered_submenu_moves_the_focus_into_it", async () => {
    const entries: MenuEntry[] = [{ kind: "submenu", label: "Sub", items: [{ kind: "item", label: "Child", run: () => {} }] }];
    mountTest(MenuList, { target: document.body, props: { entries, left: 0, top: 0, label: "Root", onclose: () => {} } });
    flushSync();
    const parent = document.querySelector<HTMLButtonElement>("button.mi")!;
    // Hover opens it without the focus; Right on the same entry then goes into it.
    parent.dispatchEvent(new MouseEvent("mouseenter"));
    flushSync();
    await tick();
    expect(document.querySelector('[aria-label="Sub"]')).not.toBeNull();
    parent.focus();
    parent.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    flushSync();
    await tick();
    expect(document.activeElement?.textContent).toBe("Child");
    // Left goes back to the parent; Right again goes in again.
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    flushSync();
    await tick();
    expect(document.activeElement).toBe(parent);
    parent.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    flushSync();
    await tick();
    expect(document.activeElement?.textContent).toBe("Child");
  });

  it("a_click_on_an_open_submenu_moves_the_focus_into_it_and_a_hover_does_not", async () => {
    const entries: MenuEntry[] = [
      { kind: "submenu", label: "Sub", items: [{ kind: "item", label: "Child", run: () => {} }] },
      { kind: "item", label: "Other", run: () => {} },
    ];
    mountTest(MenuList, { target: document.body, props: { entries, left: 0, top: 0, label: "Root", onclose: () => {} } });
    flushSync();
    const [parent] = document.querySelectorAll<HTMLButtonElement>("button.mi");
    parent.focus();
    parent.dispatchEvent(new MouseEvent("mouseenter"));
    flushSync();
    await tick();
    parent.dispatchEvent(new MouseEvent("mouseenter"));
    flushSync();
    await tick();
    expect(document.activeElement).toBe(parent);
    parent.click();
    flushSync();
    await tick();
    expect(document.activeElement?.textContent).toBe("Child");
  });
});
