<!--
  The file of a tab: its text, and of a Markdown file also rendered, alone or beside the text. The one editor stays
  mounted in every view and is only hidden: its undo history, selection and unsaved text outlast the switch.
-->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import { commands, type Message, type TextBlock } from "../api/bindings";
  import { call, CoreError, messageOf } from "../api/core";
  import { Requests } from "../async/requests";
  import { fileName } from "../paths";
  import { openFile } from "../popup/links";
  import Splitter from "../drag/Splitter.svelte";
  import { msg, t, worded } from "../i18n/i18n.svelte";
  import { overlayScroll } from "../scroll/overlay";
  import { MIN_SHARE } from "../shell/groups.svelte";
  import { showsMarkdown, type Tab, type Workspace } from "../shell/workspace.svelte";
  import ListNote from "../tools/ListNote.svelte";
  import Skeleton from "../view/Skeleton.svelte";
  import MarkdownView from "./MarkdownView.svelte";
  import TextEditor from "./TextEditor.svelte";

  /** How long the text must rest before it is rendered anew, in ms. */
  const REST = 200;

  let { ws, tab }: { ws: Workspace; tab: Tab } = $props();

  let editor: TextEditor | undefined = $state();
  let host: HTMLElement | undefined = $state();
  let side: HTMLElement | undefined = $state();
  let page: HTMLElement | undefined = $state();
  let doc: MarkdownView | undefined = $state();

  const path = $derived(tab.target.type === "file" ? tab.target.path : "");
  const text = $derived(ws.texts.get(path)?.text);
  // Without its text the editor shows, which says that it loads or why it cannot.
  const view = $derived(text !== undefined && showsMarkdown(tab.target) ? tab.fileView : "source");

  /** What was rendered last, and of which file. */
  let rendered = $state.raw<{ path: string; text: string; blocks: TextBlock[] } | null>(null);
  let failure = $state.raw<{ path: string; text: string; message: Message } | null>(null);
  const failed = $derived(failure?.path === path && failure.text === text ? failure.message : null);
  const requests = new Requests();
  /** The file being rendered and kept up with its text; `null` while nothing waits for it. */
  let followed: string | null = null;

  function render(file: string, text: string) {
    const ticket = requests.next();
    call(commands.markdownFile(tab.id, file, text)).then(
      (blocks) => {
        if (!ticket.current) return;
        if (rendered?.path !== file) page?.scrollTo?.(0, 0);
        rendered = { path: file, text, blocks };
        failure = null;
      },
      (err) => {
        if (!ticket.current) return;
        const message = err instanceof CoreError && err.error.code === "Cancelled" ? msg("markdown-cancelled") : messageOf(err);
        if (message.id === "error-markdown-too-large") rendered = null;
        failure = { path: file, text, message };
      },
    );
  }

  /** Nothing waits for the rendered text any more: a long reading under way ends. */
  function rest() {
    requests.drop();
    if (followed !== null) void call(commands.cancelMarkdown(tab.id)).catch(() => {});
    followed = null;
  }

  $effect(() => {
    const file = path;
    const now = text;
    if (view === "source" || now === undefined) return untrack(rest);
    // Supersede an earlier reading immediately, even during the pause before the next request.
    requests.drop();
    const timer = setTimeout(() => render(file, now), followed === file ? REST : 0);
    followed = file;
    return () => clearTimeout(timer);
  });
  $effect(() => () => {
    rest();
    requests.end();
  });

  function retry() {
    page?.focus();
    if (text !== undefined) render(path, text);
  }

  /** Opens where the link `href` leads, in the project it was followed in. */
  async function follow(href: string) {
    ws.dropPlaces();
    const ticket = ws.session.places.next();
    try {
      const link = await call(commands.markdownLink(path, href));
      if (!ticket.current) return;
      if (link.type === "Section") ws.pendingAnchor = { tab: tab.id, path, anchor: link.anchor };
      else if (link.type === "File") await openFile(ws, link.path, null, link.anchor);
      else await call(commands.openLink(link.href));
    } catch (err) {
      if (ticket.current) ws.report(err);
    }
  }

  function reveal(anchor: string) {
    if (anchor === "") page?.scrollTo(0, 0);
    else if (!doc?.reveal(anchor)) ws.notify({ kind: "warning", text: msg("markdown-no-heading", { anchor, file: fileName(path) }) });
  }

  // The target may be in the draft that is still waiting to render.
  $effect(() => {
    const wanted = ws.pendingAnchor;
    if (!wanted || wanted.tab !== tab.id || wanted.path !== path) return;
    if (failed) {
      ws.pendingAnchor = null;
      return;
    }
    if (rendered?.path !== path || rendered.text !== text || !page || (rendered.blocks.length && !doc)) return;
    untrack(() => {
      ws.pendingAnchor = null;
      reveal(wanted.anchor);
    });
  });

  // The focus goes along when the view it is in hides.
  $effect.pre(() => {
    const now = view;
    untrack(() => {
      const at = document.activeElement;
      if (now === "rendered" && host?.contains(at)) void tick().then(() => page?.focus());
      if (now === "source" && side?.contains(at)) void tick().then(() => editor?.focus());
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
    <div class="part side" style:flex="{view === "both" ? 1 - share : 1} 1 0" bind:this={side}>
      {#if failed?.id === "error-markdown-too-large"}
        <ListNote text={worded(failed)} button={t("view-source")} onclick={() => ws.setFileView(tab, "source")} />
      {:else if failed}
        <ListNote text={worded(failed)} button={t("button-retry")} onclick={retry} />
      {/if}
      <div class="room">
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (the keys scroll it) -->
        <div class="page" role="region" aria-label={t("view-rendered")} tabindex="0" use:overlayScroll bind:this={page}>
          {#if rendered?.path !== path}
            {#if !failed}<Skeleton shape="text" />{/if}
          {:else if rendered.blocks.length === 0}
            <p class="none">{t("markdown-nothing")}</p>
          {:else}
            {#key rendered.path}
              <MarkdownView blocks={rendered.blocks} onlink={follow} image={(src) => call(commands.markdownImage(path, src))} bind:this={doc} />
            {/key}
          {/if}
        </div>
      </div>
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
  .side {
    display: flex;
    flex-direction: column;
    background: var(--bg-editor);
  }
  .room {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .page {
    height: 100%;
    box-sizing: border-box;
    overflow: auto;
    overscroll-behavior: none;
    padding: 12px 18px;
  }
  .none {
    margin: 0;
    color: var(--text-muted);
  }
  [hidden] {
    display: none !important;
  }
</style>
