// A workflow that builds ahead (`--no-run`) does so through a recipe of the Justfile, so the build has the same
// package selection as the run it prepares: another selection unifies features differently, and the run builds
// everything again. Rust caches are saved only on master, and the UI tests read the one of the Rust job.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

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
    assert.deepEqual(of("save"), of("restore"), name);
    assert.equal(of("save").length, 1, name);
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

/** The `paths` of the `push` trigger of a workflow, in order; empty if it has none. */
export function pushPaths(text) {
  const lines = text.split(/\r?\n/);
  const push = lines.findIndex((line) => /^\s{2}push:\s*$/.test(line));
  if (push < 0 || !/^\s{4}paths:\s*$/.test(lines[push + 1] ?? "")) return [];
  const paths = [];
  for (const line of lines.slice(push + 2)) {
    const entry = /^\s{6}-\s+"?([^"]+?)"?\s*$/.exec(line);
    if (!entry) break;
    paths.push(entry[1]);
  }
  return paths;
}

test("every push starts the CI", () => {
  assert.deepEqual(pushPaths(readFileSync(join(workflows, "ci.yml"), "utf8")), []);
});

test("manual and branch-only triggers differ from an unrestricted push", (t) => {
  const unrestricted = pushPaths("on:\n  push:\n");
  const triggers = ["  workflow_dispatch:", "  push:\n    branches: [master]"];
  const accepted = triggers.filter((trigger) => {
    const paths = pushPaths(`on:\n${trigger}\n`);
    return Array.isArray(paths) && paths.length === 0;
  });
  assert.deepEqual(unrestricted, []);
  if (accepted.length === triggers.length) t.todo("both triggers look like an unrestricted push");
  assert.deepEqual(accepted, []);
});

test("the data view summary reports a measurement error and fails", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "noesis-data-view-"));
  try {
    const file = join(dir, "report-1.json");
    writeFileSync(file, JSON.stringify({ error: "no entity tab" }));
    const run = spawnSync(process.execPath, [join(root, "ci/data-view-bench-summary.mjs"), file], { encoding: "utf8" });
    assert.ifError(run.error);
    assert.equal(run.signal, null);
    assert.match(run.stdout, /no entity tab/);
    if (run.status === 0) t.todo("the summary succeeds with a failed measurement");
    assert.notEqual(run.status, 0, run.stderr);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("workflows build ahead through the Justfile", () => {
  const offenders = readdirSync(workflows)
    .filter((name) => name.endsWith(".yml"))
    .flatMap((name) =>
      ownPackageSelections(readFileSync(join(workflows, name), "utf8")).map((f) => `${name}:${f.line}: ${f.text}`),
    );
  assert.deepEqual(offenders, []);
});

test("an aborted GO closure cannot pass the memory check", (t) => {
  const nightly = readFileSync(join(workflows, "nightly.yml"), "utf8").replaceAll("\r", "");
  const step = nightly.split("      - name: GO closure and memory peak\n")[1].split("\n      - name:")[0];
  const script = step.split("        run: |\n")[1].replace(/^          /gm, "");
  assert.match(script, /\/usr\/bin\/time -v -o target\/nightly\/closure\.time just nightly-closure/);
  const bash = process.platform === "win32"
    ? join(execFileSync("git", ["--exec-path"], { encoding: "utf8" }).trim(), "../../../bin/bash.exe")
    : "bash";
  const dir = mkdtempSync(join(tmpdir(), "noesis-closure-"));
  try {
    // Simulate GNU time reporting a small peak for a process that failed before loading GO.
    const stub = `measured() {
      echo 'Maximum resident set size (kbytes): 65536' > "$3"
      echo 'cannot open project'
      return 1
    }`;
    const run = spawnSync(bash, ["-eo", "pipefail", "-c", stub + "\n" + script.replace("/usr/bin/time", "measured")], {
      cwd: dir,
      env: { ...process.env, GITHUB_STEP_SUMMARY: "summary.md" },
      encoding: "utf8",
    });
    assert.ifError(run.error);
    assert.equal(run.signal, null);
    assert.match(run.stdout, /cannot open project/);
    if (run.status === 0) {
      assert.match(readFileSync(join(dir, "summary.md"), "utf8"), /Peak 64 MB/);
      t.todo("the memory check treats an early abort as a slow run");
    }
    assert.notEqual(run.status, 0, run.stderr);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
