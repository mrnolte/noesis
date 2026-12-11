// A hanging test ends the run with a failure instead of holding it up; only the measurements, which take long by
// design, run under the `nightly` profile that never stops a test.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const read = (...parts) => readFileSync(join(root, ...parts), "utf8");

/** The `[profile.<name>]` table of `.config/nextest.toml`, as text. */
function profile(name) {
  const text = read(".config", "nextest.toml");
  const start = text.indexOf(`[profile.${name}]`);
  assert.notEqual(start, -1, `profile ${name}`);
  const end = text.indexOf("\n[", start + 1);
  return text.slice(start, end === -1 ? undefined : end);
}

/** The files that may run nextest: the Justfile, the workflows and the scripts in `ci/` besides their tests. */
function runners() {
  const workflows = readdirSync(join(root, ".github", "workflows")).map((name) => [".github", "workflows", name]);
  const scripts = readdirSync(join(root, "ci"))
    .filter((name) => /\.(mjs|sh)$/.test(name) && !name.endsWith(".test.mjs"))
    .map((name) => ["ci", name]);
  return [["Justfile"], ...workflows, ...scripts].map((parts) => read(...parts));
}

/**
 * Each command in `text` that runs ignored tests: from the last `nextest` before `--run-ignored` to the end of
 * its line, with lines continued by `\` joined, so that arguments in a list over lines count too.
 */
export function ignoredRuns(text) {
  const joined = text.replace(/\\\r?\n/g, " ");
  return [...joined.matchAll(/--run-ignored/g)].map(({ index }) => {
    const start = joined.lastIndexOf("nextest", index);
    const end = joined.indexOf("\n", index);
    return joined.slice(start === -1 ? index : start, end === -1 ? undefined : end);
  });
}

test("a_run_of_ignored_tests_is_found_over_lines", () => {
  assert.deepEqual(ignoredRuns("cargo nextest run \\\n  --run-ignored only\n"), ["nextest run    --run-ignored only"]);
  assert.equal(ignoredRuns('run("cargo", ["nextest", "run", "--profile", "nightly",\n  "--run-ignored", "only"]);\n').length, 1);
  assert.match(ignoredRuns('["nextest", "run", "--profile", "nightly",\n  "--run-ignored"]')[0], /--profile/);
});

test("a_hanging_test_is_stopped", () => {
  assert.match(profile("default"), /slow-timeout\s*=\s*\{[^}]*terminate-after\s*=\s*\d+/);
});

test("measurements_are_never_stopped", () => {
  assert.doesNotMatch(profile("nightly"), /terminate-after/);
  const runs = runners().flatMap(ignoredRuns);
  assert.ok(runs.length > 0, "the measurements run through nextest");
  for (const run of runs) assert.match(run, /--profile["',\s]+nightly\b/, run.trim());
});
