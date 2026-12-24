// `ui-accept.sh` accepts the images of the branch checked out, and without one those of no other.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash } from "./support/shell.mjs";

const script = join(dirname(fileURLToPath(import.meta.url)), "ui-accept.sh").replaceAll("\\", "/");

test("without a branch checked out nothing is accepted", () => {
  const dir = mkdtempSync(join(tmpdir(), "noesis-ui-accept-"));
  try {
    const git = (...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.org", ...args], { cwd: dir });
    git("init", "--quiet", "--initial-branch", "some/branch");
    git("commit", "--quiet", "--allow-empty", "--message", "First");
    mkdirSync(join(dir, "bin"));
    writeFileSync(join(dir, "bin", "gh"), '#!/usr/bin/env bash\necho "$*" > called\n', { mode: 0o755 });
    const called = join(dir, "called");
    const run = () => {
      rmSync(called, { force: true });
      const result = spawnSync(bash(), ["-c", 'export PATH="$PWD/bin:$PATH"; exec bash "$0"', script], { cwd: dir, encoding: "utf8" });
      assert.ifError(result.error);
      return result;
    };
    assert.equal(run().status, 0);
    assert.equal(readFileSync(called, "utf8").trim(), "workflow run ui-tests.yml --ref some/branch -f accept=true");
    git("checkout", "--quiet", "--detach");
    const detached = run();
    assert.notEqual(detached.status, 0);
    assert.match(detached.stderr, /no branch is checked out/);
    assert.equal(existsSync(called), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
