// The app ended and started again: the windows, the groups and their tabs are as they were left.

import { cpSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
import { type App, appProcesses, startApp } from "../support/app";
import { leaveFocusMode, openEntity, openFromProject } from "../support/project";
import { byLabel, choose, clickLast, switchTo, switchToShowing, until, windowsOf } from "../support/ui";

const TABS = '[role="tablist"][aria-label="Tabs"]';

/** The titles of the tabs of each group of the window. */
const groups = (b: WebdriverIO.Browser) =>
  b.execute((tabs: string) => [...document.querySelectorAll(tabs)].map((group) => [...group.querySelectorAll('[role="tab"]')].map((tab) => tab.textContent?.trim())), TABS);

test("a_restart_brings_back_windows_groups_and_tabs", { timeout: 180_000 }, async () => {
  const kept = mkdtempSync(join(tmpdir(), "noesis-ui-kept-"));
  const dir = join(kept, "run");
  const left = join(kept, "left");
  let app: App | undefined;
  try {
    app = await startApp({ project: "acme-mfg", dir });
    let b = app.browser;
    await switchTo(b, "main");
    await openFromProject(b, "glossary.md");
    await leaveFocusMode(b);
    await (await byLabel(b, "Tab Actions")).click();
    await choose(b, "tab.moveToNewWindow");
    await until(b, async () => (await windowsOf(b, "editor")).length === 1, "the window of the tab", 15_000);
    await switchTo(b, "main");
    await openFromProject(b, "mfg.ttl");
    await openEntity(b, "Classes", "Machine", "Maschine");
    await (await byLabel(b, "Tab Actions")).click();
    await choose(b, "tab.splitRight");
    await until(b, async () => (await groups(b)).length === 2, "two groups", 15_000);
    const before = await groups(b);
    expect(before).toHaveLength(2);

    // The window tells the app once a second what it shows.
    await b.pause(2_500);
    const ended = app;
    await clickLast(b, await (await byLabel(b, "Close Window")).getElement());
    await expect.poll(() => appProcesses(ended), { timeout: 20_000, interval: 500 }).toEqual([]);
    cpSync(dir, left, { recursive: true });
    await app.close();
    app = undefined;

    app = await startApp({ project: "acme-mfg", dir, again: left });
    b = app.browser;
    await switchTo(b, "main");
    await expect.poll(() => groups(b), { timeout: 30_000, interval: 500 }).toEqual(before);
    await until(b, async () => (await windowsOf(b, "editor")).length === 1, "the window of the tab", 15_000);
    await switchToShowing(b, "editor", ".cm-content");
    await until(b, () => b.execute(() => document.querySelector(".cm-content")?.textContent?.includes("Glossary") ?? false), "the text of the tab", 15_000);
  } finally {
    await app?.close();
    rmSync(kept, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});
