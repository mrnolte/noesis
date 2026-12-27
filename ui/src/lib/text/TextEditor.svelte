<!--
  Plain-text CodeMirror view backed by the window’s shared file buffer. Each editor owns its
  undo history; buffer updates map selection without adding history. Retargeting keeps the old text while loading.
-->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { Annotation, EditorState, Transaction } from "@codemirror/state";
  import { EditorView, drawSelection, highlightActiveLine, keymap, lineNumbers } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
  import { fileName } from "../paths";
  import { external } from "../source/input";
  import { applyEditorEdits, breaksFrom, editorText, fileText, lineBreaks, type EditorEdit } from "./lineBreaks";
  import { editorTheme } from "../source/theme";
  import { leaveNumbers } from "../shell/keys";
  import type { Tab, Workspace } from "../shell/workspace.svelte";
  import Skeleton from "../view/Skeleton.svelte";
  import type { Message } from "../api/bindings";
  import { msg, worded } from "../i18n/i18n.svelte";

  let { ws, tab }: { ws: Workspace; tab: Tab } = $props();

  let host: HTMLDivElement | undefined = $state();
  let view: EditorView | null = null;
  /** The file the editor shows, once its text is there. */
  let shown: string | null = $state(null);
  let error = $state<Message | null>(null);
  /** The buffer text the editor shows, with the file's own line breaks; the editor holds each as a line feed. Always
   *  the buffer's text after the editor's last change or the buffer's last update. */
  let mirrored = "";
  /** Changes that come from the buffer, not from typing here. */
  const fromBuffer = Annotation.define<boolean>();

  const path = $derived(tab.target.type === "file" ? tab.target.path : "");

  /** `to` takes `text`, the buffer's, as the smallest change, outside its undo history. */
  function follow(to: EditorView, text: string) {
    to.dispatch({
      ...external(to.state, text),
      effects: breaksFrom(text),
      annotations: [fromBuffer.of(true), Transaction.addToHistory.of(false)],
    });
  }

  function mount(file: string, text: string) {
    view?.destroy();
    if (!host) return;
    mirrored = text;
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: text,
        extensions: [
          lineNumbers(),
          history(),
          lineBreaks(text),
          drawSelection(),
          highlightActiveLine(),
          keymap.of([...historyKeymap, ...defaultKeymap]),
          editorTheme,
          EditorView.lineWrapping,
          EditorView.contentAttributes.of({ "aria-label": fileName(file) }),
          // Without its buffer (the tab points elsewhere, whose text is not there yet or cannot be read) nothing typed
          // here could be saved.
          EditorState.changeFilter.of(() => ws.texts.get(file) !== undefined),
          EditorView.updateListener.of((update) => {
            if (!update.docChanged || update.transactions.every((tr) => tr.annotation(fromBuffer))) return;
            const edits: EditorEdit[] = [];
            update.changes.iterChanges((from, to, fromB, toB) => {
              edits.push({ from, to, text: fileText(update.state, fromB, toB), exact: true });
            });
            const applied = applyEditorEdits(mirrored, edits);
            mirrored = applied.text;
            ws.texts.edit(file, mirrored);
            // A carriage return and a line feed joined into one `\r\n`: the editor takes the line break less, unless
            // newer text of the buffer came first and brought it. Typing cannot come in between: a microtask runs
            // before the next event.
            if (applied.joined.length > 0) {
              const at = update.view;
              queueMicrotask(() => {
                if (at !== view || editorText(mirrored) === at.state.doc.toString()) return;
                follow(at, mirrored);
              });
            }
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
    error = null;
    const ok = await ws.texts.open(file, true);
    if (file !== path) return;
    const buffer = ws.texts.get(file);
    if (!ok || !buffer) {
      error = msg("text-cannot-open");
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
      if (!view || mirrored === text) return;
      mirrored = text;
      follow(view, text);
    });
  });

  // The file the tab points to, at the start and after each retarget (preview tab, focus mode), also while an earlier
  // load is under way: that one is dropped, as its file is no longer the target. Back at the file shown, a failure of
  // the target in between is no longer the case; pointed at a file that could not be read, or whose buffer went
  // meanwhile, it is read again.
  $effect(() => {
    void tab.target;
    const file = path;
    untrack(() => {
      if (shown !== file || ws.texts.get(file) === undefined) void load();
      else error = null;
    });
  });

  // A line asked for from elsewhere, once the text is there; one the file no longer has is its last.
  $effect(() => {
    const wanted = ws.pendingLine;
    if (!wanted || wanted.tab !== tab.id || wanted.path !== path || shown !== path) return;
    untrack(() => {
      if (!view) return;
      ws.pendingLine = null;
      const line = view.state.doc.line(Math.min(view.state.doc.lines, Math.max(1, wanted.line)));
      view.dispatch({ selection: { anchor: line.from }, effects: EditorView.scrollIntoView(line.from, { y: "center" }) });
      view.focus();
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
  {#if error}<p class="error" role="alert">{worded(error)}</p>{/if}
  <div class="body">
    <div class="host" role="presentation" bind:this={host} onkeydowncapture={leaveNumbers}></div>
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
