// The panel anchored to an element: Escape, a press beside it, the focus, its place and its layer.

import { createRawSnippet, flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanUp, mountTest, unmountTest, until } from "../../test/helpers";
import AnchoredPopup from "./AnchoredPopup.svelte";
import NestedPopups from "./NestedPopups.fixture.svelte";

/** Node's `fs`: the UI has no Node types, and Vitest leaves CSS imports empty. */
const fs = (globalThis as unknown as { process: { getBuiltinModule(id: string): unknown } }).process.getBuiltinModule("node:fs") as {
  readFileSync(path: string, encoding: "utf8"): string;
};

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  return cleanUp();
});

const content = createRawSnippet(() => ({ render: () => `<div><input class="field" /><button type="button" class="one">One</button></div>` }));

function open(props: Partial<Record<string, unknown>> = {}) {
  const host = document.createElement("div");
  const anchor = document.createElement("button");
  host.append(anchor);
  document.body.append(host);
  anchor.focus();
  const closed = { count: 0 };
  const popup = mountTest(AnchoredPopup, {
    target: document.body,
    props: { anchor, label: "Test", onclose: () => closed.count++, children: content, ...props },
  });
  flushSync();
  return { host, anchor, closed, popup };
}

const panel = () => document.querySelector<HTMLElement>('[role="dialog"][aria-label="Test"]');
const key = (target: Element, name: string) => target.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true }));

describe("anchored popup", () => {
  it("escape_with_the_focus_on_the_anchor_closes_it_and_nothing_beneath", () => {
    const { host, anchor, closed } = open({ focus: false });
    const beneath = vi.fn();
    // A dialog around the anchor closes on Escape too: the popup above it goes first, alone.
    host.addEventListener("keydown", beneath);
    expect(document.activeElement).toBe(anchor);
    key(anchor, "Escape");
    expect(closed.count).toBe(1);
    expect(beneath).not.toHaveBeenCalled();
  });

  it("escape_in_the_popup_closes_it_and_gives_the_focus_back_to_the_anchor", async () => {
    const { anchor, closed, popup } = open();
    await tick();
    const field = document.querySelector<HTMLInputElement>(".field");
    expect(document.activeElement).toBe(field);
    key(field!, "Escape");
    expect(closed.count).toBe(1);
    await unmountTest(popup);
    expect(document.activeElement).toBe(anchor);
  });

  it("the_autofocus_element_takes_the_focus_before_the_first_control", async () => {
    const marked = createRawSnippet(() => ({ render: () => `<div><input class="field" /><button type="button" data-autofocus>One</button></div>` }));
    open({ children: marked });
    await tick();
    expect(document.activeElement?.hasAttribute("data-autofocus")).toBe(true);
  });

  it.each(["Tab", "Unidentified"])("tab_goes_round_in_it: Shift+Tab as %s", async (backwards) => {
    // In a dialog, the next element behind it would take the focus, and Escape then close the dialog.
    open();
    await tick();
    const [field, one] = [document.querySelector<HTMLElement>(".field")!, document.querySelector<HTMLElement>(".one")!];
    const tab = (target: Element, shiftKey = false) => target.dispatchEvent(new KeyboardEvent("keydown", { key: shiftKey ? backwards : "Tab", code: "Tab", shiftKey, bubbles: true, cancelable: true }));
    one.focus();
    tab(one);
    expect(document.activeElement).toBe(field);
    tab(field, true);
    expect(document.activeElement).toBe(one);
  });

  it("tab_leaves_a_popup_beside_which_the_window_stays_usable", async () => {
    open({ outside: ".menu" });
    await tick();
    const one = document.querySelector<HTMLElement>(".one")!;
    one.focus();
    one.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(one);
  });

  it("a_press_beside_it_closes_it", () => {
    const { closed } = open();
    document.querySelector<HTMLElement>(".back")?.click();
    expect(closed.count).toBe(1);
  });

  it("a_press_on_the_menu_beside_it_keeps_it_open", () => {
    const menu = document.createElement("div");
    menu.className = "menu-pop";
    const item = document.createElement("button");
    menu.append(item);
    document.body.append(menu);
    const { closed } = open({ outside: ".menu-pop" });
    // No backdrop: the menu beside it stays usable.
    expect(document.querySelector(".back")).toBeNull();
    item.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    panel()?.querySelector(".one")?.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(closed.count).toBe(0);
    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(closed.count).toBe(1);
  });

  it("it_stays_in_the_window_with_its_measured_size", () => {
    // The window of jsdom: 1024 × 768; the anchor in its bottom right corner, the panel 300 × 200.
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const rect = this.getAttribute("role") === "dialog" ? [0, 0, 300, 200] : [1000, 740, 1020, 758];
      const [left, top, right, bottom] = rect;
      return { left, top, right, bottom, width: right - left, height: bottom - top, x: left, y: top, toJSON: () => ({}) } as DOMRect;
    });
    open({ width: { min: 240, max: 400 } });
    const style = panel()!.style;
    expect(style.left).toBe(`${1024 - 8 - 300}px`);
    expect(style.top).toBe(`${740 - 4 - 200}px`);
    expect([style.minWidth, style.maxWidth]).toEqual(["240px", "400px"]);
    expect(style.visibility).toBe("");
  });

  it("a_panel_growing_keeps_its_side_of_the_anchor", () => {
    // The anchor low in the window: the small panel fits below, the grown one would not.
    let height = 100;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const rect = this.getAttribute("role") === "dialog" ? [0, 0, 300, height] : [100, 500, 160, 518];
      const [left, top, right, bottom] = rect;
      return { left, top, right, bottom, width: right - left, height: bottom - top, x: left, y: top, toJSON: () => ({}) } as DOMRect;
    });
    let grew = () => {};
    vi.stubGlobal("ResizeObserver", class {
      constructor(callback: () => void) {
        grew = callback;
      }
      observe() {}
      disconnect() {}
    });
    open();
    expect(panel()!.style.top).toBe("522px");
    height = 300;
    grew();
    flushSync();
    // Still below, as high as the room there: the rest scrolls.
    expect(panel()!.style.top).toBe("522px");
    expect(panel()!.style.maxHeight).toBe(`${768 - 8 - 522}px`);
  });

  it("it_goes_with_an_anchor_that_moves", async () => {
    let top = 100;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return this.getAttribute("role") === "dialog" ? new DOMRect(0, 0, 300, 100) : new DOMRect(100, top, 60, 18);
    });
    const { anchor } = open();
    expect(panel()!.style.top).toBe("122px");
    top = 126;
    await until(() => panel()!.style.top === "148px");
    // Gone, there is nothing to follow.
    top = 300;
    anchor.remove();
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    expect(panel()!.style.top).toBe("148px");
  });

  it("escape_closes_only_the_popup_opened_last", () => {
    const first = open({ focus: false });
    const second = open({ focus: false });
    // The focus nowhere: either popup could take the key.
    (document.activeElement as HTMLElement).blur();
    key(document.body, "Escape");
    expect([first.closed.count, second.closed.count]).toEqual([0, 1]);
  });

  it("escape_closes_a_popup_within_another_before_the_outer_one", () => {
    const anchor = document.createElement("button");
    document.body.append(anchor);
    const closed: string[] = [];
    mountTest(NestedPopups, { target: document.body, props: { anchor, closed } });
    flushSync();
    key(document.body, "Escape");
    expect(closed).toEqual(["inner"]);
  });

  it("the_focus_goes_back_also_when_the_panel_saw_it_leave_to_nowhere", async () => {
    const { anchor, popup } = open();
    await tick();
    // Removing the focused panel, or the window losing the focus, ends its focus without a next element.
    document.querySelector(".field")!.dispatchEvent(new FocusEvent("focusout", { bubbles: true, relatedTarget: null }));
    await unmountTest(popup);
    expect(document.activeElement).toBe(anchor);
  });

  it("an_anchor_gone_with_its_row_takes_no_focus", async () => {
    const { anchor, popup } = open();
    await tick();
    anchor.remove();
    await expect(unmountTest(popup)).resolves.toBeUndefined();
    expect(document.activeElement).not.toBe(anchor);
  });

  it("pick_popups_lie_above_dialogs_and_below_context_popups_and_menus", () => {
    open();
    expect(document.querySelector<HTMLElement>(".anchored")?.style.zIndex).toBe("var(--z-pick)");
    const tokens = fs.readFileSync("src/lib/theme/tokens.css", "utf8");
    const layer = (name: string) => Number(tokens.match(new RegExp(`--z-${name}:\\s*(\\d+);`))?.[1]);
    expect(layer("pick")).toBeGreaterThan(layer("dialog"));
    expect(layer("menu")).toBeGreaterThan(layer("context"));
    expect(layer("context")).toBeGreaterThan(layer("pick"));
  });
});
