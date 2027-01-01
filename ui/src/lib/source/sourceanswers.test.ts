// The source editor takes an answer only for the target it shows and while it is there; what was typed goes out
// also when the editor goes, and the session owns its queue until the core answered.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { InputDto, ModelChanged } from "../api/bindings";
import { Workspace, type Tab } from "../shell/workspace.svelte";
import SourceEditor from "./SourceEditor.svelte";
import { cleanUp, emitCore, mountTest, unmountTest, until } from "../../test/helpers";
import { foreign, msg } from "../i18n/i18n.svelte";

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((yes) => (resolve = yes));
  return { resolve, promise };
}

function source(doc: number, text = "abcdef") {
  return {
    version: 5,
    partial: false,
    doc: { id: doc, name: "a", path: "/p/a.ttl", editable: true, dirty: false, gone: false },
    format: "Turtle",
    language: "turtle",
    text,
    editable: true,
    reason: null,
  };
}

function workspace(answer: (cmd: string, args: Record<string, unknown>) => unknown): { w: Workspace; tab: Tab } {
  mockWindows("main");
  mockIPC((cmd, args) => answer(cmd, (args ?? {}) as Record<string, unknown>) ?? null, { shouldMockEvents: true });
  const w = new Workspace();
  ws = w;
  w.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: false };
  w.openTab({ type: "ontology", doc: 3 });
  const tab = w.tab(w.active);
  if (!tab) throw new Error("no tab");
  tab.mode = "source";
  return { w, tab };
}

function changed(revision: number, part: Partial<ModelChanged> = {}): ModelChanged {
  return {
    revision, label: foreign("Edit"), changed_docs: [3], changed_iris: [], headers: [], prefixes: [], texts: [3], saved: [],
    current_ontology: false, current: null, documents_added: [], documents_removed: [], documents_moved: [], undo_forgotten: [],
    axioms: { added: [], removed: [], replaced: [] }, rerender: false, input: null, ...part,
  };
}

describe("changes while a source loads", () => {
  it("a_text_mapped_before_its_first_load_answers_is_loaded_again", async () => {
    const first = deferred<unknown>();
    let reads = 0;
    const { w, tab } = workspace((cmd, a) => {
      if (cmd !== "open_source") return null;
      reads++;
      return reads === 1 ? first.promise : { editor: a.editor ?? reads, view: { ...source(a.doc as number, "abcdef mapped"), version: 6 } };
    });
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => reads === 1);
    await emitCore("ModelChanged", changed(6, { changed_docs: [], rerender: true }));
    // The answer is from before: the text was not mapped then.
    first.resolve({ editor: 1, view: { ...source(3), partial: true, editable: false, reason: "Mapping" } });
    await until(() => w.sources.get(tab.id)?.state.doc.toString() === "abcdef mapped");
    expect(w.sources.get(tab.id)?.state.readOnly).toBe(false);
    expect(reads).toBe(2);
  });

  it.each([false, true])("a_text_read_again_stays_locked_until_the_new_one_is_there (being mapped before: %s)", async (mapping) => {
    const preparing = { text: "", language: null, partial: true, editable: false, reason: msg("source-preparing") };
    let view: Record<string, unknown> = { ...source(3, "first\nsecond\nthird"), ...(mapping ? { partial: true, editable: false, reason: msg("source-mapping") } : {}) };
    let editors = 0;
    const { w, tab } = workspace((cmd, a) => (cmd === "open_source" ? { editor: a.editor ?? ++editors, view } : null));
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const text = () => w.sources.get(tab.id)!.state;
    const shown = w.sources.get(tab.id);
    shown!.dispatch({ selection: { anchor: 8 } });
    view = { ...source(3), ...preparing, version: 6 };
    await emitCore("ModelChanged", changed(6, { rerender: true }));
    await until(() => document.querySelector(".src-bar")?.textContent?.includes("being prepared") ?? false);
    expect([w.sources.get(tab.id) === shown, text().doc.toString(), text().selection.main.head, text().readOnly]).toEqual([true, "first\nsecond\nthird", 8, true]);
    view = { ...source(3, "first\nsecond\nthird\nfourth"), version: 7 };
    await emitCore("ModelChanged", changed(7, { rerender: true }));
    await until(() => text().doc.toString().endsWith("fourth"));
    expect([text().readOnly, document.querySelector(".src-bar")]).toEqual([false, null]);
    expect([w.sources.get(tab.id) === shown, text().selection.main.head]).toEqual([true, 8]);
  });

  const read = (text: string) => ({ ...source(3, text), partial: true, editable: false, reason: msg("source-mapping") });
  /** The core has the document's next text, or knows that there is none. */
  const textCame = (revision: number) => emitCore("ModelChanged", changed(revision, { changed_docs: [], rerender: true }));
  const bar = (text: string) => document.querySelector(".src-bar")?.textContent?.includes(text) ?? false;

  it.each(["loaded first", "read again"])("a_text_that_cannot_be_mapped_stays_locked_where_it_was_and_says_so (%s)", async (when) => {
    const again = when === "read again";
    let view: Record<string, unknown> = again ? source(3, "first\nsecond") : read("first\nsecond");
    let asked = 0;
    const { w, tab } = workspace((cmd, a) => {
      if (cmd !== "open_source") return null;
      asked++;
      return { editor: a.editor ?? 1, view };
    });
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const shown = w.sources.get(tab.id)!;
    shown.dispatch({ selection: { anchor: 8 } });
    if (again) {
      view = { ...read("first\nsecond\nthird"), version: 6 };
      await textCame(6);
    }
    await until(() => bar("being mapped"));
    view = { ...view, partial: false, reason: msg("source-not-prepared", { why: msg("error-source-unparsed") }) };
    await textCame(6);
    await until(() => bar("could not be prepared: the source text does not parse; the document cannot be changed"));
    expect([w.sources.get(tab.id) === shown, shown.state.doc.toString(), shown.state.selection.main.head, shown.state.readOnly]).toEqual([true, view.text, 8, true]);
    // The core tells of it itself: problems that change ask for no text.
    const before = asked;
    await emitCore("DiagnosticsChanged", { revision: 6, added: [], removed: [], changed: [], all: true });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(asked).toBe(before);
  });

  it.each(["the later first", "in turn"])("answers_while_a_text_is_mapped_leave_its_editor_there (%s)", async (order) => {
    const answers: ((view: unknown) => void)[] = [];
    const { w, tab } = workspace((cmd, a) => {
      if (cmd !== "open_source") return null;
      if (a.editor === null && answers.length === 0 && w.sources.size === 0) return { editor: 1, view: read("first\nsecond") };
      return new Promise((resolve) => answers.push((view) => resolve({ editor: a.editor ?? 2 + answers.length, view })));
    });
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const shown = w.sources.get(tab.id)!;
    shown.dispatch({ selection: { anchor: 8 } });
    // Its lock changed while it was mapped, then it was mapped.
    await emitCore("ModelChanged", changed(6, { changed_docs: [], texts: [], documents_moved: [3], rerender: true }));
    await until(() => answers.length === 1);
    await textCame(7);
    await until(() => answers.length === 2);
    const mapped = { ...source(3, "first\nsecond"), version: 7 };
    const turns = [() => answers[0](read("first\nsecond")), () => answers[1](mapped)];
    for (const turn of order === "in turn" ? turns : turns.reverse()) {
      turn();
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    expect([w.sources.get(tab.id) === shown, shown.state.selection.main.head, shown.state.readOnly, document.querySelector(".src-bar")]).toEqual([true, 8, false, null]);
    expect(answers).toHaveLength(2);
  });

  it.each(["the load first", "the question first"])("a_text_whose_core_editor_ended_is_built_anew_once (%s)", async (order) => {
    const asked: { editor: unknown; answer: () => void }[] = [];
    let editors = 1;
    const { w, tab } = workspace((cmd, a) => {
      if (cmd !== "open_source") return null;
      if (w.sources.size === 0) return { editor: 1, view: source(3) };
      // The core knows the editors it gave out since, not the first.
      const editor = a.editor === null || a.editor === 1 ? ++editors : a.editor;
      return new Promise((resolve) => asked.push({ editor: a.editor, answer: () => resolve({ editor, view: { ...source(3, "abcdefg"), version: 7 } }) }));
    });
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const first = w.sources.get(tab.id);
    await emitCore("ModelChanged", changed(6));
    await until(() => asked.length === 1);
    asked[0].answer();
    await until(() => asked.length === 2);
    expect(asked[1].editor).toBeNull();
    await emitCore("ModelChanged", changed(7));
    await until(() => asked.length === 3);
    const turns = order === "the load first" ? [1, 2] : [2, 1];
    asked[turns[0]].answer();
    await new Promise((resolve) => setTimeout(resolve, 20));
    const built = w.sources.get(tab.id)!;
    if (order === "the load first") built.dispatch({ selection: { anchor: 3 } });
    asked[turns[1]].answer();
    for (let next = 3; next < 6; next++) {
      await new Promise((resolve) => setTimeout(resolve, 20));
      asked[next]?.answer();
    }
    await new Promise((resolve) => setTimeout(resolve, 20));
    const last = w.sources.get(tab.id)!;
    expect([last === first, last.state.doc.toString()]).toEqual([false, "abcdefg"]);
    if (order === "the load first") expect([last === built, last.state.selection.main.head]).toEqual([true, 3]);
    else expect(built, "nothing built before the load").toBe(first);
  });

  it("a_change_of_the_target_before_does_not_load_the_next_one_twice", async () => {
    const second = deferred<unknown>();
    const reads: unknown[] = [];
    const { w, tab } = workspace((cmd, a) => {
      if (cmd !== "open_source") return null;
      reads.push(a.doc);
      return a.doc === 4 ? second.promise : { editor: 1, view: source(3) };
    });
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    tab.target = { type: "ontology", doc: 4 };
    tab.key = "ontology:4";
    flushSync();
    await until(() => reads.includes(4));
    await emitCore("ModelChanged", changed(6));
    second.resolve({ editor: 2, view: source(4, "other") });
    await until(() => w.sources.get(tab.id)?.state.doc.toString() === "other");
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(reads).toEqual([3, 4]);
  });

  it("the_source_of_an_entity_shows_the_latest_answer_whatever_the_order", async () => {
    const entity = (revision: number, text: string) => ({ revision, iri: "urn:a", text, lines: text.split("\n").map(() => ({ doc: null, editable: false })), highlights: [], folds: [], documents: [] });
    const six = deferred<unknown>();
    const failing = deferred<unknown>();
    let reads = 0;
    const { w, tab } = workspace((cmd) => {
      if (cmd !== "view_entity_source") return null;
      reads++;
      if (reads === 2) return six.promise;
      if (reads === 4) return failing.promise.then(() => Promise.reject({ code: "UnknownEntity", message: foreign("gone") }));
      return entity(reads === 1 ? 5 : reads === 3 ? 7 : 9, `text ${reads}`);
    });
    tab.target = { type: "entity", iri: "urn:a" };
    tab.key = "entity:urn:a";
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    const text = () => w.sources.get(tab.id)?.state.doc.toString();
    await until(() => text() === "text 1");
    await emitCore("ModelChanged", changed(6));
    await emitCore("ModelChanged", changed(7));
    await until(() => text() === "text 3");
    six.resolve(entity(6, "text 2"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(text()).toBe("text 3");
    // An error of an older question neither closes the tab nor shows.
    await emitCore("ModelChanged", changed(8));
    await emitCore("ModelChanged", changed(9));
    await until(() => text() === "text 5");
    failing.resolve(null);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(text()).toBe("text 5");
    expect(w.tab(tab.id)).toBeDefined();
    expect(document.querySelector('[role="alert"]')).toBeNull();
  });
});

describe("source editor answers", () => {
  it("colors_of_the_document_shown_before_do_not_reach_the_one_shown_now", async () => {
    const old = deferred<unknown>();
    let asked3 = false;
    let read4 = false;
    const { w, tab } = workspace((cmd, a) => {
      if (cmd === "open_source") {
        if (a.doc === 4) read4 = true;
        return { editor: a.doc, view: source(a.doc as number) };
      }
      if (cmd === "source_decorations") {
        if (a.doc === 3) {
          asked3 = true;
          return old.promise;
        }
        return { version: 5, doc: a.doc, highlights: [], folds: [], broken: [] };
      }
      return null;
    });
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => asked3);
    tab.target = { type: "ontology", doc: 4 };
    tab.key = "ontology:4";
    flushSync();
    await until(() => read4);
    await new Promise((resolve) => setTimeout(resolve, 80));
    // Same revision, other document: not its colors.
    old.resolve({ version: 5, doc: 3, highlights: [{ from: 0, to: 3, capture: "keyword" }], folds: [], broken: [] });
    await new Promise((resolve) => setTimeout(resolve, 30));
    await tick();
    expect(document.querySelector(".cm-kw")).toBeNull();
  });

  it("joined_line_breaks_leave_the_editor_with_the_core_line_breaks", async () => {
    const answer = deferred<unknown>();
    let asked = false;
    const { w, tab } = workspace((cmd) => {
      if (cmd === "open_source") return { editor: 1, view: source(3, "a\rx\nb") };
      if (cmd === "input_text") {
        asked = true;
        return answer.promise;
      }
      return null;
    });
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const view = w.sources.get(tab.id);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 2, to: 3 } });
    await until(() => asked);
    // Typed while the core answers.
    view.dispatch({ changes: { from: 4, insert: "c" } });
    answer.resolve({ diagnostics: [], seq: 1, version: 6, applied: true, resync: null, joined: [1], drafts: [], message: null });
    await until(() => view.state.doc.lines === 2);
    expect(view.state.doc.toString()).toBe("a\nbc");
  });

  it("core_editors_end_with_their_target_and_the_editor", async () => {
    let editors = 0;
    const closed: number[] = [];
    const late = deferred<unknown>();
    const { w, tab } = workspace((cmd, a) => {
      if (cmd === "open_source") {
        editors++;
        // The third load answers only after the target changed again.
        if (editors === 3) return late.promise;
        return { editor: editors, view: source(a.doc as number) };
      }
      if (cmd === "close_source") closed.push(a.editor as number);
      return null;
    });
    const editor = mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    tab.target = { type: "ontology", doc: 4 };
    tab.key = "ontology:4";
    flushSync();
    await until(() => closed.includes(1));
    tab.target = { type: "ontology", doc: 5 };
    tab.key = "ontology:5";
    flushSync();
    await until(() => editors === 3);
    tab.target = { type: "ontology", doc: 6 };
    tab.key = "ontology:6";
    flushSync();
    late.resolve({ editor: 3, view: source(5) });
    await until(() => closed.includes(3));
    await until(() => editors === 4);
    await unmountTest(editor);
    await until(() => closed.includes(4));
    expect(closed.sort()).toEqual([1, 2, 3, 4]);
  });

  it("a_text_that_comes_after_the_editor_went_makes_no_queue", async () => {
    const read = deferred<unknown>();
    const { w, tab } = workspace((cmd) => (cmd === "open_source" ? read.promise.then((view) => ({ editor: 1, view })) : null));
    const editor = mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await tick();
    await unmountTest(editor);
    read.resolve(source(3));
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(w.inputs.size).toBe(0);
  });

  it("what_was_typed_goes_out_when_the_editor_goes_and_its_queue_stays_until_answered", async () => {
    const sent: InputDto[] = [];
    const answer = deferred<unknown>();
    const { w, tab } = workspace((cmd, a) => {
      if (cmd === "open_source") return { editor: 1, view: source(3, "abc") };
      if (cmd === "input_text") {
        sent.push(a.input as InputDto);
        return answer.promise;
      }
      return null;
    });
    const editor = mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const view = w.sources.get(tab.id);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 3, insert: "d" } });
    // Gone before the pause of the input is over.
    await unmountTest(editor);
    await until(() => sent.length === 1);
    expect(sent[0].edits).toEqual([{ from: 3, to: 3, text: "d" }]);
    // Saving and closing wait for it until the core answered.
    expect(w.inputs.size).toBe(1);
    answer.resolve({ diagnostics: [], seq: 1, version: 6, applied: true, resync: null, joined: [], drafts: [], message: null });
    await until(() => w.inputs.size === 0);
  });

  it("undo_and_redo_wait_for_what_was_just_typed", async () => {
    for (const which of ["undo", "redo"] as const) {
      const asked: string[] = [];
      const answer = deferred<unknown>();
      const { w, tab } = workspace((cmd) => {
        if (cmd === "open_source") return { editor: 1, view: source(3, "abc") };
        if (cmd === "input_text" || cmd === "undo" || cmd === "redo") asked.push(cmd);
        return cmd === "input_text" ? answer.promise : null;
      });
      const editor = mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
      await until(() => w.sources.size === 1);
      w.sources.get(tab.id)?.dispatch({ changes: { from: 3, insert: "d" } });
      const stepped = w.step(which);
      await until(() => asked.length > 0);
      await new Promise((resolve) => setTimeout(resolve, 20));
      // The core has not taken the input yet.
      expect(asked).toEqual(["input_text"]);
      answer.resolve({ diagnostics: [], seq: 1, version: 6, applied: true, resync: null, joined: [], drafts: [], message: null });
      await stepped;
      expect(asked).toEqual(["input_text", which]);
      await unmountTest(editor);
      w.stop();
    }
  });

  it("the_queue_of_a_gone_editor_ends_with_the_session", async () => {
    const sent: InputDto[] = [];
    const answer = deferred<unknown>();
    const { w, tab } = workspace((cmd, a) => {
      if (cmd === "open_source") return { editor: 1, view: source(3, "abc") };
      if (cmd === "input_text") {
        sent.push(a.input as InputDto);
        return answer.promise;
      }
      return null;
    });
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    w.sources.get(tab.id)?.dispatch({ changes: { from: 3, insert: "d" } });
    const queues = [...w.inputs];
    w.session.end();
    expect(w.session.inputs.size).toBe(0);
    await new Promise((resolve) => setTimeout(resolve, 200));
    expect(sent).toEqual([]);
    expect(queues).toHaveLength(1);
  });
});
