<!--
  Plain-text CodeMirror view backed by the window’s shared file buffer. Each editor owns its
  undo history; buffer updates map selection without adding history. Retargeting keeps the old text while loading.
-->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { Annotation, EditorState, Transaction } from "@codemirror/state";
  import { EditorView, drawSelection, highlightActiveLine, keymap, lineNumbers } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap, redo, redoDepth, undo, undoDepth } from "@codemirror/commands";
  import { fileName, isMarkdown } from "../paths";
  import { external } from "../source/input";
  import { applyEditorEdits, breaksFrom, editorText, fileText, lineBreaks, type EditorEdit } from "./lineBreaks";
  import { markdownHighlighting } from "./markdown";
  import { editorTheme, setStripe } from "../source/theme";
  import OverText from "../source/OverText.svelte";
  import { overText } from "../source/overText";
  import { decorationField, setPart } from "../source/decorations";
  import { Requests } from "../async/requests";
  import { call } from "../api/core";
  import { popupContext } from "../popup/side.svelte";
  import { enterPlace, leavePlace } from "../actions/place.svelte";
  import { editorFixes } from "../source/editorFixes";
  import ProblemPills from "../problems/ProblemPills.svelte";
  import { marksOf } from "./textProblems";
  import ContextMenu, { type OpenMenu } from "../shell/ContextMenu.svelte";
  import { leaveNumbers } from "../shell/keys";
  import type { Tab, Workspace } from "../shell/workspace.svelte";
  import Skeleton from "../view/Skeleton.svelte";
  import { commands, type Message, type ProblemMark, type TextProblems } from "../api/bindings";
  import { msg, worded } from "../i18n/i18n.svelte";

  let { ws, tab }: { ws: Workspace; tab: Tab } = $props();

  let host: HTMLDivElement | undefined = $state();
  let view: EditorView | null = null;
  /** The file the editor shows, once its text is there. */
  let shown: string | null = $state(null);
  let canUndo = $state(false);
  let canRedo = $state(false);
  let error = $state<Message | null>(null);
  /** The buffer text the editor shows, with the file's own line breaks; the editor holds each as a line feed. Always
   *  the buffer's text after the editor's last change or the buffer's last update. */
  let mirrored = "";
  /** Changes that come from the buffer, not from typing here. */
  const fromBuffer = Annotation.define<boolean>();

  const path = $derived(tab.target.type === "file" ? tab.target.path : "");
  const popups = popupContext();
  const over = overText();
  /** The context menu on a marked range. */
  let menu: OpenMenu | null = $state(null);
  const fixes = editorFixes(() => ws, () => view, (element, ids, bulb) => popups.pin(element, ids, null, bulb), (open) => (menu = open));
  const loads = new Requests();
  let diagnostics = $state.raw<TextProblems | null>(null);
  let marks: ProblemMark[] = [];

  function show(found: TextProblems | null) {
    diagnostics = found;
    if (!view) return;
    const doc = view.state.doc;
    // Information counts, but has no mark and no stop, as in the views.
    marks = marksOf(doc, (found?.problems ?? []).filter((p) => p.severity !== "Info"));
    view.dispatch({
      effects: [
        setPart.of({ version: found?.revision ?? 0, highlights: [], broken: [], folds: [], problems: marks }),
        setStripe.of({
          marks: marks.map((mark, i) => ({
            severity: mark.severity,
            at: (doc.lineAt(mark.from).number - 1) / Math.max(1, doc.lines - 1),
            key: String(i),
          })),
          onmark: (key, stroke) => jump(marks[Number(key)], stroke),
        }),
      ],
    });
  }

  /** The core locates problems in the saved file. Never mark a draft or an answer for a previous tab target. */
  async function refresh() {
    const ticket = loads.next();
    const buffer = ws.texts.get(path);
    if (shown !== path || !buffer?.hash || buffer.edited || buffer.external) return show(null);
    const hash = buffer.hash;
    if (untrack(() => diagnostics && diagnostics.hash !== hash)) show(null);
    try {
      const found = await call(commands.textProblems(path));
      if (ticket.current) show(found?.hash === hash ? found : null);
    } catch {
      // The file or project may be gone.
      if (ticket.current) show(null);
    }
  }

  $effect(() => {
    void refresh();
  });

  function jump(mark: ProblemMark | undefined, origin?: HTMLElement) {
    if (!mark || !view || path !== shown) return;
    const editor = view;
    const { from, to } = mark;
    editor.dispatch({ selection: { anchor: from, head: to }, effects: EditorView.scrollIntoView(from, { y: "center" }) });
    editor.focus();
    // The editor scrolls in its next frame, after everything that asked it to measure: a popup placed before would stand
    // where the text was.
    requestAnimationFrame(() => {
      if (view !== editor || !marks.includes(mark) || editor.state.selection.main.from !== from) return;
      let el: HTMLElement | null | undefined;
      // An empty line has no text to decorate. Its line box still anchors the popup.
      if (from === to) {
        const { node } = editor.domAtPos(from);
        el = (node instanceof Element ? node : node.parentElement)?.closest<HTMLElement>(".cm-line");
      } else {
        el = [...editor.dom.querySelectorAll<HTMLElement>("[data-problems]")].find((it) =>
          it.dataset.problems?.split(" ").includes(mark.ids[0]) && editor.posAtDOM(it, 0) === from);
      }
      if (el) popups.pin(el, mark.ids, null, origin);
    });
  }

  function step(forward: boolean) {
    if (!view || !marks.length) return;
    const { from } = view.state.selection.main;
    const mark = forward ? marks.find((m) => m.from > from) ?? marks[0] : marks.findLast((m) => m.from < from) ?? marks[marks.length - 1];
    if (tab.fileView !== "rendered") return jump(mark);
    const editor = view;
    ws.setFileView(tab, "source");
    void tick().then(() => {
      if (view === editor && ws.active === tab.id && tab.fileView === "source" && marks.includes(mark)) jump(mark);
    });
  }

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
    canUndo = canRedo = false;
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
          keymap.of([
            { key: "F2", run: () => (step(true), true) },
            { key: "Shift-F2", run: () => (step(false), true) },
            ...fixes.keys,
            ...historyKeymap, ...defaultKeymap,
          ]),
          editorTheme,
          isMarkdown(file) ? markdownHighlighting : [],
          over.extension,
          decorationField,
          fixes.problems,
          EditorView.lineWrapping,
          EditorView.contentAttributes.of({ "aria-label": fileName(file) }),
          // Without its buffer (the tab points elsewhere, whose text is not there yet or cannot be read) nothing typed
          // here could be saved.
          EditorState.changeFilter.of(() => ws.texts.get(file) !== undefined),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) {
              canUndo = undoDepth(update.state) > 0;
              canRedo = redoDepth(update.state) > 0;
            }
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
    const id = tab.id;
    const stop = ws.onDiagnostics?.(() => void refresh(), id);
    ws.steppers?.set(id, step);
    ws.fileHistories?.set(id, {
      get canUndo() { return shown === path && canUndo; },
      get canRedo() { return shown === path && canRedo; },
      undo: () => { if (view && shown === path) undo(view); },
      redo: () => { if (view && shown === path) redo(view); },
    });
    return () => {
      ws.fileHistories?.delete(id);
      stop?.();
      leavePlace(fixes.place);
      ws.steppers?.delete(id);
      loads.end();
      view?.destroy();
      view = null;
    };
  });

  export function focus() {
    view?.focus();
  }

  /** Goes to the problem `id` in the text; information has no mark there and shows in the Problems window. */
  function goTo(id: string) {
    const mark = marks.find((m) => m.ids.includes(id));
    if (mark) jump(mark);
    else ws.showProblems([id]);
  }
</script>

<div class="text" role="presentation" onfocusin={(event) => enterPlace(fixes.place, event.currentTarget)}>
  {#if error}<p class="error" role="alert">{worded(error)}</p>{/if}
  <div class="body">
    {#if diagnostics && diagnostics.problems.length > 0}
      <OverText place={over}>
        <ProblemPills
          problems={{ counted: diagnostics.problems, revision: diagnostics.revision, pending: false, checking: diagnostics.partial }}
          leads={ws.openTool !== null}
          onjump={goTo}
          onstep={step}
          onopen={(ids) => (ws.openTool ? ws.showCountedProblems(ids, tab.title) : goTo(ids[0]))}
        />
      </OverText>
    {/if}
    <div class="host" role="presentation" bind:this={host} onkeydowncapture={leaveNumbers}></div>
    {#if shown === null && !error}<div class="wait"><Skeleton shape="text" /></div>{/if}
  </div>
</div>
{#if menu}<ContextMenu {menu} onclose={() => (menu = null)} />{/if}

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
