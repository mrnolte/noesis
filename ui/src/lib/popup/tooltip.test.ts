import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installTooltips, tipBeside, tipOwner, tipPlace } from "./tooltip";
import { uiSettings } from "../settings.svelte";
import type { MenuEntry } from "../shell/menu";
import MenuList from "../shell/MenuList.svelte";
import { cleanUp, mountTest, uiSettingsOf } from "../../test/helpers";

/** The user's settings of these tests, with times of their own. */
const DELAY_MS = 450;
beforeEach(() => {
  uiSettings.current = uiSettingsOf({ tooltipMs: DELAY_MS });
});

describe("tooltips", () => {
  afterEach(async () => {
    vi.useRealTimers();
    await cleanUp();
    document.body.innerHTML = "";
  });

  it("ui_tooltip_title_moves_to_data_tip", () => {
    document.body.innerHTML = `<button title="Close (Esc)"><span id="in">x</span></button>`;
    const owner = tipOwner(document.getElementById("in"));
    expect(owner?.tagName).toBe("BUTTON");
    expect(owner?.hasAttribute("title")).toBe(false);
    expect(owner?.getAttribute("data-tip")).toBe("Close (Esc)");
  });

  it("ui_tooltip_empty_title_has_none", () => {
    document.body.innerHTML = `<span id="a" title=""></span>`;
    expect(tipOwner(document.getElementById("a"))).toBeNull();
  });

  it("ui_tooltip_goes_below_or_above", () => {
    const view = { width: 800, height: 600 };
    expect(tipPlace({ left: 100, top: 100, bottom: 120 }, { width: 100, height: 30 }, 110, view)).toEqual({ left: 102, top: 126 });
    // No room below: above the element.
    expect(tipPlace({ left: 100, top: 570, bottom: 590 }, { width: 100, height: 30 }, 110, view).top).toBe(534);
    // Kept inside the window at the right.
    expect(tipPlace({ left: 780, top: 100, bottom: 120 }, { width: 100, height: 30 }, 790, view).left).toBe(694);
  });

  it("ui_tooltip_shows_after_the_delay_and_hides_on_press", () => {
    vi.useFakeTimers();
    installTooltips(document);
    const button = document.createElement("button");
    button.title = "Expand All";
    document.body.append(button);
    const tip = document.querySelector<HTMLElement>(".tip");
    button.dispatchEvent(new MouseEvent("pointerover", { bubbles: true, clientX: 10 }));
    expect(tip?.hidden).toBe(true);
    vi.advanceTimersByTime(DELAY_MS);
    expect(tip?.hidden).toBe(false);
    expect(tip?.textContent).toBe("Expand All");
    button.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    expect(tip?.hidden).toBe(true);
  });

  it("without_the_settings_no_tooltip_shows", () => {
    uiSettings.current = null;
    vi.useFakeTimers();
    installTooltips(document);
    const button = document.createElement("button");
    button.title = "Expand All";
    document.body.append(button);
    const tip = [...document.querySelectorAll<HTMLElement>(".tip")].at(-1);
    button.dispatchEvent(new MouseEvent("pointerover", { bubbles: true, clientX: 10 }));
    vi.advanceTimersByTime(10_000);
    expect(tip?.hidden).toBe(true);
  });

  it("the_tooltip_of_a_menu_entry_chosen_with_a_key_leaves_the_menus_free", () => {
    const view = { width: 800, height: 600 };
    const menu = { left: 100, top: 100, right: 300, bottom: 400 };
    const size = { width: 200, height: 30 };
    expect(tipBeside({ left: 104, top: 140 }, menu, size, view), "right").toEqual({ left: 306, top: 140 });
    expect(tipBeside({ left: 504, top: 140 }, { ...menu, left: 500, right: 700 }, size, view), "left").toEqual({ left: 294, top: 140 });
    const wide = { ...menu, right: 750 };
    expect(tipBeside({ left: 104, top: 140 }, wide, size, view), "below").toEqual({ left: 104, top: 406 });
    expect(tipBeside({ left: 104, top: 140 }, { ...wide, bottom: 590 }, size, view), "above").toEqual({ left: 104, top: 64 });
    expect(tipBeside({ left: 104, top: 140 }, { ...wide, top: 20, bottom: 590 }, size, view), "no room").toBeNull();
    // Kept inside the window at the bottom.
    expect(tipBeside({ left: 104, top: 585 }, { ...menu, bottom: 595 }, size, view)).toEqual({ left: 306, top: 564 });
  });

  it("a_cut_menu_entry_shows_its_tooltip_to_the_keys_and_says_it_once", () => {
    vi.useFakeTimers();
    installTooltips(document);
    const entries: MenuEntry[] = [
      { kind: "item", label: "Delete a…", title: "Delete a long name", cut: true, run: () => {} },
      { kind: "item", label: "Copy", title: "Copy to the clipboard", run: () => {} },
    ];
    mountTest(MenuList, { target: document.body, props: { entries, left: 0, top: 0, label: "Fixes", onclose: () => {} } });
    flushSync();
    const [cut, whole] = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
    expect([cut, whole].map((entry) => entry.getAttribute("aria-description"))).toEqual(["Delete a long name", null]);
    const tip = [...document.querySelectorAll<HTMLElement>(".tip")].at(-1)!;
    const arrow = (entry: HTMLElement) => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
      entry.focus();
      vi.advanceTimersByTime(DELAY_MS);
    };
    arrow(cut);
    expect(tip.hidden).toBe(false);
    expect(tip.textContent).toBe("Delete a long name");
    expect(tip.getAttribute("aria-hidden"), "its entry says it already").toBe("true");
    arrow(whole);
    expect(tip.hidden, "its label says all").toBe(true);
    // Pressed with the pointer, it runs: nothing is to be read there.
    cut.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    cut.focus();
    vi.advanceTimersByTime(DELAY_MS);
    expect(tip.hidden).toBe(true);
  });

  it("a_hidden_tab_does_not_open_a_delayed_tooltip", async () => {
    vi.useFakeTimers();
    installTooltips(document);
    const pane = document.createElement("div");
    const button = document.createElement("button");
    button.title = "Close Tab";
    pane.append(button);
    document.body.append(pane);
    const tip = document.querySelector<HTMLElement>(".tip");
    button.dispatchEvent(new MouseEvent("pointerover", { bubbles: true, clientX: 10 }));
    pane.hidden = true;
    await vi.advanceTimersByTimeAsync(DELAY_MS);
    expect(tip?.hidden).toBe(true);
  });

  it("ui_tooltip_hides_with_its_element", async () => {
    vi.useFakeTimers();
    installTooltips(document);
    const pane = document.createElement("div");
    const button = document.createElement("button");
    button.title = "Close Tab";
    pane.append(button);
    document.body.append(pane);
    const tip = [...document.querySelectorAll<HTMLElement>(".tip")].at(-1);
    button.dispatchEvent(new MouseEvent("pointerover", { bubbles: true, clientX: 10 }));
    vi.advanceTimersByTime(DELAY_MS);
    expect(tip?.hidden).toBe(false);
    // Hidden with its pane (a tab switched by key): no pointer event comes.
    pane.hidden = true;
    await Promise.resolve();
    expect(tip?.hidden).toBe(true);
  });
});
