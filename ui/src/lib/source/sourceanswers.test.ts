// The source editor takes an answer only for the target it shows and while it is there; what was typed goes out
// also when the editor goes, and the session owns its queue until the core answered.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { InputDto } from "../api/bindings";
import { Workspace, type Tab } from "../shell/workspace.svelte";
import SourceEditor from "./SourceEditor.svelte";
import { cleanUp, mountTest, unmountTest, until } from "../../test/helpers";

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
    doc: { id: doc, name: "a", path: "/p/a.ttl", editable: true, dirty: false },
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
    const { w, tab } = workspace((cmd) => {
      if (cmd === "open_source") return { editor: 1, view: source(3, "a\rx\nb") };
      if (cmd === "input_text") return answer.promise;
      return null;
    });
    mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => w.sources.size === 1);
    const view = w.sources.get(tab.id);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 2, to: 3 } });
    await new Promise((resolve) => setTimeout(resolve, 200));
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
