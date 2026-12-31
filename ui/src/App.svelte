<!--
  Project window: project opening, menus, tool routing, persistence and window-level dialogs.
  Workspace owns project/editor state; this component binds it to the native window and DOM.
-->
<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount, untrack } from "svelte";
  import { commands, events, type Goal, type Message, type RecentProject, type Theme, type ViewRef } from "./lib/api/bindings";
  import { call, CoreError, messageOf } from "./lib/api/core";
  import DataViewBench from "./lib/bench/DataViewBench.svelte";
  import Dialog from "./lib/shell/Dialog.svelte";
  import EditorArea from "./lib/shell/EditorArea.svelte";
  import { FileDrops } from "./lib/shell/filedrops.svelte";
  import OpenQuestion from "./lib/shell/OpenQuestion.svelte";
  import { Opening } from "./lib/shell/opening.svelte";
  import OpeningArea from "./lib/shell/OpeningArea.svelte";
  import { keptState, Persister, windowPart } from "./lib/shell/persist.svelte";
  import { fileName } from "./lib/paths";
  import { currentRecent } from "./lib/shell/recent";
  import StatusBar from "./lib/shell/StatusBar.svelte";
  import TitleBar from "./lib/shell/TitleBar.svelte";
  import { targetOf } from "./lib/shell/transfer";
  import ViewHost from "./lib/shell/ViewHost.svelte";
  import { Workspace } from "./lib/shell/workspace.svelte";
  import { uiSettings } from "./lib/settings.svelte";
  import { ToolLayout, TOOLS, type ToolId } from "./lib/tools/layout.svelte";
  import ToolArea from "./lib/tools/ToolArea.svelte";
  import ToolView from "./lib/tools/ToolView.svelte";
  import ToolWindow from "./lib/tools/ToolWindow.svelte";
  import { applyChange, ListGoals, targetOfTab, toolOf, ToolWindows } from "./lib/tools/windowed.svelte";
  import Skeleton from "./lib/view/Skeleton.svelte";
  import type { ProjectWindow } from "./lib/actions/context";
  import { app } from "./lib/actions/platform.svelte";
  import { entries } from "./lib/actions/menus";
  import { mainMenu, PROJECT_SWITCHER, windowContext } from "./lib/actions/registry";
  import ShortcutsDialog from "./lib/actions/ShortcutsDialog.svelte";
  import { foreign, msg, t, worded } from "./lib/i18n/i18n.svelte";

  const ws = new Workspace();
  /** Where the tool windows are; kept for the session and saved with the UI state. */
  const layout = new ToolLayout();
  let area: ToolArea | undefined = $state();
  const toolWindows = new ToolWindows(layout, {
    open: (id) => call(openToolWindow(id)),
    close: (id) => commands.closeToolWindow(id),
    failed: (id, error) => {
      ws.notify({ kind: "warning", reported: error instanceof CoreError, text: msg("notify-stays-in-window", { name: toolTitle(id), why: messageOf(error) }) });
      // Docked again, it goes where its window was to go.
      void commands.takeToolGoal(id).then((asked) => {
        if (!asked) return;
        if (toolOf(asked.goal) === "problems") ws.leadProblems(asked);
        else goals.ask(asked);
      }, () => {});
    },
  });
  const opening = new Opening(ws);
  /** Files from the Explorer; „Open as Project“ asks „This Window / New Window“. */
  const drops = new FileDrops(ws, (path, name) => void opening.pick(path, name));
  /** The project this window was made for, as it was given. */
  let path: string | null = $state(null);
  let bench = $state(false);
  let auto = $state(false);
  /** Whether „About“ shows. */
  let about = $state(false);
  /** Whether „Keyboard Shortcuts“ shows. */
  let shortcuts = $state(false);
  let recent: RecentProject[] = $state([]);
  /** Whether a change of the recent projects was heard: newer than the answer to the first question. */
  let recentHeard = false;
  const theme: Theme = $derived(uiSettings.current?.theme ?? "System");
  /** „Select in Project/Entities Window“ from a tab: what the docked lists select. */
  const goals = new ListGoals(() => ws.project?.root ?? null);
  /** Another project, not what else is told of the one that is open. */
  const root = $derived(ws.project?.root ?? null);
  $effect(() => {
    void root;
    // What the lists of a closed project did not take is gone, also when it opens again.
    return () => goals.clear();
  });

  /** The UI state of this window: read before its project opens, the layout
   *  at once, the tabs once the documents are known; sent to the app whenever it changes. */
  ws.saved = keptState(ws, layout);
  const persister = new Persister(ws, () => windowPart(ws, layout));

  ws.shell = {
    maximized: () => layout.maximized,
    toggleMaximized: () => layout.toggleMaximized(),
    selectInProject: (doc) => selectIn({ type: "Document", doc }),
    selectFileInProject: (path) => selectIn({ type: "File", path }),
    selectInEntities: (iri, front) => selectIn({ type: "Entity", iri }, front),
  };

  const active = $derived(ws.tab(ws.active));
  const activeDoc = $derived(active?.target.type === "ontology" ? active.target.doc : null);
  const project = $derived(ws.project?.root ?? ws.openingPath ?? path);
  /** The entry of the recent projects that is this window's project. */
  let current: string | null = $state(null);
  $effect(() => {
    let stale = false;
    currentRecent(project, recent)
      .then((path) => {
        if (!stale) current = path;
      })
      .catch(() => {
        // Unknown: no project is checked rather than the one of an earlier question.
        if (!stale) current = null;
      });
    return () => {
      stale = true;
    };
  });
  const format = $derived(activeDoc === null ? null : ws.infos().find((d) => d.id === activeDoc)?.format || null);

  const own: ProjectWindow = {
    layout,
    opening,
    get recent() {
      return recent;
    },
    get current() {
      return current;
    },
    toggleTool,
    show: (dialog) => {
      if (dialog === "about") about = true;
      else if (dialog === "bench") bench = true;
      else shortcuts = true;
    },
  };
  const context = $derived(windowContext(ws, own));
  const menus = $derived(mainMenu(context));
  const switcher = $derived(entries(PROJECT_SWITCHER, context));

  /** Whether the tool window `id` shows in a window of its own. */
  const windowed = (id: ToolId) => layout.tools[id].visible && layout.tools[id].mode === "window";

  /** Alt+n, the menu: a tool window in a window of its own comes to the front; any other shows, gets the focus
   *  or hides (ToolArea). */
  function toggleTool(id: ToolId) {
    if (windowed(id)) void toolWindows.show(id);
    else area?.toggle(id);
  }

  /** The tool window that lists `goal`, in a window of its own, goes there, also one that opens only now. */
  function send(project: string, goal: Goal) {
    void call(commands.setToolGoal({ project, goal })).catch((err) => ws.report(err));
  }

  /** Shows the list that has `goal` with it selected; without `front` a window of its own that shows already stays
   *  where it is. */
  function selectIn(goal: Goal, front = true) {
    const project = ws.project?.root;
    if (project === undefined) return;
    const id = toolOf(goal);
    if (layout.tools[id].mode === "window") send(project, goal);
    else goals.ask({ project, goal });
    // One that was hidden comes to the front as it opens.
    if (!layout.tools[id].visible) layout.show(id);
    else if (front && windowed(id)) void toolWindows.show(id);
  }

  /** What the Problems window is to show goes to its own window, if it has one. */
  function sendProblems() {
    const asked = layout.tools.problems.mode === "window" ? ws.takeProblems() : null;
    if (asked) send(asked.project, asked.goal);
  }
  // Also as it leaves this window with the filter of a pill.
  $effect(() => {
    if (layout.tools.problems.mode === "window") untrack(sendProblems);
  });

  /** Something in the editors leads to the tool window `id`: it shows with the focus. */
  function openTool(id: ToolId) {
    if (id === "problems") sendProblems();
    if (windowed(id)) void toolWindows.show(id);
    else void layout.open(id);
  }

  function toolTitle(id: ToolId): Message {
    return TOOLS.find((t) => t.id === id)?.title ?? foreign(id);
  }

  function openToolWindow(id: ToolId) {
    const name = ws.project?.name ?? (project ? fileName(project) : "Noesis");
    // Dragged out of the window: where it was released, its head under the pointer.
    const at = layout.windowAt[id];
    return commands.openToolWindow(id, `${worded(toolTitle(id))} – ${name}`, layout.tools[id].slot, at ? { x: Math.round(at.x - 60), y: Math.round(at.y - 16) } : null);
  }

  $effect(() => toolWindows.sync(ws.project?.root ?? null));

  // The tool windows in windows of their own mark the row of the active tab. Told also without any: one that opens
  // later starts with it.
  $effect(() => {
    void commands.setActiveTarget(targetOfTab(ws.tab(ws.active))).catch(() => {});
  });

  async function loadRecent() {
    try {
      const list = (await commands.recentProjects()) ?? [];
      if (!recentHeard) recent = list;
    } catch {
      // Without the list the switcher shows none.
    }
  }

  // The views of the open tabs: the check of the project looks at them first.
  let viewsTimer: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    const views = ws.tabs.flatMap((t): ViewRef[] =>
      t.target.type === "entity" ? [{ type: "Entity", iri: t.target.iri }] : t.target.type === "ontology" ? [{ type: "Ontology", doc: t.target.doc }] : [],
    );
    const active = ws.project !== null;
    if (viewsTimer !== null) clearTimeout(viewsTimer);
    viewsTimer = setTimeout(() => {
      if (active) void commands.setOpenViews(views).catch(() => {});
    }, 100);
  });

  onMount(() => {
    const listening = ws.listen().catch((err) => ws.report(err));
    ws.openTool = openTool;
    // What a tool window in its own window sends is about the project it showed then.
    const toolOpen = events.toolOpenEvent(getCurrentWebviewWindow()).listen(({ payload: { project, target: open } }) => {
      if (project !== ws.project?.root) return;
      if (open.type === "Problem") return ws.revealProblem(open.reveal);
      const { target, title, kind } = targetOf(open.target);
      if (target.type === "file") void ws.openFile(target.path, open.line);
      else ws.openTab(target, title, kind);
    });
    // A selection in a tool window in its own window: the preview tab shows it.
    const toolSelect = events.toolSelectEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      if (payload.project !== ws.project?.root) return;
      const { target, title, kind } = targetOf(payload.target);
      if (target.type === "file") void ws.selectFile(target.path);
      else ws.select(target, title, kind);
    });
    const toolChange = events.toolChangeEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      // × of its window docks it: the window is gone already.
      if (payload.change.type === "Dock") toolWindows.gone(payload.id);
      applyChange(layout, payload.id, payload.change);
    });
    // „Select in …“ in an editor window.
    const selectInList = events.selectInListEvent(getCurrentWebviewWindow()).listen(({ payload: { asked } }) => {
      if (asked.project === ws.project?.root) selectIn(asked.goal);
    });
    const recentChanged = events.recentChangedEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      recentHeard = true;
      recent = payload;
    });
    // „Cannot Save the Window Layout“ and the like, from the app.
    const workspaceNotice = events.workspaceNoticeEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      ws.notify({ kind: "warning", reported: true, text: payload });
    });
    persister.start();
    void loadRecent();
    // The window shows once its page can draw.
    void commands.ready().catch(() => {});
    // The project opens once the window hears the events of its core, from the state it starts with.
    void listening.then(() => commands.startup()).then(async (startup) => {
      if (!startup?.path) return;
      path = startup.path;
      await opening.start(startup);
      // After opening, which shows a tab of its own: the list to scroll has to be in front.
      if (startup.data_view_bench) {
        auto = true;
        bench = true;
      }
      if (await commands.screenshotProject().catch(() => null)) {
        // The screenshot sequence (macOS, `shell.yml`), loaded only when it plays.
        const { projectSequence } = await import("./lib/shell/sequence");
        void projectSequence({ ws, layout, theme: () => theme });
      }
    });
    return () => {
      void recentChanged.then((stop) => stop()).catch(() => {});
      void workspaceNotice.then((stop) => stop()).catch(() => {});
      persister.stop();
      void toolOpen.then((stop) => stop()).catch(() => {});
      void toolSelect.then((stop) => stop()).catch(() => {});
      void toolChange.then((stop) => stop()).catch(() => {});
      void selectInList.then((stop) => stop()).catch(() => {});
      ws.stop();
    };
  });
</script>

<ViewHost {ws} {drops} projectWindow={own} onmore={() => layout.show("notifications")}>
  <div class="win">
    <TitleBar {menus} {switcher} {project} name={ws.project?.name ?? null} />
    {#if ws.project === null && ws.opening && (ws.openingPath ?? path) !== null}
      <!-- The final structure at once: tool windows and editor with quiet skeletons until the project is there;
           also when it replaces the project of this window. -->
      {@const name = fileName(ws.openingPath ?? path ?? "")}
      <ToolArea {layout}>
        {#snippet editor()}
          <OpeningArea {ws} {name} oncancel={() => void opening.cancel()} />
        {/snippet}
        {#snippet tool(id)}
          <ToolWindow {id} title={worded(toolTitle(id))} {layout}><Skeleton shape="tree" delay={0} quiet /></ToolWindow>
        {/snippet}
      </ToolArea>
    {:else if ws.project === null}
      <main class="island alone">
        <div class="empty">
          <h1>Noesis</h1>
        </div>
      </main>
    {:else}
      <!-- After a missed event of the core, the views show anew from its state. -->
      {#key `${ws.resyncs} ${ws.project.root}`}
        <ToolArea {layout} bind:this={area}>
          {#snippet editor()}
            <EditorArea {ws} />
          {/snippet}
          {#snippet tool(id)}
            <ToolView {ws} {layout} {id} locate={goals.locate} onlocated={() => goals.fileTaken()} locateEntity={goals.locateEntity} onlocatedEntity={() => goals.entityTaken()} />
          {/snippet}
        </ToolArea>
      {/key}
    {/if}
    <!-- Also while the project opens: the window has its final structure at once. -->
    {#if ws.project !== null || (ws.opening && (ws.openingPath ?? path) !== null)}<StatusBar {ws} {format} />{/if}
  </div>
</ViewHost>
{#if bench}<DataViewBench {ws} {auto} onclose={() => (bench = false)} />{/if}
<OpenQuestion {opening} />
{#if shortcuts}<ShortcutsDialog onclose={() => (shortcuts = false)} />{/if}
{#if about}
  <Dialog title={t("action-about")} onclose={() => (about = false)}>
    <p>Noesis{app.info.version ? ` ${app.info.version}` : ""}</p>
    <p class="hint">{t("app-about")}</p>
    {#snippet footer()}
      <button type="button" class="btn pri" onclick={() => (about = false)}>{t("button-ok")}</button>
    {/snippet}
  </Dialog>
{/if}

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
  .island {
    flex: 1;
    min-height: 0;
    background: var(--bg-island);
    border-radius: var(--radius-island);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .island.alone {
    margin: 0 6px;
  }
  .empty {
    margin: auto;
    text-align: center;
    color: var(--text-muted);
  }
  .empty h1 {
    color: var(--text-strong);
    font-size: 22px;
  }
  .hint {
    color: var(--text-muted);
  }
</style>
