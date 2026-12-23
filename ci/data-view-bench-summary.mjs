// Reports of the data view benchmark as one Markdown table:
// `node ci/data-view-bench-summary.mjs [--runs <n>] <report.json>...`. The workflow writes it to the job summary, so
// the values of all runs can be copied at once. Every report gets its row; afterwards it fails if a run reported an
// error, a report cannot be read or lacks a measurement, or there are not `n` reports (at least one without `--runs`).
import { readFileSync } from "node:fs";
import { basename } from "node:path";

const fps = (s) => (s ? `${s.meanFps} / ${s.low1Fps}` : "–");
const ms = (t) => (t ? `${t.median} (${t.p95})` : "–");

/** What every run measures, with the field that holds its value. */
const MEASURES = {
  scroll: "meanFps",
  scrollAll: "meanFps",
  updateUi: "median",
  updateScript: "median",
  updateTotal: "median",
  sourceScroll: "meanFps",
  typing: "median",
};

/** The view the benchmark is about has 10 000 rows; one with fewer is another view, or part of it is folded. */
const ROWS = 9_900;

const args = process.argv.slice(2);
let expected = null;
if (args[0] === "--runs") {
  expected = Number(args[1]);
  args.splice(0, 2);
}

const lines = [
  "| Report | WebView · Hz | Scroll 3000 px/s | Whole pass | 50 rows UI (p95) | Script | Arrange / flatten / index / DOM | Event to painted (p95) | Source scroll | List : source | Typing |",
  "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
];
const problems = [];
const notes = [];
for (const file of args) {
  const name = basename(file, ".json");
  let r;
  try {
    r = JSON.parse(readFileSync(file, "utf8"));
    if (r === null || typeof r !== "object") throw new Error("no report");
  } catch (err) {
    lines.push(`| ${name} | ${err.message} |`);
    problems.push(`${name}: ${err.message}`);
    continue;
  }
  if (r.error) {
    lines.push(`| ${name} | error: ${r.error} |`);
    problems.push(`${name}: ${r.error}`);
    continue;
  }
  const p = r.updateParts;
  lines.push(
    [
      name,
      `${r.info?.webview ?? "?"} · ${r.refreshHz ?? "?"}`,
      fps(r.scroll),
      fps(r.scrollAll),
      ms(r.updateUi),
      r.updateScript?.median ?? "–",
      p ? `${p.arrange.median} / ${p.flatten.median} / ${p.index.median} / ${p.dom.median}` : "–",
      ms(r.updateTotal),
      fps(r.sourceScroll),
      r.listToSource ?? "–",
      r.typing?.median ?? "–",
    ].join(" | ").replace(/^/, "| ") + " |",
  );
  const missing = Object.entries(MEASURES).filter(([key, value]) => typeof r[key]?.[value] !== "number");
  if (missing.length > 0) {
    problems.push(`${name}: not measured: ${missing.map(([key]) => key).join(", ")}`);
  }
  if (!(r.rows >= ROWS)) problems.push(`${name}: ${r.rows ?? "no"} rows instead of ${ROWS} or more`);
  notes.push(...(r.notes ?? []).map((note) => `- ${name}: ${note}`));
}
if (expected !== null && !(Number.isInteger(expected) && expected > 0)) {
  problems.push("the number of runs is not a positive whole number");
} else if (args.length !== (expected ?? Math.max(args.length, 1))) {
  problems.push(`${args.length} reports of ${expected ?? "at least 1"} runs`);
}
if (notes.length > 0) lines.push("", ...notes);
if (problems.length > 0) lines.push("", ...problems.map((problem) => `- **failed**: ${problem}`));
console.log(lines.join("\n"));
process.exitCode = problems.length > 0 ? 1 : 0;
