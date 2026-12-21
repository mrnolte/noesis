import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installTooltips, tipOwner, tipPlace } from "./tooltip";
import { uiSettings } from "../settings.svelte";
import { uiSettingsOf } from "../../test/helpers";

/** The user's settings of these tests, with times of their own. */
const DELAY_MS = 450;
beforeEach(() => {
  uiSettings.current = uiSettingsOf({ tooltipMs: DELAY_MS });
});

describe("tooltips", () => {
  afterEach(() => {
    document.body.innerHTML = "";
    vi.useRealTimers();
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

  it.fails("a_hidden_tab_does_not_open_a_delayed_tooltip", async () => {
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
