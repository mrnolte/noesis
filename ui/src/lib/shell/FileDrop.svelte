<!--
  WebView file-drop event adapter and FileDrops questions. Native physical positions become CSS pixels before
  target lookup; FileDrops owns classification, copying and the pending question resolvers.
-->
<script lang="ts">
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { onMount } from "svelte";
  import type { Point } from "../drag/drag.svelte";
  import Dialog from "./Dialog.svelte";
  import type { FileDrops } from "./filedrops.svelte";

  let { drops }: { drops: FileDrops } = $props();

  let remember = $state(false);
  let all = $state(false);

  /** A position of the drag event (physical px in the WebView) as a point in this window. */
  function point(position: { x: number; y: number }): Point {
    const scale = window.devicePixelRatio || 1;
    const x = position.x / scale;
    const y = position.y / scale;
    return { x, y, screenX: window.screenX + x, screenY: window.screenY + y };
  }

  onMount(() => {
    let paths: string[] = [];
    const stop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "enter") {
        paths = payload.paths;
        drops.enter(paths, point(payload.position));
      } else if (payload.type === "over") {
        drops.over(point(payload.position));
      } else if (payload.type === "drop") {
        void drops.drop(payload.paths, point(payload.position));
      } else {
        drops.leave();
      }
    });
    return () => {
      void stop.then((unlisten) => unlisten()).catch(() => {});
      drops.dispose();
    };
  });

  const external = $derived(drops.external);
  const conflict = $derived(drops.conflict);

  function answerExternal(choice: "CopyIntoProject" | "OpenAsProject" | null) {
    drops.answerExternalQuestion(choice, remember);
    remember = false;
  }

  function answerConflict(policy: "Replace" | "KeepBoth" | "Skip" | null) {
    drops.answerConflictQuestion(policy, all);
    all = false;
  }
</script>

{#if external}
  {@const names = external.names}
  <Dialog title={`Open ${names.length === 1 ? names[0] : `${names.length} Files`}`} onclose={() => answerExternal(null)}>
    <p>
      {names.length === 1 ? "The file is" : "The files are"} not in the project. Copy {names.length === 1 ? "it" : "them"} into
      the project folder, or open {names.length === 1 ? "it" : "the first one"} as a project of its own?
    </p>
    {#if names.length > 1}<p class="files">{names.join(", ")}</p>{/if}
    <label class="check"><input type="checkbox" bind:checked={remember} /> Don't Ask Again</label>
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => answerExternal(null)}>Cancel</button>
      <button type="button" class="btn" class:pri={!external.addable} onclick={() => answerExternal("OpenAsProject")}>Open as Project</button>
      {#if external.addable}
        <button type="button" class="btn pri" onclick={() => answerExternal("CopyIntoProject")}>Copy into Project</button>
      {/if}
    {/snippet}
  </Dialog>
{:else if conflict}
  <Dialog title={`${conflict.name} Already Exists`} onclose={() => answerConflict(null)}>
    <p>The folder has a file or folder of this name already.</p>
    {#if conflict.more}<label class="check"><input type="checkbox" bind:checked={all} /> Apply to All</label>{/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => answerConflict("Skip")}>Skip</button>
      <button type="button" class="btn" onclick={() => answerConflict("KeepBoth")}>Keep Both</button>
      <button type="button" class="btn pri" onclick={() => answerConflict("Replace")}>Replace</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  p {
    margin: 0 0 10px;
  }
  .files {
    font-family: var(--font-mono);
    font-size: var(--size-small);
    color: var(--text-muted);
    word-break: break-all;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-muted);
  }
</style>
