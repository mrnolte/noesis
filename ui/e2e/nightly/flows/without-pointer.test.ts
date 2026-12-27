// A whole piece of work with the keyboard alone: a project opened from the welcome window, an entity found, changed and
// saved, the change taken back, and the project closed.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { withApp } from "../../support/app";
import { idle, Key, shortcut, switchTo, type, until, windowsOf } from "../../support/ui";

type Browser = WebdriverIO.Browser;

/** The label of what has the focus; of a row of a view that of the group in it. */
const focused = (b: Browser) =>
  b.execute(() => {
    const at = document.activeElement;
    return at?.getAttribute("aria-label") ?? at?.querySelector('[role="group"]')?.getAttribute("aria-label") ?? "";
  });

/** Presses `key` until what has the focus is labelled `label`; fails after `most` presses. */
async function press(b: Browser, key: string[], label: string, most = 60) {
  const seen: string[] = [];
  for (let i = 0; i <= most; i++) {
    seen.push(await focused(b));
    if (seen[i] === label) return;
    await shortcut(b, key);
  }
  throw new Error(`the keyboard does not reach "${label}"; it was at ${[...new Set(seen)].join(", ")}`);
}

/** Presses Down until the entry of the action `id` has the focus. */
async function toEntry(b: Browser, id: string) {
  const there = () => b.execute((id: string) => document.activeElement?.getAttribute("data-action") === id, id);
  for (let i = 0; i < 30 && !(await there()); i++) await shortcut(b, [Key.Down]);
  expect(await there(), `the entry ${id} has the focus`).toBe(true);
}

test("a_project_is_opened_changed_saved_and_closed_without_a_pointer", async () => {
  await withApp({ project: null, recent: "acme-mfg" }, async (app) => {
    const b = app.browser;
    const file = join(app.recent!, "ontologies", "mfg.ttl");
    const before = readFileSync(file, "utf8");

    // The first recent project that can be opened.
    await switchTo(b, "welcome");
    await b.$('[role="list"] [role="listitem"]').waitForDisplayed({ timeout: 10_000 });
    await until(b, () => b.execute(() => document.activeElement?.matches("input") ?? false), "the search has the focus");
    await type(b, "recent");
    await shortcut(b, [Key.Enter]);
    await switchTo(b, "main", { ms: 60_000 });
    await b.$('[role="tree"][aria-label="Project"]').waitForDisplayed({ timeout: 60_000 });
    await idle(b);
    await b.execute(() => {
      const page = window as unknown as { pressed: string[] };
      page.pressed = [];
      for (const kind of ["pointerdown", "mousedown", "touchstart"]) window.addEventListener(kind, () => page.pressed.push(kind), true);
    });

    // The class, found in its tool window.
    await press(b, [Key.Tab], "Entities");
    await shortcut(b, [Key.Ctrl, "f"]);
    await until(b, async () => (await focused(b)) === "Filter Entities", "the filter has the focus");
    await type(b, "Machine");
    await until(b, () => b.execute(() => [...document.querySelectorAll('[role="tree"][aria-label="Entities"] [role="treeitem"]')].some((row) => row.textContent?.includes("Maschine"))), "the class is found");
    // Down leads from the filter into the tree.
    const chosen = () => b.execute(() => document.querySelector('[role="tree"][aria-label="Entities"] [aria-selected="true"]')?.textContent?.trim() ?? "");
    for (let i = 0; i < 3 && !/Maschine$/.test(await chosen()); i++) await shortcut(b, [Key.Down]);
    await shortcut(b, [Key.Enter]);
    await b.$('.editor [role="tree"][aria-label="Maschine"]').waitForDisplayed({ timeout: 10_000, timeoutMsg: "Enter does not open the class" });

    // Its label.
    const inView = () => b.execute(() => document.activeElement?.closest('.editor [role="tree"][aria-label="Maschine"]') !== null);
    for (let i = 0; i < 60 && !(await inView()); i++) await shortcut(b, [Key.Tab]);
    await press(b, [Key.Down], "rdfs:label machine");
    await shortcut(b, [Key.Enter]);
    await until(b, async () => (await focused(b)) === "Annotation Value", "the value has the focus");
    await shortcut(b, [Key.Ctrl, "a"]);
    await type(b, "machine by keys");
    await shortcut(b, [Key.Enter]);
    await until(b, async () => (await focused(b)) === "rdfs:label machine by keys", "the changed row has the focus");
    await shortcut(b, [Key.Ctrl, "s"]);
    await until(b, () => readFileSync(file, "utf8").includes('"machine by keys"@en'), "the label is saved", 15_000);

    // Undo, and the file is as before.
    await shortcut(b, [Key.Ctrl, "z"]);
    await b.$('.editor [role="group"][aria-label="rdfs:label machine"]').waitForExist({ timeout: 10_000, timeoutMsg: "the label is not back" });
    await shortcut(b, [Key.Ctrl, "s"]);
    await until(b, () => readFileSync(file, "utf8") === before, "the file is as before", 15_000);

    // Closed over the main menu.
    await press(b, [Key.Tab], "Main Menu", 120);
    await shortcut(b, [Key.Enter]);
    await until(b, () => b.execute(() => document.activeElement?.closest('[role="menu"]') !== null), "the menu has the focus");
    await shortcut(b, [Key.Right]);
    await toEntry(b, "file.closeProject");
    expect(await b.execute(() => (window as unknown as { pressed: string[] }).pressed)).toEqual([]);
    await shortcut(b, [Key.Enter]);
    await switchTo(b, "welcome", { ms: 20_000 });
    await until(b, async () => (await windowsOf(b, "main")).length === 0, "the project window goes", 10_000);
  });
});
