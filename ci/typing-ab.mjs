import { spawnSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { isEntry } from "../ui/scripts/entry.mjs";

const budget = 20;
/** The nextest profiles of this checkout: a comparison checkout may predate the profile that never stops a test. */
const nextestConfig = join(fileURLToPath(import.meta.url), "..", "..", ".config", "nextest.toml");
const timingRow = /^\| `([^`]+)` \| (\d+) \| [\d.]+ ms \| ([\d.]+) ms \| [\d.]+ ms \| [\d.]+ ms \| [\d.]+ ms \| [\d.]+ ms, [\d.]+ ms \|$/gm;

/** Reads the table printed by the ignored typing test, including on older comparison commits. */
export function readTypingRun(output, status) {
  const text = output.replace(/\x1b\[[0-9;]*m/g, "").replace(/\r/g, "");
  const rows = new Map();
  for (const [, file, bytes, p95] of text.matchAll(timingRow)) {
    if (rows.has(file) || !Number.isFinite(Number(p95))) throw new Error(`Invalid typing measurement for ${file}`);
    rows.set(file, { bytes: Number(bytes), p95: Number(p95) });
  }
  if (!rows.size) throw new Error("The typing test produced no measurements");
  const workloads = [...text.matchAll(/^typing workload: (.+)\t([0-9a-f]{16})$/gm)];
  for (const [, file, workload] of workloads) {
    const row = rows.get(file);
    if (!row || row.workload) throw new Error(`Invalid typing workload for ${file}`);
    row.workload = workload;
  }
  if (workloads.length && workloads.length !== rows.size) throw new Error("Incomplete typing workloads");
  if (status !== 0) {
    const failure = text.match(/^planning over 20 ms: (\[.*\])$/m);
    if (status !== 100 || !failure || !/^test result: FAILED\. 0 passed; 1 failed;/m.test(text)) {
      throw new Error(`The typing test failed with status ${status}`);
    }
    const measured = new Map([...rows].map(([file, row]) => [`${file}: ${row.p95.toFixed(1)} ms`, row]));
    const misses = JSON.parse(failure[1]);
    if (!Array.isArray(misses) || misses.length === 0 || !misses.every((miss) => measured.get(miss)?.p95 >= budget)) {
      throw new Error("The typing test failure does not match its measurements");
    }
    for (const miss of misses) {
      const row = measured.get(miss);
      if (row.p95 === budget) row.overBudget = true;
    }
  }
  return rows;
}

function verifyRuns(runs) {
  const first = runs[0];
  for (const run of runs.slice(1)) {
    if (run.size !== first.size || [...first].some(([file, { bytes, workload }]) => {
      const row = run.get(file);
      return row?.bytes !== bytes || row.workload !== workload;
    })) {
      throw new Error("The typing corpus changed between repetitions");
    }
  }
}

/** Compares planning p95 per file and requires both pairs to exceed the same margins. */
export function compareTyping(base, current) {
  verifyRuns(current);
  if (base) {
    if (base.length !== current.length) throw new Error("Missing typing comparison run");
    verifyRuns(base);
  }
  return [...current[0]].map(([file, { bytes, workload }]) => {
    const old = base?.map((run) => run.get(file));
    const newRows = current.map((run) => run.get(file));
    const next = newRows.map(({ p95 }) => p95);
    const comparable = old?.every((row) => row?.bytes === bytes && (!row.workload || !workload || row.workload === workload));
    const regression = comparable && next.every((p95, i) => {
      const currentTenths = Math.round(p95 * 10);
      const baseTenths = Math.round(old[i].p95 * 10);
      return currentTenths - baseTenths >= 10 && 10 * currentTenths > 11 * baseTenths;
    });
    return {
      file,
      base: comparable ? old.map(({ p95 }) => p95) : null,
      current: next,
      overBudget: newRows.some(({ p95, overBudget }) => p95 > budget || overBudget),
      regression: Boolean(regression),
    };
  });
}

function run(command, args, cwd, inherit = false) {
  const result = spawnSync(command, args, { cwd, encoding: "utf8", stdio: inherit ? "inherit" : "pipe" });
  if (result.error) throw result.error;
  if (result.signal) throw new Error(`${command} ended with ${result.signal}`);
  return result;
}

function measure(cwd, requireWorkloads = false) {
  const config = run("just", ["--evaluate", "nightly_packages"], cwd);
  if (config.status !== 0 || !config.stdout.trim()) throw new Error(`Could not read the nightly packages\n${config.stderr}`);
  const result = run("cargo", ["nextest", "run", "--release", "--config-file", nextestConfig, "--profile", "nightly",
    ...config.stdout.trim().split(/\s+/), "--run-ignored", "only", "--no-capture", "-E", "test(/(^|::)block_reparse_within_limit$/)"], cwd);
  const output = `${result.stdout}\n${result.stderr}`;
  try {
    const rows = readTypingRun(output, result.status);
    if (requireWorkloads && [...rows.values()].some((row) => !row.workload)) {
      throw new Error("The current typing test did not report its edit workloads");
    }
    return rows;
  } catch (error) {
    console.error(output);
    throw error;
  }
}

function main(basePath, baseSha) {
  const currentPath = process.cwd();
  const paths = basePath ? [basePath, currentPath] : [currentPath];
  for (const path of paths) {
    if (run("just", ["nightly-build"], path, true).status !== 0) throw new Error(`Could not build typing test in ${path}`);
  }
  console.log(basePath ? `Typing: baseline ${baseSha}, current, current, baseline` : "Typing: current only (no baseline)");
  const old = basePath ? [measure(basePath)] : null;
  const next = [measure(currentPath, true)];
  if (old) {
    next.push(measure(currentPath, true));
    old.push(measure(basePath));
  }
  const report = compareTyping(old, next);
  const format = (values) => values?.map((value) => value.toFixed(1)).join(" / ") ?? "–";
  const lines = [
    "## Typing latency (planning p95 in ms)",
    "",
    basePath ? `Baseline commit ${baseSha}. Both pairs must be over 10% and at least 1 ms slower to fail.` : "No comparable baseline. Absolute budget reported only.",
    "",
    "| File | Baseline | Current | Result |",
    "| --- | ---: | ---: | --- |",
    ...report.map((row) => {
      const notes = [row.regression && "regression", row.overBudget && "over 20 ms", !row.base && "no comparison"].filter(Boolean);
      return `| \`${row.file}\` | ${format(row.base)} | ${format(row.current)} | ${notes.join(", ") || "OK"} |`;
    }),
  ];
  if (old && [...old[0].values()].some(({ workload }) => !workload)) {
    lines.push("", "The baseline uses the legacy test with the same corpus manifest and fixed random seed. It does not report edit fingerprints.");
  }
  if (basePath && report.every((row) => !row.base)) {
    console.log(`${process.env.GITHUB_ACTIONS ? "::warning::" : ""}No typing measurement could be compared with ${baseSha}: its edits or files are others.`);
  }
  const summary = `${lines.join("\n")}\n`;
  console.log(summary);
  if (process.env.GITHUB_ACTIONS && report.some(({ overBudget }) => overBudget)) {
    console.log("::warning::Typing exceeded the 20 ms planning budget. See the typing comparison in the job summary.");
  }
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\n${summary}`);
  return report.some(({ regression }) => regression) ? 1 : 0;
}

if (isEntry(import.meta.url)) {
  try {
    process.exitCode = main(process.argv[2], process.argv[3]);
  } catch (error) {
    console.error(`Typing comparison: ${error.message}`);
    process.exitCode = 1;
  }
}
