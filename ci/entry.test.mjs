// Tests of `ui/scripts/entry.mjs`: a script does its work however it is called.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(import.meta.url), "..", "..");

test("a_script_called_through_a_link_does_its_work", () => {
  const dir = mkdtempSync(join(tmpdir(), "noesis-entry-"));
  const link = join(dir, "checkout");
  try {
    symlinkSync(root, link, "junction");
    // Each fails at once by what it is given, so one that does nothing is told from one that finds nothing.
    for (const [script, args, says] of [
      ["ui/scripts/check-licenses.mjs", ["no-such-folder"], /licenses list failed/],
      ["ci/site-links.mjs", [], /usage/],
      ["ci/missing-scenes.mjs", [], /usage/],
      // It says so of a build that fails, and also where the program that builds is missing.
      ["ci/typing-ab.mjs", [dir], /^Typing comparison: /m],
      ["site/scripts/screens.mjs", [dir], /is not in/],
    ]) {
      for (const from of [root, link]) {
        const { status, stderr } = spawnSync(process.execPath, [join(from, script), ...args], { cwd: root, encoding: "utf8" });
        assert.notEqual(status, 0, `${from}: ${script}`);
        assert.match(stderr, says, `${from}: ${script}`);
      }
    }
    const quick = spawnSync(process.execPath, [join(link, "ci/quick.mjs"), "--dry-run"], { cwd: root, encoding: "utf8" });
    assert.match(quick.stdout, /quick: just fmt/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("every_script_asks_one_place_whether_it_was_called", () => {
  for (const folder of ["ci", "site/scripts", "ui/scripts"]) {
    for (const file of readdirSync(join(root, folder)).filter((name) => /\.mjs$/.test(name) && !/\.test\.mjs$/.test(name))) {
      if (file === "entry.mjs") continue;
      assert.ok(!readFileSync(join(root, folder, file), "utf8").includes("process.argv[1]"), `${folder}/${file}`);
    }
  }
});
