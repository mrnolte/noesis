// The settings dialog: what it changes counts at once in every window, a change in the project can be undone, and the
// open dialog follows the settings files.

import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openEntity, tabTitles } from "../support/project";
import { byLabel, byText, choose, dialogButton, dialogClosed, fileHolds, Key, mainMenu, shortcut, switchTo, switchToShowing, until } from "../support/ui";
import { say, speaks } from "../support/words";

type Browser = WebdriverIO.Browser;

const MACHINE = '[role="tree"][aria-label="Maschine"]';

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});
// A dialog one test left open must not block the next.
afterEach(async () => {
  const b = app.browser;
  const dialog = b.$('[role="dialog"]');
  if (await dialog.isExisting()) {
    await (await dialogButton(b, say("button-cancel"))).click();
    await dialogClosed(b);
  }
});

const userFile = () => join(app.dir, "profile", "settings.toml");
const projectFile = () => join(app.project as string, ".noesis", "settings.toml");
const textOfFile = (path: string) => (existsSync(path) ? readFileSync(path, "utf8") : null);
const option = (key: string) => `[role="dialog"] [data-key="${key}"]`;

/** Shows the page `page` of the open dialog. */
async function showPage(b: Browser, page: string) {
  const entry = b.$(`[role="dialog"] [data-page="${page}"]`);
  await entry.waitForDisplayed({ timeout: 10_000 });
  await entry.click();
  await until(b, async () => (await entry.getAttribute("aria-current")) === "page", `the page ${page}`);
}

/** Opens the dialog with its keys, on `page`. */
async function openSettings(b: Browser, page: string) {
  await shortcut(b, [Key.Ctrl, Key.Alt, "s"]);
  await b.$(`[role="dialog"][aria-label="${say("settings-title")}"]`).waitForDisplayed({ timeout: 10_000 });
  await showPage(b, page);
}

async function press(b: Browser, name: string) {
  await (await dialogButton(b, name)).click();
}

/** The theme and the language the current window shows. */
const look = (b: Browser) => b.execute(() => [document.documentElement.dataset.theme, document.documentElement.lang]);

test("flow_settings_apply_in_every_window", async () => {
  const b = app.browser;
  const main = await switchTo(b, "main");
  await openEntity(b, "Classes", "Machine", "Maschine");
  await leaveFocusMode(b);
  await (await byLabel(b, "Tab Actions")).click();
  await choose(b, "tab.moveToNewWindow");
  const editor = await switchToShowing(b, "editor", MACHINE);

  await b.switchToWindow(main);
  await mainMenu(b, "File", "file.settings");
  await showPage(b, "appearance");
  await (await byText(b, '[role="dialog"] [role="radio"]', "Islands Light")).click();
  await showPage(b, "languages");
  await (await byText(b, `${option("appearance.language")} label`, "Deutsch")).click();
  await press(b, "Apply");
  speaks("de");
  // The open dialog changes its words and has nothing left to save.
  await b.$(`[role="dialog"][aria-label="${say("settings-title")}"]`).waitForDisplayed({ timeout: 10_000 });
  for (const window of [main, editor]) {
    await b.switchToWindow(window);
    await until(b, async () => JSON.stringify(await look(b)) === '["light","de"]', "light and in German");
  }

  // The same dialog in the editor window, back to English.
  await openSettings(b, "languages");
  await (await byText(b, `${option("appearance.language")} label`, "English")).click();
  await press(b, say("button-ok"));
  speaks("en");
  await dialogClosed(b);
  await b.switchToWindow(main);
  await until(b, async () => JSON.stringify(await look(b)) === '["light","en"]', "in English again");
  await press(b, "Cancel");
  await dialogClosed(b);
});

test("a_project_option_is_one_step_of_undo", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  const before = textOfFile(projectFile());
  await openSettings(b, "formatting");
  const readBack = option("write.read_back");
  await (await byText(b, `${readBack} button`, "This Project")).click();
  await b.$(`${readBack} input`).click();
  await byText(b, readBack, "are not checked for losses");
  await (await byText(b, `${option("write.missing_declarations")} button`, "This Project")).click();
  await (await byText(b, `${option("write.missing_declarations")} label`, "Add Without Asking")).click();
  await press(b, "OK");
  await dialogClosed(b);
  await fileHolds(b, projectFile(), (text) => /read_back\s*=\s*false/.test(text) && /missing_declarations\s*=\s*"add"/.test(text), "both options are set");
  await shortcut(b, [Key.Ctrl, "z"]);
  await until(b, () => textOfFile(projectFile()) === before, "the file is as it was");
});

test("the_open_dialog_follows_the_settings_file", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openSettings(b, "editor-general");
  const file = userFile();
  // As another program writes it: never half a file.
  writeFileSync(`${file}.writing`, `popups.tooltip = 1234\n${readFileSync(file, "utf8")}`);
  renameSync(`${file}.writing`, file);
  const field = b.$(`${option("popups.tooltip")} input`);
  await until(b, async () => (await field.getValue()) === "1234", "the value of the file shows");
  await press(b, "Cancel");
  await dialogClosed(b);
});

test("the_settings_file_opens_as_text_from_the_dialog", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openSettings(b, "cache");
  await press(b, "Open Settings File");
  await dialogClosed(b);
  await until(b, async () => (await tabTitles(b)).some((t) => t.startsWith("settings.toml")), "a tab of settings.toml");
  await byText(b, ".cm-content", "language");
  expect(existsSync(userFile())).toBe(true);
});
