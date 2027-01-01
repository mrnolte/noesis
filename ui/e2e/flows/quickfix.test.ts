// Navigate from Problems and apply fixes with and without a preview.

import { appendFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { openFromProject, toolButton, treeRow } from "../support/project";
import { byText, choose, chooseIn, contextMenu, dialogButton, idle, Key, shortcut, switchTo, textOf, until } from "../support/ui";

let app: App;
beforeEach(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterEach(async () => {
  await app?.close();
});

const PROBLEM = '[role="tree"][aria-label="Problems"] [role="treeitem"]';
const NO_LANGUAGE = "Text without language tag in rdfs:comment";
const NO_INVERSE = "controls has no inverse";

// The list is long and draws only the rows in sight: the tool window's filter (Ctrl+F) narrows it to `text` first.
const problemRow = (b: WebdriverIO.Browser, filter: string, text: string) => treeRow(b, "Problems", filter, text);
/** Escape, and no popup of a problem left that a later step could take for its own. */
async function unpinned(b: WebdriverIO.Browser) {
  await shortcut(b, [Key.Escape]);
  await until(b, async () => !(await b.$(".pinned").isExisting()), "no pinned popup", 10_000);
}
const gone = (b: WebdriverIO.Browser, text: string) =>
  until(b, async () => !(await b.$$(PROBLEM).map((row) => textOf(row))).some((shown) => shown.includes(text)), `"${text}" is gone from Problems`);

test("a_double_click_on_a_problem_pins_its_fixes_at_the_place", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg.ttl");
  const foreground = await toolButton(b, "Problems", "Filter by the Foreground Tabs");
  await foreground.click();
  await (await byText(b, PROBLEM, NO_LANGUAGE)).doubleClick();
  await byText(b, ".pinned", NO_LANGUAGE);
  // Resting on a fix shows what it changes beside the popup.
  await (await byText(b, "button.fix", "Tag as @en")).moveTo();
  await b.$("[data-beside]").waitForDisplayed({ timeout: 10_000, timeoutMsg: "no preview of the fix" });
  expect(await textOf(await b.$("[data-beside]").getElement())).toContain("@en");
});

test("flow_quickfix", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg.ttl");
  // The Problems tool window follows the foreground tab (W): the ten problems of the header of mfg.ttl.
  await (await toolButton(b, "Problems", "Filter by the Foreground Tabs")).click();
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
  await (await toolButton(b, "Problems", "Filter by the Foreground Tabs")).click();
  await contextMenu(b, await problemRow(b, "controls", NO_INVERSE));
  await chooseIn(b, "problem.fixes", "Create Inverse");
  const dialog = b.$('[role="dialog"]');
  await dialog.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no preview dialog" });
  await (await dialogButton(b, "Apply")).click();
  await until(b, async () => !(await dialog.isExisting()), "preview closed");
  await gone(b, NO_INVERSE);
});

test("alt_enter_after_f2_shows_the_fix_and_runs_none", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg.ttl");
  await (await toolButton(b, "Problems", "Filter by the Foreground Tabs")).click();
  await byText(b, PROBLEM, NO_LANGUAGE);
  await (await byText(b, '[role="tab"]', "mfg")).click();
  let found = null;
  for (let i = 0; i < 4 && !found; i++) {
    await shortcut(b, [Key.F2]);
    found = await byText(b, "button.fix", "Tag as @en", 2_000).catch(() => null);
  }
  expect(found, "the fix for the missing language tag").not.toBeNull();
  await until(b, () => b.execute(() => document.activeElement?.closest(".gpop") != null), "the focus in the popup");
  const file = join(app.project!, "ontologies/mfg.ttl");
  const before = readFileSync(file, "utf8");
  await shortcut(b, [Key.Alt, Key.Enter]);
  await b.$("[data-beside]").waitForDisplayed({ timeout: 10_000, timeoutMsg: "no preview of the fix" });
  expect(await textOf(await b.$("[data-beside]").getElement())).toContain("@en");
  // Nothing ran: the popup and the problem are there, and there is nothing to save.
  expect(await b.$(".pinned button.fix").isExisting()).toBe(true);
  await shortcut(b, [Key.Ctrl, "s"]);
  await idle(b);
  expect(readFileSync(file, "utf8")).toBe(before);
  await byText(b, PROBLEM, NO_LANGUAGE);
  // Enter alone runs the one shown.
  await shortcut(b, [Key.Enter]);
  await gone(b, NO_LANGUAGE);
});

test("the_menu_and_the_bulb_of_a_problem_lead_to_its_source_its_rule_and_its_fixes", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const NO_DOMAIN = "controls has no domain";
  // The place in the text, though a row of a view stands for it too.
  await contextMenu(b, await problemRow(b, "controls", NO_DOMAIN));
  await choose(b, "problem.goToSource");
  await until(b, () => b.execute(() => !!document.querySelector(".cm-activeLine")?.textContent?.includes(":controls")), "the caret at controls in the source");
  // The bulb of its line shows the fixes.
  const inText = b.$(".cm-lineNumbers .fix-bulb");
  await inText.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no bulb at the line" });
  await unpinned(b);
  await inText.click();
  await byText(b, ".pinned button.fix", "Add Domain");
  await unpinned(b);
  await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
  await until(b, async () => !(await b.$(".cm-content").isExisting()), "the view again");

  // The bulb of the selected problem opens its menu; its rule is configured below it, one step to undo.
  await (await problemRow(b, "controls", NO_DOMAIN)).click();
  await b.$('[data-tool="problems"] .sel .fix-bulb').click();
  await choose(b, "problem.configureRule", "problem.suppressHere");
  await gone(b, NO_DOMAIN);
  await (await byText(b, '[role="tab"]', "mfg")).click();
  await shortcut(b, [Key.Ctrl, "z"]);
  await problemRow(b, "controls", NO_DOMAIN);

  // The bulb of the row in focus in a view, which takes the keyboard back from the filter.
  await (await byText(b, '[role="tab"]', "mfg")).click();
  await shortcut(b, [Key.F2]);
  await b.$(".pinned").waitForDisplayed({ timeout: 10_000 });
  await unpinned(b);
  const inView = b.$(".cell.focused > .fix-bulb");
  await inView.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no bulb at the row" });
  await inView.click();
  await b.$(".pinned button.fix").waitForDisplayed({ timeout: 10_000 });
  await unpinned(b);
});

test("a_double_click_on_a_broken_statement_selects_it_in_the_source", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const broken = ":Broken rdf:type rdf:type rdf:type ; .";
  appendFileSync(join(app.project!, "ontologies/mfg-de.ttl"), `\n${broken}\n`);
  await (await problemRow(b, "Syntax error", "Syntax error")).doubleClick();
  await byText(b, ".pinned", "Syntax error");
  await shortcut(b, [Key.Escape]);
  await b.execute(() => document.querySelector<HTMLElement>(".cm-content")?.focus());
  await until(b, () => b.execute(() => {
    const marked = document.querySelector(".cm-broken");
    return !!marked?.textContent && document.getSelection()?.toString() === marked.textContent;
  }), "the marked token selected in the editor", 3000);
});
