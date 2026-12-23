import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash } from "./support/shell.mjs";

const script = fileURLToPath(new URL("bench-ab.sh", import.meta.url));

/** The bash 3.2 of macOS lacks `mapfile`, which the script needs; elsewhere its lack is a failure. */
const lacks = process.platform === "darwin" && spawnSync(bash(), ["-c", "type mapfile"]).status !== 0 ? "needs bash 4 or newer" : null;

test("a benchmark at the beginning of a large baseline tree is found", (t) => {
  if (lacks) return t.skip(lacks);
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

/** Runs bench-ab.sh against commit `old` with fake `git` and `cargo` that log their calls; `compare` is the shell code
 * of the fake `bench-compare`. Returns the run and the logged calls. */
function runWithFakes(compare) {
  const dir = mkdtempSync(join(tmpdir(), "noesis-bench-ab-"));
  try {
    const bin = join(dir, "bin");
    mkdirSync(bin);
    mkdirSync(join(dir, "crates", "example", "benches"), { recursive: true });
    const log = join(dir, "calls.log");
    writeFileSync(join(bin, "git"), `#!/usr/bin/env bash
case "$1" in
    rev-parse)
        case "$2" in
            --show-toplevel) pwd ;;
            --verify) echo old ;;
            HEAD) echo current ;;
        esac ;;
    ls-tree) echo crates/example/benches/edit.rs ;;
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
    const run = spawnSync(bash(), ["-c", 'export PATH="$PWD/bin:$PATH"; exec bash "$1" old', "bench-test", script], {
      cwd: dir,
      encoding: "utf8",
    });
    assert.ifError(run.error);
    const calls = readFileSync(log, "utf8").trim().split("\n");
    return { run, calls };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("regressions are measured again in the other order, and only those confirmed fail", (t) => {
  if (lacks) return t.skip(lacks);
  const { run, calls } = runWithFakes(`case "$*" in
    *--regressed-filter*) echo '^(command/add/pizza\.ttl)$' ;;
    *--confirm*) echo 'confirmed table'; exit 0 ;;
    *) echo 'first table'; exit 1 ;;
esac`);
  assert.deepEqual(calls, [
    "checkout old",
    "bench old in bench-ab: --save-baseline base",
    "bench current in bench-ab: --baseline-lenient base",
    "compare --baseline base",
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

test("without a regression nothing is measured again", (t) => {
  if (lacks) return t.skip(lacks);
  const { run, calls } = runWithFakes(`echo 'first table'; exit 0`);
  assert.deepEqual(calls, [
    "checkout old",
    "bench old in bench-ab: --save-baseline base",
    "bench current in bench-ab: --baseline-lenient base",
    "compare --baseline base",
  ]);
  assert.equal(run.status, 0, run.stderr);
});
