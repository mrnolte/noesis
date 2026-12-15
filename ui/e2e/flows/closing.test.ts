// Closing with unsaved text in a project window and one of its editor windows („Exit“): with
// `windows.unsaved_on_close = "each_window"` every window asks about its own text, the editor window first; with
// `"project_window"` the project window asks once for both. „Cancel“ keeps every window with its text; the answers
// that save reach the files on disk before the app ends.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openFromProject } from "../support/project";
import { byLabel, byText, choose, dialogClosed, fileHolds, Key, mainMenu, shortcut, switchTo, switchToShowing, textOf, type, until, windowsOf } from "../support/ui";

const QUESTION = '[role="dialog"][aria-label$="Has Unsaved Changes"]';

/** Types `text` at the end of the text tab showing now. */
async function append(b: WebdriverIO.Browser, text: string) {
  const editor = b.$(".cm-content");
  await editor.waitForDisplayed({ timeout: 10_000 });
  await editor.click();
  await shortcut(b, [Key.Ctrl, Key.End]);
  await type(b, text);
  await until(b, async () => (await textOf(await editor.getElement())).includes(text), `typed ${text}`);
}

/** glossary.md with unsaved text in an editor window, safety-rules.md with unsaved text in the project window. */
async function twoWindowsWithText(app: App) {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "glossary.md");
  await leaveFocusMode(b);
  await append(b, " Editor window.");
  await (await byLabel(b, "Tab Actions")).click();
  await choose(b, "tab.moveToNewWindow");
  await switchToShowing(b, "editor", ".cm-content");
  await until(b, async () => (await textOf(await b.$(".cm-content").getElement())).includes(" Editor window."), "text moved along");
  await switchTo(b, "main");
  await openFromProject(b, "safety-rules.md");
  await append(b, " Project window.");
}

/** The question about unsaved changes in a window showing `page`, with its text. */
async function question(b: WebdriverIO.Browser, page: "main" | "editor") {
  await until(
    b,
    async () => {
      for (const handle of await windowsOf(b, page)) {
        await b.switchToWindow(handle);
        if (await b.$(QUESTION).isExisting()) return true;
      }
      return false;
    },
    `a question in the ${page} window`,
  );
  return textOf(await b.$(QUESTION).getElement());
}

/** Answers the question showing with `label`; with `last`, the app ends on it and nothing is left to wait for. */
async function answer(b: WebdriverIO.Browser, label: string, last = false) {
  await (await byText(b, `${QUESTION} button`, label)).click();
  if (!last) await dialogClosed(b);
}

/** No window shows a question, and both windows are still there. */
async function nothingClosed(b: WebdriverIO.Browser) {
  await b.pause(1000);
  for (const page of ["main", "editor"] as const) {
    const handles = await windowsOf(b, page);
    expect(handles.length, `${page} windows`).toBe(1);
    await b.switchToWindow(handles[0]);
    expect(await b.$(QUESTION).isExisting(), `a question in the ${page} window`).toBe(false);
  }
}

const file = (app: App, name: string) => join(app.project ?? "", "docs", name);

describe("each window asks", () => {
  let app: App;
  beforeAll(async () => {
    app = await startApp({ project: "acme-mfg", settings: '[windows]\nunsaved_on_close = "each_window"\n' });
    await twoWindowsWithText(app);
  });
  afterAll(async () => {
    await app?.close();
  });

  test("flow_exit_asks_each_window", async () => {
    const b = app.browser;
    const glossary = readFileSync(file(app, "glossary.md"), "utf8");
    // The editor window asks first; „Cancel“ there keeps everything open.
    await switchTo(b, "main");
    await mainMenu(b, "File", "file.exit");
    expect(await question(b, "editor")).toContain("glossary.md");
    await answer(b, "Cancel");
    await nothingClosed(b);
    // Again: „Don't Save“ in the editor window, then the project window asks about its own text.
    await switchTo(b, "main");
    await mainMenu(b, "File", "file.exit");
    await question(b, "editor");
    await answer(b, "Don't Save");
    expect(await question(b, "main")).toContain("safety-rules.md");
    await answer(b, "Save All", true);
    await fileHolds(b, file(app, "safety-rules.md"), (text) => text.includes(" Project window."), "the project window's text");
    expect(readFileSync(file(app, "glossary.md"), "utf8")).toBe(glossary);
  });
});

describe("the project window asks", () => {
  let app: App;
  beforeAll(async () => {
    app = await startApp({ project: "acme-mfg", settings: '[windows]\nunsaved_on_close = "project_window"\n' });
    await twoWindowsWithText(app);
  });
  afterAll(async () => {
    await app?.close();
  });

  test("flow_exit_asks_the_project_window", async () => {
    const b = app.browser;
    // One question in the project window, naming the editor window's text too; „Cancel“ keeps everything open.
    await switchTo(b, "main");
    await mainMenu(b, "File", "file.exit");
    const asked = await question(b, "main");
    expect(asked).toContain("glossary.md");
    expect(asked).toContain("safety-rules.md");
    await answer(b, "Cancel");
    await nothingClosed(b);
    // „Save All“: the editor window saves its text without asking, then the app ends.
    await switchTo(b, "main");
    await mainMenu(b, "File", "file.exit");
    await question(b, "main");
    await answer(b, "Save All", true);
    await fileHolds(b, file(app, "safety-rules.md"), (text) => text.includes(" Project window."), "the project window's text");
    await fileHolds(b, file(app, "glossary.md"), (text) => text.includes(" Editor window."), "the editor window's text");
  });
});
