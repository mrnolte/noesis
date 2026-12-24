import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import SegmentToggle from "../shell/SegmentToggle.svelte";
import { motion } from "../shell/tabbar";
import { applyMotion } from "./motion.svelte";

/** The part of Node's `fs` this test needs; the UI has no Node types. */
interface Fs {
  globSync(pattern: string): string[];
  readFileSync(path: string, encoding: "utf8"): string;
}
const fs = (globalThis as unknown as { process: { getBuiltinModule(id: string): unknown } }).process.getBuiltinModule("node:fs") as Fs;

const canAnimate = Object.getOwnPropertyDescriptor(Element.prototype, "animate");

/** Elements can animate (jsdom's cannot), and the system asks for reduced motion or not. */
function system(reduce: boolean) {
  Object.defineProperty(Element.prototype, "animate", { configurable: true, value: () => ({}) });
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: reduce && query.includes("reduce"), media: query }));
}

afterEach(() => {
  if (canAnimate) Object.defineProperty(Element.prototype, "animate", canAnimate);
  else delete (Element.prototype as Partial<Element>).animate;
  vi.unstubAllGlobals();
  applyMotion(true);
});

/** The rules `selector { body }` in `css`, which has no nested blocks, each selector of a list on its own. */
function rules(css: string): string[] {
  return [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].flatMap(([, selectors, body]) =>
    selectors.split(",").map((selector) => `${selector.trim()} {${body.replace(/\s+/g, " ")}}`),
  );
}

describe("animations", () => {
  it("animations_off_work_as_reduced_motion", () => {
    system(false);
    applyMotion(true);
    expect(motion()).toBeGreaterThan(0);
    expect(document.documentElement.dataset.motion).toBeUndefined();
    applyMotion(false);
    expect(motion()).toBe(0);
    expect(document.documentElement.dataset.motion).toBe("off");
    applyMotion(true);
    expect(motion()).toBeGreaterThan(0);
  });

  it("the_system_decides_whatever_the_setting_says", () => {
    system(true);
    for (const animations of [true, false]) {
      applyMotion(animations);
      expect(motion()).toBe(0);
    }
  });

  it("what_shows_already_follows_the_setting", () => {
    system(false);
    const component = mount(SegmentToggle, {
      target: document.body,
      props: { label: "View", options: [{ value: "a", icon: "", label: "A", title: "A" }], value: "a", onchange: () => {} },
    });
    const still = () => document.querySelector(".slide")?.classList.contains("still");
    expect(still()).toBe(false);
    applyMotion(false);
    flushSync();
    expect(still()).toBe(true);
    applyMotion(true);
    flushSync();
    expect(still()).toBe(false);
    void unmount(component);
  });

  it("every_style_for_reduced_motion_holds_for_the_setting_too", () => {
    const media = /@media \(prefers-reduced-motion: reduce\) \{((?:[^{}]*\{[^{}]*\})*)\s*\}/g;
    const missing: string[] = [];
    let found = 0;
    for (const path of fs.globSync("src/**/*.{svelte,css}")) {
      const text = fs.readFileSync(path, "utf8").replaceAll("\r\n", "\n").replace(/\/\*[\s\S]*?\*\//g, "");
      const blocks = [...text.matchAll(media)];
      expect(blocks.length, `${path}: every block is read`).toBe(text.split("prefers-reduced-motion").length - 1);
      const outside = rules(text.replace(media, "")).map((rule) => rule.replace(/^:global\((.*?\])\)/, "$1"));
      for (const rule of blocks.flatMap(([, css]) => rules(css))) {
        found += 1;
        if (!outside.includes(`:root[data-motion="off"] ${rule}`)) missing.push(`${path}: ${rule}`);
      }
    }
    expect(missing).toEqual([]);
    expect(found).toBeGreaterThan(0);
  });
});
