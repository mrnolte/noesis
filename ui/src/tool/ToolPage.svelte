<!--
  Detached tool window sharing its owner’s core. Opens and selects targets in the project window;
  the native close action docks the tool again.
-->
<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount, tick } from "svelte";
  import { commands, events, type ToolGoal, type ToolStartup, type ToolTarget } from "../lib/api/bindings";
  import { call } from "../lib/api/core";
  import { logError } from "../lib/shell/errors";
  import { targetOf, toolTargetOf } from "../lib/shell/transfer";
  import SideWindow from "../lib/shell/SideWindow.svelte";
  import ViewHost from "../lib/shell/ViewHost.svelte";
  import { Workspace } from "../lib/shell/workspace.svelte";
  import { worded } from "../lib/i18n/i18n.svelte";
  import { TOOLS, type ToolId } from "../lib/tools/layout.svelte";
  import { isTool, ListGoals, RemoteLayout } from "../lib/tools/windowed.svelte";
  import ToolView from "../lib/tools/ToolView.svelte";

  const ws = new Workspace();
  let startup: ToolStartup | null = $state(null);
  let layout: RemoteLayout | null = $state(null);

  const title = $derived.by(() => {
    const tool = TOOLS.find((t) => t.id === startup?.id);
    return tool ? worded(tool.title) : "";
  });
  const project = $derived(ws.project?.name ?? "");

  // The window's title follows the project's name.
  $effect(() => {
    if (title && project) void getCurrentWebviewWindow().setTitle(`${title} – ${project}`).catch(() => {});
  });

  /** The project of this window: its project window may show another one when a click arrives there. */
  const root = () => ws.project?.root ?? "";
  ws.redirect = (destination) => void call(commands.openFromTool(root(), destination)).catch((err) => ws.report(err));
  ws.redirectSelect = ({ target, title, kind }) =>
    void call(commands.selectFromTool(root(), toolTargetOf(target, title, kind))).catch((err) => ws.report(err));

  /** What the project window leads to in the Entities or the Project window. */
  const goals = new ListGoals(() => ws.project?.root ?? null);
  /** Problems the project window leads to, until this window shows their project. */
  let waiting = $state.raw<{ project: string; ids: string[] } | null>(null);
  $effect(() => {
    if (waiting === null || waiting.project !== ws.project?.root) return;
    ws.problemGoal = { ids: waiting.ids, root: waiting.project };
    waiting = null;
  });
  function lead({ project, goal }: ToolGoal) {
    if (goal.type === "Problems") waiting = { project, ids: goal.ids };
    else goals.ask({ project, goal });
  }

  onMount(() => {
    const window = getCurrentWebviewWindow();
    const mirror = (target: ToolTarget | null) => ws.mirrorActive(target === null ? null : targetOf(target));
    /** Whether a change of the active tab was heard: newer than what the window starts with. */
    let heard = false;
    const active = events.activeTargetEvent(window).listen(({ payload }) => {
      heard = true;
      mirror(payload.target);
    });
    /** Takes what the project window leads to; the list goes there. Asked again once the window knows which it is. */
    const takeGoal = async () => {
      if (startup === null) return;
      const goal = await commands.takeToolGoal(startup.id).catch(() => null);
      if (goal) lead(goal);
    };
    const asked = events.toolGoalEvent(window).listen(() => void takeGoal());
    void (async () => {
      // Its first questions only after it hears the events of the core, from the state it starts with.
      await Promise.all([ws.listen(), active, asked]);
      const started = await commands.toolStartup();
      if (!started || !isTool(started.id)) throw new Error(`no tool window ${started?.id ?? ""}`);
      ws.adopt(await call(commands.projectInfo()));
      if (!heard) mirror(started.active);
      layout = new RemoteLayout(started.id, RemoteLayout.slot(started.slot), (change) => void call(commands.changeTool(change)).catch(() => {}));
      startup = started;
      // Asked for before this window could hear it.
      void takeGoal();
      await tick();
      await commands.ready();
    })().catch((err) => {
      // Nobody sees this window yet: without it, the project window docks the tool again and says so.
      logError(err, "ToolWindow");
      void window.close().catch(() => {});
    });
    return () => {
      void active.then((stop) => stop()).catch(() => {});
      void asked.then((stop) => stop()).catch(() => {});
      ws.stop();
    };
  });
</script>

<ViewHost {ws} tabs={false}>
  <SideWindow>
    {#snippet bar()}
      <span class="wtitle" data-tauri-drag-region>{title}</span>
      {#if project}<span class="proj" data-tauri-drag-region>{project}</span>{/if}
    {/snippet}
    {#if startup && layout && ws.project}
      {#key ws.resyncs}<ToolView {ws} {layout} id={startup.id as ToolId} locate={goals.locate} onlocated={() => goals.fileTaken()} locateEntity={goals.locateEntity} onlocatedEntity={() => goals.entityTaken()} />{/key}
    {/if}
  </SideWindow>
</ViewHost>

<style>
  .proj {
    color: var(--text-faint);
  }
</style>
