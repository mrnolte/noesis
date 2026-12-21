// The log a flow checks for page errors must be there: a missing, empty or unreadable one is no clean start.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { pageErrors, startLog } from "./startlog";

let dir = "";
afterEach(() => {
  if (dir) rmSync(dir, { recursive: true, force: true });
});

function profile(files: Record<string, string> | null): string {
  dir = mkdtempSync(join(tmpdir(), "startlog-"));
  if (files) {
    mkdirSync(join(dir, "profile", "log"), { recursive: true });
    for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, "profile", "log", name), text);
  }
  return dir;
}

const START = "2026-12-21T12:00:00Z  INFO app: started\n";

describe("startLog", () => {
  it("a_missing_log_is_no_clean_start", () => {
    expect(() => startLog(profile(null))).toThrow(/no app log/);
  });

  it("an_empty_log_is_no_clean_start", () => {
    expect(() => startLog(profile({ "noesis.log": "" }))).toThrow(/empty/);
  });

  it("an_unreadable_log_is_no_clean_start", () => {
    const at = profile({});
    // A folder where the newest log file would be cannot be read as one.
    mkdirSync(join(at, "profile", "log", "noesis.log"));
    expect(() => startLog(at)).toThrow(/no app log/);
  });

  it("a_page_error_in_the_log_is_found", () => {
    const log = startLog(profile({ "noesis.log": `${START}2026-12-21T12:00:01Z ERROR ui: TypeError: x is undefined\n` }));
    expect(pageErrors(log)).toEqual(["2026-12-21T12:00:01Z ERROR ui: TypeError: x is undefined"]);
  });

  it("a_log_without_page_errors_passes", () => {
    expect(pageErrors(startLog(profile({ "noesis.log": START })))).toEqual([]);
  });
});
