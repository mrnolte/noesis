// Flow „Problem per Quickfix beheben“: F2 pins the problem popup
// and applies a fix; a fix with a preview from the Problems tool window; each problem leaves the Problems tool window.

import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { openFromProject, toolButton, treeRow } from "../support/project";
import { byText, chooseIn, contextMenu, dialogButton, Key, shortcut, switchTo, textOf, until } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

const PROBLEM = '[role="tree"][aria-label="Problems"] [role="treeitem"]';
const NO_LANGUAGE = "Text without language tag in comment";
const NO_INVERSE = "controls has no inverse";

// The list is long and draws only the rows in sight: the tool window's filter (Ctrl+F) narrows it to `text` first.
const problemRow = (b: WebdriverIO.Browser, filter: string, text: string) => treeRow(b, "Problems", filter, text);
const gone = (b: WebdriverIO.Browser, text: string) =>
  until(b, async () => !(await b.$$(PROBLEM).map((row) => textOf(row))).some((shown) => shown.includes(text)), `"${text}" is gone from Problems`);

test("flow_quickfix", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg.ttl");
  // The Problems tool window follows the foreground tab (W): the ten problems of the header of mfg.ttl.
  await (await toolButton(b, "Problems", "Automatically Filter by the Foreground Tabs")).click();
  await byText(b, PROBLEM, NO_LANGUAGE);

  // F2 walks the counted problems of the view: the comment without a language tag; its popup offers „Tag as @en“,
  // F2 has already pinned the popup; its button applies the fix.
  const fix = async () => byText(b, "button.fix", "Tag as @en", 2_000).catch(() => null);
  // The keyboard goes back to the view (its tab) from the filter of the tool window.
  await (await byText(b, '[role="tab"]', "mfg")).click();
  let found = null;
  for (let i = 0; i < 4 && !found; i++) {
    await shortcut(b, [Key.F2]);
    found = await fix();
  }
  expect(found, "the fix for the missing language tag").not.toBeNull();
  await (await byText(b, "button.fix", "Tag as @en")).click();
  await gone(b, NO_LANGUAGE);

  // „Create Inverse …“ adds several axioms: the preview shows first, Apply runs it. The missing inverse is a
  // problem of an entity, not of the ontology header in the foreground: all problems again, narrowed by the filter.
  await (await toolButton(b, "Problems", "Automatically Filter by the Foreground Tabs")).click();
  await contextMenu(b, await problemRow(b, "controls", NO_INVERSE));
  await chooseIn(b, "problem.fixes", "Create Inverse");
  const dialog = b.$('[role="dialog"]');
  await dialog.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no preview dialog" });
  await (await dialogButton(b, "Apply")).click();
  await until(b, async () => !(await dialog.isExisting()), "preview closed");
  await gone(b, NO_INVERSE);
});
