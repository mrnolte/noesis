// Tool windows in the mode „Window“: the dialogs of Project and Entities, and the content of Problems and Language.

import { afterAll, afterEach, beforeAll, test } from "vitest";
import { type App, startApp } from "../support/app";
import { toolButton, treeRow } from "../support/project";
import { byText, choose, chooseIn, contextMenu, dialogClosed, dismiss, switchTo, switchToShowing, windowsOf } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});
// A dialog or menu one test opened must not block the next (× closes a dialog, a click beside closes a menu).
afterEach(async () => {
  const b = app.browser;
  const dialog = b.$('[role="dialog"]');
  if (await dialog.isExisting()) {
    await dialog.$('button[aria-label="Close"]').click();
    await dialogClosed(b);
  }
  await dismiss(b);
});

/** Puts the tool window `title` into a window of its own (⋮ › Window) and switches to it: to the handle that is new,
 * not one by position, since the driver lists handles in no defined order. */
async function inOwnWindow(b: WebdriverIO.Browser, title: string) {
  await switchTo(b, "main");
  const before = new Set(await windowsOf(b, "tool"));
  await (await toolButton(b, title, `${title} Options`)).click();
  await chooseIn(b, "tool.viewMode", "Window");
  let added: string | undefined;
  await b.waitUntil(async () => (added = (await windowsOf(b, "tool")).find((handle) => !before.has(handle))) !== undefined, {
    timeout: 15_000,
    timeoutMsg: `no window for ${title}`,
  });
  await b.switchToWindow(added as string);
  await b.$('section[aria-label="' + title + '"]').waitForDisplayed({ timeout: 15_000 });
}

const dialog = (b: WebdriverIO.Browser, title: string) =>
  b.$(`[role="dialog"][aria-label^="${title}"]`).waitForDisplayed({ timeout: 5_000, timeoutMsg: `no dialog "${title}"` });

test("tool_window_project_new_file_dialog", async () => {
  const b = app.browser;
  await inOwnWindow(b, "Project");
  await (await toolButton(b, "Project", "New…")).click();
  await choose(b, "file.newOntology");
  await dialog(b, "New");
});

test("tool_window_project_delete_dialog", async () => {
  const b = app.browser;
  await switchToShowing(b, "tool", 'section[aria-label="Project"]');
  await contextMenu(b, await treeRow(b, "Project", "README", "README.md"));
  await choose(b, "tree.delete");
  await dialog(b, "Delete");
});

test("tool_window_entities_new_subclass_dialog", async () => {
  const b = app.browser;
  await inOwnWindow(b, "Classes");
  await contextMenu(b, await treeRow(b, "Classes", "Machine", "Maschine"));
  await choose(b, "entity.newBelow");
  await dialog(b, "New");
});

test("tool_window_problems_shows_problems", async () => {
  const b = app.browser;
  await inOwnWindow(b, "Problems");
  // Problems, not an Entities tree with the title „Problems“.
  await byText(b, 'section[aria-label="Problems"] [role="treeitem"]', "The catalog maps", 5_000);
});

test("tool_window_language_shows_language", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await inOwnWindow(b, "Language");
  // Language of the ontology in the foreground (its tab list), not an Entities tree with the title „Language“.
  await b.$('section[aria-label="Language"] [role="tablist"][aria-label^="Language of"]').waitForDisplayed({ timeout: 5_000 });
});
