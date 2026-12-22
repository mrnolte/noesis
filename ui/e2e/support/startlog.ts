// The app's log of the current start, for flows that check it: the profile is new with each start, so its newest
// log file is this start's.

import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

/** The newest log file in the profile below `dir` and its text; throws if there is none or it cannot be read. */
export function newestLog(dir: string): { path: string; text: string } {
  const logs = join(dir, "profile", "log");
  const path = readdirSync(logs)
    .map((name) => join(logs, name))
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
  if (path === undefined) throw new Error(`no log file in ${logs}`);
  return { path, text: readFileSync(path, "utf8") };
}

/** The text of the newest log file in the profile below `dir`; throws if there is none, it is empty or unreadable. */
export function startLog(dir: string): string {
  const logs = join(dir, "profile", "log");
  let text: string;
  try {
    text = newestLog(dir).text;
  } catch (err) {
    throw new Error(`no app log of this start in ${logs}: ${String(err).split("\n")[0]}`);
  }
  if (text.trim() === "") throw new Error(`the app log of this start in ${logs} is empty`);
  return text;
}

/** The lines of `log` that report an error of a page (the log target `ui`). */
export function pageErrors(log: string): string[] {
  return log.split(/\r?\n/).filter((line) => line.includes(" ui: "));
}
