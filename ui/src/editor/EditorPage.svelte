<!--
  Detached editor window sharing its owner’s core. Restores groups/tabs, accepts transfers,
  persists its window part and closes after its last tab.
-->
<script lang="ts">
  import { app } from "../lib/actions/platform.svelte";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount, tick } from "svelte";
  import { commands, type TabDropAnswer } from "../lib/api/bindings";
  import { call } from "../lib/api/core";
  import EditorArea from "../lib/shell/EditorArea.svelte";
  import { Persister, restoreLook, restoreTabs, windowPart } from "../lib/shell/persist.svelte";
  import { FileDrops } from "../lib/shell/filedrops.svelte";
  import Logo from "../lib/shell/Logo.svelte";
  import { tabOf } from "../lib/shell/transfer";
  import WindowButtons from "../lib/shell/WindowButtons.svelte";
  import ViewHost from "../lib/shell/ViewHost.svelte";
  import { Workspace } from "../lib/shell/workspace.svelte";

  const ws = new Workspace();
  /** Files from the Explorer; an editor window opens a project in a new window. */
  const drops = new FileDrops(ws, (path) => void call(commands.openInNewWindow(path)).catch((err) => ws.report(err)));
  const mac = $derived(app.info.platform === "macos");
  /** Whether its first tabs are open: from then on the window closes with its last tab. */
  let started = $state(false);
  /** Its part of the UI state of the project: sent to the app when it changes. */
  const persister = new Persister(() => windowPart(ws, null));

  const name = $derived(ws.project?.name ?? "");

  $effect(() => {
    if (name) void getCurrentWebviewWindow().setTitle(`${name} – Noesis`).catch(() => {});
  });

  $effect(() => {
    if (started && ws.tabs.length === 0) void getCurrentWebviewWindow().close().catch(() => {});
  });

  onMount(() => {
    void (async () => {
      // Its first questions only after it hears the events of the core, from the state it starts with.
      await ws.listen();
      const startup = await commands.editorStartup();
      if (!startup) return;
      const id = startup.drop_id;
      if (id !== null && await commands.claimTabDrop(id) === null) return;
      let answer: TabDropAnswer = "Unavailable";
      try {
        ws.adopt(await call(commands.projectInfo()));
        await ws.loadUndo();
        if (startup.part) {
          restoreLook(ws, null, startup.part);
          await restoreTabs(ws, startup.part);
          ws.restoring = [];
        }
        for (const transfer of startup.tabs) {
          const opened = tabOf(transfer);
          const target = opened.target;
          if (target.type === "ontology" && !ws.infos().some((doc) => doc.id === target.doc)) return;
          if (!ws.received(opened)) {
            answer = "ConflictingText";
            return;
          }
          ws.openTab(target, opened.title, opened.kind);
          const tab = ws.tab(ws.active);
          if (!tab) return;
          tab.mode = opened.mode;
          ws.receivedView(tab.id, opened.view);
        }
        await tick();
        started = ws.tabs.length > 0;
        if (id !== null && !started) return;
        answer = "Accepted";
      } finally {
        // Only the sender shows the new window. A late answer cannot expose a second copy.
        if (id !== null && !await commands.answerTabDrop(id, answer)) answer = "Unavailable";
      }
      if (answer !== "Accepted") return;
      persister.start();
      if (id === null) await commands.ready();
    })().catch((err) => ws.report(err));
    return () => {
      persister.stop();
      ws.stop();
    };
  });

  // Tabs that come later (dragged in) keep the window open too.
  $effect(() => {
    if (ws.tabs.length > 0) started = true;
  });
</script>

<ViewHost {ws} {drops}>
  <div class="win">
    <header class="top" class:mac data-tauri-drag-region>
      <span class="logo"><Logo /></span>
      <span class="wtitle" data-tauri-drag-region>{name}</span>
      <span class="sp" data-tauri-drag-region></span>
      <WindowButtons />
    </header>
    <div class="body">
      {#if ws.project}{#key ws.resyncs}<EditorArea {ws} />{/key}{/if}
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
  .logo {
    display: inline-flex;
  }
  .wtitle {
    font-weight: 600;
    color: var(--text-strong);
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
  }
</style>
