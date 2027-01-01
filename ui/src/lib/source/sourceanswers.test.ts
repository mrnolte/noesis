// The source editor takes an answer only for the target it shows and while it is there; what was typed goes out
// also when the editor goes, and the session owns its queue until the core answered.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { InputDto, ModelChanged } from "../api/bindings";
import { Workspace, type Tab } from "../shell/workspace.svelte";
import SourceEditor from "./SourceEditor.svelte";
import { cleanUp, emitCore, mountTest, unmountTest, until } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";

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
      return reads === 1 ? first.promise : { editor: reads, view: { ...source(a.doc as number, "abcdef mapped"), version: 6 } };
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
    const preparing = { text: "", partial: true, editable: false, reason: foreign("Preparing") };
    let view: Record<string, unknown> = { ...source(3, "first\nsecond\nthird"), ...(mapping ? { partial: true, editable: false, reason: foreign("Mapping") } : {}) };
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
    await until(() => document.querySelector(".src-bar")?.textContent?.includes("Preparing") ?? false);
    expect([w.sources.get(tab.id) === shown, text().doc.toString(), text().selection.main.head, text().readOnly]).toEqual([true, "first\nsecond\nthird", 8, true]);
    view = { ...source(3, "first\nsecond\nthird\nfourth"), version: 7 };
    await emitCore("ModelChanged", changed(7, { rerender: true }));
    await until(() => text().doc.toString().endsWith("fourth"));
    expect([text().readOnly, document.querySelector(".src-bar")]).toEqual([false, null]);
    if (!mapping) expect(text().selection.main.head).toBe(8);
  });

  it("a_text_read_again_that_cannot_be_mapped_shows_why_once_the_problems_change", async () => {
    let view: Record<string, unknown> = source(3, "before");
    const { w, tab } = workspace((cmd, a) => (cmd === "open_source" ? { editor: a.editor ?? 1, view } : null));
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const bar = (text: string) => document.querySelector(".src-bar")?.textContent?.includes(text) ?? false;
    view = { ...source(3, ""), version: 6, partial: true, editable: false, reason: foreign("Preparing") };
    await emitCore("ModelChanged", changed(6, { rerender: true }));
    await until(() => bar("Preparing"));
    // No change of the text follows a mapping that failed.
    view = { ...view, partial: false, reason: foreign("Unparsed") };
    await emitCore("DiagnosticsChanged", { revision: 6, added: [], removed: [], changed: [], all: true });
    await until(() => bar("Unparsed"));
    expect(w.sources.get(tab.id)?.state.doc.toString()).toBe("");
  });

  it.each(["loaded first", "read again"])("a_text_shown_as_read_that_cannot_be_mapped_says_so_once_the_problems_change (%s)", async (when) => {
    const mapping = { partial: true, editable: false, reason: foreign("Mapping") };
    const first = when === "loaded first";
    let view: Record<string, unknown> = { ...source(3, "first\nsecond"), ...(first ? mapping : {}) };
    const { w, tab } = workspace((cmd, a) => (cmd === "open_source" ? { editor: a.editor ?? 1, view } : null));
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const shown = w.sources.get(tab.id)!;
    shown.dispatch({ selection: { anchor: 8 } });
    const bar = (text: string) => document.querySelector(".src-bar")?.textContent?.includes(text) ?? false;
    if (!first) {
      view = { ...source(3, "first\nsecond\nthird"), ...mapping, version: 6 };
      await emitCore("ModelChanged", changed(6, { rerender: true }));
    }
    await until(() => bar("Mapping"));
    const problems = { revision: 6, added: [], removed: [], changed: [], all: true };
    // Other problems come while it is still being mapped: the editor stays as it is.
    await emitCore("DiagnosticsChanged", problems);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect([bar("Mapping"), w.sources.get(tab.id) === shown, shown.state.selection.main.head]).toEqual([true, true, 8]);
    view = { ...view, partial: false, reason: foreign("Unparsed") };
    await emitCore("DiagnosticsChanged", problems);
    await until(() => bar("Unparsed"));
    expect([w.sources.get(tab.id)!.state.readOnly, bar("Mapping")]).toEqual([true, false]);
  });

  it("a_text_found_mapped_when_the_problems_change_is_not_loaded_anew_while_the_user_types", async () => {
    let taken = false;
    let view: Record<string, unknown> = { ...source(3), partial: true, editable: false, reason: foreign("Mapping") };
    const { w, tab } = workspace((cmd, a) => {
      if (cmd === "open_source") return { editor: a.editor ?? 1, view };
      if (cmd !== "input_text") return null;
      taken = true;
      return { applied: true, version: 6, joined: [], resync: null, message: null, diagnostics: [], drafts: null };
    });
    await w.listen();
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const shown = w.sources.get(tab.id)!;
    view = source(3);
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await until(() => !shown.state.readOnly);
    shown.dispatch({ changes: { from: 0, insert: "x" }, selection: { anchor: 1 } });
    await until(() => taken && !tab.sourceBusy);
    view = { ...source(3, "xabcdef"), version: 6 };
    await emitCore("ModelChanged", changed(6, { input: { editor: 1, seq: 1 } }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect([w.sources.get(tab.id) === shown, shown.state.selection.main.head]).toEqual([true, 1]);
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
