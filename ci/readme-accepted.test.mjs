// `readme-accepted.sh` takes the picture of the README from an accepting run of the branch checked out, both themes or none.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash } from "./support/shell.mjs";

const script = join(dirname(fileURLToPath(import.meta.url)), "readme-accepted.sh").replaceAll("\\", "/");

/** Runs `use` in a repository of its own whose `gh` knows the runs `of` its commits gives, newest first, and keeps the
 *  pictures `kept` by run. */
function inRepository(of, kept, use) {
  const dir = mkdtempSync(join(tmpdir(), "noesis-readme-accepted-"));
  try {
    const git = (...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.org", ...args], { cwd: dir, encoding: "utf8" }).trim();
    // Each with a message of its own: two alike in the same second would be one commit.
    const commit = (message) => {
      git("commit", "--quiet", "--allow-empty", "--message", message);
      return git("rev-parse", "HEAD");
    };
    git("init", "--quiet", "--initial-branch", "branch");
    const first = commit("First");
    git("checkout", "--quiet", "-b", "other");
    const other = commit("Other");
    git("checkout", "--quiet", "branch");
    commit("Second");
    mkdirSync(join(dir, "bin"));
    writeFileSync(join(dir, "bin", "runs"), of({ first, other }).map(([run, sha]) => `${run} ${sha}\n`).join(""));
    for (const [run, files] of Object.entries(kept)) {
      mkdirSync(join(dir, "bin", run, "app", "150"), { recursive: true });
      for (const file of files) writeFileSync(join(dir, "bin", run, "app", "150", file), `${file} of ${run}`);
    }
    // `gh api …` lists the runs, `gh run download <run> --name … --dir <folder>` copies the pictures.
    writeFileSync(join(dir, "bin", "gh"), '#!/usr/bin/env bash\nif [ "$1" = api ]; then cat bin/runs; else cp -R "bin/$3/." "$7/"; fi\n', { mode: 0o755 });
    const result = spawnSync(bash(), ["-c", 'export PATH="$PWD/bin:$PATH"; exec bash "$0"', script], { cwd: dir, encoding: "utf8" });
    assert.ifError(result.error);
    use(result, join(dir, ".github", "readme"));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
const BOTH = ["readme-dark.png", "readme-light.png"];

test("the picture of the README comes from an accepting run of this branch", () => {
  inRepository(({ first, other }) => [["2", other], ["1", first]], { 1: BOTH, 2: BOTH }, (result, folder) => {
    assert.equal(result.status, 0, result.stderr);
    for (const theme of ["dark", "light"]) assert.equal(readFileSync(join(folder, `${theme}.png`), "utf8"), `readme-${theme}.png of 1`);
  });
});

test("without both accepted pictures the README keeps what it has", () => {
  for (const [of, kept, said] of [
    [({ first }) => [["1", first]], { 1: ["readme-dark.png"] }, /accepted no readme-light/],
    [({ other }) => [["2", other]], { 2: BOTH }, /no accepting run of this branch/],
    [() => [], {}, /no accepting run of this branch/],
  ]) {
    inRepository(of, kept, (result, folder) => {
      assert.notEqual(result.status, 0);
      assert.match(result.stderr, said);
      assert.equal(existsSync(folder), false);
    });
  }
});
