// Setup of the flows and the app scenes: a failed test leaves a picture of the app's current window and
// the titles of all windows in `target/ui-scenes/<os>/failures/`, which CI uploads with the scenes' pictures. On a
// runner nobody watches, that is the only way to see what the app showed.

import { execFileSync } from "node:child_process";
import { beforeEach } from "vitest";
import { appLog, current } from "./app";
import { outputDir } from "./compare";
import { recordFailure } from "./failure-record";

/** On Linux the app processes still running (an app that outlived its session would compete with the next). */
function processes(): string {
  if (process.platform !== "linux") return "";
  try {
    const all = execFileSync("ps", ["-eo", "pid,pgid,etime,args"], { encoding: "utf8" });
    const apps = all.split("\n").filter((line) => /target\/debug\/app\b|WebKitWebDriver|tauri-driver/.test(line));
    return `processes:\n${apps.join("\n")}\n`;
  } catch {
    return "";
  }
}

beforeEach(({ task, onTestFailed }) => {
  onTestFailed(async () => {
    const app = current;
    if (!app) return;
    const name = task.name.replace(/[^\w-]+/g, "_");
    const missing = await recordFailure(outputDir("failures"), name, {
      screenshot: () => app.browser.takeScreenshot(),
      url: () => app.browser.getUrl(),
      tasks: async () => String((await app.browser.$('button[title="Running Tasks"]').getProperty("innerText")) ?? ""),
      local: () => `${processes()}${appLog(app.dir)}`,
    }).catch((err: unknown) => [`all (${String(err).split("\n")[0]})`]);
    if (missing.length > 0) console.log(`failure recorded without ${missing.join("; ")}`);
  });
});
