import { describe, expect, it } from "vitest";

/** The part of Node's `fs` this test needs; the UI has no Node types. */
interface Fs {
  globSync(pattern: string): string[];
  readFileSync(path: string, encoding: "utf8"): string;
}
const fs = (globalThis as unknown as { process: { getBuiltinModule(id: string): unknown } }).process.getBuiltinModule("node:fs") as Fs;

// Every style sheet and component of the UI, as text (Vitest leaves CSS imports empty).
const sources = Object.fromEntries(fs.globSync("src/**/*.{svelte,css}").map((path) => [path.replaceAll("\\", "/"), fs.readFileSync(path, "utf8")]));

describe("overscroll", () => {
  it("no_overscroll_on_scroll_containers", () => {
    const tokens = Object.entries(sources).find(([path]) => path.endsWith("theme/tokens.css"))?.[1] ?? "";
    expect(tokens).toMatch(/html,\s*body\s*\{[^}]*overscroll-behavior:\s*none/);
    expect(tokens).toMatch(/\.cm-scroller\s*\{[^}]*overscroll-behavior:\s*none/);
    expect(Object.keys(sources).length).toBeGreaterThan(20);
    const missing: string[] = [];
    for (const [path, text] of Object.entries(sources)) {
      // Each rule that lets its element scroll keeps the scrolling inside, without stretching.
      for (const rule of text.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
        const body = rule[2];
        if (/overflow(-[xy])?:\s*(auto|scroll)/.test(body) && !/overscroll-behavior:\s*none/.test(body)) {
          missing.push(`${path}: ${rule[1].trim()}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });
});
