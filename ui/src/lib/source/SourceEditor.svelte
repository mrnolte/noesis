<!--
  CodeMirror source view: core-provided text, viewport decorations and debounced UTF-16 input.
  Ontology input uses workspace undo; virtual entity frames and unsupported formats are read-only.
  Retargeting keeps the old text until the new source arrives.
-->
<script lang="ts">
  import { editorFixes } from "./editorFixes";
  import { enterPlace, leavePlace } from "../actions/place.svelte";
  import { onDestroy, onMount, untrack } from "svelte";
  import { Annotation, ChangeSet, Compartment, EditorState, RangeSetBuilder, type Extension } from "@codemirror/state";
  import {
    Decoration,
    EditorView,
    GutterMarker,
    WidgetType,
    drawSelection,
    gutter,
    highlightActiveLine,
    keymap,
    lineNumbers,
  } from "@codemirror/view";
  import { defaultKeymap } from "@codemirror/commands";
  import { codeFolding, foldGutter, foldKeymap } from "@codemirror/language";
  import { commands, type Diagnostic, type EntitySourceView, type InputResult, type Message, type ModelChanged, type SourceView } from "../api/bindings";
  import { logError, sendLog } from "../shell/errors";
  import { call, CoreError, messageOf } from "../api/core";
  import { OnItsWay, untilGoingOn } from "../async/goingon.svelte";
  import { Requests, type Ticket } from "../async/requests";
  import { icons } from "../icons";
  import type { Tab, Workspace } from "../shell/workspace.svelte";
  import { brokenTooltips, decorationField, folds, requestRange, setPart } from "./decorations";
  import { external, HeldInput, InputQueue, typedDrafts, type Kept, type Untaken } from "./input";
  import { addDrafts, drafts, draftsOf } from "./drafts";
  import { DRAFT_MENU } from "../actions/draft";
  import { entries } from "../actions/menus";
  import { editorTheme, setStripe } from "./theme";
  import OverText from "./OverText.svelte";
  import { BENEATH, overText } from "./overText";
  import { setUntaken, untaken, untakenRanges } from "./untaken";
  import "./highlight.css";
  import { popupContext } from "../popup/side.svelte";
  import { msg, t, worded } from "../i18n/i18n.svelte";
  import { LiveWords } from "../i18n/live.svelte";
  import { PROBLEM_GONE } from "../problems/quickfix";
  import { leaveNumbers } from "../shell/keys";
  import ContextMenu, { type OpenMenu } from "../shell/ContextMenu.svelte";
  import ProblemPills from "../problems/ProblemPills.svelte";
  import { nextProblem } from "../problems/navigate";
  import type { Severity, ViewProblem } from "../api/bindings";
  import Skeleton from "../view/Skeleton.svelte";

  let { ws, tab: current }: { ws: Workspace; tab: Tab } = $props();

  let host: HTMLDivElement | undefined = $state();
  let reason: Message | null = $state(null);
  let error = $state.raw<Message | null>(null);
  let language: string | null = $state(null);
  let view: EditorView | null = null;
  let queue: InputQueue | null = null;
  /** The tab `queue` is registered for in `ws.sourceInputs`. */
  let queueTab: string | null = null;
  /** The version of the text shown: of the document's text, or the revision of an entity's source. */
  let textVersion = 0;
  /** The core's editor of the document shown; its input has a base of its own. */
  let editor: number | null = null;
  let stale = false;
  /** The text shows as it was read, its mapping still runs: read-only, loaded anew once it is mapped. */
  let partial = false;
  /** The core's last answer was partial: the next problems ask again, as a mapping that fails changes no text. */
  let awaited = false;
  const fromCore = Annotation.define<boolean>();
  const editable = new Compartment();
  let decorationTimer: ReturnType<typeof setTimeout> | null = null;
  /** The text shows once it has its first colors, not white before; at the latest after
   *  `UNCOLORED_MS`. */
  let colored = $state(false);
  const UNCOLORED_MS = 300;
  let uncolored: ReturnType<typeof setTimeout> | null = null;
  /** The target key the editor shows, and the one being loaded. */
  let shown = $state<string | null>(null);
  let loading: string | null = null;
  /** One ticket per load of a target: what is asked about the text shown (its colors, marks, a new text, the next
   *  problem) counts only while no other load came and the editor is there. */
  const loads = new Requests();
  /** What `refresh` asks: only the latest answer counts. A lock changes without a new version of the text, so the
   *  version does not order the answers. */
  const refreshes = new Requests();
  /** The loads of the target shown, the first and those that show it anew: only the latest answer counts. */
  const reloads = new Requests();
  /** The target changed while its first load was on its way: what that brings may be older. */
  let missed = false;
  let shownTicket: Ticket | null = null;
  /** A text was mounted: until then the skeleton shows. */
  let mounted = $state(false);

  const target = $derived(current.target);
  const popups = popupContext();
  const over = overText();

  type Counted = { id: string; severity: Severity };
  /** What the core counts last for the target `key`; `viewed` are the problems of an entity in the order of its view. */
  let counts = $state.raw<{ key: string; counted: Counted[]; viewed: ViewProblem[]; revision: number; checking: boolean } | null>(null);
  let pillRevision = $state(0);
  /** Input is on its way to the core: what it counts is of the text before. */
  let unanswered = $state(false);
  /** The pill of the text shown. Its numbers stay until the core has new ones, so that nothing moves while the user
   *  types. */
  const pills = $derived(
    counts !== null && counts.key === current.key && shown === current.key && counts.counted.length > 0
      ? { ...counts, checking: counts.checking || unanswered, pending: false }
      : null,
  );

  // The stripe combines ranges and omits information. Count the file, including off-screen rows. Input that was refused
  // leaves the core with the text before, whose problems count on.
  $effect(() => {
    void pillRevision;
    const of = target;
    const key = current.key;
    if (unanswered || shown !== key || of.type === "file") return;
    let live = true;
    async function read() {
      if (of.type === "entity") {
        const answer = await call(commands.viewProblems({ type: "Entity", iri: of.iri }));
        const viewed = answer.problems;
        if (live) counts = { key, counted: viewed.filter((p) => p.counted), viewed, revision: answer.revision, checking: answer.partial };
        return;
      }
      if (of.type !== "ontology") return;
      const { revision, partial, groups } = await call(commands.problemGroups({ severities: [] }, [{ type: "File", doc: of.doc }], "Severity", null));
      if (!live) return;
      const counted = (groups ?? []).flatMap(({ key, ids }) => (key.type === "Severity" ? ids.map((id) => ({ id, severity: key.severity })) : []));
      counts = { key, counted, viewed: [], revision, checking: partial };
    }
    const timer = setTimeout(() => void read().catch(() => { if (live) counts = null; }), 120);
    return () => { live = false; clearTimeout(timer); };
  });

  async function jumpFromPill(id: string) {
    const ticket = shownTicket;
    if (target.type === "ontology" && ticket && !queue?.busy()) {
      try {
        const place = await call(commands.sourcePlace(target.doc, id, null));
        if (!ticket.current || queue?.busy()) return;
        if (place.type === "At" && place.version === textBase()) return goTo(place.from, place.to, id);
      } catch {
        if (!ticket.current) return;
      }
    }
    leadTo(id);
  }

  /** Leads to the problem `id`, which has no place in the text: in the Problems window, or where there is none, to its
   *  item in the view of the entity. */
  function leadTo(id: string) {
    if (ws.openTool) return ws.showProblems([id]);
    const problem = counts?.viewed.find((p) => p.id === id);
    if (problem && target.type === "entity") {
      ws.revealProblem({ view: { type: "Entity", iri: target.iri }, anchor: problem.anchor, ids: [id], file: null, text: null });
    }
  }

  /** The problem of the entity the arrows led to last. */
  let walked: string | null = null;
  /** The next or previous problem of the entity: its source is written by the core and knows no places of problems. */
  function stepEntity(forward: boolean) {
    // Once each, where it stands first: one can have several places in the view.
    const problems = (pills?.viewed ?? []).filter((p, i, all) => p.counted && all.findIndex((q) => q.counted && q.id === p.id) === i);
    const at = problems.findIndex((p) => p.id === walked);
    const next = nextProblem(problems, at < 0 ? null : at, forward);
    if (!next) return;
    walked = next.id;
    leadTo(next.id);
  }

  /** The marks of problems along the scroll bar, one per part of the file. */
  async function stripe() {
    const ticket = shownTicket;
    if (!view || !ticket || target.type !== "ontology" || language === null) return;
    try {
      const marks = await call(commands.sourceProblemMarks(target.doc));
      if (!ticket.current) return;
      view?.dispatch({
        effects: setStripe.of({
          marks: marks.map((m) => ({ at: m.at ?? 0, severity: m.severity, key: String(m.line) })),
          onmark: (key, stroke) => {
            if (!view) return;
            const line = view.state.doc.line(Math.min(view.state.doc.lines, Math.max(1, Number(key))));
            view.dispatch({ selection: { anchor: line.from }, effects: EditorView.scrollIntoView(line.from, { y: "start", yMargin: BENEATH }) });
            view.focus();
            due.value = { from: line.from, stroke };
            requestDecorations();
          },
        }),
      });
    } catch {
      // Without marks the bar stays plain.
    }
  }

  /** The context menu on a marked range. */
  let menu: OpenMenu | null = $state(null);
  const { place, keys: fixKeys, problems } = editorFixes(() => ws, () => view, (element, ids, bulb) => popups.pin(element, ids, null, bulb), (open) => (menu = open));

  /** A jump names a problem, a scroll bar mark names a line. Wait until the editor draws its marks. */
  const due = new OnItsWay<{ id: string; from: number } | { stroke: HTMLElement; from: number }>();
  onDestroy(() => {
    leavePlace(place);
    due.value = null;
  });

  /** Selects `from` to `to` in the middle of the editor and pins the popup of the problem `id` there. */
  function goTo(from: number, to: number, id: string | null) {
    if (!view) return;
    view.dispatch({ selection: { anchor: from, head: to }, effects: EditorView.scrollIntoView(from, { y: "center" }) });
    view.focus();
    due.value = id === null ? null : { id, from };
    requestDecorations();
  }

  /** Pins the popup due, now that the marks of `from` to `to` are drawn. */
  function pinDue(from: number, to: number) {
    // Not scrolled there yet: the marks of the new part follow.
    if (!view || !due.value || due.value.from < from || due.value.from > to) return;
    const wanted = due.value;
    due.value = null;
    const marked = [...view.dom.querySelectorAll<HTMLElement>("[data-problems]")];
    if ("stroke" in wanted) {
      const editor = view;
      const at = marked.find((m) => editor.state.doc.lineAt(editor.posAtDOM(m, 0)).from === wanted.from);
      if (at) popups.pin(at, null, null, wanted.stroke);
    } else {
      const at = marked.find((m) => m.dataset.problems?.split(" ").includes(wanted.id));
      if (at) popups.pin(at, null, null);
    }
  }

  /** Goes to a place asked for from elsewhere, once the core knows it in the text the editor has. */
  async function reveal() {
    const wanted = ws.pendingReveal;
    const ticket = shownTicket;
    if (!wanted?.text || wanted.tab !== current.id || target.type !== "ontology" || wanted.view.type !== "Ontology") return;
    if (wanted.view.doc !== target.doc || !view || !ticket?.current || shown !== current.key || queue?.hasPending()) return;
    try {
      const place = await call(commands.sourcePlace(target.doc, wanted.text.id, wanted.text.related));
      if (!ticket.current || ws.pendingReveal !== wanted) return;
      // Asked again with the next text or the next problems.
      if (place.type === "Later" || (place.type === "At" && (place.version !== textBase() || queue?.hasPending()))) return;
      ws.pendingReveal = null;
      if (place.type === "Gone") return ws.notify({ kind: "info", text: PROBLEM_GONE });
      const { from, to } = queue?.inEditor(place.from, place.to) ?? place;
      goTo(from, to, wanted.text.related === null ? wanted.text.id : null);
    } catch {
      // The project closed.
    }
  }

  /** F2 / Shift+F2 in the source: the next or previous range with a problem, with its popup pinned. */
  async function step(forward: boolean) {
    if (target.type === "entity") return stepEntity(forward);
    const ticket = shownTicket;
    if (!view || !ticket || target.type !== "ontology") return;
    const { doc } = target;
    ws.dropPlaces();
    const { head } = view.state.selection.main;
    await untilGoingOn(async (request) => {
      try {
        const mark = await call(commands.sourceNextProblem(doc, queue?.inCore(head) ?? head, forward));
        if (!mark || !view || !ticket.current || !request.current) return;
        const { from, to } = queue?.inEditor(mark.from, mark.to) ?? mark;
        goTo(from, to, mark.ids[0]);
      } catch {
        // The project closed.
      }
    }, ws.session.places);
  }

  function editability(readOnly: boolean): Extension {
    // Tab leads into a locked text too: what floats over it makes way for the caret.
    return [EditorState.readOnly.of(readOnly), EditorView.editable.of(!readOnly), readOnly ? EditorView.contentAttributes.of({ tabindex: "0" }) : []];
  }

  /** Follows whether the core takes input for the shown document now, and why not; the text and its drafts stay. */
  function follow(source: { editable: boolean; reason: Message | null }) {
    reason = source.reason;
    if (view && view.state.readOnly === source.editable) {
      view.dispatch({ effects: editable.reconfigure(editability(!source.editable)) });
    }
  }

  function editorExtensions(readOnly: boolean, extra: Extension[] = []): Extension[] {
    return [
      lineNumbers(),
      codeFolding(),
      foldGutter({ openText: "▾", closedText: "▸" }),
      drawSelection(),
      highlightActiveLine(),
      decorationField,
      problems,
      EditorView.domEventHandlers({
        // The user scrolls on: no popup once the place comes into sight again.
        wheel: () => void (due.value = null),
      }),
      folds(),
      brokenTooltips(),
      untaken(),
      drafts((view, id) => entries(DRAFT_MENU, { ws, view, id })),
      keymap.of([
        { key: "Mod-z", run: () => (void ws.step("undo"), true) },
        { key: "Mod-y", run: () => (void ws.step("redo"), true) },
        { key: "Mod-Shift-z", run: () => (void ws.step("redo"), true) },
        { key: "F2", run: () => (void step(true), true) },
        { key: "Shift-F2", run: () => (void step(false), true) },
        ...fixKeys,
        ...foldKeymap,
        ...defaultKeymap,
      ]),
      editable.of(editability(readOnly)),
      editorTheme,
      over.extension,
      EditorView.lineWrapping,
      EditorView.contentAttributes.of(() => ({ "aria-label": current.title })),
      EditorView.updateListener.of((update) => {
        if (update.docChanged && queue) {
          for (const tr of update.transactions) {
            if (tr.docChanged && !tr.annotation(fromCore)) queue.push(tr.changes, tr.startState.doc);
          }
        }
        // Drafts count as input not taken: saving and closing see them, and the tab is marked.
        const count = draftsOf(update.state).length;
        if (queue && count !== draftsOf(update.startState).length) {
          queue.setDrafts(count);
          ws.textsChanged();
        }
        // The user moved on meanwhile: no popup over it.
        if (update.docChanged || update.selectionSet) due.value = null;
        if (update.selectionSet && current.id === ws.active) ws.dropPlaces();
        if (update.viewportChanged || update.docChanged) requestDecorations();
      }),
      ...extra,
    ];
  }

  function mount(text: string, extensions: Extension[], ticket: Ticket) {
    shownTicket = ticket;
    // Another target: its text shows with its first colors, like the first one.
    if (shown !== null && shown !== loading) {
      colored = false;
      if (uncolored) clearTimeout(uncolored);
      uncolored = setTimeout(() => (colored = true), UNCOLORED_MS);
    }
    shown = loading;
    view?.destroy();
    if (!host) return;
    view = new EditorView({ parent: host, state: EditorState.create({ doc: text, extensions }) });
    mounted = true;
    ws.sources.set(current.id, view);
  }

  function requestDecorations() {
    if (target.type !== "ontology" || language === null) {
      colored = true;
      return;
    }
    if (decorationTimer) clearTimeout(decorationTimer);
    decorationTimer = setTimeout(() => {
      void decorate();
      void reveal();
    }, 40);
  }

  /** The version of the text the editor has: input the core took moves it on. */
  const textBase = () => queue?.base ?? textVersion;

  async function decorate() {
    const ticket = shownTicket;
    if (!view || !ticket || target.type !== "ontology" || (queue && queue.busy())) return;
    const { from, to } = requestRange(view.viewport, view.state.doc.length);
    try {
      const part = await call(commands.sourceDecorations(target.doc, from, to));
      // Only an answer for the text the editor has: of its target, no input open, the version of the editor's text.
      if (!ticket.current) return;
      if (view && part.version === textBase() && !(queue && queue.busy())) {
        view.dispatch({ effects: setPart.of({ ...part, from, to }) });
        pinDue(from, to);
      }
    } catch {
      // Keep the old decorations.
    }
    colored = true;
    void stripe();
  }

  /** The input queue of the editor is `next` now. The one before is the session's until the core answered what it
   *  still holds; it no longer acts on this editor, and what the core did not take of it is gone, which it says. */
  function replaceQueue(next: InputQueue | null) {
    const old = queue;
    const session = ws.session;
    if (old) {
      old.release((all) => {
        // Its input is answered: unless the editor shows its document again, the core's editor ends.
        if (old.editor !== editor) closeEditor(old.editor);
        if (!session.inputs.delete(old)) return;
        if (!session.alive) return;
        if (!all) ws.notify({ kind: "warning", text: msg("notify-input-discarded", { input: ws.fileName(old.doc) }) });
        ws.textsChanged();
      });
    }
    if (old && queueTab !== null && session.sourceInputs.get(queueTab) === old) {
      const tab = ws.tab(queueTab);
      if (tab) tab.sourceBusy = false;
    }
    queue = next;
    unanswered = next?.hasPending() ?? false;
    // Under the tab it was registered for; another editor of that tab may have mounted meanwhile: only this entry goes.
    if (old && queueTab !== null && ws.sourceInputs.get(queueTab) === old) ws.sourceInputs.delete(queueTab);
    queueTab = next ? current.id : null;
    if (next) {
      // What the editor before held is in this one now.
      const held = ws.sourceInputs.get(current.id);
      ws.inputs.add(next);
      ws.sourceInputs.set(current.id, next);
      if (held instanceof HeldInput) {
        ws.inputs.delete(held);
        ws.textsChanged();
      }
    }
  }

  /** The input of `doc` through the core's editor `id`, from the text at `version`. What the core does not take
   *  stays in the editor, marked, and is said as a refused command is; it goes out again with the next change. */
  function inputOf(doc: number, id: number, version: number): InputQueue {
    const session = ws.session;
    const tab = current;
    const made: InputQueue = new InputQueue(
      doc,
      id,
      version,
      (input) => call(commands.inputText(input)),
      (text, version, kept) => take(text, version, kept),
      {
        busyChanged: (busy) => {
          if (!session.alive || queue !== made) return;
          tab.sourceBusy = busy;
          unanswered = made.hasPending();
          // A place asked for meanwhile waited for it too.
          if (ws.pendingReveal) void reveal();
          // A text that came meanwhile waited for this answer.
          if (!busy && stale) void refresh(doc);
        },
        refused: (result, ranges) => {
          if (session.alive) sendLog({ type: "Refused", id: "source-not-taken-why" });
          notTaken(made, reasonOf(result), result.diagnostics, ranges);
        },
        failed: (err, ranges) => {
          if (session.alive && !(err instanceof CoreError)) logError(err, "Action");
          notTaken(made, messageOf(err), [], ranges);
        },
        joined: (positions) => {
          if (made !== queue || !view) return;
          view.dispatch({ changes: made.joinChange(positions, view.state.doc.length), annotations: fromCore.of(true) });
        },
        taken: () => {
          if (made === queue) view?.dispatch({ effects: setUntaken.of(null) });
          if (session.alive) ws.textsChanged();
        },
        kept: (message) => {
          if (made === queue) view?.dispatch({ effects: setUntaken.of(null) });
          if (!session.alive) return;
          ws.notify({ kind: "warning", text: msg("source-kept", { why: message }) });
          ws.textsChanged();
        },
        reset: (message) => {
          if (made === queue) view?.dispatch({ effects: setUntaken.of(null) });
          if (!session.alive) return;
          sendLog({ type: "Refused", id: "source-not-taken-why" });
          ws.rejectedWith([], msg("source-not-taken-why", { why: message }));
          ws.textsChanged();
        },
      },
    );
    return made;

    function notTaken(of: InputQueue, reason: Message, diagnostics: Diagnostic[], ranges: Untaken[]) {
      const shows = of === queue && view !== null;
      if (shows) view?.dispatch({ effects: setUntaken.of({ ranges, reason }) });
      if (!session.alive) return;
      ws.rejectedWith(diagnostics, msg("source-not-taken-why", { why: reason }), shows ? { label: msg("button-show"), run: () => showUntaken(of) } : null);
      ws.textsChanged();
    }
  }

  /** Why the core did not take an input: its first diagnostic, else its message. */
  function reasonOf(result: InputResult): Message {
    const first = result.diagnostics[0];
    return first?.message ?? result.message ?? msg("source-refused");
  }

  /** Selects what the core did not take of `of`, while this editor still shows it. */
  function showUntaken(of: InputQueue) {
    if (of !== queue || !view) return;
    ws.active = current.id;
    // Kept hidden while the tab shows the editor: the source comes to the front.
    current.mode = "source";
    const ranges = untakenRanges(view.state);
    if (ranges.length === 0) return;
    const from = ranges[0].from;
    view.dispatch({ selection: { anchor: from, head: ranges[ranges.length - 1].to }, effects: EditorView.scrollIntoView(from, { y: "center" }) });
    view.focus();
  }

  /** The page is about to be built anew: what the core did not take waits for the next editor of the tab, which takes
   *  it as drafts. */
  function hold() {
    // No answer still coming takes it back into this editor.
    loads.end();
    if (!view || !queue || shown !== current.key) return;
    const open = queue.busy();
    if (!open && draftsOf(view.state).length === 0) return;
    const held = new HeldInput(queue.doc, view.state, open);
    queue.handOver();
    replaceQueue(null);
    ws.inputs.add(held);
    ws.sourceInputs.set(current.id, held);
    ws.textsChanged();
  }

  /** What the text shown, or the editor before a rebuild of the page, has that the core did not take. */
  function untakenOf(doc: number, key: string | null): { state: EditorState; open: boolean } | null {
    if (shown === key && view) return { state: view.state, open: queue?.busy() ?? false };
    const held = ws.sourceInputs.get(current.id);
    return held instanceof HeldInput && held.doc === doc ? held : null;
  }

  /** The drafts of `state` moved onto `text`, the text the editor shows next; with input `open` also that. */
  function carryDrafts({ state, open }: { state: EditorState; open: boolean }, text: string) {
    const spec = external(state, text);
    const change = spec ? ChangeSet.of(spec.changes, state.doc.length) : null;
    const carried = draftsOf(state).map(({ at, text, deleted }) => ({ at: change ? change.mapPos(at, -1) : at, text, deleted }));
    return spec && open ? [...difference(state, spec.changes), ...carried] : carried;
  }

  /** What the editor has in place of the core's text, as a draft. */
  function difference(state: EditorState, { from, to, insert }: { from: number; to: number; insert: string }) {
    return [{ at: from, text: state.doc.sliceString(from, to), deleted: insert }];
  }

  /** Ends the core's editor `id`, which no queue and no text of this editor needs any more. */
  function closeEditor(id: number) {
    // Without a project or a window the core's editor has ended with it.
    void call(commands.closeSource(id)).catch(() => {});
  }

  /** The core's editor is `next` now; the one before ends once its queue is answered, or now without one. */
  function adopt(next: number | null) {
    const old = editor;
    editor = next;
    if (old !== null && old !== next && queue?.editor !== old) closeEditor(old);
  }

  /** The core read the file of `source` again and has no text of it to show yet. */
  const isOnItsWay = (source: SourceView) => source.partial && source.text === "";

  async function loadDocument(doc: number, ticket: Ticket) {
    const key = loading;
    const reload = reloads.next();
    try {
      // Each load has a core editor of its own, so that the numbers of its input name it alone.
      const opened = await call(commands.openSource(doc, null));
      if (!ticket.current || !reload.current) {
        closeEditor(opened.editor);
        return;
      }
      const source = opened.view;
      if (shown === key && view && isOnItsWay(source)) {
        closeEditor(opened.editor);
        // The text shown stays, locked; loaded anew once the next one is mapped.
        partial = true;
        awaited = true;
        follow(source);
        return;
      }
      awaited = source.partial;
      adopt(opened.editor);
      reason = source.reason;
      language = source.language;
      textVersion = source.version;
      partial = source.partial;
      // Loaded anew for the same target (its text was mapped): the editor stays where it was, its drafts with it.
      const scroll = shown === key ? (view?.scrollDOM.scrollTop ?? 0) : 0;
      const before = untakenOf(doc, key);
      const carried = before ? carryDrafts(before, source.text) : [];
      if (shown === key && view) queue?.handOver();
      // Also while the document is read-only: its drafts count as input not taken, and it may become editable.
      replaceQueue(inputOf(doc, opened.editor, source.version));
      mount(source.text, editorExtensions(!source.editable), ticket);
      if (view && carried.length > 0) view.dispatch({ effects: addDrafts.of(carried) });
      if (view && scroll > 0) view.scrollDOM.scrollTop = scroll;
      stale = false;
      requestDecorations();
      if (missed) {
        missed = false;
        if (partial) void loadDocument(doc, ticket);
        else void refresh(doc, true);
      }
    } catch (err) {
      if (ticket.current && reload.current) error = messageOf(err);
    }
  }

  /** Takes the core's text as the smallest change: cursor and scroll position map through it. What the editor
   *  `kept` stays as drafts at its place. */
  function take(text: string, version: number, kept: Kept | null = null): boolean {
    textVersion = version;
    queue?.rebase(version);
    if (!view) return false;
    const state = view.state;
    const spec = external(state, text);
    // The editor's own drafts, in its text now: where the core placed nothing, what differs from the core's text
    // (with what the core has there); else what was typed meanwhile.
    const whole = () => (spec ? difference(state, spec.changes) : []);
    const own = kept?.drafts === null ? whole() : kept?.typed ? typedDrafts(kept.typed, state.doc) : [];
    const change = spec ? ChangeSet.of(spec.changes, state.doc.length) : null;
    const placed = [...own.map((d) => ({ ...d, at: change ? change.mapPos(d.at, -1) : d.at })), ...(kept?.drafts ?? [])];
    if (spec || placed.length > 0) {
      view.dispatch({ ...(spec ?? {}), effects: placed.length > 0 ? addDrafts.of(placed) : [], annotations: fromCore.of(true) });
    }
    requestDecorations();
    return placed.length > 0;
  }

  /** Brings the shown text of `doc` and whether it takes input up to date. With input open the text waits for its
   *  answer; whether it takes input does not, if that changed (`relocked`) or the editor is locked. */
  async function refresh(doc: number, relocked = false) {
    const ticket = shownTicket;
    if (!ticket) return;
    // Each new text asked for is a further base of the core's editor, which keeps only a few, and open input needs
    // its own. A locked editor asks all the same, or it could miss that it takes input again.
    if (queue?.busy() && !relocked && !view?.state.readOnly) {
      stale = true;
      return;
    }
    const request = refreshes.next();
    try {
      const opened = await call(commands.openSource(doc, editor));
      if (!ticket.current) return;
      if (opened.editor !== editor) {
        // The core's editor ended (its document went, or it was closed): load anew.
        closeEditor(opened.editor);
        void loadDocument(doc, ticket);
        return;
      }
      if (!request.current) return;
      const source = opened.view;
      follow(source);
      awaited = source.partial;
      // Mapped, or it cannot be: nothing to load anew.
      if (!source.partial) partial = false;
      if (queue?.busy()) stale = true;
      else if (isOnItsWay(source)) stale = false;
      else {
        stale = false;
        if (source.version >= textBase()) take(source.text, source.version);
      }
    } catch {
      // The next event tries again.
    }
  }

  const lockWords = new LiveWords();
  class Lock extends GutterMarker {
    toDOM() {
      const span = document.createElement("span");
      span.className = "cm-lock";
      span.innerHTML = icons.lock;
      lockWords.add(span, () => (span.title = t("read-only")));
      return span;
    }
    destroy(dom: Node) {
      lockWords.drop(dom);
    }
  }
  const lock = new Lock();

  class OntologyTag extends WidgetType {
    name: string;
    cls: string;
    doc: number;
    constructor(name: string, cls: string, doc: number) {
      super();
      this.name = name;
      this.cls = cls;
      this.doc = doc;
    }
    eq(other: OntologyTag) {
      return other.name === this.name && other.doc === this.doc;
    }
    toDOM() {
      const span = document.createElement("span");
      span.className = `ont ${this.cls} ref cm-tag`;
      span.dataset.doc = String(this.doc);
      span.innerHTML = `<span class="od"></span>`;
      span.append(this.name);
      return span;
    }
  }

  function entityExtensions(source: EntitySourceView): Extension[] {
    const names = new Map(source.documents.map((d) => [d.id, d.name]));
    const roLines = new Set<number>();
    const lines = new RangeSetBuilder<Decoration>();
    const state = EditorState.create({ doc: source.text });
    let previous: number | null = null;
    source.lines.forEach((origin, i) => {
      const line = state.doc.line(i + 1);
      if (origin.doc !== null && !origin.editable) {
        roLines.add(i + 1);
        lines.add(line.from, line.from, Decoration.line({ class: "cm-ro-line" }));
      }
      if (origin.doc !== null && origin.doc !== ws.current && origin.doc !== previous) {
        lines.add(
          line.to,
          line.to,
          Decoration.widget({
            widget: new OntologyTag(names.get(origin.doc) ?? "…", ws.tagClass(origin.doc), origin.doc),
            side: 1,
          }),
        );
      }
      previous = origin.doc;
    });
    const decorations = lines.finish();
    return [
      gutter({
        class: "cm-lock-gutter",
        lineMarker: (view, block) => (roLines.has(view.state.doc.lineAt(block.from).number) ? lock : null),
      }),
      EditorView.decorations.of(decorations),
    ];
  }

  async function loadEntity(iri: string, ticket: Ticket) {
    const key = loading;
    const reload = reloads.next();
    try {
      const source = await call(commands.viewEntitySource(iri));
      if (!ticket.current || !reload.current) return;
      reason = msg("source-of-entity-read-only");
      language = "manchester";
      textVersion = source.revision;
      adopt(null);
      replaceQueue(null);
      const scroll = shown === key ? (view?.scrollDOM.scrollTop ?? 0) : 0;
      mount(source.text, editorExtensions(true, entityExtensions(source)), ticket);
      view?.dispatch({
        effects: setPart.of({ version: source.revision, highlights: source.highlights, folds: source.folds, broken: [] }),
      });
      if (view) view.scrollDOM.scrollTop = scroll;
      colored = true;
      ws.know(source.documents);
      if (missed) {
        missed = false;
        void loadEntity(iri, ticket);
      }
    } catch (err) {
      // The entity it showed is gone: the tab closes.
      if (ticket.current && reload.current && !(shown === key && ws.entityGone(current.id, err))) {
        error = messageOf(err);
      }
    }
  }

  /** Loads what the tab shows now; input not yet sent for the text before goes first. */
  async function load() {
    const key = current.key;
    const of = target;
    loading = key;
    error = null;
    if (uncolored) clearTimeout(uncolored);
    uncolored = setTimeout(() => (colored = true), UNCOLORED_MS);
    const ticket = loads.next();
    missed = false;
    if (queue && shown !== key) await ws.session.settle({ editors: [queue], retry: true });
    if (!ticket.current) return;
    if (of.type === "ontology") await loadDocument(of.doc, ticket);
    else if (of.type === "entity") await loadEntity(of.iri, ticket);
  }

  function changed(event: ModelChanged) {
    if (loading !== current.key || target.type === "file") return;
    const doc = target.type === "ontology" ? target.doc : null;
    const concerns =
      doc === null
        ? event.changed_docs.length > 0 || event.rerender
        : // Moved also when its lock changed: the editor follows it.
          [event.texts, event.documents_added, event.documents_moved].some((docs) => docs.includes(doc));
    if (!concerns) return;
    // The text of the target before still shows: the load under way asks again once it is there.
    if (shown !== current.key) {
      missed = true;
      return;
    }
    if (target.type === "entity") {
      // The same target anew: its ticket stays, so that a failed reload leaves the text shown working.
      void loadEntity(target.iri, shownTicket ?? loads.next());
      return;
    }
    if (doc === null) return;
    // Its text was mapped: editable now, with its colors.
    if (partial && !queue?.busy()) {
      void loadDocument(doc, shownTicket ?? loads.next());
      return;
    }
    if (event.input !== null && queue && event.input.editor === queue.editor && event.input.seq <= queue.last()) {
      // Our own input: its answer moves the base; the decorations follow.
      requestDecorations();
      return;
    }
    void refresh(doc, event.documents_moved.includes(doc));
  }

  // A new target after the first: load it.
  $effect(() => {
    const key = current.key;
    untrack(() => {
      if (loading !== null && loading !== key) void load();
    });
  });

  // A place asked for while the text shows already; one that loads asks with its first colors.
  $effect(() => {
    if (ws.pendingReveal) untrack(() => void reveal());
  });

  onMount(() => {
    void load();
    const { id } = current;
    const stop = ws.subscribe(changed, id);
    const stopRebuild = ws.onRebuild(hold, id);
    // The problems changed: their marks follow.
    const stopProblems = ws.onDiagnostics(() => {
      pillRevision++;
      requestDecorations();
      if (awaited && target.type === "ontology" && shown === current.key) void refresh(target.doc);
    }, id);
    // The text being mapped can be colored now: the request that found it not yet asks again.
    const stopColors = ws.onProvisionalColors((doc) => {
      if (target.type === "ontology" && target.doc === doc) requestDecorations();
    }, id);
    ws.sourceSteppers.set(id, (forward) => void step(forward));
    return () => {
      stop();
      stopRebuild();
      stopProblems();
      stopColors();
      ws.sourceSteppers.delete(id);
      // No answer acts on this editor any more, nor makes a queue; what was typed still goes out.
      loads.end();
      refreshes.end();
      adopt(null);
      replaceQueue(null);
      if (decorationTimer) clearTimeout(decorationTimer);
      if (uncolored) clearTimeout(uncolored);
      view?.destroy();
      view = null;
      ws.sources.delete(id);
    };
  });
</script>

<div class="src" role="presentation" onfocusin={(e) => enterPlace(place, e.currentTarget)}>
  {#if reason}
    <div class="src-bar" role="note"><span class="note">{@html icons.lock}</span>{worded(reason)}</div>
  {/if}
  {#if error}
    <p class="error" role="alert">{worded(error)}</p>
  {/if}
  <div class="body">
    {#if pills}
      <OverText place={over}>
        <ProblemPills problems={pills} leads={ws.openTool !== null} onjump={jumpFromPill} onstep={step}
          onopen={(ids) => ws.openTool ? ws.showCountedProblems(ids, current.title) : void jumpFromPill(ids[0])} />
      </OverText>
    {/if}
    <div class="host lang-{language ?? 'none'}" class:uncolored={!colored} role="presentation" bind:this={host} onkeydowncapture={leaveNumbers}></div>
    {#if !error && (!mounted || !colored)}<div class="wait"><Skeleton shape="text" /></div>{/if}
  </div>
</div>
{#if menu}<ContextMenu {menu} onclose={() => (menu = null)} />{/if}

<style>
  .src {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg-editor);
  }
  .src-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 18px 6px 16px;
    font-size: var(--size-list);
    color: var(--text-faint);
    border-bottom: 1px solid var(--border);
  }
  .note {
    display: inline-flex;
  }
  .note :global(svg) {
    width: 12px;
    height: 12px;
  }
  .host.uncolored {
    visibility: hidden;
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
  .host :global(.cm-broken) {
    text-decoration: underline wavy var(--squiggle-error);
    text-underline-offset: 4px;
    text-decoration-thickness: 1px;
    text-decoration-skip-ink: none;
  }
  /* Typed, not taken: a tint behind the text, so that its own squiggles still show. */
  .host :global(.cm-not-taken) {
    background: var(--bg-error);
    border-bottom: 1px dashed var(--squiggle-error);
  }
  .host :global(.cm-not-taken-gap) {
    border-left: 2px solid var(--squiggle-error);
    margin-left: -1px;
  }
  /* A draft: typed input the core did not place, beside the text, with its actions. */
  .host :global(.cm-draft) {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin: 0 4px;
    padding: 0 4px;
    border: 1px dashed var(--error);
    border-radius: var(--radius-small);
    background: var(--bg-error);
    font-family: var(--font-ui);
    font-size: 0.85em;
  }
  .host :global(.cm-draft-label) {
    white-space: pre;
  }
  .host :global(.cm-draft-action) {
    border: none;
    background: none;
    color: var(--link);
    font: inherit;
    padding: 0 2px;
    cursor: pointer;
  }
  .host :global(.cm-draft-action:disabled) {
    color: var(--text-faint);
    cursor: default;
  }
  .host :global(.cm-ro-line) {
    background: var(--bg-child);
  }
  .host :global(.cm-lock) {
    display: inline-flex;
    color: var(--text-faint);
    padding: 0 4px;
  }
  .host :global(.cm-lock svg) {
    width: 11px;
    height: 11px;
  }
  .host :global(.cm-tag) {
    margin-left: 16px;
    vertical-align: middle;
    height: 16px;
    font-size: var(--size-badge);
  }
  /* As the app's tooltips: the popups' color, round corners, no frame. */
  .host :global(.cm-tooltip) {
    background: var(--bg-popup);
    border: 0;
    border-radius: var(--radius-control);
    box-shadow: var(--shadow-menu);
    color: var(--text);
  }
  .host :global(.cm-problem) {
    padding: 6px 10px;
    font-family: var(--font-ui);
    font-size: var(--size-mono);
    color: var(--error-text);
  }
</style>
