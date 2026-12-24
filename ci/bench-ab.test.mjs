import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash } from "./support/shell.mjs";

const script = fileURLToPath(new URL("bench-ab.sh", import.meta.url));

test("a benchmark at the beginning of a large baseline tree is found", () => {
  const dir = mkdtempSync(join(tmpdir(), "noesis-bench-ab-"));
  try {
    const bin = join(dir, "bin");
    mkdirSync(bin);
    writeFileSync(join(bin, "git"), `#!/usr/bin/env bash
case "$1" in
    rev-parse)
        case "$2" in
            --show-toplevel) pwd ;;
            --verify) echo old ;;
            HEAD) echo current ;;
        esac ;;
    ls-tree)
        echo crates/example/benches/edit.rs
        printf 'crates/example/src/module_%05d.rs\\n' {1..12000} ;;
    worktree)
        if [[ "$2" == add ]]; then
            echo 'checking out the baseline'
            exit 27
        fi ;;
    *) exit 28 ;;
esac
`, { mode: 0o755 });
    writeFileSync(join(bin, "cargo"), "#!/usr/bin/env bash\nexit 29\n", { mode: 0o755 });
    const run = spawnSync(bash(), ["-c", 'export PATH="$PWD/bin:$PATH"; exec bash "$1" old', "bench-test", script], {
      cwd: dir,
      encoding: "utf8",
    });
    assert.ifError(run.error);
    assert.match(run.stdout, /checking out the baseline/, run.stderr);
    assert.equal(run.status, 27, run.stderr);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

/** Runs bench-ab.sh with `args` (commit `old` by default) and fake `git`, `cargo` and `node` that log their calls;
 * `compare` is the shell code of the fake `bench-compare`, `files` are more files of the tree, `env` more variables.
 * Every commit but `gone` exists. Returns the run and the logged calls. */
function runWithFakes(compare, { args = ["old"], files = {}, env = {} } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "noesis-bench-ab-"));
  try {
    const bin = join(dir, "bin");
    mkdirSync(bin);
    mkdirSync(join(dir, "crates", "example", "benches"), { recursive: true });
    mkdirSync(join(dir, "ci"));
    mkdirSync(join(dir, "corpus"));
    copyFileSync(fileURLToPath(new URL("accepted-base.sh", import.meta.url)), join(dir, "ci", "accepted-base.sh"));
    for (const [name, text] of Object.entries({ "corpus/manifest.tsv": "files\n", ...files })) writeFileSync(join(dir, name), text);
    writeFileSync(join(bin, "node"), `#!/usr/bin/env bash\necho "node $1 \${3:-}" >> "$PWD/calls.log"\n`, { mode: 0o755 });
    const log = join(dir, "calls.log");
    writeFileSync(join(bin, "git"), `#!/usr/bin/env bash
case "$1" in
    rev-parse)
        case "$2" in
            --show-toplevel) pwd ;;
            --verify) commit="\${4%%^*}"; [[ -n "$commit" && "$commit" != gone ]] || exit 1; echo "$commit" ;;
            HEAD) echo current ;;
        esac ;;
    ls-tree) echo crates/example/benches/edit.rs ;;
    show) cat corpus/manifest.tsv ;;
    worktree)
        if [[ "$2" == add ]]; then
            mkdir -p "$4/crates/example/benches"
            echo "checkout $5" >> "${log}"
        fi ;;
    *) ;;
esac
`, { mode: 0o755 });
    writeFileSync(join(bin, "cargo"), `#!/usr/bin/env bash
where=current
[[ "$PWD" == */bench-base ]] && where=old
if [[ "$1" == bench ]]; then
    shift
    while [[ "$1" != -- ]]; do shift; done
    shift
    echo "bench $where in $(basename "$CRITERION_HOME"): $*" >> "${log}"
    exit 0
fi
shift 8
echo "compare $*" >> "${log}"
${compare}
`, { mode: 0o755 });
    const run = spawnSync(bash(), ["-c", 'export PATH="$PWD/bin:$PATH"; exec bash "$@"', "bench-test", script, ...args], {
      cwd: dir,
      env: { ...process.env, GITHUB_ACTIONS: "", GITHUB_STEP_SUMMARY: "", ...env },
      encoding: "utf8",
    });
    assert.ifError(run.error);
    const calls = existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : [];
    return { run, calls };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("regressions are measured again in the other order, and only those confirmed fail", () => {
  const { run, calls } = runWithFakes(`case "$*" in
    *--regressed-filter*) echo '^(command/add/pizza\.ttl)$' ;;
    *--confirm*) echo 'confirmed table'; exit 0 ;;
    *) echo 'first table'; exit 1 ;;
esac`);
  assert.deepEqual(calls, [
    "checkout old",
    "bench old in bench-ab: --save-baseline base",
    "bench current in bench-ab: --baseline-lenient base",
    "compare --baseline base --expect-comparison",
    "compare --baseline base --regressed-filter",
    "bench current in bench-ab-again: --save-baseline again ^(command/add/pizza\.ttl)$",
    "bench old in bench-ab-again: --baseline-lenient again ^(command/add/pizza\.ttl)$",
    calls.at(-1),
  ]);
  assert.match(calls.at(-1), /^compare --baseline base --confirm \S*\/target\/bench-ab-again$/);
  assert.match(run.stdout, /confirmed table/);
  assert.doesNotMatch(run.stdout, /first table/);
  assert.equal(run.status, 0, run.stderr);
});

test("without a regression nothing is measured again", () => {
  const { run, calls } = runWithFakes(`echo 'first table'; exit 0`);
  assert.deepEqual(calls, [
    "checkout old",
    "bench old in bench-ab: --save-baseline base",
    "bench current in bench-ab: --baseline-lenient base",
    "compare --baseline base --expect-comparison",
  ]);
  assert.equal(run.status, 0, run.stderr);
});

test("a commit to compare with that does not exist fails before anything is measured", () => {
  const { run, calls } = runWithFakes("exit 0", { args: ["gone"], env: { GITHUB_ACTIONS: "true" } });
  assert.equal(run.status, 2, run.stderr);
  assert.match(run.stderr, /^::error::.*no commit 'gone' to compare with/m);
  assert.deepEqual(calls, []);
});

test("without a commit to compare with the current benchmarks are measured alone", () => {
  const { run, calls } = runWithFakes("echo table", { args: ["--", "load/"] });
  assert.equal(run.status, 0, run.stderr);
  assert.deepEqual(calls, ["bench current in bench-ab: --save-baseline current load/", "compare --baseline base"]);
});

/** The commit typing was compared with, if any. */
const typingBase = ({ calls }) => /^node ci\/typing-ab\.mjs (.*)$/.exec(calls.find((call) => call.startsWith("node ci/typing-ab.mjs")))[1];
const ACCEPTED = "0123456789abcdef0123456789abcdef01234567";

test("typing is compared with the last green run while no other start is accepted", () => {
  const typing = (entry, green) =>
    runWithFakes("exit 0", { args: ["--typing", "old"], files: { "ci/typing-base": `# The reason.\n${entry}\n` }, env: { NOESIS_TYPING_GREEN: green } });
  assert.equal(typingBase(typing("", "green")), "green");
  assert.equal(typingBase(typing(ACCEPTED, "green")), "green", "the fake says that it is newer");
  assert.equal(typingBase(typing(ACCEPTED, "")), ACCEPTED);
  const none = typing("", "");
  assert.equal(typingBase(none), "");
  assert.match(none.run.stderr, /no baseline for typing/);
  assert.equal(none.run.status, 0);
  const broken = typing("0123", "green");
  assert.equal(broken.run.status, 1);
  assert.match(broken.run.stderr, /must hold one full commit id/);
  assert.deepEqual(broken.calls, []);
});
