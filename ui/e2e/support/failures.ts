// Setup of the flows and the app scenes: a failed test leaves a picture of the app's current window and
// the titles of all windows in `target/ui-scenes/<os>/failures/`, which CI uploads with the scenes' pictures. On a
// runner nobody watches, that is the only way to see what the app showed.

import { beforeEach } from "vitest";
import { current, recordApp } from "./app";

beforeEach(({ task, onTestFailed }) => {
  onTestFailed(async () => {
    if (current) await recordApp(current, task.name);
  });
});
