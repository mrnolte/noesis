// The data view benchmark: scrolling a view of 10 000 rows, the update of 50 rows after an event,
// scrolling the source text, and typing until the structured editor shows it. Frame times come from
// requestAnimationFrame. The report is a table („Copy as Markdown“) and, with `--data-view-bench`, a JSON file; it
// names the WebView and the refresh rate, and splits the script time of an update.

import { commands, type AxiomIdDto, type SystemInfo } from "../api/bindings";
import { call } from "../api/core";
import type { PatchTiming, Workspace } from "../shell/workspace.svelte";
import { foreign } from "../i18n/i18n.svelte";

/** The entity of the generated data (`cargo run -p testkit --bin data-view-bench-data`). */
export const BENCH_ENTITY = "http://example.org/pt2#Big";

interface FrameStats {
  frames: number;
  meanFps: number;
  /** The fps of the slowest 1 % of frames. */
  low1Fps: number;
  /** The share of frames longer than 18 ms. */
  slowShare: number;
}

export interface Times {
  runs: number;
  median: number;
  p95: number;
  max: number;
}

/** Where the script time of an update goes. */
interface UpdateParts {
  /** `patchEntity`: the patch applied to the arranged view. */
  arrange: Times;
  flatten: Times;
  /** The height index of the list. */
  index: Times;
  /** The rest until the DOM is updated: Svelte, mounting the new rows. */
  dom: Times;
}

export interface Report {
  system: string;
  /** OS, WebView version, under Linux the session (from the app). */
  info: SystemInfo | null;
  /** The refresh rate, estimated from the frame intervals while idle. */
  refreshHz: number | null;
  date: string;
  rows: number;
  /** Scrolling at 3000 px/s for 10 s. */
  scroll: FrameStats | null;
  /** One pass over the whole list in 15 s. */
  scrollAll: FrameStats | null;
  /** From the patch data in JS to the painted frame (≤ 16 ms). */
  updateUi: Times | null;
  /** From the patch data in JS to the updated DOM, without layout, paint and waiting for the frame. */
  updateScript: Times | null;
  updateParts: UpdateParts | null;
  /** From the event to the painted frame, fetching included (≤ 50 ms). */
  updateTotal: Times | null;
  sourceScroll: FrameStats | null;
  /**
   * Mean fps of the list at 3000 px/s divided by mean fps of the source text in the same run (the measure
   * for the fallback under Linux).
   */
  listToSource: number | null;
  /** From the keystroke to the structured editor painted (≤ 300 ms). */
  typing: Times | null;
  notes: string[];
}

const frame = () => new Promise<number>((resolve) => requestAnimationFrame((t) => resolve(t)));
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function frameStats(intervals: number[]): FrameStats {
  const sorted = [...intervals].sort((a, b) => b - a);
  const mean = intervals.reduce((s, d) => s + d, 0) / Math.max(1, intervals.length);
  const worst = sorted.slice(0, Math.max(1, Math.ceil(sorted.length / 100)));
  const worstMean = worst.reduce((s, d) => s + d, 0) / worst.length;
  return {
    frames: intervals.length,
    meanFps: round(1000 / mean),
    low1Fps: round(1000 / worstMean),
    slowShare: round(intervals.filter((d) => d > 18).length / Math.max(1, intervals.length), 3),
  };
}

export function times(values: number[]): Times {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (q: number) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? 0;
  return { runs: values.length, median: round(at(0.5)), p95: round(at(0.95)), max: round(sorted[sorted.length - 1] ?? 0) };
}

function round(value: number, digits = 1): number {
  const f = 10 ** digits;
  return Math.round(value * f) / f;
}

/** The refresh rate: the median frame interval while nothing happens, over `frames` frames. */
async function refreshRate(frames = 60): Promise<number> {
  const intervals: number[] = [];
  let last = await frame();
  for (let i = 0; i < frames; i++) {
    const now = await frame();
    intervals.push(now - last);
    last = now;
  }
  intervals.sort((a, b) => a - b);
  return round(1000 / intervals[Math.floor(intervals.length / 2)]);
}

/** Scrolls `element` at `speed` px/s from top to bottom and returns the frame intervals. */
async function scrollRun(element: HTMLElement, speed = 3000, limit = 20000): Promise<number[]> {
  element.scrollTop = 0;
  await frame();
  const intervals: number[] = [];
  let last = await frame();
  const start = last;
  while (element.scrollTop + element.clientHeight < element.scrollHeight - 1 && last - start < limit) {
    const now = await frame();
    intervals.push(now - last);
    element.scrollTop = ((now - start) / 1000) * speed;
    last = now;
  }
  return intervals;
}

/** Waits for the next patch of tab `tab` that is painted. */
function nextPatch(ws: Workspace, tab: string, timeout = 10000): Promise<PatchTiming | null> {
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      ws.onPatched = null;
      resolve(null);
    }, timeout);
    ws.onPatched = (timing) => {
      if (timing.tab !== tab) return;
      clearTimeout(timer);
      ws.onPatched = null;
      resolve(timing);
    };
  });
}

/** Runs the benchmark on the entity tab `tab` of `ws`; `log` reports progress. */
export async function run(ws: Workspace, tabId: string, log: (step: string) => void): Promise<Report> {
  const notes: string[] = [];
  const tab = ws.tab(tabId);
  const handle = ws.views.get(tabId);
  if (!tab || !handle) throw new Error("open the entity tab first");
  tab.mode = "editor";
  // Everything open, also the usages: the list holds all rows.
  handle.foldAll(true);
  await sleep(300);
  const list = handle.list();
  const element = list?.element();
  if (!element) throw new Error("the view has no list yet");
  const rows = handle.items().length;
  const info = await commands.systemInfo().catch(() => null);
  const refreshHz = await refreshRate();
  log(`Scrolling ${rows} rows`);
  await scrollRun(element, 3000, 5000); // warm up
  const scroll = frameStats(await scrollRun(element, 3000, 10000));
  log("Scrolling over the whole list");
  const speed = Math.max(3000, element.scrollHeight / 15);
  const scrollAll = frameStats(await scrollRun(element, speed, 20000));
  if (scroll.frames === 0 || scrollAll.frames === 0)
    notes.push(`scrolling: the list did not scroll (${element.clientHeight} of ${element.scrollHeight} px, ${ws.active === tabId ? "in front" : "behind another tab"})`);

  log("Updating 50 rows");
  const view = handle.view();
  const docs = view?.documents.filter((d) => d.editable) ?? [];
  let updateUi: Times | null = null;
  let updateScript: Times | null = null;
  let updateParts: UpdateParts | null = null;
  let updateTotal: Times | null = null;
  if (view && docs.length >= 2) {
    const from = view.documents.find((d) => d.id === ws.current) ?? docs[0];
    const to = docs.find((d) => d.id !== from.id) ?? docs[1];
    // 50 rows of the description, scrolled into view.
    const group = view.sections.find((s) => s.id === "description")?.groups.find((g) => g.entries.length >= 50);
    let ids: AxiomIdDto[] =
      group?.entries.flatMap((e) => (e.type === "row" && e.row.provenance.doc === from.id ? [e.row.id] : [])).slice(0, 50) ?? [];
    const index = handle.items().findIndex((it) => group !== undefined && it.key === `g:${group.id}`);
    if (index >= 0) list?.scrollToIndex(index, "start");
    await sleep(300);
    const ui: number[] = [];
    const script: number[] = [];
    const total: number[] = [];
    const parts = { arrange: [] as number[], flatten: [] as number[], index: [] as number[], dom: [] as number[] };
    let target = to.id;
    for (let i = 0; i < 20 && ids.length === 50; i++) {
      const painted = nextPatch(ws, tabId);
      const applied = await call(
        commands.execute({ label: foreign("Benchmark Move"), commands: [{ type: "MoveComponents", ids, to: target }], expected: ws.revision }),
      );
      const timing = await painted;
      if (timing) {
        ui.push(timing.painted - timing.data);
        script.push(timing.updated - timing.data);
        total.push(timing.painted - timing.received);
        parts.arrange.push(timing.arranged - timing.data);
        parts.flatten.push(timing.flatten);
        parts.index.push(timing.index);
        parts.dom.push(timing.updated - timing.arranged - timing.flatten - timing.index);
      } else notes.push(`move ${i + 1}: no patch painted`);
      ids = applied.created;
      target = target === to.id ? from.id : to.id;
    }
    updateUi = ui.length > 0 ? times(ui) : null;
    updateScript = script.length > 0 ? times(script) : null;
    updateParts =
      script.length > 0
        ? { arrange: times(parts.arrange), flatten: times(parts.flatten), index: times(parts.index), dom: times(parts.dom) }
        : null;
    updateTotal = total.length > 0 ? times(total) : null;
    if (ids.length > 0 && target === from.id) {
      // Odd number of moves: put the axioms back.
      await call(commands.execute({ label: foreign("Benchmark Move Back"), commands: [{ type: "MoveComponents", ids, to: from.id }], expected: ws.revision }));
    }
  } else {
    notes.push("50-row update skipped: the view needs rows from two editable documents");
  }

  log("Scrolling the source text");
  const docTab = ws.tabs.find((t) => t.target.type === "ontology" && t.target.doc === ws.current);
  let sourceScroll: FrameStats | null = null;
  let typing: Times | null = null;
  if (docTab) {
    ws.active = docTab.id;
    docTab.mode = "source";
    await sleep(1500);
    const editor = ws.sources.get(docTab.id);
    const scroller = editor?.scrollDOM;
    if (scroller) {
      await scrollRun(scroller, 3000, 8000);
      sourceScroll = frameStats(await scrollRun(scroller, 3000, 15000));
    } else notes.push("source scroll skipped: no source editor");

    log("Typing until the editor shows it");
    if (editor) {
      const text = editor.state.doc.toString();
      const anchor = text.indexOf("rdfs:label");
      const values: number[] = [];
      for (let i = 0; i < 10 && anchor >= 0; i++) {
        const painted = nextPatch(ws, tabId, 5000);
        const start = performance.now();
        // A label of the entity gets one more character (the entity tab patches its row).
        const at = editor.state.doc.toString().indexOf('"', anchor) + 1;
        editor.dispatch({ changes: { from: at, insert: "x" }, userEvent: "input.type" });
        const timing = await painted;
        if (timing) values.push(timing.painted - start);
        else notes.push(`typing ${i + 1}: the structured editor did not update`);
        await sleep(1100);
      }
      typing = values.length > 0 ? times(values) : null;
    }
    ws.active = tabId;
  } else {
    notes.push("source steps skipped: no ontology tab of the current ontology");
  }
  return {
    system: navigator.userAgent,
    info,
    refreshHz,
    date: new Date().toISOString(),
    rows,
    scroll,
    scrollAll,
    updateUi,
    updateScript,
    updateParts,
    updateTotal,
    sourceScroll,
    listToSource: scroll && sourceScroll ? round(scroll.meanFps / sourceScroll.meanFps, 2) : null,
    typing,
    notes,
  };
}

/** The report as a Markdown table. */
export function markdown(report: Report): string {
  const f = (s: FrameStats | null) =>
    s ? `${s.meanFps} fps mean, ${s.low1Fps} fps 1 % low, ${(s.slowShare * 100).toFixed(1)} % > 18 ms (${s.frames} frames)` : "–";
  const t = (s: Times | null) => (s ? `median ${s.median} ms, p95 ${s.p95} ms, max ${s.max} ms (${s.runs} runs)` : "–");
  const p = report.updateParts;
  const info = report.info;
  const system = info ? `${info.os} · WebView ${info.webview ?? "?"}${info.session ? ` · ${info.session}` : ""} · ` : "";
  return [
    `Data View Benchmark · ${report.date} · ${report.system}`,
    "",
    `${system}${report.refreshHz ?? "?"} Hz`,
    "",
    "| Measure | Target | Result |",
    "| --- | --- | --- |",
    `| Scroll ${report.rows} rows at 3000 px/s | ≥ 55 fps | ${f(report.scroll)} |`,
    `| One pass over all rows in 15 s | ≥ 55 fps | ${f(report.scrollAll)} |`,
    `| 50 rows, patch data to painted | ≤ 16 ms | ${t(report.updateUi)} |`,
    `| 50 rows, patch data to DOM updated | – | ${t(report.updateScript)} |`,
    `| – arrange / flatten / height index / DOM (median) | – | ${p ? `${p.arrange.median} / ${p.flatten.median} / ${p.index.median} / ${p.dom.median} ms` : "–"} |`,
    `| 50 rows, event to painted | ≤ 50 ms | ${t(report.updateTotal)} |`,
    `| Scroll source text | ≥ 55 fps | ${f(report.sourceScroll)} |`,
    `| List to source text (mean fps) | ≥ 0.9 under Linux | ${report.listToSource ?? "–"} |`,
    `| Typing to structured editor | ≤ 300 ms | ${t(report.typing)} |`,
    ...(report.notes.length > 0 ? ["", ...report.notes.map((n) => `- ${n}`)] : []),
  ].join("\n");
}
