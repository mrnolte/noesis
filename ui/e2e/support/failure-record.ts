// What a failed flow or scene leaves behind: each part on its own, so that a WebDriver connection that broke with the
// app takes neither the local diagnostics nor a picture already written with it.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** Where the parts of a failure come from; the asynchronous ones ask the app and may fail. */
export interface FailureProbe {
  /** The window's picture, base64 PNG. */
  screenshot(): Promise<string>;
  /** The URL of the window shown. */
  url(): Promise<string>;
  /** The text of the running tasks button. */
  tasks(): Promise<string>;
  /** What this machine knows by itself: processes and the app log. */
  local(): string;
}

/** The first line of what was thrown, for a short note. */
function first(err: unknown): string {
  return String(err).split("\n")[0] ?? "";
}

/**
 * Writes `<name>.png` and `<name>.txt` into `dir`; returns what it could not get. The text file is always written,
 * with the parts that failed named in it.
 */
export async function recordFailure(dir: string, name: string, probe: FailureProbe): Promise<string[]> {
  mkdirSync(dir, { recursive: true });
  const missing: string[] = [];
  try {
    writeFileSync(join(dir, `${name}.png`), Buffer.from(await probe.screenshot(), "base64"));
  } catch (err) {
    missing.push(`picture (${first(err)})`);
  }
  let url: string;
  try {
    url = await probe.url();
  } catch (err) {
    url = "unknown";
    missing.push(`window (${first(err)})`);
  }
  let tasks = "";
  try {
    tasks = await probe.tasks();
  } catch {
    // Without them the record still says what else there is.
  }
  let local: string;
  try {
    local = probe.local();
  } catch (err) {
    local = "";
    missing.push(`local diagnostics (${first(err)})`);
  }
  const running = tasks.replace(/\s+/g, " ").trim() || "none";
  const lacking = missing.length > 0 ? `missing: ${missing.join("; ")}\n` : "";
  writeFileSync(join(dir, `${name}.txt`), `window: ${url}\nrunning tasks: ${running}\n${lacking}${local}\n`);
  return missing;
}
