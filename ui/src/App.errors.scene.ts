// The project window reports no error of its own while it shows and changes: the keyboard focus inside a part that
// goes in the middle of an update (the browser reports the focus leaving while the page is being changed), and the
// window changing its size (items a measurement brings in must not be measured in the same pass, or ResizeObserver
// reports a loop).

import { expect, test } from "vitest";
import { page } from "vitest/browser";
import { flushSync } from "svelte";
import App from "./App.svelte";
import { coreMock, mockApp, mounted, settled, until } from "./lib/scene";

/** The errors the page reports while `run` runs: uncaught ones and those Svelte logs. */
async function errorsDuring(run: () => Promise<void>): Promise<string[]> {
  const errors: string[] = [];
  const onerror = (event: ErrorEvent) => errors.push(String(event.message));
  const rejected = (event: PromiseRejectionEvent) => errors.push(String(event.reason));
  const logged = console.error;
  console.error = (...args: unknown[]) => {
    errors.push(args.map(String).join(" "));
    logged(...args);
  };
  window.addEventListener("error", onerror);
  window.addEventListener("unhandledrejection", rejected);
  try {
    await run();
  } finally {
    window.removeEventListener("error", onerror);
    window.removeEventListener("unhandledrejection", rejected);
    console.error = logged;
  }
  return errors;
}

test("hiding_a_focused_tool_window_logs_no_state_error", async () => {
  mockApp("dark", coreMock);
  await mounted(App, {}, async () => {
    const tree = () => document.querySelector<HTMLElement>('[role="tree"][aria-label="Entities"]');
    await until(() => (tree()?.querySelectorAll('[role="treeitem"]').length ?? 0) > 1, "the entity tree");
    await settled();
    const errors = await errorsDuring(async () => {
      tree()?.focus();
      await settled();
      expect(tree()?.contains(document.activeElement), "the focus is in the tool window").toBe(true);
      // Hidden with the focus inside: its content leaves the page during the update.
      const stripe = document.querySelector<HTMLButtonElement>('button[aria-label^="Entities"]');
      stripe?.click();
      flushSync();
      await settled();
      await until(() => tree() === null || tree()?.offsetParent === null, "the tool window hidden");
      await settled();
    });
    expect(errors.filter((e) => /state_unsafe_mutation|ResizeObserver/.test(e))).toEqual([]);
  });
});

/** The layout of a window kept with the Language tool window open at the bottom right and the window minimized. */
const LANGUAGE_BOTTOM_RIGHT = {
  tools: {
    entities: { slot: "lt", mode: "pinned", visible: false },
    objectProperties: { slot: "lt", mode: "pinned", visible: true },
    language: { slot: "br", mode: "pinned", visible: true },
    problems: { slot: "bl", mode: "pinned", visible: false },
    project: { slot: "lb", mode: "pinned", visible: false },
  },
  sizes: { bottom: 476, bottomSplit: 0.73, left: 376, leftSplit: 0.5, right: 619, rightSplit: 0.5 },
  floats: {},
  window_at: {},
  restoring: null,
  order: ["problems", "entities", "objectProperties", "project", "language"],
};

test("window_opening_tiny_then_large_has_no_resize_loop", async () => {
  await page.viewport(320, 240);
  mockApp("dark", (cmd, args) => (cmd === "workspace_state" ? { part: { layout: LANGUAGE_BOTTOM_RIGHT }, notice: null } : coreMock(cmd, args)));
  const errors = await errorsDuring(async () => {
    await mounted(App, {}, async () => {
      await until(() => document.querySelector('section[aria-label="Language"]') !== null, "the Language tool window");
      await page.viewport(1920, 1040);
      await settled();
      await page.viewport(320, 240);
      await settled();
      await page.viewport(1280, 800);
      await settled();
    });
  });
  expect(errors.filter((e) => /ResizeObserver|state_unsafe_mutation/.test(e))).toEqual([]);
});
