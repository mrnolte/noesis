// A workflow that builds ahead (`--no-run`) does so through a recipe of the Justfile, so the build has the same
// package selection as the run it prepares: another selection unifies features differently, and the run builds
// everything again. Rust caches are saved only on master, and the UI tests read the one of the Rust job.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, globSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash, stepScript } from "./support/shell.mjs";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const workflows = join(root, ".github", "workflows");

/**
 * Commands of a workflow that build ahead with Cargo and their own package selection (`-p x`, `-px`, `--package x`,
 * `--package=x`). A command continued with `\` counts as one, reported at its first line.
 */
export function ownPackageSelections(text) {
  const commands = [];
  text.split(/\r?\n/).forEach((line, i) => {
    const last = commands.at(-1);
    if (last?.continued) {
      last.text += ` ${line.trim()}`;
      last.continued = /\\\s*$/.test(line);
    } else {
      commands.push({ line: i + 1, text: line.trim(), continued: /\\\s*$/.test(line) });
    }
  });
  return commands
    .map(({ line, text }) => ({ line, text: text.replace(/\\\s+/g, " ") }))
    .filter(({ text }) => /\bcargo\b/.test(text) && /\s--no-run\b/.test(text) && /(^|\s)(-p\s*\S|--package[\s=]\S)/.test(text));
}

test("a build ahead with its own package selection is found", () => {
  const workflow = [
    "steps:",
    "  - run: cargo nextest run --release -p model -p api --no-run",
    "  - run: just nightly-build",
    "  - run: cargo build --release -p app",
    "  - run: |",
    "      cargo nextest run --release \\",
    "        --package=model --no-run",
    "  - run: cargo bench -pmodel --no-run",
  ].join("\n");
  assert.deepEqual(
    ownPackageSelections(workflow).map((f) => f.line),
    [2, 6, 8],
  );
});

/**
 * The `with:` settings of every `Swatinem/rust-cache` step of a workflow, with the line of its `uses:`.
 */
export function rustCaches(text) {
  const lines = text.split(/\r?\n/);
  const caches = [];
  lines.forEach((line, i) => {
    const uses = /^(\s*)(?:- )?uses:\s*Swatinem\/rust-cache@/.exec(line);
    if (!uses) return;
    const settings = {};
    let j = i + 1;
    if (/^\s*with:\s*$/.test(lines[j] ?? "")) {
      const indent = /^\s*/.exec(lines[j + 1] ?? "")[0].length;
      for (j += 1; j < lines.length && /^\s*/.exec(lines[j])[0].length === indent && lines[j].trim(); j += 1) {
        const [key, ...value] = lines[j].trim().split(":");
        settings[key.trim()] = value.join(":").trim();
      }
    }
    caches.push({ line: i + 1, settings });
  });
  return caches;
}

const MASTER_ONLY = "${{ github.ref == 'refs/heads/master' }}";

test("the settings of a Rust cache are read", () => {
  const workflow = [
    "steps:",
    "  - uses: Swatinem/rust-cache@v2",
    "  - uses: Swatinem/rust-cache@v2",
    "    with:",
    "      shared-key: dev",
    `      save-if: ${MASTER_ONLY}`,
    "  - run: cargo build",
  ].join("\n");
  assert.deepEqual(rustCaches(workflow), [
    { line: 2, settings: {} },
    { line: 3, settings: { "shared-key": "dev", "save-if": MASTER_ONLY } },
  ]);
});

// GitHub keeps 10 GB of caches per repository and evicts the oldest beyond: caches saved on every branch push the
// ones of master out, and a branch reads only its own and master's. So only master saves.
test("only master saves a Rust cache", () => {
  const offenders = readdirSync(workflows)
    .filter((name) => name.endsWith(".yml"))
    .flatMap((name) =>
      rustCaches(readFileSync(join(workflows, name), "utf8"))
        .filter((c) => c.settings["save-if"] !== MASTER_ONLY && c.settings["save-if"] !== "false")
        .map((c) => `${name}:${c.line}`),
    );
  assert.deepEqual(offenders, []);
});

// The app scenes build the same debug binaries as the Rust job: they read its cache instead of building every
// dependency again under a key of their own.
test("the UI tests read the cache of the Rust job", () => {
  const read = (name) => rustCaches(readFileSync(join(workflows, name), "utf8"));
  const rust = read("ci.yml").map((c) => c.settings["shared-key"]);
  const ui = read("ui-tests.yml").map((c) => c.settings["shared-key"]);
  assert.equal(rust.length, 1);
  assert.ok(rust[0], "ci.yml names a shared key");
  assert.deepEqual(ui, rust);
  assert.deepEqual(read("ui-tests.yml").map((c) => c.settings["save-if"]), ["false"]);
});

/** The top-level `env:` entries of a workflow that are part of the key of a Rust cache. */
export function cacheEnv(text) {
  const lines = text.split(/\r?\n/);
  const start = lines.findIndex((line) => /^env:\s*$/.test(line));
  const env = {};
  if (start < 0) return env;
  for (const line of lines.slice(start + 1)) {
    if (/^\S/.test(line)) break;
    const entry = /^\s+([A-Z_][A-Z0-9_]*):\s*(.*)$/.exec(line);
    if (entry && /^(CARGO|RUST|CC|CFLAGS|CXX|CMAKE)/.test(entry[1])) env[entry[1]] = entry[2];
  }
  return env;
}

// The cache key holds a hash of these variables: one more in one of the two workflows and the UI tests miss the cache.
test("the UI tests build with the variables of the Rust job", () => {
  const env = (name) => cacheEnv(readFileSync(join(workflows, name), "utf8"));
  assert.ok(Object.keys(env("ci.yml")).length > 0);
  assert.deepEqual(env("ui-tests.yml"), env("ci.yml"));
});

// A restore and a save of the same cache that name different paths or keys never meet.
test("the browser cache is saved where it is restored", () => {
  for (const name of ["ci.yml", "ui-tests.yml"]) {
    const lines = readFileSync(join(workflows, name), "utf8").split(/\r?\n/);
    const of = (prefix) =>
      lines
        .map((line, i) => (new RegExp(`uses: actions/cache/${prefix}@`).test(line) ? lines.slice(i + 1, i + 6) : null))
        .filter(Boolean)
        .map((block) => block.filter((l) => /^\s+(path|key):/.test(l)).map((l) => l.trim()));
    const [saved, ...more] = of("save");
    assert.deepEqual(more, [], name);
    assert.ok(of("restore").length > 0, name);
    for (const restored of of("restore")) assert.deepEqual(restored, saved, name);
  }
});

// Without a session bus, every start of the app on Linux waits 25 s for a D-Bus timeout. The bus runs inside the
// display, so that the services it starts (the desktop portal) reach the display as well.
test("the app starts on a virtual display with a session bus of its own", () => {
  const offenders = readdirSync(workflows)
    .filter((name) => name.endsWith(".yml"))
    .flatMap((name) =>
      readFileSync(join(workflows, name), "utf8")
        .split(/\r?\n/)
        .map((line, i) => ({ line: i + 1, text: line }))
        .filter(({ text }) => /\bxvfb-run\b/.test(text) && !/^\s*#/.test(text) && !/\bxvfb-run\b(?:\s+(?:-a|-s\s+"[^"]*"))*\s+dbus-run-session\s+--\s/.test(text))
        .map(({ line }) => `${name}:${line}`),
    );
  assert.deepEqual(offenders, []);
});

/**
 * How a push starts a workflow: `every` (no condition), `some` (branches, tags, paths or anything else below `push`),
 * `never`, or `unknown` for a form of `on:` this does not read.
 */
export function pushTrigger(text) {
  const lines = text.split(/\r?\n/).filter((line) => line.trim() !== "" && !/^\s*#/.test(line));
  const on = lines.findIndex((line) => /^on:\s*(#.*)?$/.test(line));
  if (on < 0) return "unknown";
  const end = lines.findIndex((line, i) => i > on && /^\S/.test(line));
  const triggers = lines.slice(on + 1, end < 0 ? undefined : end);
  if (!/^ {2}\S/.test(triggers[0] ?? "")) return "unknown";
  const push = triggers.findIndex((line) => /^ {2}push\b/.test(line));
  if (push < 0) return "never";
  if (!/^ {2}push:\s*(#.*)?$/.test(triggers[push])) return "unknown";
  return /^ {4}/.test(triggers[push + 1] ?? "") ? "some" : "every";
}

test("every push starts the CI", () => {
  assert.equal(pushTrigger(readFileSync(join(workflows, "ci.yml"), "utf8")), "every");
});

test("missing, restricted and unknown triggers differ from an unrestricted push", () => {
  const of = (...lines) => pushTrigger(["name: CI", "", "on:", ...lines, "", "jobs:", "  push:", ""].join("\n"));
  assert.equal(of("  push:"), "every");
  assert.equal(of("  # Every push.", "  push:", "  # By hand as well.", "  workflow_dispatch:", "    inputs:"), "every");
  assert.equal(of("  workflow_dispatch:"), "never");
  assert.equal(of("  pull_request:", "    paths:", "      - ui/**"), "never");
  assert.equal(of("  push:", "    branches: [master]"), "some");
  assert.equal(of("  push:", "    paths-ignore:", "      - README.md"), "some");
  assert.equal(of("  push:", "    # Not everywhere.", "", "    tags: [v1]", "    paths:", "      - ui/**"), "some");
  assert.equal(of("  push: { branches: [master] }"), "unknown");
  assert.equal(of("    push:"), "unknown");
  assert.equal(pushTrigger("on: [workflow_dispatch]\njobs:\n"), "unknown");
  assert.equal(pushTrigger("jobs:\n  push:\n"), "unknown");
});

/** The files a `node --test` command starts, its patterns expanded; quotes as a shell takes them. */
export function startedTests(command) {
  const [, args] = /^node --test\s+(.*)$/.exec(command.trim()) ?? [];
  assert.ok(args, `no test run: ${command}`);
  return [...args.matchAll(/"([^"]*)"|(\S+)/g)]
    .flatMap((m) => globSync(m[1] ?? m[2], { cwd: root }))
    .map((file) => file.replaceAll("\\", "/"))
    .sort();
}

test("the tests a command starts are found by name and by pattern", () => {
  assert.deepEqual(startedTests("node --test ci/quick.test.mjs ci/missing.test.mjs"), ["ci/quick.test.mjs"]);
  assert.ok(startedTests('node --test "ci/*.test.mjs"').includes("ci/workflows.test.mjs"));
});

// A script test CI does not start guards nothing: a new one runs without being added to a list.
test("the CI and the recipe start every script test", () => {
  const listed = (...args) => execFileSync("git", ["ls-files", ...args, "-z", "--", "*.test.mjs"], { cwd: root, encoding: "utf8" });
  const all = [listed("--cached"), listed("--others", "--exclude-standard")]
    .flatMap((paths) => paths.split("\0").filter(Boolean))
    .filter((path) => existsSync(join(root, path)))
    .sort();
  assert.ok(all.length > 0);
  const recipe = /^ci-test:\s*\r?\n\s+(.*)$/m.exec(readFileSync(join(root, "Justfile"), "utf8"))[1];
  assert.deepEqual(startedTests(recipe), all, "just ci-test");
  assert.deepEqual(startedTests(stepScript(readFileSync(join(workflows, "ci.yml"), "utf8"), "CI scripts")), all, "ci.yml");
});

/** A report of the data view benchmark with every measurement. */
function report(changes = {}) {
  const scroll = { frames: 600, meanFps: 60, low1Fps: 55, slowShare: 0 };
  const times = { runs: 20, median: 8, p95: 12, max: 14 };
  return {
    info: { webview: "143.0" },
    refreshHz: 60,
    rows: 10102,
    scroll,
    scrollAll: scroll,
    updateUi: times,
    updateScript: times,
    updateParts: { arrange: times, flatten: times, index: times, dom: times },
    updateTotal: times,
    sourceScroll: scroll,
    listToSource: 1,
    typing: times,
    notes: [],
    ...changes,
  };
}

/** Runs the step „Summary“ of the workflow on `reports` (file name to report, or to its text), as GitHub runs it. */
function summarize(reports, runs = "3") {
  const dir = mkdtempSync(join(tmpdir(), "noesis-data-view-"));
  try {
    mkdirSync(join(dir, "target", "data-view-bench"), { recursive: true });
    for (const [name, content] of Object.entries(reports)) {
      writeFileSync(join(dir, "target", "data-view-bench", name), typeof content === "string" ? content : JSON.stringify(content));
    }
    const script = stepScript(readFileSync(join(workflows, "data-view-bench.yml"), "utf8"), "Summary");
    assert.match(script, /node ci\//);
    const run = spawnSync(bash(), ["--noprofile", "--norc", "-eo", "pipefail", "-c", script.replace("node ci/", 'node "$CI_DIR"/')], {
      cwd: dir,
      env: { ...process.env, CI_DIR: join(root, "ci").replaceAll("\\", "/"), RUNS: runs, GITHUB_STEP_SUMMARY: "summary.md" },
      encoding: "utf8",
    });
    assert.ifError(run.error);
    assert.equal(run.signal, null);
    assert.equal(readFileSync(join(dir, "summary.md"), "utf8"), run.stdout);
    return run;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("the data view summary passes with every value of every run", () => {
  const run = summarize({ "report-Linux-1.json": report(), "report-Linux-2.json": report(), "report-Linux-3.json": report() });
  assert.equal(run.status, 0, run.stdout + run.stderr);
  assert.equal(run.stdout.match(/^\| report-Linux-\d \| 143\.0 · 60 \|/gm)?.length, 3);
  assert.doesNotMatch(run.stdout, /failed/);
});

test("the data view summary shows every report and fails for one that failed, is unreadable or lacks a value", () => {
  const failing = [
    [{ error: "no entity tab" }, /no entity tab/],
    ["{", /JSON/],
    ["null", /no report/],
    [report({ typing: null, notes: ["typing 1: the structured editor did not update"] }), /typing 1: the structured editor did not update[^]*not measured: typing/],
    [report({ rows: 12 }), /12 rows instead of/],
    // What the page writes for a frame rate without a frame.
    [report({ scroll: { frames: 0, meanFps: null, low1Fps: null, slowShare: 0 } }), /not measured: scroll/],
  ];
  for (const [broken, reason] of failing) {
    const run = summarize({ "report-Linux-1.json": report(), "report-Linux-2.json": broken, "report-Linux-3.json": report() });
    assert.equal(run.status, 1, run.stdout + run.stderr);
    assert.match(run.stdout, reason);
    assert.equal(run.stdout.match(/^\| report-Linux-\d \|/gm)?.length, 3, "every report has its row");
  }
});

test("the data view summary fails without a report for every run", () => {
  assert.equal(summarize({}).status, 1);
  const short = summarize({ "report-Linux-1.json": report(), "report-Linux-2.json": report() });
  assert.equal(short.status, 1);
  assert.match(short.stdout, /2 reports of 3 runs/);
  assert.equal(summarize({}, "0").status, 1);
  assert.equal(summarize({ "report-Linux-1.json": report() }, "x").status, 1);
  assert.equal(spawnSync(process.execPath, [join(root, "ci/data-view-bench-summary.mjs")]).status, 1);
});

test("the reports of a failed data view run are uploaded", () => {
  const text = readFileSync(join(workflows, "data-view-bench.yml"), "utf8");
  assert.match(text, /- uses: actions\/upload-artifact@v\d+\r?\n\s+if: always\(\)/);
});

test("the UI tests fail for a scene without a reference and name the scenes not compared", () => {
  const steps = readFileSync(join(workflows, "ui-tests.yml"), "utf8").split(/^ {6}- /m);
  for (const project of ["components", "scenes", "nightly-scenes"]) {
    const step = steps.find((s) => s.includes(`vitest run --project ${project}`));
    assert.match(step, /^ {10}UI_REFERENCES: required$/m, project);
    assert.doesNotMatch(step, /--bail/, project);
  }
  const at = (text) => steps.findIndex((s) => s.includes(text));
  assert.ok(at("node ci/missing-scenes.mjs") > at("vitest run --project nightly-scenes"), "after all scenes");
  const last = steps.find((s) => s.includes("node ci/missing-scenes.mjs"));
  assert.match(last, /if: \$\{\{ !cancelled\(\) && steps\.scenes\.outcome != 'skipped' \}\}/);
});

// A flow that fails compares no picture, so it must not cost the references a run was started for; a part of them must
// not become the references either.
test("the accepted references are kept when all scenes ran through, whatever the flows did", () => {
  const steps = readFileSync(join(workflows, "ui-tests.yml"), "utf8").split(/^ {6}- /m);
  const upload = steps.find((s) => s.includes("name: ui-references-") && s.includes("uses: actions/upload-artifact"));
  const condition = /^ {8}if: \$\{\{ (.*) \}\}$/m.exec(upload)[1].split(" && ").sort();
  assert.deepEqual(condition, [
    "!cancelled()",
    "steps.components.outcome == 'success'",
    "steps.nightly-scenes.outcome == 'success'",
    "steps.references.outputs.accept == '1'",
    "steps.scenes.outcome == 'success'",
  ]);
  for (const id of ["components", "nightly-scenes", "references", "scenes"]) assert.ok(steps.some((s) => s.includes(`\n        id: ${id}\n`)), id);
});

// The values a scheduled run gives: there `inputs` is empty.
test("the UI tests run at night on master, on both systems, apart from the runs started by hand", () => {
  const text = readFileSync(join(workflows, "ui-tests.yml"), "utf8");
  const crons = (name) => [...readFileSync(join(workflows, name), "utf8").matchAll(/^ {4}- cron: "(.*)"$/gm)].map((m) => m[1]);
  assert.equal(crons("ui-tests.yml").length, 1);
  assert.notDeepEqual(crons("ui-tests.yml"), crons("nightly.yml"));
  assert.match(text, /^ {4}if: \$\{\{ github\.event_name != 'schedule' \|\| github\.ref == 'refs\/heads\/master' \}\}$/m);
  assert.match(text, /^ {2}group: .*\$\{\{ github\.event_name \}\}/m);
  assert.match(text, /system: \$\{\{ fromJSON\(.* \|\| '\["linux","windows"\]'\) \}\}/);
  for (const project of ["components", "scenes", "nightly-scenes", "flows", "nightly-flows"]) {
    assert.match(text, new RegExp(`vitest run --project ${project}( --bail 3)?"$`, "m"), project);
  }
});

/** What the step that loads the references decides, as `event`, with the input `accept`, where no run ever accepted. */
function acceptsFirst(event, accept) {
  const script = stepScript(readFileSync(join(workflows, "ui-tests.yml"), "utf8"), "Load the accepted references");
  const dir = mkdtempSync(join(tmpdir(), "noesis-accept-"));
  try {
    // `gh` finds no artifact; `jq` then counts none and names no run. It reads to the end, or writing to it fails.
    const stubs = `gh() { echo '[]'; }\njq() { cat > /dev/null; if [ "$1" = length ]; then echo 0; fi; }\n`;
    const env = { ...process.env, ACCEPT: accept, EVENT: event, NAME: "none", DIR: "none", GITHUB_REPOSITORY: "a/b", GITHUB_OUTPUT: "output" };
    const run = spawnSync(bash(), ["-eo", "pipefail", "-c", stubs + script.replaceAll("${{ matrix.system }}", "linux")], { cwd: dir, encoding: "utf8", env });
    assert.equal(run.status, 0, run.stderr);
    return readFileSync(join(dir, "output"), "utf8").trim();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a nightly run of the UI tests never accepts its pictures", () => {
  assert.equal(acceptsFirst("schedule", ""), "accept=");
  assert.equal(acceptsFirst("schedule", "1"), "accept=");
  assert.equal(acceptsFirst("workflow_dispatch", ""), "accept=1");
  assert.equal(acceptsFirst("workflow_dispatch", "1"), "accept=1");
});

test("workflows build ahead through the Justfile", () => {
  const offenders = readdirSync(workflows)
    .filter((name) => name.endsWith(".yml"))
    .flatMap((name) =>
      ownPackageSelections(readFileSync(join(workflows, name), "utf8")).map((f) => `${name}:${f.line}: ${f.text}`),
    );
  assert.deepEqual(offenders, []);
});

/**
 * Runs the step of the nightly run that measures the GO closure, with a test that prints `log` and ends with `status`,
 * and GNU time reporting a peak of `kb` (none: no value).
 */
function closureStep({ log = "", status = 0, kb }) {
  const script = stepScript(readFileSync(join(workflows, "nightly.yml"), "utf8"), "GO closure and memory peak");
  assert.match(script, /bash ci\/go-closure\.sh \/usr\/bin\/time -v -o target\/nightly\/closure\.time just nightly-closure/);
  const dir = mkdtempSync(join(tmpdir(), "noesis-closure-"));
  try {
    mkdirSync(join(dir, "ci"));
    copyFileSync(join(root, "ci/go-closure.sh"), join(dir, "ci/go-closure.sh"));
    writeFileSync(join(dir, "log"), log);
    const peak = kb === undefined ? "Command terminated by signal 9" : `Maximum resident set size (kbytes): ${kb}`;
    writeFileSync(join(dir, "measured"), `echo '${peak}' > "$3"; cat log; exit ${status}\n`);
    const run = spawnSync(bash(), ["-eo", "pipefail", "-c", script.replace("/usr/bin/time", "bash measured")], {
      cwd: dir,
      env: { ...process.env, GITHUB_ACTIONS: "true", GITHUB_STEP_SUMMARY: "summary.md" },
      encoding: "utf8",
    });
    assert.ifError(run.error);
    assert.equal(run.signal, null);
    return { status: run.status, out: run.stdout + run.stderr, summary: readFileSync(join(dir, "summary.md"), "utf8") };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const USABLE = "GO closure: 17 documents, usable after 8.3s, source texts after 12.7s\n";
const WITHIN = `${USABLE}GO closure measured: within 15 s\n`;
const OVER = `${USABLE}GO closure measured: over 15 s\n`;
/** 2.25 GiB in KiB. */
const PEAK = 2304 * 1024;

test("the memory check of the GO closure holds its limit exactly", () => {
  const at = closureStep({ log: WITHIN, kb: PEAK });
  assert.equal(at.status, 0, at.out);
  assert.match(at.summary, /Peak 2304 MB .* within 15 s/);
  assert.doesNotMatch(at.out, /::/);
  const above = closureStep({ log: WITHIN, kb: PEAK + 1 });
  assert.equal(above.status, 1, above.out);
  assert.match(above.out, /::error::GO closure: peak/);
});

test("a GO closure that opens slowly is a warning, and its memory limit holds", () => {
  const slow = closureStep({ log: OVER, status: 100, kb: PEAK });
  assert.equal(slow.status, 0, slow.out);
  assert.match(slow.out, /::warning::GO closure not usable within 15 s/);
  assert.equal(closureStep({ log: OVER, status: 100, kb: PEAK + 1 }).status, 1);
});

test("a GO closure without a whole measurement fails the memory check", () => {
  const small = 65536;
  for (const [what, run] of Object.entries({
    "ended before opening": { log: "cannot open project\n", status: 100, kb: small },
    "source texts missing": { log: `${USABLE}every source text is there\n`, status: 100, kb: small },
    "failed for another reason within the time": { log: WITHIN, status: 100, kb: small },
    "nothing ran": { log: "", status: 0, kb: small },
    "no memory peak": { log: WITHIN, status: 0 },
    "an empty memory peak": { log: WITHIN, status: 0, kb: "" },
    "slow without a memory peak": { log: OVER, status: 100 },
  })) {
    const { status, out } = closureStep(run);
    assert.equal(status, 1, `${what}: ${out}`);
    assert.match(out, /::error::/, what);
  }
});

test("the local nightly run passes over a slow GO closure only", () => {
  const recipe = /^nightly base=.*\r?\n((?: {4}.*\r?\n)+)/m.exec(readFileSync(join(root, "Justfile"), "utf8"))[1].split(/\r?\n/);
  assert.deepEqual(recipe.filter((line) => /^\s+-/.test(line)), [], "no line's failure is ignored");
  assert.ok(recipe.some((line) => /ci\/go-closure\.sh '\{\{just_executable\(\)\}\}' nightly-closure$/.test(line)));
  const dir = mkdtempSync(join(tmpdir(), "noesis-closure-"));
  try {
    const run = (log, status) => {
      writeFileSync(join(dir, "log"), log);
      return spawnSync(bash(), [join(root, "ci/go-closure.sh"), "bash", "-c", `cat log; exit ${status}`], { cwd: dir, encoding: "utf8" }).status;
    };
    assert.equal(run(WITHIN, 0), 0);
    assert.equal(run(OVER, 100), 0);
    assert.equal(run("error: could not compile\n", 101), 1);
    assert.equal(run(WITHIN, 100), 1);
    assert.equal(run("", 0), 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the GO closure test says what the memory check reads", () => {
  const source = readFileSync(join(root, "crates/api/tests/open_go_closure.rs"), "utf8");
  assert.match(source, /"GO closure measured: \{\} 15 s",\s+if within \{ "within" \} else \{ "over" \}/);
});
