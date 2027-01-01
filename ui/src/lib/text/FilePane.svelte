<!--
  The file of a tab: its text, and of a Markdown file also rendered, alone or beside the text. The one editor stays
  mounted in every view and is only hidden: its undo history, selection and unsaved text outlast the switch.
-->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import { commands, type Message, type TextBlock } from "../api/bindings";
  import { call, messageOf } from "../api/core";
  import { Requests } from "../async/requests";
  import Splitter from "../drag/Splitter.svelte";
  import { t, worded } from "../i18n/i18n.svelte";
  import RichText from "../row/RichText.svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { MIN_SHARE } from "../shell/groups.svelte";
  import { showsMarkdown, type Tab, type Workspace } from "../shell/workspace.svelte";
  import Skeleton from "../view/Skeleton.svelte";
  import TextEditor from "./TextEditor.svelte";

  let { ws, tab }: { ws: Workspace; tab: Tab } = $props();

  let editor: TextEditor | undefined = $state();
  let host: HTMLElement | undefined = $state();
  let page: HTMLElement | undefined = $state();

  const path = $derived(tab.target.type === "file" ? tab.target.path : "");
  const text = $derived(ws.texts.get(path)?.text);
  // Without its text the editor shows, which says that it loads or why it cannot.
  const view = $derived(text !== undefined && showsMarkdown(tab.target) ? tab.fileView : "source");

  /** What was rendered last, and of which file. */
  let rendered = $state.raw<{ path: string; blocks: TextBlock[] } | null>(null);
  let error = $state<Message | null>(null);
  const requests = new Requests();
  $effect(() => () => requests.end());

  $effect(() => {
    if (view === "source" || text === undefined) return requests.drop();
    const ticket = requests.next();
    const file = path;
    call(commands.markdownFile(file, text)).then(
      (blocks) => {
        if (!ticket.current) return;
        rendered = { path: file, blocks };
        error = null;
      },
      (err) => {
        if (ticket.current) error = messageOf(err);
      },
    );
  });

  // The focus goes along when the view it is in hides.
  $effect.pre(() => {
    const now = view;
    untrack(() => {
      const at = document.activeElement;
      if (now === "rendered" && host?.contains(at)) void tick().then(() => page?.focus());
      if (now === "source" && page?.contains(at)) void tick().then(() => editor?.focus());
    });
  });

  let share = $state(0.5);
  function divide(splitter: HTMLElement): (px: number) => void {
    const total = Math.max(1, splitter.parentElement?.clientWidth ?? 0);
    const start = share;
    return (px) => (share = Math.min(1 - MIN_SHARE, Math.max(MIN_SHARE, start + px / total)));
  }
</script>

<div class="file">
  <div class="part" hidden={view === "rendered"} style:flex="{view === "both" ? share : 1} 1 0" bind:this={host}>
    <TextEditor {ws} {tab} bind:this={editor} />
  </div>
  {#if view === "both"}
    <Splitter
      axis="x"
      label={t("resize-area", { name: t("view-source") })}
      title={t("drag-to-resize")}
      value={share * 100}
      min={MIN_SHARE * 100}
      max={(1 - MIN_SHARE) * 100}
      begin={divide}
      reset={() => (share = 0.5)}
    />
  {/if}
  {#if view !== "source"}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (the keys scroll it) -->
    <div class="part page" role="region" aria-label={t("view-rendered")} tabindex="0" use:overlayScroll style:flex="{view === "both" ? 1 - share : 1} 1 0" bind:this={page}>
      {#if error}<p class="error" role="alert">{worded(error)}</p>{/if}
      {#if rendered?.path === path}
        <RichText text={{ markdown: true, blocks: rendered.blocks }} />
      {:else if !error}
        <Skeleton shape="text" />
      {/if}
    </div>
  {/if}
</div>

<style>
  .file {
    display: flex;
    height: 100%;
    min-height: 0;
  }
  .part {
    min-width: 0;
    min-height: 0;
  }
  .page {
    overflow: auto;
    overscroll-behavior: none;
    padding: 12px 18px;
    background: var(--bg-editor);
  }
  .error {
    color: var(--error-text);
    margin: 0 0 8px;
  }
  [hidden] {
    display: none !important;
  }
</style>
