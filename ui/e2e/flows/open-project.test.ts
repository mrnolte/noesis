// Project windows: the welcome window opens a recent project
// (W), the main menu lists it (M), File › Close Project returns to the welcome window.

import { afterAll, afterEach, beforeAll, test } from "vitest";
import { type App, startApp } from "../support/app";
import { actionItem, byLabel, byText, choose, dismiss, mainMenu, menuItem, switchTo, windowsOf } from "../support/ui";

let app: App;
beforeAll(async () => {
  // No project on the command line, one in the recent projects: the welcome window shows first.
  app = await startApp({ project: null, recent: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});
// A menu one test opened must not block the next.
afterEach(async () => {
  if (app) await dismiss(app.browser);
});

test("flow_open_project", async () => {
  const b = app.browser;
  await switchTo(b, "welcome");
  await (await byText(b, '[role="list"] [role="listitem"] button', "recent")).click();
  await switchTo(b, "main");
  await b.$('[role="tree"][aria-label="Project"]').waitForDisplayed({ timeout: 60_000 });
  // M: File › Recent Projects lists it.
  await (await byLabel(b, "Main Menu")).click();
  await (await menuItem(b, "File")).click();
  await choose(b, "file.recent");
  await actionItem(b, "file.recent", "recent");
});

// The project window goes and the welcome window shows.
test("flow_close_project", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await mainMenu(b, "File", "file.closeProject");
  await switchTo(b, "welcome", { ms: 20_000 });
  await b.waitUntil(async () => (await windowsOf(b, "main")).length === 0, { timeout: 10_000, timeoutMsg: "the project window stays" });
});
