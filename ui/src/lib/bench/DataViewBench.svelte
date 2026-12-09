<!--
  Data view benchmark dialog. Automatic startup writes the report through finishDataViewBench and exits the app.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { commands } from "../api/bindings";
  import { call } from "../api/core";
  import type { Workspace } from "../shell/workspace.svelte";
  import { markdown, BENCH_ENTITY, run, type Report } from "./dataViewBench";

  let { ws, auto = false, onclose }: { ws: Workspace; auto?: boolean; onclose: () => void } = $props();
  let step = $state("");
  let report: Report | null = $state(null);
  let error = $state("");
  let running = $state(false);
  let copied = $state(false);

  async function start() {
    running = true;
    error = "";
    report = null;
    try {
      let tab = ws.tab(ws.active);
      if (!tab || tab.target.type !== "entity") {
        ws.openTab({ type: "entity", iri: BENCH_ENTITY });
        tab = ws.tab(ws.active);
        await new Promise((resolve) => setTimeout(resolve, 2500));
      }
      if (!tab) throw new Error("no entity tab");
      report = await run(ws, tab.id, (s) => (step = s));
      if (auto) await call(commands.finishDataViewBench(JSON.stringify(report, null, 2)));
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
      if (auto) await call(commands.finishDataViewBench(JSON.stringify({ error }))).catch(() => undefined);
    } finally {
      running = false;
      step = "";
    }
  }

  async function copy() {
    if (!report) return;
    await navigator.clipboard.writeText(markdown(report));
    copied = true;
  }

  onMount(() => {
    if (auto) void start();
  });
</script>

<div class="backdrop" role="presentation"></div>
<div class="dlg" role="dialog" aria-label="Data View Benchmark" aria-modal="true">
  <h2>Data View Benchmark</h2>
  <p class="muted">
    Runs on the open entity tab (or {BENCH_ENTITY} from <code>just data-view-bench</code>): scrolling, updating 50
    rows, scrolling the source text, typing until the editor shows it.
  </p>
  {#if running}<p class="step" aria-live="polite">{step || "Starting"}…</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if report}
    <pre class="md">{markdown(report)}</pre>
  {/if}
  <div class="actions">
    {#if report}<button type="button" class="btn" onclick={copy}>{copied ? "Copied" : "Copy as Markdown"}</button>{/if}
    <button type="button" class="btn pri" disabled={running} onclick={start}>Run</button>
    <button type="button" class="btn" disabled={running} onclick={onclose}>Close</button>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: var(--z-dialog);
    background: rgba(0, 0, 0, 0.3);
  }
  .dlg {
    position: fixed;
    z-index: var(--z-dialog);
    left: 50%;
    top: 12%;
    transform: translateX(-50%);
    width: min(820px, calc(100vw - 32px));
    background: var(--bg-popup);
    border: 1px solid var(--border-popup);
    border-radius: var(--radius-island);
    box-shadow: var(--shadow-dialog);
    padding: 16px 18px;
  }
  h2 {
    margin: 0 0 6px;
    font-size: 15px;
  }
  .muted {
    color: var(--text-muted);
    margin: 0 0 10px;
  }
  .step {
    color: var(--text-soft);
  }
  .error {
    color: var(--error-text);
  }
  .md {
    font-family: var(--font-mono);
    font-size: var(--size-list);
    background: var(--bg-sunken);
    padding: 10px;
    border-radius: var(--radius-popup);
    white-space: pre-wrap;
  }
  .actions {
    display: flex;
    gap: 8px;
    justify-content: flex-end;
  }
</style>
