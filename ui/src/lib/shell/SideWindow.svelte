<!-- The frame of a window beside the project window (editor, tool): a title bar to drag the window by, with room for
the macOS window buttons, the window's own buttons on the right, and the body below. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../actions/platform.svelte";
  import WindowButtons from "./WindowButtons.svelte";

  let {
    bar,
    children,
  }: {
    /**
     * The left part of the title bar: a title in `class="wtitle"`. Each part that should drag the window too carries
     * `data-tauri-drag-region`.
     */
    bar: Snippet;
    children: Snippet;
  } = $props();

  const mac = $derived(app.info.platform === "macos");
</script>

<div class="win">
  <header class="top" class:mac data-tauri-drag-region>
    {@render bar()}
    <span class="sp" data-tauri-drag-region></span>
    <WindowButtons />
  </header>
  <div class="body">
    {@render children()}
  </div>
</div>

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
  /* The macOS window buttons sit over the bar's left end. */
  .top.mac {
    padding-left: 78px;
  }
  .top :global(.wtitle) {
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
    flex-direction: column;
  }
  .body > :global(*) {
    flex: 1;
    min-height: 0;
  }
</style>
