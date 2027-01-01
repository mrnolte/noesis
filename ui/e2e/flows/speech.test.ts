// The language of the app changes while a project is open: the project window, a tool window and an editor window of
// their own follow at once, and what was typed and what can be undone stays.

import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openEntity, openFromProject, toolButton } from "../support/project";
import { actionItem, byLabel, byText, choose, chooseBelow, contextMenu, dialogButton, dialogClosed, dismiss, Key, mainMenu, menuItem, shortcut, switchTo, switchToShowing, textOf, type, until } from "../support/ui";
import { type Language, say, speaks } from "../support/words";

const MACHINE = "https://w3id.org/acme/mfg#Machine";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

/** Sets the language in the user's settings, from the window at hand. */
async function speakIn(b: WebdriverIO.Browser, language: Language) {
  const failed = await b.execute(async (value: string) => {
    const { invoke } = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: object) => Promise<unknown> } }).__TAURI_INTERNALS__;
    return invoke("change_settings", { project: null, changes: [{ layer: "User", key: "appearance.language", entry: null, value: { type: "Text", value } }], unsuppress: [] }).then(
      () => null,
      (err) => JSON.stringify(err),
    );
  }, language);
  expect(failed).toBeNull();
  speaks(language);
}

const project = () => `section[aria-label="${say("tool-project")}"]`;

/** The first entry of the menu Edit: what Undo would take back. */
async function undoEntry(b: WebdriverIO.Browser): Promise<string> {
  await (await byLabel(b, say("menu-main"))).click();
  await (await menuItem(b, say("menu-edit"))).click();
  const shown = (await textOf(await (await actionItem(b, "edit.undo")).getElement())).replace(/\s+/g, " ").trim();
  await dismiss(b);
  return shown;
}

test("flow_every_window_follows_the_language", async () => {
  const b = app.browser;
  await switchTo(b, "main");

  // An entity in an editor window, the project tree in a tool window.
  await openEntity(b, "Classes", "Machine", "machine");
  await leaveFocusMode(b);
  await (await byLabel(b, "Tab Actions")).click();
  await choose(b, "tab.moveToNewWindow");
  const editor = await switchToShowing(b, "editor", '[role="tree"][aria-label="machine"]');
  await byText(b, '[role="tree"][aria-label="machine"] *', MACHINE);

  // A change that can be undone, and text no file has yet.
  const main = await switchTo(b, "main");
  await (await toolButton(b, "Project", "New…")).click();
  await choose(b, "file.newFolder");
  await b.$('[role="dialog"] input').waitForDisplayed({ timeout: 10_000 });
  await type(b, "drafts");
  await (await dialogButton(b, "Create")).click();
  await dialogClosed(b);
  await openFromProject(b, "glossary.md");
  const text = b.$(".cm-content");
  await text.waitForDisplayed({ timeout: 10_000 });
  await text.click();
  await shortcut(b, [Key.Ctrl, Key.End]);
  await type(b, "typed before");
  const typed = async () => (await textOf(await text.getElement())).includes("typed before");
  await until(b, typed, "the text is typed");

  await (await toolButton(b, "Project", "Project Options")).click();
  await chooseBelow(b, "tool.viewMode", "Window");
  const tool = await switchToShowing(b, "tool", project());
  await b.switchToWindow(main);
  const undoInEnglish = await undoEntry(b);
  expect(undoInEnglish).toMatch(/^Undo/);

  /** Waits until the class has the name `name` in the tree of the project window, where the filter found it. */
  const classIs = (name: string) => byText(b, '[role="tree"] [role="treeitem"]', name);
  await classIs("machine");
  await speakIn(b, "de");
  for (const [window, words] of [
    [main, `button[aria-label="${say("menu-main")}"]`],
    [tool, project()],
    [editor, `[aria-label="${say("window-close")}"]`],
  ]) {
    await b.switchToWindow(window);
    await b.$(words).waitForDisplayed({ timeout: 10_000, timeoutMsg: `not in German: ${words}` });
    expect(await b.execute(() => document.documentElement.lang)).toBe("de");
  }
  // The texts of the core in the editor window too: a context menu and the names of its entries.
  await b.$('[role="tree"][aria-label="Maschine"]').waitForDisplayed({ timeout: 10_000, timeoutMsg: "the entity has no German name" });
  await contextMenu(b, await byText(b, '[role="tree"][aria-label="Maschine"] *', MACHINE));
  await menuItem(b, say("kind-new-below-asking", { kind: "Class" }));
  await dismiss(b);

  await b.switchToWindow(main);
  await classIs("Maschine");
  expect(await typed()).toBe(true);
  const undoInGerman = await undoEntry(b);
  expect(undoInGerman).toContain(say("action-undo"));
  expect(undoInGerman).not.toBe(undoInEnglish);
  // Undo still takes back what was typed before the change.
  await text.click();
  await shortcut(b, [Key.Ctrl, "z"]);
  await until(b, async () => !(await typed()), "the typed text is undone");

  await speakIn(b, "en");
  await byLabel(b, "Main Menu");
  await classIs("machine");
  await mainMenu(b, "View");
  await dismiss(b);
});
