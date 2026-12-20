<!--
  Detached tool window sharing its owner’s core. Opens and selects targets in the project window;
  the native close action docks the tool again.
-->
<script lang="ts">
  import { app } from "../lib/actions/platform.svelte";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount, tick } from "svelte";
  import { commands, events, type ToolStartup, type ToolTarget } from "../lib/api/bindings";
  import { call } from "../lib/api/core";
  import { logError } from "../lib/shell/errors";
  import WindowButtons from "../lib/shell/WindowButtons.svelte";
  import { targetOf, toolTargetOf } from "../lib/shell/transfer";
  import ViewHost from "../lib/shell/ViewHost.svelte";
  import { Workspace, type TabKind, type TabTarget } from "../lib/shell/workspace.svelte";
  import { TOOLS, type ToolId } from "../lib/tools/layout.svelte";
  import { isTool, RemoteLayout } from "../lib/tools/windowed.svelte";
  import ToolView from "../lib/tools/ToolView.svelte";

  const ws = new Workspace();
  let startup: ToolStartup | null = $state(null);
  let layout: RemoteLayout | null = $state(null);
  const mac = $derived(app.info.platform === "macos");

  const title = $derived(TOOLS.find((t) => t.id === startup?.id)?.title ?? "");
  const project = $derived(ws.project?.name ?? "");

  // The window's title follows the project's name.
  $effect(() => {
    if (title && project) void getCurrentWebviewWindow().setTitle(`${title} – ${project}`).catch(() => {});
  });

  /** What the project window opens or previews for `target`. */
  const toolTarget = (target: TabTarget, name?: string, kind?: TabKind): ToolTarget =>
    toolTargetOf(target, name ?? (target.type === "entity" ? target.iri : ""), kind ?? "Class");
  ws.redirect = (target, name, kind) => void call(commands.openFromTool(toolTarget(target, name, kind))).catch((err) => ws.report(err));
  ws.redirectSelect = ({ target, title, kind }) =>
    void call(commands.selectFromTool(toolTarget(target, title, kind))).catch((err) => ws.report(err));

  onMount(() => {
    const window = getCurrentWebviewWindow();
    const mirror = (target: ToolTarget | null) => ws.mirrorActive(target === null ? null : targetOf(target).target);
    /** Whether a change of the active tab was heard: newer than what the window starts with. */
    let heard = false;
    const active = events.activeTargetEvent(window).listen(({ payload }) => {
      heard = true;
      mirror(payload.target);
    });
    void (async () => {
      // Its first questions only after it hears the events of the core, from the state it starts with.
      await Promise.all([ws.listen(), active]);
      const started = await commands.toolStartup();
      if (!started || !isTool(started.id)) throw new Error(`no tool window ${started?.id ?? ""}`);
      ws.adopt(await call(commands.projectInfo()));
      if (!heard) mirror(started.active);
      layout = new RemoteLayout(started.id, RemoteLayout.slot(started.slot), (change) => void call(commands.changeTool(change)).catch(() => {}));
      startup = started;
      await tick();
      await commands.ready();
    })().catch((err) => {
      // Nobody sees this window yet: without it, the project window docks the tool again and says so.
      logError(err, "tool window");
      void window.close().catch(() => {});
    });
    return () => {
      void active.then((stop) => stop()).catch(() => {});
      ws.stop();
    };
  });
</script>

<ViewHost {ws} tabs={false}>
  <div class="win">
    <header class="top" class:mac data-tauri-drag-region>
      <span class="wtitle" data-tauri-drag-region>{title}</span>
      {#if project}<span class="proj" data-tauri-drag-region>{project}</span>{/if}
      <span class="sp" data-tauri-drag-region></span>
      <WindowButtons />
    </header>
    <div class="body">
      {#if startup && layout && ws.project}
        {#key ws.resyncs}<ToolView {ws} {layout} id={startup.id as ToolId} />{/key}
      {/if}
    </div>
  </div>
</ViewHost>

<style>
  :global(#app) {
    height: 100%;
  }
  .win {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-env);
  }
  .top {
    flex: none;
    height: 40px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 12px;
    user-select: none;
  }
  .top.mac {
    padding-left: 78px;
  }
  .wtitle {
    font-weight: 600;
    color: var(--text-strong);
  }
  .proj {
    color: var(--text-faint);
  }
  .sp {
    flex: 1;
    align-self: stretch;
  }
  .body {
    flex: 1;
    min-height: 0;
    margin: 0 6px 6px;
    display: flex;
    flex-direction: column;
  }
  .body > :global(section) {
    flex: 1;
    min-height: 0;
  }
</style>
