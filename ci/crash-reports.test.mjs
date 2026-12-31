// `crash-reports.sh` keeps the reports of a crashed app for the artifacts of the job (`shell.yml`).
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash } from "./support/shell.mjs";

const here = join(fileURLToPath(import.meta.url), "..");

/** What the script keeps of `reports` (name to text), and what it prints. */
function kept(reports) {
  const dir = mkdtempSync(join(tmpdir(), "noesis-crash-")).replaceAll("\\", "/");
  try {
    mkdirSync(`${dir}/reports`);
    for (const [name, text] of Object.entries(reports)) writeFileSync(`${dir}/reports/${name}`, text);
    const run = spawnSync(bash(), [join(here, "crash-reports.sh"), "app", `${dir}/out`], {
      encoding: "utf8",
      env: { ...process.env, REPORTS: `${dir}/reports`, WAIT: "0" },
    });
    assert.equal(run.status, 0, run.stderr);
    let files = [];
    try {
      files = readdirSync(`${dir}/out`);
    } catch {
      // Nothing was kept.
    }
    return { files, printed: run.stdout };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("only reports of the app are kept", () => {
  const { files } = kept({ "app-2026-01-02-030405.ips": "{}", "Dock-2026-01-02-030405.ips": "{}" });
  assert.deepEqual(files, ["app-2026-01-02-030405.ips"]);
});

test("without a report the step says so and does not fail", () => {
  const { files, printed } = kept({});
  assert.deepEqual(files, []);
  assert.match(printed, /no crash report of app/);
});

test("a report with a token stays out", () => {
  // One of letters and digits, one with the id of an app and a web token, and three after an escape.
  for (const token of [`ghs_${"a".repeat(36)}`, `ghs_12345_eyJhbGciOi.${"b".repeat(30)}.c-d_e`, `\\nghp_${"a".repeat(36)}`, `key%3Dgho_${"a".repeat(36)}`, `key\\u003dghp_${"a".repeat(36)}`]) {
    const { files, printed } = kept({ "app-1.ips": `{"text": "${token}"}`, "app-2.ips": "{}" });
    assert.deepEqual(files, ["app-2.ips"]);
    assert.match(printed, /left out, as it has a token: app-1\.ips/);
  }
});

test("a report with the name of a function that only looks like a token is kept", () => {
  const text = '{"symbol": "right_child_or_parent_kv_of_the_node"}\n{"symbol": "alloc::highs_and_lows_of_the_whole_tree"}\n';
  assert.deepEqual(kept({ "app-1.ips": text }).files, ["app-1.ips"]);
});

test("the workflow keeps the reports only when the pictures themselves fail, and stays red", () => {
  const text = readFileSync(join(here, "..", ".github", "workflows", "shell.yml"), "utf8");
  const steps = text.split(/\r?\n(?= {6}- )/);
  const pictures = steps.find((s) => s.includes("ci/shell-screenshots.sh target/shell"));
  assert.ok(pictures && !pictures.includes("continue-on-error"));
  assert.match(pictures, /^ {8}id: screenshots$/m);
  const failed = "if: failure() && steps.screenshots.outcome == 'failure' && runner.os == 'macOS'";
  const report = steps.find((s) => s.includes("ci/crash-reports.sh app target/shell-crash"));
  assert.ok(report?.includes(failed));
  const upload = steps.find((s) => s.includes("path: target/shell-crash"));
  assert.ok(upload?.includes(failed));
});
