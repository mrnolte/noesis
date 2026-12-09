// Setup of the flows and the app scenes: a failed test leaves a picture of the app's current window and
// the titles of all windows in `target/ui-scenes/<os>/failures/`, which CI uploads with the scenes' pictures. On a
// runner nobody watches, that is the only way to see what the app showed.

import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { beforeEach } from "vitest";
import { appLog, current } from "./app";
import { outputDir } from "./compare";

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
    const dir = outputDir("failures");
    const name = task.name.replace(/[^\w-]+/g, "_");
    try {
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, `${name}.png`), Buffer.from(await app.browser.takeScreenshot(), "base64"));
      const url = await app.browser.getUrl();
      const tasks = await app.browser.$('button[title="Running Tasks"]').getProperty("innerText").catch(() => "");
      writeFileSync(
        join(dir, `${name}.txt`),
        `window: ${url}\nrunning tasks: ${String(tasks ?? "").replace(/\s+/g, " ").trim() || "none"}\n${processes()}${appLog(app.dir)}\n`,
      );
    } catch (err) {
      console.log(`no picture of the failure: ${String(err).split("\n")[0]}`);
    }
  });
});
