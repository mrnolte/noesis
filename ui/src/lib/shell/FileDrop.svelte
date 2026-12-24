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
  import { msg, t } from "../i18n/i18n.svelte";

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
  <Dialog title={t("open-something", { name: names.length === 1 ? names[0] : msg("files-count", { count: names.length }) })} onclose={() => answerExternal(null)}>
    <p>{t("drop-outside", { count: names.length })}</p>
    {#if names.length > 1}<p class="files">{names.join(", ")}</p>{/if}
    <label class="check"><input type="checkbox" bind:checked={remember} /> {t("drop-dont-ask")}</label>
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => answerExternal(null)}>{t("button-cancel")}</button>
      <button type="button" class="btn" class:pri={!external.addable} onclick={() => answerExternal("OpenAsProject")}>{t("drop-open-as-project")}</button>
      {#if external.addable}
        <button type="button" class="btn pri" onclick={() => answerExternal("CopyIntoProject")}>{t("drop-copy")}</button>
      {/if}
    {/snippet}
  </Dialog>
{:else if conflict}
  <Dialog title={t("drop-exists", { name: conflict.name })} onclose={() => answerConflict(null)}>
    <p>{t("drop-exists-why")}</p>
    {#if conflict.more}<label class="check"><input type="checkbox" bind:checked={all} /> {t("drop-apply-all")}</label>{/if}
    {#snippet footer()}
      <button type="button" class="btn" onclick={() => answerConflict("Skip")}>{t("drop-skip")}</button>
      <button type="button" class="btn" onclick={() => answerConflict("KeepBoth")}>{t("drop-keep-both")}</button>
      <button type="button" class="btn pri" onclick={() => answerConflict("Replace")}>{t("drop-replace")}</button>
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
