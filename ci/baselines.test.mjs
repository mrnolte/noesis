// What the nightly run compares with: the commit of the last green run or an accepted one. An entry that names no
// commit of the repository fails the run, and a run without anything to compare with says so.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash, stepScript } from "./support/shell.mjs";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const UNKNOWN = "0123456789abcdef0123456789abcdef01234567";
let dir;
/** Three commits, oldest first. */
let commits;

const git = (...args) =>
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false", ...args], { cwd: dir, encoding: "utf8" }).trim();

before(() => {
  dir = mkdtempSync(join(tmpdir(), "noesis-baselines-"));
  git("init", "-q");
  commits = ["one", "two", "three"].map((message) => {
    git("commit", "-q", "--allow-empty", "-m", message);
    return git("rev-parse", "HEAD");
  });
  mkdirSync(join(dir, "ci"));
  mkdirSync(join(dir, "bin"));
  copyFileSync(join(root, "ci/accepted-base.sh"), join(dir, "ci/accepted-base.sh"));
  // `gh run list … --branch <branch> …`: the commit in the file `green-<branch>`.
  writeFileSync(join(dir, "bin/gh"), '#!/usr/bin/env bash\n[[ "$3 $5" == "--workflow --branch" ]] || exit 9\ncat "green-$6"\n', { mode: 0o755 });
});
after(() => rmSync(dir, { recursive: true, force: true }));

function run(script, ...args) {
  const result = spawnSync(bash(), ["-eo", "pipefail", "-c", `export PATH="$PWD/bin:$PATH"\n${script}`, "test", ...args], {
    cwd: dir,
    env: { ...process.env, GITHUB_ACTIONS: "true", GITHUB_OUTPUT: "output", GITHUB_REF_NAME: "branch" },
    encoding: "utf8",
  });
  assert.ifError(result.error);
  return { status: result.status, out: result.stdout, all: result.stdout + result.stderr };
}

test("an accepted baseline is one commit of the repository", () => {
  const read = (text) => {
    writeFileSync(join(dir, "ci/base"), text);
    return run('bash ci/accepted-base.sh "$1"', "ci/base");
  };
  assert.deepEqual(read("# None.\n\n"), { status: 0, out: "", all: "" });
  assert.equal(read(`# Why.\r\n${commits[0]}\r\n\r\n# More, e.g. ${UNKNOWN}\r\n`).out, `${commits[0]}\n`);
  for (const [text, reason] of [
    [UNKNOWN, /::error::ci\/base names the commit 0123456789\w+, which this repository does not have/],
    [commits[0].slice(0, 8), /must hold one full commit id/],
    [`${commits[0]}\n${commits[1]}`, /must hold one full commit id/],
    ["master", /must hold one full commit id/],
  ]) {
    const broken = read(`${text}\n`);
    assert.equal(broken.status, 1, text);
    assert.equal(broken.out, "", text);
    assert.match(broken.all, reason);
  }
  assert.match(run('bash ci/accepted-base.sh "$1"', "ci/none").all, /ci\/none is missing/);
});

/** The step of the nightly run that picks the commit, after the green runs `branch` and `master` (commits, or none). */
function pick({ branch = "", master = "", accepted = "" }) {
  writeFileSync(join(dir, "green-branch"), branch);
  writeFileSync(join(dir, "green-master"), master);
  writeFileSync(join(dir, "ci/bench-base"), `# The reason.\n${accepted}\n`);
  writeFileSync(join(dir, "output"), "");
  const result = run(stepScript(readFileSync(join(root, ".github/workflows/nightly.yml"), "utf8"), "Commit of the last green run or the accepted baseline"));
  const output = Object.fromEntries(readFileSync(join(dir, "output"), "utf8").trim().split("\n").map((line) => line.split("=")));
  return { ...result, ...output };
}

test("the nightly run compares with the last green run, on a new branch with that of master", () => {
  const [one, two] = commits;
  const own = pick({ branch: two, master: one });
  assert.deepEqual([own.status, own.sha, own.last_green], [0, two, two], own.all);
  assert.doesNotMatch(own.all, /::/);
  const fresh = pick({ master: one });
  assert.deepEqual([fresh.status, fresh.sha, fresh.last_green], [0, one, one], fresh.all);
  // The branch was pushed anew: its green run measured a commit that is gone.
  const rewritten = pick({ branch: UNKNOWN, master: one });
  assert.deepEqual([rewritten.status, rewritten.sha], [0, one], rewritten.all);
  assert.match(rewritten.all, /::warning::.*does not have/);
});

test("a green run beside the branch is no baseline, the commit both come from is", () => {
  const [one, two] = commits;
  const commit = (...parents) => git("commit-tree", "HEAD^{tree}", "-m", "beside", ...parents.flatMap((parent) => ["-p", parent]));
  const beside = pick({ master: commit(one) });
  assert.deepEqual([beside.status, beside.sha, beside.last_green], [0, one, one], beside.all);
  // The branch was pushed anew, and its former commit is still there.
  assert.equal(pick({ branch: commit(two), master: one }).sha, two);
  const foreign = pick({ master: commit() });
  assert.deepEqual([foreign.status, foreign.sha], [0, ""], foreign.all);
  assert.match(foreign.all, /::warning::.*shares no commit/);
  assert.match(foreign.all, /::warning::No commit to compare with/);
});

test("an accepted baseline counts when it is newer than the last green run", () => {
  const [one, two, three] = commits;
  assert.equal(pick({ branch: two, accepted: three }).sha, three);
  assert.equal(pick({ branch: two, accepted: three }).last_green, two);
  assert.equal(pick({ branch: two, accepted: one }).sha, two);
  assert.equal(pick({ accepted: one }).sha, one);
});

test("the nightly run fails for an unknown accepted baseline and warns without any", () => {
  const unknown = pick({ branch: commits[0], accepted: UNKNOWN });
  assert.equal(unknown.status, 1);
  assert.match(unknown.all, /::error::ci\/bench-base names the commit/);
  const none = pick({});
  assert.equal(none.status, 0, none.all);
  assert.equal(none.sha, "");
  assert.match(none.all, /::warning::No commit to compare with/);
});
