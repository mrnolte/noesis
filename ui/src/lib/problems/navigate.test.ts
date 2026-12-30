import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { EditorView } from "@codemirror/view";
import { createRawSnippet, flushSync, getAllContexts, tick } from "svelte";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { Anchor, Diagnostic, InputDto, Location, SourcePlace, SourceView, ViewProblem } from "../api/bindings";
import { shownAt } from "../fixtures";
import { foreign } from "../i18n/i18n.svelte";
import ViewHost from "../shell/ViewHost.svelte";
import { Workspace } from "../shell/workspace.svelte";
import SourceEditor from "../source/SourceEditor.svelte";
import TextEditor from "../text/TextEditor.svelte";
import { cleanUp, emitCore, mountTest, stubRangeLayout, until } from "../../test/helpers";
import { nextProblem, openLocation } from "./navigate";
import { PROBLEM_GONE } from "./quickfix";
import { stripeKey, stripeMarks } from "./stripe";

let ws: Workspace | null = null;
beforeAll(stubRangeLayout);

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

const row = (key: number): Anchor => ({ type: "Row", axiom: { doc: 1, key }, iri: null, literal: null });

function problem(id: string, key: number, over: Partial<ViewProblem> = {}): ViewProblem {
  return { id, rule: "r", severity: "Warning", anchor: row(key), value_type_path: null, counted: true, ...over };
}

describe("navigate", () => {
  const all = [problem("a", 1), problem("b", 2, { counted: false }), problem("c", 3), problem("d", 4, { severity: "Info", counted: false })];

  it("next_wraps", () => {
    expect(nextProblem(all, null, true)?.id).toBe("a");
    expect(nextProblem(all, 0, true)?.id).toBe("c");
    expect(nextProblem(all, 2, true)?.id).toBe("a");
  });

  it("previous_from_focused_row", () => {
    expect(nextProblem(all, 2, false)?.id).toBe("a");
    expect(nextProblem(all, 0, false)?.id).toBe("c");
    expect(nextProblem(all, null, false)?.id).toBe("c");
  });

  it("skips_uncounted", () => {
    expect(nextProblem([problem("x", 1, { counted: false })], null, true)).toBeNull();
    expect(nextProblem(all, 0, true)?.id).not.toBe("b");
  });
});

describe("the way to a problem", () => {
  const TEXT = ":A a :B .\n:Broken a a a .\n:C a :D .\n";
  const FROM = TEXT.indexOf(":Broken");
  const TO = TEXT.indexOf(" .\n:C");

  /** A place in the text of document 3, as the core names one without an axiom. */
  const inText = (over: Partial<Location> = {}): Location => ({
    file: "/p/a.ttl",
    line: 2,
    column: 1,
    range: { start: 10, end: 24 },
    doc: 3,
    axiom: null,
    anchor: { type: "Document", doc: 3 },
    view: { type: "Ontology", doc: 3 },
    ...over,
  });
  const broken = (location: Location, related: Location[] = []): Diagnostic => ({
    id: "d1", rule: "syntax.parse-error", severity: "Error", locations: [location], message: foreign("Broken"), detail: null, related, fixes: [], suppressible: false,
  });

  /** A window of a project whose document 3 has `TEXT`; the core says where a place is with `place`. */
  function open(place: () => SourcePlace | Promise<SourcePlace>) {
    const asked: unknown[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "open_source") {
          const doc = { id: 3, name: "a.ttl", path: shownAt("/p/a.ttl"), editable: true, dirty: false, gone: false, origin: { type: "Project" } } as SourceView["doc"];
          return { editor: 1, view: { version: 5, partial: false, doc, format: "Turtle", language: "turtle", text: TEXT, editable: true, reason: null } };
        }
        if (cmd === "source_decorations") {
          const mark = (from: number, id: string) => ({ from, to: from + 2, severity: "Error", ids: [id] });
          return { version: 5, highlights: [], folds: [], broken: [], problems: [mark(0, "other"), mark(FROM, "d1")], provisional: false };
        }
        if (cmd === "source_place") {
          asked.push(args);
          return place();
        }
        if (cmd === "source_next_problem") {
          asked.push(args);
          return { from: FROM, to: TO, severity: "Error", ids: ["d1"] };
        }
        if (cmd === "input_text") {
          const { seq, base } = (args as { input: InputDto }).input;
          return { diagnostics: [], seq, version: base, applied: false, resync: null, joined: [], drafts: [], message: foreign("Unknown class") };
        }
        if (cmd === "diagnostics_by_id") return (args as { ids: string[] }).ids.map((id) => ({ ...broken(inText()), id, message: foreign(`Told by ${id}`) }));
        if (cmd === "file_target") return { type: "Text", path: "notes.md" };
        if (cmd === "read_file") return { path: "notes.md", text: "one\ntwo\nthree", hash: "h" };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    const w = new Workspace();
    ws = w;
    w.listen();
    w.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    return { w, asked };
  }

  /** The active tab of `w`, its source mounted if it shows it. */
  function shownTab(w: Workspace) {
    const tab = w.tab(w.active);
    if (!tab) throw new Error("no tab");
    if (tab.mode === "source") {
      // In a window, which has the popups.
      const setup = (target: Element) => void mountTest(SourceEditor, { target, context: getAllContexts(), props: { ws: w, tab } });
      mountTest(ViewHost, { target: document.body, props: { ws: w, children: createRawSnippet(() => ({ render: () => "<main></main>", setup })) } });
    }
    return tab;
  }
  const chosen = (w: Workspace) => {
    const main = w.sources.get(w.active ?? "")?.state.selection.main;
    return main ? [main.from, main.to] : null;
  };
  const at = (from = FROM, to = TO, version = 5): SourcePlace => ({ type: "At", version, from, to });

  it("a_problem_in_the_text_opens_the_source_at_its_range", async () => {
    const { w, asked } = open(() => at());
    openLocation(w, inText(), broken(inText()));
    expect(shownTab(w).mode).toBe("source");
    await until(() => chosen(w)?.[0] === FROM);
    expect(chosen(w)).toEqual([FROM, TO]);
    expect(asked).toEqual([{ doc: 3, id: "d1", related: null }]);
    // Its own popup, not that of the first mark of the text.
    await until(() => (document.querySelector(".pinned")?.textContent ?? "").includes("Told by d1"));
    expect(document.querySelector(".pinned")?.textContent).not.toContain("Told by other");
  });

  it("a_related_place_in_the_text_is_asked_for_as_such", async () => {
    const first = inText({ range: { start: 0, end: 9 }, line: 1 });
    const { w, asked } = open(() => at(0, 9));
    // As the fix that goes there names it: without what it is in a view.
    openLocation(w, { ...first, anchor: null, view: null }, broken(inText(), [first]));
    expect(shownTab(w).mode).toBe("source");
    await until(() => chosen(w)?.[1] === 9);
    expect(asked).toEqual([{ doc: 3, id: "d1", related: 0 }]);
  });

  it("a_place_waits_for_the_problems_of_the_latest_text", async () => {
    let place: SourcePlace = { type: "Later" };
    const { w, asked } = open(() => place);
    openLocation(w, inText(), broken(inText()));
    shownTab(w);
    await until(() => asked.length > 0);
    await tick();
    expect(chosen(w)).toEqual([0, 0]);
    place = at();
    await emitCore("DiagnosticsChanged", { revision: 5, added: [], removed: [], changed: [], all: true });
    await until(() => chosen(w)?.[0] === FROM);
  });

  it("a_problem_in_a_text_file_opens_it_at_its_line", async () => {
    const { w } = open(() => ({ type: "Gone" }));
    const notes = (line: number) => inText({ file: "/p/notes.md", line, range: null, doc: null, anchor: null, view: null });
    openLocation(w, notes(2), broken(notes(2)));
    await until(() => w.active !== null);
    const tab = shownTab(w);
    expect(tab.target).toEqual({ type: "file", path: "notes.md" });
    mountTest(TextEditor, { target: document.body, props: { ws: w, tab } });
    await until(() => document.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(document.querySelector<HTMLElement>(".cm-editor")!)!;
    const line = () => view.state.doc.lineAt(view.state.selection.main.head).number;
    await until(() => line() === 2);
    // The file got shorter since: its last line. The text shows already.
    openLocation(w, notes(40), broken(notes(40)));
    await until(() => line() === 3);
  });

  it("a_later_navigation_drops_the_waiting_place", async () => {
    let answer: (place: SourcePlace) => void = () => {};
    const { w, asked } = open(() => new Promise((resolve) => (answer = resolve)));
    openLocation(w, inText(), broken(inText()));
    const tab = shownTab(w);
    await until(() => asked.length === 1);
    w.openTab({ type: "entity", iri: "http://e/A" });
    answer(at());
    await tick();
    await tick();
    expect(w.pendingReveal).toBeNull();
    expect(w.sources.get(tab.id)?.state.selection.main.head).toBe(0);
    // Back at the tab by hand: it stays as it was left.
    w.pickTab(tab.id);
    flushSync();
    expect(asked.length).toBe(1);

    // A choice in a tree and another tab take the user elsewhere too.
    for (const leave of [() => w.select({ type: "entity", iri: "http://e/B" }), () => w.cycleTab(1)]) {
      openLocation(w, inText(), broken(inText()));
      expect(w.pendingReveal).not.toBeNull();
      leave();
      expect(w.pendingReveal).toBeNull();
    }
  });

  it("a_problem_of_a_row_still_opens_the_view", () => {
    const { w } = open(() => at());
    openLocation(w, inText(), broken(inText()));
    expect(w.tab(w.active)?.mode).toBe("source");
    const place = inText({ anchor: row(7) });
    openLocation(w, place, broken(place));
    expect(shownTab(w)).toMatchObject({ mode: "editor", target: { type: "ontology", doc: 3 } });
    expect(w.pendingReveal).toMatchObject({ anchor: row(7), ids: ["d1"], text: null });
  });

  it("a_detached_tool_sends_the_place_to_the_project_window", async () => {
    const { w } = open(() => at());
    const sent: unknown[] = [];
    w.redirect = (destination) => void sent.push(destination);
    openLocation(w, inText(), broken(inText()));
    await w.openFile("notes.md", 2);
    expect(sent).toMatchObject([
      { type: "Problem", reveal: { view: { type: "Ontology", doc: 3 }, text: { id: "d1" } } },
      { type: "Tab", target: { type: "File", path: "notes.md" }, line: 2 },
    ]);
    expect(w.active).toBeNull();
  });

  it("opening_another_tab_cancels_a_file_still_being_read", async () => {
    const { w } = open(() => at());
    const reading = w.openFile("notes.md", 2);
    w.openTab({ type: "ontology", doc: 3 });
    await reading;
    expect(w.tab(w.active)?.target).toEqual({ type: "ontology", doc: 3 });
    expect(w.pendingLine).toBeNull();
  });

  it("a_cancelled_jump_keeps_unsaved_text_in_focus_mode", async () => {
    const { w } = open(() => at());
    w.enterFocus();
    await w.openFile("notes.md");
    w.texts.edit("notes.md", "mine");
    w.openTab({ type: "ontology", doc: 3 });
    expect(w.texts.get("notes.md")?.text).toBe("mine");
    const first = w.openFile("notes.md", 2);
    w.openTab({ type: "entity", iri: "http://e/A" });
    await first;
    expect(w.texts.get("notes.md")?.text).toBe("mine");
  });

  it("two_jumps_to_one_file_keep_the_buffer_of_the_later_one", async () => {
    const { w } = open(() => at());
    await Promise.all([w.openFile("notes.md", 1), w.openFile("notes.md", 2)]);
    expect(w.pendingLine?.line).toBe(2);
    expect(w.texts.get("notes.md")?.text).toBe("one\ntwo\nthree");
  });

  it("closing_the_tab_drops_its_pending_place", () => {
    const { w } = open(() => at());
    openLocation(w, inText(), broken(inText()));
    w.closeTab(w.active!);
    expect(w.pendingReveal).toBeNull();
  });

  it("f2_returns_to_the_view_even_while_the_source_is_mounted", () => {
    const { w } = open(() => at());
    openLocation(w, inText(), broken(inText()));
    const steps: boolean[] = [];
    w.steppers.set(w.active!, (forward) => void steps.push(forward));
    shownTab(w);
    flushSync();
    const rowPlace = inText({ anchor: row(7) });
    openLocation(w, rowPlace, broken(rowPlace));
    w.stepProblem(true);
    expect(steps).toEqual([true]);
  });

  it("a_place_is_found_in_a_text_with_refused_input", async () => {
    const { w, asked } = open(() => at());
    w.openTab({ type: "ontology", doc: 3 });
    const tab = w.tab(w.active)!;
    tab.mode = "source";
    shownTab(w);
    await until(() => w.sources.has(tab.id));
    w.sources.get(tab.id)!.dispatch({ changes: { from: 0, insert: "typed" } });
    // Asked for while the input is still on its way.
    openLocation(w, inText(), broken(inText()));
    await until(() => chosen(w)?.[0] === FROM + 5);
    expect(chosen(w)).toEqual([FROM + 5, TO + 5]);
    expect(w.pendingReveal).toBeNull();
    // And once it is refused.
    openLocation(w, inText(), broken(inText()));
    await until(() => asked.length === 2 && w.pendingReveal === null);
    expect(chosen(w)).toEqual([FROM + 5, TO + 5]);
  });

  it("the_next_problem_is_found_in_a_text_with_refused_input", async () => {
    const { w, asked } = open(() => at());
    w.openTab({ type: "ontology", doc: 3 });
    const tab = w.tab(w.active)!;
    tab.mode = "source";
    shownTab(w);
    await until(() => w.sources.has(tab.id));
    const refused = vi.spyOn(w, "rejectedWith");
    w.sources.get(tab.id)!.dispatch({ changes: { from: 0, insert: "typed" }, selection: { anchor: 9 } });
    await until(() => refused.mock.calls.length > 0);
    w.stepProblem(true);
    await until(() => chosen(w)?.[1] === TO + 5);
    expect(chosen(w)).toEqual([FROM + 5, TO + 5]);
    // The caret stands at 4 in the text the core has.
    expect(asked).toEqual([{ doc: 3, offset: 4, forward: true }]);
  });

  it("a_problem_that_is_gone_from_the_text_is_said", async () => {
    const { w } = open(() => ({ type: "Gone" }));
    const said = vi.spyOn(w, "notify");
    openLocation(w, inText(), broken(inText()));
    shownTab(w);
    await until(() => said.mock.calls.length > 0);
    expect(said).toHaveBeenCalledWith({ kind: "info", text: PROBLEM_GONE });
  });

  it("a_jump_changes_the_mode_of_the_focus_mode_only_for_what_it_shows", () => {
    const { w } = open(() => at());
    const entity = (name: string) => w.select({ type: "entity", iri: `http://e/${name}` });
    w.enterFocus();
    entity("A");
    openLocation(w, inText(), broken(inText()));
    expect(w.focusTab?.mode).toBe("source");
    entity("B");
    expect(w.focusTab?.mode).toBe("editor");
    // Chosen by hand, a mode stays.
    w.toggleMode();
    const place = inText({ anchor: row(7) });
    openLocation(w, place, broken(place));
    expect(w.focusTab?.mode).toBe("editor");
    entity("A");
    expect(w.focusTab?.mode).toBe("source");
    openLocation(w, inText(), broken(inText()));
    w.toggleMode();
    entity("B");
    expect(w.focusTab?.mode).toBe("editor");
  });

  it("switching_the_mode_or_the_focus_mode_drops_a_waiting_place", () => {
    const { w } = open(() => at());
    for (const leave of [() => w.toggleMode(), () => w.enterFocus(), () => void w.exitFocus()]) {
      openLocation(w, inText(), broken(inText()));
      expect(w.pendingReveal).not.toBeNull();
      leave();
      expect(w.pendingReveal).toBeNull();
    }
  });

  it("moving_the_caret_cancels_a_pending_jump", async () => {
    const { w, asked } = open(() => ({ type: "Later" }));
    openLocation(w, inText(), broken(inText()));
    const tab = shownTab(w);
    await until(() => asked.length > 0);
    w.sources.get(tab.id)?.dispatch({ selection: { anchor: 2 } });
    expect(w.pendingReveal).toBeNull();
  });
});

describe("stripe", () => {
  it("two_annotation_marks_on_one_axiom_have_distinct_targets", () => {
    const list = [problem("a", 1, { value_type_path: [0] }), problem("a", 1, { value_type_path: [1] })];
    const marks = stripeMarks(list, (p) => p.value_type_path![0], (i) => i * 10, 100);
    expect(marks).toHaveLength(2);
    expect(marks[1].key).not.toBe(marks[0].key);
    expect(marks[1].key).toBe(stripeKey(list[1]));
    expect(marks[1].key).not.toBe(stripeKey({ ...list[1], id: "other" }));
  });

  it("stripe_marks_join_in_a_bucket_and_skip_info", () => {
    const list = [problem("a", 1), problem("b", 1, { severity: "Error" }), problem("c", 9), problem("i", 5, { severity: "Info", counted: false })];
    const itemOf = (p: ViewProblem) => (p.anchor.type === "Row" ? p.anchor.axiom.key : null);
    const marks = stripeMarks(list, itemOf, (i) => i * 10, 100, 400);
    expect(marks.map((m) => m.severity)).toEqual(["Error", "Warning"]);
    expect(marks[0].key).toBe(stripeKey(list[0]));
    expect(marks[0].at).toBeCloseTo(0.1);
    expect(stripeMarks(list, () => null, (i) => i, 100)).toEqual([]);
  });
});
