// The menus act on settings of the user: a switch in one window holds in every window and lands in the settings file.

import { join } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { leaveFocusMode, openEntity } from "../support/project";
import { actionItem, byLabel, choose, chooseIn, dismiss, fileHolds, menuItem, switchTo, switchToShowing, until } from "../support/ui";

const MACHINE = '[role="tree"][aria-label="Maschine"]';

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

const SETTINGS = () => join(app.dir, "profile", "settings.toml");

/** The choice of Wide Tables made, as the menu `open` opens shows it; the menu is closed again. */
async function madeWideTables(b: WebdriverIO.Browser, open: () => Promise<void>): Promise<string> {
  await open();
  await choose(b, "view.wideTables");
  let made = "";
  for (const label of ["Scroll Each Table", "Wrap to View Width", "Scroll Whole View"]) {
    if ((await (await actionItem(b, "view.wideTables", label)).getAttribute("aria-checked")) === "true") made = label;
  }
  await dismiss(b);
  return made;
}

/** Opens the ⋮ of the tabs of the current window, or of its focus mode. */
async function tabActions(b: WebdriverIO.Browser) {
  const focus = b.$('[aria-label="Focus Mode Actions"]');
  await (await ((await focus.isExisting()) ? focus : byLabel(b, "Tab Actions"))).click();
}

async function viewMenu(b: WebdriverIO.Browser) {
  await (await byLabel(b, "Main Menu")).click();
  await (await menuItem(b, "View")).click();
}

test("menu_toggles_follow_settings_in_all_windows", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openEntity(b, "Classes", "Machine", "Maschine");
  await leaveFocusMode(b);
  await (await byLabel(b, "Tab Actions")).click();
  await choose(b, "tab.moveToNewWindow");
  await switchToShowing(b, "editor", MACHINE);
  expect(await madeWideTables(b, () => tabActions(b))).toBe("Scroll Each Table");

  // The main menu of the project window switches it; the editor window follows.
  await switchTo(b, "main");
  await viewMenu(b);
  await choose(b, "view.wideTables");
  await chooseIn(b, "view.wideTables", "Wrap to View Width");
  await fileHolds(b, SETTINGS(), (text) => /wide_tables\s*=\s*"wrap"/.test(text), "kept as a setting");
  await switchToShowing(b, "editor", MACHINE);
  await until(b, async () => (await madeWideTables(b, () => tabActions(b))) === "Wrap to View Width", "the editor window follows");

  // And back: the ⋮ of the editor window switches it for the project window.
  await tabActions(b);
  await choose(b, "view.wideTables");
  await chooseIn(b, "view.wideTables", "Scroll Whole View");
  await switchTo(b, "main");
  await until(b, async () => (await madeWideTables(b, () => viewMenu(b))) === "Scroll Whole View", "the project window follows");
});

test("the_order_of_rows_follows_in_all_windows", async () => {
  const b = app.browser;
  const rows = () => b.execute((tree: string) => [...document.querySelectorAll<HTMLElement>(`${tree} [data-row]`)].map((row) => row.dataset.row).join(" "), MACHINE);
  await switchToShowing(b, "editor", MACHINE);
  const custom = await rows();
  expect(custom).not.toBe("");

  // The window that shows the rows is another one than that of the menu.
  await switchTo(b, "main");
  await viewMenu(b);
  await choose(b, "view.rowOrder");
  await chooseIn(b, "view.rowOrder", "As in the Document");
  await fileHolds(b, SETTINGS(), (text) => /row_order\s*=\s*"document"/.test(text), "kept as a setting");
  await switchToShowing(b, "editor", MACHINE);
  await until(b, async () => (await rows()) !== custom, "the rows follow");

  await tabActions(b);
  await choose(b, "view.rowOrder");
  await chooseIn(b, "view.rowOrder", "Custom");
  await until(b, async () => (await rows()) === custom, "the rows are back in the order of the user");
});
