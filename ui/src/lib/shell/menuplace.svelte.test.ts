// Where a menu stays while its entries and the window change.

import { flushSync, tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanUp, mountTest } from "../../test/helpers";
import type { MenuEntry } from "./menu";
import MenuList from "./MenuList.svelte";

const ROW = 30;
const WIDTH = 200;

/** jsdom lays nothing out: a menu is `WIDTH` wide and `ROW` high per entry. */
beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const height = this.matches(".menu-pop") ? this.querySelectorAll(":scope > button").length * ROW : 0;
    return { x: 0, y: 0, left: 0, top: 0, right: WIDTH, bottom: height, width: WIDTH, height, toJSON: () => ({}) } as DOMRect;
  });
  resize(1000, 800);
});
afterEach(async () => {
  await cleanUp();
  vi.restoreAllMocks();
});

function resize(width: number, height: number) {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  Object.defineProperty(window, "innerHeight", { configurable: true, value: height });
  window.dispatchEvent(new Event("resize"));
}

const entries = (n: number): MenuEntry[] => Array.from({ length: n }, (_, i) => ({ kind: "item", label: `Entry ${i}`, run: () => {} }));

async function settle() {
  flushSync();
  await tick();
  await tick();
  flushSync();
}

function place(): { left: number; top: number } {
  const menu = document.querySelector<HTMLElement>(".menu-pop");
  if (!menu) throw new Error("no menu");
  return { left: parseFloat(menu.style.left), top: parseFloat(menu.style.top) };
}

describe("place of a menu", () => {
  it("a_menu_whose_entries_grow_moves_up_to_stay_in_the_window", async () => {
    const props = $state({ entries: entries(2), left: 100, top: 700, label: "Menu", onclose: () => {} });
    mountTest(MenuList, { target: document.body, props });
    await settle();
    expect(place().top).toBe(700);
    props.entries = entries(6);
    await settle();
    expect(place().top).toBe(800 - 4 - 6 * ROW);
  });

  it("a_menu_follows_a_window_that_gets_smaller", async () => {
    mountTest(MenuList, { target: document.body, props: { entries: entries(2), left: 700, top: 100, label: "Menu", onclose: () => {} } });
    await settle();
    expect(place().left).toBe(700);
    resize(800, 800);
    await settle();
    expect(place().left).toBe(800 - 4 - WIDTH);
  });
});
