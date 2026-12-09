// What the repository tracks: no state of an IDE, which belongs to the machine and not to Noesis.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(import.meta.url), "..", "..");

/** Folders of IDE state; each one is ignored as a whole. */
const IDE_STATE = [".idea/", ".fleet/", ".zed/"];

test("no IDE state is tracked", () => {
  const tracked = execFileSync("git", ["ls-files", "--", ...IDE_STATE], { cwd: root, encoding: "utf8" })
    .split("\n")
    .filter(Boolean);
  assert.deepEqual(tracked, []);
});
