// Reports of the data view benchmark as one Markdown table: `node ci/data-view-bench-summary.mjs <report.json>...`.
// The workflow writes it to the job summary, so the values of all runs can be copied at once.
import { readFileSync } from "node:fs";
import { basename } from "node:path";

const fps = (s) => (s ? `${s.meanFps} / ${s.low1Fps}` : "–");
const ms = (t) => (t ? `${t.median} (${t.p95})` : "–");

const lines = [
  "| Report | WebView · Hz | Scroll 3000 px/s | Whole pass | 50 rows UI (p95) | Script | Arrange / flatten / index / DOM | Event to painted (p95) | Source scroll | List : source | Typing |",
  "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
];
for (const file of process.argv.slice(2)) {
  let r;
  try {
    r = JSON.parse(readFileSync(file, "utf8"));
  } catch (err) {
    lines.push(`| ${basename(file)} | ${err.message} |`);
    continue;
  }
  if (r.error) {
    lines.push(`| ${basename(file)} | error: ${r.error} |`);
    continue;
  }
  const p = r.updateParts;
  lines.push(
    [
      basename(file, ".json"),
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
}
console.log(lines.join("\n"));
