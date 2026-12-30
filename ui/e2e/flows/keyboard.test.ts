// The source text and text files with the keyboard alone: into the text and out of it, typing, a syntax error, problems
// and their fixes, saving, and a text that is read-only.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { openFromProject } from "../support/project";
import { byText, checked, idle, Key, mainMenu, shortcut, switchTo, textOf, type, until } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg", settings: "[save]\non_focus_loss = false\n" });
  await switchTo(app.browser, "main");
});
afterAll(async () => {
  await app?.close();
});

type Browser = WebdriverIO.Browser;

/** The problems of a pinned popup. */
const POPUP = '.pinned[aria-label="Problems"]';

const text = (path: string) => readFileSync(join(app.project!, path), "utf8");
const inText = (b: Browser) => b.execute(() => document.activeElement?.matches(".cm-content") ?? false);

/** The text showing; those of the tabs behind it stay in the page. */
async function content(b: Browser): Promise<WebdriverIO.Element> {
  let found: WebdriverIO.Element | null = null;
  await until(b, async () => {
    for (const element of await b.$$(".cm-content").getElements()) if (await element.isDisplayed()) found = element;
    return found !== null;
  }, "a text", 10_000);
  return found as unknown as WebdriverIO.Element;
}
const shown = async (b: Browser) => textOf(await content(b));

/** Presses `keys` until the caret is in the text, or no longer is; fails after a round through the window. */
async function step(b: Browser, keys: string[], into: boolean) {
  for (let i = 0; i < 80; i++) {
    await shortcut(b, keys);
    if ((await inText(b)) === into) return;
  }
  throw new Error(`the keyboard does not come ${into ? "into" : "out of"} the text`);
}

/** The source text of the ontology in `file`, with the caret in it. */
async function sourceOf(b: Browser, file: string, tab: string) {
  await openFromProject(b, file);
  await (await byText(b, '[role="tab"]', tab)).click();
  await idle(b);
  const sources = await b.$$(".src").map((element) => element.isDisplayed());
  if (!sources.includes(true)) await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
  await content(b);
  if (!(await inText(b))) await step(b, [Key.Tab], true);
}

test("source_text_is_typed_undone_and_saved_with_the_keyboard", async () => {
  const b = app.browser;
  const before = text("ontologies/mfg-de.ttl");
  await sourceOf(b, "mfg-de.ttl", "mfg-de");
  await shortcut(b, [Key.Ctrl, Key.End]);
  const untyped = await shown(b);
  await type(b, "# typed");
  await shortcut(b, [Key.Ctrl, "s"]);
  await until(b, async () => text("ontologies/mfg-de.ttl").includes("# typed"), "the comment in the file", 10_000);
  // One step or several: a pause between two keys begins another.
  for (let now = await shown(b); now !== untyped; ) {
    const last = now;
    await shortcut(b, [Key.Ctrl, "z"]);
    await until(b, async () => (now = await shown(b)) !== last, "a step taken back");
  }
  await shortcut(b, [Key.Ctrl, "s"]);
  await until(b, async () => text("ontologies/mfg-de.ttl") === before, "the file as before", 10_000);
  // Tab does not indent: it leads on, and Shift+Tab back.
  await shortcut(b, [Key.Tab]);
  expect(await inText(b)).toBe(false);
  await step(b, [Key.Shift, Key.Tab], true);
});

test("a_syntax_error_in_the_source_is_marked_until_it_is_repaired", async () => {
  const b = app.browser;
  await sourceOf(b, "mfg-de.ttl", "mfg-de");
  await shortcut(b, [Key.Ctrl, Key.End]);
  await type(b, "<https://w3id.org/acme/mfg-de> rdfs:comment .");
  await b.$(".cm-broken").waitForExist({ timeout: 10_000, timeoutMsg: "the syntax error is not marked" });
  expect(await shown(b)).toContain("rdfs:comment .");
  await shortcut(b, [Key.Left]);
  await type(b, '"repaired"@en ');
  await b.$(".cm-broken").waitForExist({ timeout: 10_000, reverse: true, timeoutMsg: "still marked after the repair" });
  expect(await shown(b)).toContain('rdfs:comment "repaired"@en .');
});

/** The fix „Tag as @en“ of the popup showing, if there is one. */
const tagFix = (b: Browser) => byText(b, "button.fix", "Tag as @en", 1_000).catch(() => null);

test("a_problem_of_the_source_has_the_popup_and_the_fixes_of_the_view", async () => {
  const b = app.browser;
  await sourceOf(b, "mfg.ttl", "mfg");
  await checked(b);
  await shortcut(b, [Key.Ctrl, Key.Home]);
  // The menu: the key of the action rests while the caret is in a text.
  for (let i = 0; i < 20 && !(await tagFix(b)); i++) await mainMenu(b, "Navigate", "nav.nextProblem");
  expect(await tagFix(b), "the fix for the missing language tag").not.toBeNull();
  await shortcut(b, [Key.Escape]);
  await until(b, async () => (await tagFix(b)) === null, "the popup closed");
  if (!(await inText(b))) await step(b, [Key.Tab], true);
  await shortcut(b, [Key.Alt, Key.Enter]);
  expect(await tagFix(b), "the fixes at the caret").not.toBeNull();
  await shortcut(b, [Key.Escape]);
  if (!(await inText(b))) await step(b, [Key.Tab], true);
  await shortcut(b, [Key.Alt, Key.Shift, Key.Enter]);
  await until(b, async () => /time uses `owl-time`\."@en ;/.test(await shown(b)), "the language tag in the text", 10_000);
});

test("f2_goes_to_the_next_problem_from_the_caret", async () => {
  const b = app.browser;
  await sourceOf(b, "mfg.ttl", "mfg");
  await checked(b);
  await shortcut(b, [Key.Ctrl, Key.Home]);
  await shortcut(b, [Key.F2]);
  await b.$(POPUP).waitForDisplayed({ timeout: 10_000, timeoutMsg: "no popup of a problem" });
});

test("the_popup_of_a_problem_gives_the_focus_back_to_the_text", async () => {
  const b = app.browser;
  await sourceOf(b, "mfg.ttl", "mfg");
  await checked(b);
  await shortcut(b, [Key.Ctrl, Key.Home]);
  await mainMenu(b, "Navigate", "nav.nextProblem");
  await b.$(POPUP).waitForDisplayed({ timeout: 10_000, timeoutMsg: "no popup of a problem" });
  await until(b, () => b.execute((popup) => document.activeElement?.matches(popup) ?? false, POPUP), "the focus in the popup");
  await shortcut(b, [Key.Escape]);
  await b.$(POPUP).waitForExist({ timeout: 10_000, reverse: true });
  await until(b, () => inText(b), "the caret in the text again", 3_000);
});

test("the_source_of_a_read_only_ontology_says_why_and_takes_no_key", async () => {
  const b = app.browser;
  const before = text("imports/bfo-core.owl");
  await openFromProject(b, "bfo-core.owl");
  await idle(b);
  await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
  const why = b.$(".src-bar");
  await why.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no reason why the text is read-only" });
  expect(await textOf(await why.getElement())).toContain("RDF/XML is read-only in the source view");
  const source = await content(b);
  expect(await source.getAttribute("contenteditable")).toBe("false");
  const read = await shown(b);
  await source.click();
  await type(b, "typed");
  expect(await shown(b)).toBe(read);
  expect(text("imports/bfo-core.owl")).toBe(before);
});

test("a_text_file_is_typed_and_saved_with_the_keyboard", async () => {
  const b = app.browser;
  await openFromProject(b, "glossary.md");
  await (await byText(b, '[role="tab"]', "glossary.md")).click();
  await content(b);
  if (!(await inText(b))) await step(b, [Key.Tab], true);
  await shortcut(b, [Key.Ctrl, Key.End]);
  await type(b, " typed");
  await shortcut(b, [Key.Ctrl, "s"]);
  await until(b, async () => text("docs/glossary.md").includes(" typed"), "the word in the file", 10_000);
  await shortcut(b, [Key.Tab]);
  expect(await inText(b)).toBe(false);
  await step(b, [Key.Shift, Key.Tab], true);
});
