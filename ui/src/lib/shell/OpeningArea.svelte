<!-- Opening skeleton with restored tab titles, task progress and cancellation. -->
<script lang="ts">
  import Skeleton from "../view/Skeleton.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import TabButton from "./TabButton.svelte";
  import type { TabKind, Workspace } from "./workspace.svelte";
  import { t, worded } from "../i18n/i18n.svelte";

  let { ws, name, oncancel }: { ws: Workspace; name: string; oncancel: () => void } = $props();

  /** The task that opens the project: the first without a group. */
  const task = $derived(ws.tasks.find((t) => t.parent === null) ?? null);
  const progress = $derived(task?.progress ?? null);
  /** The tabs of the kept state, by title and badge, until the project is open; the focus mode has none. */
  const tabs = $derived(
    ws.restoring.map((t) => ({
      target: t.kind === "File" ? ({ type: "file", path: t.title } as const) : ({ type: "entity", iri: t.title } as const),
      kind: t.kind as TabKind,
      title: t.title,
      readOnly: false,
      preview: false,
      dirty: false,
    })),
  );
</script>

<div class="area">
  <div class="island">
    {#if tabs.length > 0 && !ws.restoringFocus}
      <div class="otabs" role="tablist" aria-label={t("menu-tabs")}>
        {#each tabs as tab, i (i)}
          <div class="otab"><TabButton {tab} active={ws.restoring[i]?.active ?? i === 0} first={i === 0} pinned={false} onactivate={() => {}} onclose={() => {}} onunpin={() => {}} /></div>
        {/each}
      </div>
    {/if}
    <Skeleton shape="entity" delay={0} quiet />
    <div class="card" role="status">
      <p>{t("opening-dots", { name })}</p>
      <div class="bar"><ProgressBar value={progress} label={t("opening", { name })} /></div>
      {#if task?.step}<p class="step">{worded(task.step)}</p>{/if}
      <button type="button" class="btn" onclick={oncancel}>{t("button-cancel")}</button>
    </div>
  </div>
</div>

<style>
  .area {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
  }
  .island {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    background: var(--bg-editor);
    border-radius: var(--radius-island);
    overflow: hidden;
  }
  /* As the tab bar of a group (`TabBar`), without its behaviour: the titles stand where they will be. */
  .otabs {
    --edge: var(--border);
    display: flex;
    height: var(--head-height);
    overflow: hidden;
    pointer-events: none;
    background:
      linear-gradient(var(--edge), var(--edge)) left bottom / 100% 1px no-repeat,
      var(--bg-tabbar);
  }
  .otab {
    position: relative;
    flex: none;
  }
  .card {
    position: absolute;
    inset: 0;
    margin: auto;
    width: 280px;
    height: fit-content;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 18px 20px;
    border-radius: var(--radius-popup);
    background: var(--bg-editor);
    box-shadow: 0 0 0 1px var(--border), var(--shadow-menu);
    color: var(--text-muted);
  }
  .card p {
    margin: 0;
  }
  .step {
    font-size: var(--size-small);
    color: var(--text-faint);
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bar {
    width: 100%;
    height: 3px;
    border-radius: 2px;
    overflow: hidden;
    background: var(--bg-control);
  }
</style>
