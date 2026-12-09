<!--
  Detached editor window sharing its owner’s core. Restores groups/tabs, accepts transfers,
  persists its window part and closes after its last tab.
-->
<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount } from "svelte";
  import { commands } from "../lib/api/bindings";
  import { call } from "../lib/api/core";
  import EditorArea from "../lib/shell/EditorArea.svelte";
  import { Persister, restoreLook, restoreTabs, windowPart } from "../lib/shell/persist.svelte";
  import { FileDrops } from "../lib/shell/filedrops.svelte";
  import Logo from "../lib/shell/Logo.svelte";
  import { tabOf } from "../lib/shell/transfer";
  import WindowButtons from "../lib/shell/WindowButtons.svelte";
  import ViewHost from "../lib/shell/ViewHost.svelte";
  import { Workspace } from "../lib/shell/workspace.svelte";
  import { followTheme } from "../lib/theme/theme";

  const ws = new Workspace();
  /** Files from the Explorer; an editor window opens a project in a new window. */
  const drops = new FileDrops(ws, (path) => void call(commands.openInNewWindow(path)).catch((err) => ws.report(err)));
  const mac = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);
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
    const unfollow = followTheme();
    void (async () => {
      // Its first questions only after it hears the events of the core, from the state it starts with.
      await ws.listen({ focusSave: false });
      const startup = await commands.editorStartup();
      if (!startup) return;
      ws.adopt(await call(commands.projectInfo()));
      await ws.loadUndo();
      // Opened again from the kept state of its project: its groups and tabs as they were.
      if (startup.part) {
        restoreLook(ws, null, startup.part);
        await restoreTabs(ws, startup.part);
        ws.restoring = [];
      }
      for (const transfer of startup.tabs) {
        const opened = tabOf(transfer);
        if (!ws.received(opened)) continue;
        ws.openTab(opened.target, opened.title, opened.kind);
        const tab = ws.tab(ws.active);
        if (tab) tab.mode = opened.mode;
        if (tab) ws.receivedView(tab.id, opened.view);
      }
      started = ws.tabs.length > 0;
      persister.start();
      void commands.ready().catch(() => {});
    })().catch((err) => ws.report(err));
    return () => {
      persister.stop();
      unfollow();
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
