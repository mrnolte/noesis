// The app's own log after a start with a project, its checks, the entity view and a change of the window size: no
// error of the pages (ResizeObserver loops, state changed in the middle of an update).

import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { pageErrors, startLog } from "../support/startlog";
import { leaveFocusMode, openEntity } from "../support/project";
import { idle, switchTo } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

test("flow_start_logs_no_page_error", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openEntity(b, "Classes", "Machine", "Maschine");
  await leaveFocusMode(b);
  await idle(b);
  for (const [width, height] of [[900, 640], [1400, 900], [1280, 800]]) {
    await b.setWindowSize(width, height);
    await b.pause(500);
  }
  await b.pause(1000);
  // A log that is missing, empty or unreadable fails here: without it the start was not checked.
  expect(pageErrors(startLog(app.dir))).toEqual([]);
});
