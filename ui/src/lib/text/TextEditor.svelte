<!--
  Plain-text CodeMirror view backed by the window’s shared file buffer. Each editor owns its
  undo history; buffer updates map selection without adding history. Retargeting keeps the old text while loading.
-->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { Annotation, EditorState, Transaction } from "@codemirror/state";
  import { EditorView, drawSelection, highlightActiveLine, keymap, lineNumbers } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
  import { external } from "../source/input";
  import { editorTheme } from "../source/theme";
  import type { Tab, Workspace } from "../shell/workspace.svelte";
  import Skeleton from "../view/Skeleton.svelte";

  let { ws, tab }: { ws: Workspace; tab: Tab } = $props();

  let host: HTMLDivElement | undefined = $state();
  let view: EditorView | null = null;
  /** The file the editor shows, once its text is there. */
  let shown: string | null = $state(null);
  let error = $state("");
  /** Changes that come from the buffer, not from typing here. */
  const fromBuffer = Annotation.define<boolean>();

  const path = $derived(tab.target.type === "file" ? tab.target.path : "");

  function mount(file: string, text: string) {
    view?.destroy();
    if (!host) return;
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: text,
        extensions: [
          lineNumbers(),
          history(),
          drawSelection(),
          highlightActiveLine(),
          keymap.of([...historyKeymap, ...defaultKeymap]),
          editorTheme,
          EditorView.lineWrapping,
          EditorView.updateListener.of((update) => {
            if (!update.docChanged || update.transactions.every((tr) => tr.annotation(fromBuffer))) return;
            ws.texts.edit(file, update.state.doc.toString());
            // Typed in the preview tab: it stays as a tab of its own.
            if (tab.preview) ws.keepOpen(tab.id);
          }),
        ],
      }),
    });
    shown = file;
  }

  /** Loads the text of the file the tab shows; the old text stays until it is there. */
  async function load() {
    const file = path;
    error = "";
    const ok = await ws.texts.open(file, true);
    if (file !== path) return;
    const buffer = ws.texts.get(file);
    if (!ok || !buffer) {
      error = "Cannot Open the File";
      return;
    }
    mount(file, buffer.text);
  }

  // The text changed in another tab of the file, or came from disk: the editor takes it as the smallest change,
  // outside its own undo history.
  $effect(() => {
    const text = ws.texts.get(path)?.text;
    if (text === undefined || shown !== path) return;
    untrack(() => {
      if (!view || view.state.doc.toString() === text) return;
      const spec = external(view.state, text);
      if (spec) view.dispatch({ ...spec, annotations: [fromBuffer.of(true), Transaction.addToHistory.of(false)] });
    });
  });

  // The file the tab points to, at the start and after each retarget (preview tab, focus mode), also while an earlier
  // load is under way: that one is dropped, as its file is no longer the target. Back at the file shown, a failure of
  // the target in between is no longer the case; pointed at a file that could not be read, it is read again.
  $effect(() => {
    void tab.target;
    const file = path;
    untrack(() => {
      if (shown !== file || (error !== "" && shown === null)) void load();
      else error = "";
    });
  });

  onMount(() => {
    return () => {
      view?.destroy();
      view = null;
    };
  });
</script>

<div class="text">
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div class="body">
    <div class="host" bind:this={host}></div>
    {#if shown === null && !error}<div class="wait"><Skeleton shape="text" /></div>{/if}
  </div>
</div>

<style>
  .text {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg-editor);
  }
  .body {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .host {
    height: 100%;
  }
  .wait {
    position: absolute;
    inset: 0;
  }
  .host :global(.cm-editor) {
    height: 100%;
  }
  .error {
    color: var(--error-text);
    padding: 8px 18px;
    margin: 0;
  }
</style>
