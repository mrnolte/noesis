<!--
  Project window: project opening, menus, tool routing, persistence and window-level dialogs.
  Workspace owns project/editor state; this component binds it to the native window and DOM.
-->
<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount, tick } from "svelte";
  import { commands, events, type RecentProject, type Theme, type ViewRef, type WindowPart } from "./lib/api/bindings";
  import DataViewBench from "./lib/bench/DataViewBench.svelte";
  import Dialog from "./lib/shell/Dialog.svelte";
  import EditorArea from "./lib/shell/EditorArea.svelte";
  import { FileDrops } from "./lib/shell/filedrops.svelte";
  import { mainMenu, type MenuActions } from "./lib/shell/menu";
  import OpenQuestion from "./lib/shell/OpenQuestion.svelte";
  import { Opening } from "./lib/shell/opening.svelte";
  import OpeningArea from "./lib/shell/OpeningArea.svelte";
  import { Persister, restoreLook, restoreTabs, windowPart } from "./lib/shell/persist.svelte";
  import { fileName } from "./lib/paths";
  import { currentRecent } from "./lib/shell/recent";
  import StatusBar from "./lib/shell/StatusBar.svelte";
  import TitleBar from "./lib/shell/TitleBar.svelte";
  import { targetOf } from "./lib/shell/transfer";
  import ViewHost from "./lib/shell/ViewHost.svelte";
  import { Workspace } from "./lib/shell/workspace.svelte";
  import { changeUiSetting, uiSettings } from "./lib/settings.svelte";
  import { ToolLayout, TOOLS, type ToolId } from "./lib/tools/layout.svelte";
  import ToolArea from "./lib/tools/ToolArea.svelte";
  import ToolView from "./lib/tools/ToolView.svelte";
  import ToolWindow from "./lib/tools/ToolWindow.svelte";
  import { scopeMenu } from "./lib/shell/scope";
  import { applyChange, targetOfTab, windowsToSync } from "./lib/tools/windowed.svelte";
  import Skeleton from "./lib/view/Skeleton.svelte";
  import { shortcutLetter } from "./lib/shell/keys";

  const ws = new Workspace();
  /** Where the tool windows are; kept for the session and saved with the UI state. */
  const layout = new ToolLayout();
  let area: ToolArea | undefined = $state();
  /** The tool windows that have a window of their own now, and the project they show. */
  const toolWindows = new Set<ToolId>();
  let toolWindowsRoot: string | null = null;
  const opening = new Opening(ws);
  /** Files from the Explorer; „Open as Project“ asks „This Window / New Window“. */
  const drops = new FileDrops(ws, (path, name) => void opening.pick(path, name));
  /** The project this window was made for, as it was given. */
  let path: string | null = $state(null);
  let bench = $state(false);
  let auto = $state(false);
  /** The version for „About“, while it shows. */
  let about: string | null = $state(null);
  let recent: RecentProject[] = $state([]);
  /** Whether a change of the recent projects was heard: newer than the answer to the first question. */
  let recentHeard = false;
  const theme: Theme = $derived(uiSettings.current?.theme ?? "System");
  /** „Select in Project Window“ from a tab: the document whose file the Project tool window selects. */
  let locate: { doc: number } | { path: string } | null = $state(null);
  /** „Select in Entities Window“ from a tab: the entity the Entities tool window selects. */
  let locateEntity: { iri: string } | null = $state(null);

  /** The UI state of this window: read before its project opens, the layout
   *  at once, the tabs once the documents are known; sent to the app whenever it changes. */
  let kept: WindowPart | null = null;
  ws.saved = {
    before: async (opening) => {
      const startup = await commands.workspaceState(opening);
      if (startup.notice) ws.notify({ kind: "warning", text: startup.notice });
      kept = startup.part;
      // Without a kept layout, as in a new window.
      if (kept) restoreLook(ws, layout, kept);
      else ws.trees = {};
      if (!kept?.layout) layout.restoreDefault();
    },
    after: async () => {
      const part = kept;
      kept = null;
      const restored = part ? await restoreTabs(ws, part) : false;
      // The editor windows of last time open where they were.
      void commands.restoreWindows().catch(() => {});
      return restored;
    },
  };
  const persister = new Persister(() => windowPart(ws, layout));

  ws.shell = {
    maximized: () => layout.maximized,
    toggleMaximized: () => layout.toggleMaximized(),
    selectInProject: (doc) => {
      if (!layout.tools.project.visible) layout.show("project");
      locate = { doc };
    },
    selectFileInProject: (path) => {
      if (!layout.tools.project.visible) layout.show("project");
      locate = { path };
    },
    selectInEntities: (iri) => {
      if (!layout.tools.entities.visible) layout.show("entities");
      locateEntity = { iri };
    },
  };

  const active = $derived(ws.tab(ws.active));
  const activeDoc = $derived(active?.target.type === "ontology" ? active.target.doc : null);
  const activeFile = $derived(active?.target.type === "file" ? active.target.path : null);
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

  const actions: MenuActions = {
    open: () => void opening.choose(),
    openRecent: (p) => void opening.pick(p, recent.find((r) => r.path === p)?.name),
    forgetRecent: (p) => void commands.forgetRecent(p),
    closeProject: () => void opening.closeProject(),
    renameProject: () => ws.dialog.replace({ type: "renameProject" }),
    save: () => {
      if (activeDoc !== null) void ws.saving.save([activeDoc]);
      else if (activeFile !== null) void ws.texts.save(activeFile);
    },
    saveAll: () => void ws.saving.saveAll(),
    exit: () => void commands.exit(),
    undo: () => void ws.step("undo"),
    redo: () => void ws.step("redo"),
    setTheme: (t) => void changeUiSetting({ theme: t }).catch((err) => ws.report(err)),
    nextProblem: () => void ws.stepProblem(true),
    previousProblem: () => void ws.stepProblem(false),
    nextTab: () => ws.cycleTab(1),
    previousTab: () => ws.cycleTab(-1),
    reopenClosedTab: () => ws.reopenClosed(),
    maximizeEditor: () => layout.toggleMaximized(),
    openPreviewTab: () => ws.openPreview(),
    toggleFocusMode: () => ws.toggleFocus(),
    toggleTool: (id) => toggleTool(id as ToolId),
    hideAllTools: () => layout.hideAll(),
    // Tabs, groups and editor windows stay.
    restoreDefaultLayout: () => {
      layout.restoreDefault();
      if (ws.focusMode) ws.toggleFocus();
    },
    setWideTables: (mode) => void changeUiSetting({ wideTables: mode }).catch((err) => ws.report(err)),
    setCompactEmptySections: (on) => void changeUiSetting({ compactEmptySections: on }).catch((err) => ws.report(err)),
    setMarkDeclared: (on) => void changeUiSetting({ markDeclared: on }).catch((err) => ws.report(err)),
    about: () => void commands.appInfo().then((info) => (about = info.version)),
    dataViewBench: () => (bench = true),
    newEntity: () => ws.requestNewEntity({ type: "any", kind: ws.lastKind }),
    moveAxioms: () => ws.requestMove(movableNow()),
  };

  /** The rows of axioms the active view would move. */
  function movableNow() {
    const id = ws.active;
    return id === null ? [] : (ws.movable.get(id)?.() ?? []);
  }
  const menus = $derived(
    mainMenu({
      hasProject: ws.project !== null,
      hasSettings: ws.project?.has_settings ?? false,
      activeDoc,
      activeFile,
      undo: ws.undoState?.undo ?? null,
      redo: ws.undoState?.redo ?? null,
      theme,
      recent,
      current,
      tools: TOOLS.map((t) => ({ ...t, visible: layout.tools[t.id].visible })),
      movable: movableNow().length,
      reopenable: ws.reopenable,
      maximized: layout.maximized,
      focusMode: ws.focusMode,
      wideTables: ws.wideTables,
      compactEmptySections: ws.compactEmptySections,
      markDeclared: ws.markDeclared,
      filterEntries: scopeMenu(
        "Taxonomies and Axioms of All Views",
        ws.taxonomyScope,
        (next) => ws.setAllScopes(next),
        () => ws.chooseOntologies("Show Entities and Axioms of", () => ws.taxonomyScope, (next) => ws.setAllScopes(next)),
        ws.infos().length === 0,
      ),
      actions,
    }),
  );

  /** Alt+n, the menu: a tool window in a window of its own comes to the front; any other shows, gets the focus
   *  or hides (ToolArea). */
  function toggleTool(id: ToolId) {
    const placed = layout.tools[id];
    if (placed.visible && placed.mode === "window") void openToolWindow(id);
    else void area?.toggle(id);
  }

  async function openToolWindow(id: ToolId) {
    const title = TOOLS.find((t) => t.id === id)?.title ?? id;
    const name = ws.project?.name ?? (project ? fileName(project) : "Noesis");
    // Dragged out of the window: where it was released, its head under the pointer.
    const at = layout.windowAt[id];
    await commands.openToolWindow(id, `${title} – ${name}`, layout.tools[id].slot, at ? { x: Math.round(at.x - 60), y: Math.round(at.y - 16) } : null);
  }

  // Exactly the tool windows in mode „Window“ have one; another project in this window starts them anew.
  $effect(() => {
    const root = ws.project?.root ?? null;
    if (root !== toolWindowsRoot) {
      for (const id of toolWindows) void commands.closeToolWindow(id);
      toolWindows.clear();
      toolWindowsRoot = root;
    }
    if (root === null) return;
    const { opening, closing } = windowsToSync(layout, toolWindows);
    for (const id of closing) {
      toolWindows.delete(id);
      void commands.closeToolWindow(id);
    }
    for (const id of opening) {
      toolWindows.add(id);
      void openToolWindow(id);
    }
  });

  // The tool windows in windows of their own mark the row of the active tab.
  $effect(() => {
    const target = targetOfTab(ws.tab(ws.active));
    if (layout.windowed().length > 0) void commands.setActiveTarget(target);
  });

  /** The keys of the project window besides those of the views; `true` if it handled the event. */
  function onkeydown(event: KeyboardEvent): boolean {
    const mod = event.ctrlKey || event.metaKey;
    // By code, not key: Ctrl+Alt is AltGr on many layouts, where E gives „€“.
    const tool = event.altKey && !mod && !event.shiftKey ? TOOLS.find((t) => t.shortcut === `Alt+${event.code.replace("Digit", "")}`) : undefined;
    if (tool && ws.project !== null) {
      // Alt+1 Entities, Alt+2 Project.
      event.preventDefault();
      toggleTool(tool.id);
    } else if (event.ctrlKey && event.shiftKey && event.key === "F12" && ws.project !== null) {
      // Maximize Editor / Restore Layout.
      event.preventDefault();
      layout.toggleMaximized();
    } else if (mod && !event.altKey && !event.shiftKey && shortcutLetter(event) === "o") {
      event.preventDefault();
      void opening.choose();
    } else {
      return false;
    }
    return true;
  }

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
    ws.problemsTool = () => layout.show("problems");
    ws.languageTool = () => {
      layout.show("language");
      // Focused, so the keys work in it at once.
      // Without scrolling: the window clips, and a focus that scrolls would move its content under its head.
      void tick().then(() =>
        (
          layout.focusTargets.get("language")?.() ??
          document.querySelector<HTMLElement>('[data-tool="language"] [role="tab"][aria-selected="true"]')
        )?.focus({ preventScroll: true }),
      );
    };
    const toolOpen = events.toolOpenEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      const { target, title, kind } = targetOf(payload);
      if (target.type === "file") void ws.openFile(target.path);
      else ws.openTab(target, title, kind);
    });
    // A selection in a tool window in its own window: the preview tab shows it.
    const toolSelect = events.toolSelectEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      const { target, title, kind } = targetOf(payload);
      if (target.type === "file") void ws.selectFile(target.path);
      else ws.select(target, title, kind);
    });
    const toolChange = events.toolChangeEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      // × of its window docks it: the window is gone already.
      if (payload.change.type === "Dock") toolWindows.delete(payload.id as ToolId);
      applyChange(layout, payload.id, payload.change);
    });
    const recentChanged = events.recentChangedEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      recentHeard = true;
      recent = payload;
    });
    // „Cannot Save the Window Layout“ and the like, from the app.
    const workspaceNotice = events.workspaceNoticeEvent(getCurrentWebviewWindow()).listen(({ payload }) => {
      ws.notify({ kind: "warning", text: payload });
    });
    persister.start();
    void loadRecent();
    // The window shows once its page can draw.
    void commands.ready().catch(() => {});
    // The project opens once the window hears the events of its core, from the state it starts with.
    void listening.then(() => commands.startup()).then(async (startup) => {
      if (!startup?.path) return;
      path = startup.path;
      if (startup.data_view_bench) {
        auto = true;
        bench = true;
      }
      await opening.start(startup);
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
      ws.stop();
    };
  });
</script>

<ViewHost {ws} {drops} keys={onkeydown} onmore={() => layout.show("notifications")}>
  <div class="win">
    <TitleBar {menus} {project} {current} name={ws.project?.name ?? null} {recent} onopen={actions.open} onrecent={actions.openRecent} onforget={actions.forgetRecent} onclose={actions.closeProject} />
    {#if ws.project === null && ws.opening && (ws.openingPath ?? path) !== null}
      <!-- The final structure at once: tool windows and editor with quiet skeletons until the project is there;
           also when it replaces the project of this window. -->
      {@const name = fileName(ws.openingPath ?? path ?? "")}
      <ToolArea {layout}>
        {#snippet editor()}
          <OpeningArea {ws} {name} oncancel={() => void opening.cancel()} />
        {/snippet}
        {#snippet tool(id)}
          <ToolWindow {id} title={TOOLS.find((t) => t.id === id)?.title ?? id} {layout}><Skeleton shape="tree" delay={0} /></ToolWindow>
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
            <ToolView {ws} {layout} {id} {locate} onlocated={() => (locate = null)} {locateEntity} onlocatedEntity={() => (locateEntity = null)} />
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
{#if about !== null}
  <Dialog title="About Noesis" onclose={() => (about = null)}>
    <p>Noesis {about}</p>
    <p class="hint">A desktop IDE for OWL 2 ontologies. GPL-3.0-or-later.</p>
    {#snippet footer()}
      <button type="button" class="btn pri" onclick={() => (about = null)}>OK</button>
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
