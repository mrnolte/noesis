<!-- Current editable ontology and root tasks with progress and cancellation; imported ontologies remain read-only. In
     offline mode a notice that goes online on a click. -->
<script lang="ts">
  import { commands, type TaskStatusDto } from "../api/bindings";
  import { call } from "../api/core";
  import { icons } from "../icons";
  import Popup from "./Popup.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import { motion } from "./tabbar";
  import type { Workspace } from "./workspace.svelte";
  import { fileName } from "../paths";
  import { changeUiSetting, uiSettings } from "../settings.svelte";
  import { t, worded } from "../i18n/i18n.svelte";

  let { ws, format }: { ws: Workspace; format: string | null } = $props();

  const docs = $derived(ws.infos().map((info) => ({ info, ref: ws.documents.get(info.id) })));
  const editable = $derived(docs.filter((d) => d.ref?.editable ?? d.info.origin.type === "Project"));
  const imported = $derived(docs.filter((d) => !(d.ref?.editable ?? d.info.origin.type === "Project")));
  const name = (id: number) => {
    const path = ws.infos().find((d) => d.id === id)?.path.path;
    return ws.documents.get(id)?.name ?? (path === undefined ? "…" : fileName(path));
  };
  const tasks = $derived(ws.tasks.filter((t) => t.parent === null));
  const main = $derived(tasks[0] ?? null);

  /** What `task` does: its title, with its step if it says one. */
  const taskText = (task: TaskStatusDto) => worded(task.title) + (task.step ? ` · ${worded(task.step)}` : "");

  function withEstimate(label: string, task: TaskStatusDto) {
    const ms = task.eta_ms;
    if (ms === null) return label;
    const time = ms < 60_000 ? t("status-under-minute") : t("status-minutes-left", { minutes: Math.round(ms / 60_000) });
    return label + " · " + time;
  }
</script>

<footer class="status">
  <!-- An open popup belongs to its project. -->
  {#key ws.session}
    <Popup label={t("ontology-current")} above>
      {#snippet button({ open, toggle })}
        <button
          type="button"
          class="curo"
          aria-expanded={open}
          aria-haspopup="menu"
          title={t("status-saved-here")}
          disabled={ws.project === null}
          onclick={toggle}
        >
          <span class="lab">{t("ontology-current")}</span>
          {#if ws.project === null}
            <span class="bone cur-bone" class:still={motion() === 0} role="img" aria-label={t("loading")}></span>
          {:else if ws.current !== null}
            <span class="ont {ws.tagClass(ws.current)}"><span class="od"></span>{name(ws.current)}</span>
          {:else}
            <span class="none">{t("none")}</span>
          {/if}
        </button>
      {/snippet}
      {#snippet content(close)}
        <div class="mlab">{t("status-editable")}</div>
        {#each editable as d (d.info.id)}
          <button
            type="button"
            class="mi"
            role="menuitemradio"
            aria-checked={d.info.id === ws.current}
            onclick={() => {
              close();
              void ws.setCurrent(d.info.id);
            }}
          >
            <span class="chk">{d.info.id === ws.current ? "✓" : ""}</span><span class="od {ws.tagClass(d.info.id)}"></span><span
              class="mono">{name(d.info.id)}</span
            ><span class="kbd">{fileName(d.info.path.path)}</span>
          </button>
        {/each}
        {#if imported.length > 0}
          <div class="msep"></div>
          <div class="mlab">{t("status-imported")}</div>
          {#each imported as d (d.info.id)}
            <div class="mi" role="menuitem" aria-disabled="true">
              <span class="chk"></span><span class="od {ws.tagClass(d.info.id)}"></span><span class="mono">{name(d.info.id)}</span><span class="kbd"
                >{t("read-only")}</span
              >
            </div>
          {/each}
        {/if}
      {/snippet}
    </Popup>
    <span class="sp"></span>
    {#if main}
      <Popup label={t("status-tasks")} role="dialog" above end>
        {#snippet button({ open, toggle })}
          <button type="button" class="task" title={withEstimate(t("status-running"), main)} aria-expanded={open} onclick={toggle}>
            <span class="tt" title={withEstimate(taskText(main), main)}>{taskText(main)}</span>
            {#if tasks.length > 1}<span class="more">+{tasks.length - 1}</span>{/if}
            <span class="bar"><ProgressBar value={main.progress} track={false} /></span>
          </button>
        {/snippet}
        {#snippet content()}
          <div class="tasks">
            {#each tasks as task (task.id)}
              <div class="trow">
                <span class="tt">{withEstimate(taskText(task), task)}</span>
                <span class="bar"><ProgressBar value={task.progress} label={worded(task.title)} track={false} /></span>
                {#if task.cancellable}
                  <button
                    type="button"
                    class="ib sm"
                    title={t("button-cancel")}
                    aria-label={t("status-cancel", { task: worded(task.title) })}
                    onclick={() => void call(commands.cancelTask(task.id)).catch((e) => ws.report(e))}>{@html icons.x}</button
                  >
                {/if}
              </div>
            {/each}
          </div>
        {/snippet}
      </Popup>
    {/if}
  {/key}
  {#if uiSettings.current?.offline}
    <button
      type="button"
      class="offline"
      title={t("status-go-online")}
      onclick={() => void changeUiSetting({ offline: false }).catch((e) => ws.report(e))}
      ><span class="oi">{@html icons.globeX}</span>{t("status-offline")}</button
    >
  {/if}
  {#if format}<span title={t("status-format")}>{format}</span>{/if}
  <span title={t("status-encoding")}>UTF-8</span>
</footer>

<style>
  .status {
    flex: none;
    height: 28px;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 12px 0 6px;
    font-size: var(--size-list);
    color: var(--text-muted);
    white-space: nowrap;
  }
  .sp {
    flex: 1;
  }
  .cur-bone {
    width: 72px;
    height: 10px;
  }
  .curo {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 22px;
    padding: 0 8px;
    border: 0;
    background: none;
    border-radius: var(--radius-control);
    color: var(--text);
    cursor: pointer;
    font-size: var(--size-list);
  }
  .curo:hover:not(:disabled) {
    background: var(--hover-tint);
  }
  .curo:disabled {
    cursor: default;
  }
  .curo .lab {
    color: var(--text-muted);
  }
  .curo .ont {
    background: transparent;
    color: var(--text);
  }
  .none {
    color: var(--text-faint);
  }
  .mono {
    font-family: var(--font-mono);
    font-size: var(--size-list);
  }
  .task {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    border: 0;
    background: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: var(--size-list);
    height: 22px;
    padding: 0 6px;
    border-radius: var(--radius-control);
  }
  .task:hover,
  .offline:hover {
    background: var(--hover-tint);
  }
  .offline {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    border: 0;
    background: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: var(--size-list);
    height: 22px;
    padding: 0 6px;
    border-radius: var(--radius-control);
  }
  .oi {
    display: inline-flex;
    width: 14px;
    height: 14px;
  }
  .oi :global(svg) {
    width: 100%;
    height: 100%;
    fill: currentColor;
  }
  .tt {
    max-width: 280px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .more {
    color: var(--text-muted);
  }
  .bar {
    width: 90px;
    height: 3px;
    border-radius: 2px;
    background: var(--bg-control-hover);
    overflow: hidden;
    display: inline-block;
  }
  .tasks {
    min-width: 360px;
  }
  .trow {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 90px 22px;
    align-items: center;
    gap: 8px;
    padding: 4px 8px;
    font-size: var(--size-mono);
    color: var(--text);
  }
</style>
