// The record of a failed flow keeps every part it can get, whichever part fails.

import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { type FailureProbe, recordFailure } from "./failure-record";

const PNG = Buffer.from("picture").toString("base64");
let dir = "";

afterEach(() => {
  if (dir) rmSync(dir, { recursive: true, force: true });
});

function probe(parts: Partial<FailureProbe>): FailureProbe {
  return {
    screenshot: async () => PNG,
    url: async () => "tauri://localhost/editor.html",
    tasks: async () => "Open go",
    local: () => "app log: started",
    ...parts,
  };
}

describe("recordFailure", () => {
  it("a_refused_screenshot_keeps_the_log_and_the_window", async () => {
    dir = mkdtempSync(join(tmpdir(), "failure-"));
    const missing = await recordFailure(dir, "flow", probe({ screenshot: () => Promise.reject(new Error("session gone")) }));
    expect(existsSync(join(dir, "flow.png"))).toBe(false);
    const text = readFileSync(join(dir, "flow.txt"), "utf8");
    expect(text).toContain("window: tauri://localhost/editor.html");
    expect(text).toContain("app log: started");
    expect(missing).toEqual(["picture (Error: session gone)"]);
  });

  it("a_refused_url_keeps_the_picture_already_written", async () => {
    dir = mkdtempSync(join(tmpdir(), "failure-"));
    const missing = await recordFailure(dir, "flow", probe({ url: () => Promise.reject(new Error("session gone")) }));
    expect(readFileSync(join(dir, "flow.png"), "utf8")).toBe("picture");
    const text = readFileSync(join(dir, "flow.txt"), "utf8");
    expect(text).toContain("window: unknown");
    expect(text).toContain("app log: started");
    // The picture is there: only the window is reported missing.
    expect(missing).toEqual(["window (Error: session gone)"]);
  });

  it("everything_there_is_recorded_without_a_note", async () => {
    dir = mkdtempSync(join(tmpdir(), "failure-"));
    expect(await recordFailure(dir, "flow", probe({}))).toEqual([]);
    expect(readFileSync(join(dir, "flow.txt"), "utf8")).toBe(
      "window: tauri://localhost/editor.html\nrunning tasks: Open go\napp log: started\n",
    );
  });
});
