import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { EditorView } from "@codemirror/view";
import { applyFirstFix, quickFixes } from "../actions/edit";
import type { ModelChanged, SourceView } from "../api/bindings";
import { foreign, msg } from "../i18n/i18n.svelte";
import { Workspace } from "../shell/workspace.svelte";
import SourceEditor from "./SourceEditor.svelte";
import { setPopupContext } from "../popup/side.svelte";
import { cleanUp, emitCore, mountTest, pressAt, stubRangeLayout, until } from "../../test/helpers";
import { shownAt } from "../fixtures";

let ws: Workspace | null = null;

afterEach(() => cleanUp({ afterUnmount: () => {
  ws?.stop();
  ws = null;
} }));

const TEXT = "@prefix : <http://e/a#> .\n:A a <http://www.w3.org/2002/07/owl#Class> .\n";

function source(partial: boolean): SourceView {
  return {
    version: partial ? 4 : 5,
    partial,
    doc: { id: 3, name: "a.ttl", path: shownAt("/p/a.ttl"), editable: true, dirty: false, gone: false, origin: { type: "Project" } } as SourceView["doc"],
    format: "Turtle",
    language: "turtle",
    text: TEXT,
    editable: !partial,
    reason: partial ? msg("source-mapping") : null,
  };
}

function mapped(): ModelChanged {
  return {
    revision: 5,
    label: foreign("Map Source Text"),
    changed_docs: [],
    changed_iris: [],
    headers: [],
    prefixes: [],
    texts: [3],
    saved: [],
    current_ontology: false,
    current: null,
    documents_added: [],
    documents_removed: [],
    documents_moved: [],
    undo_forgotten: [],
    axioms: { added: [], removed: [], replaced: [] },
    rerender: true,
    input: null,
  };
}

describe("source editor", () => {
  it("the_source_pill_asks_once_for_its_file", async () => {
    const asked: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "open_source") return { editor: 1, view: source(false) };
      if (cmd === "problem_groups") {
        asked.push(args);
        return { revision: 5, stand: 1, partial: false, groups: [
          { key: { type: "Severity", severity: "Error" }, ids: ["one"] }, { key: { type: "Severity", severity: "Info" }, ids: ["two"] },
        ] };
      }
      return null;
    }, { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.openTool = () => {};
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active)!;
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => !!document.querySelector(".src .pill"));
    document.querySelector<HTMLButtonElement>(".src .pill")!.click();
    expect(ws.pillFilter?.ids).toEqual(["one", "two"]);
    expect(asked).toEqual([{ filter: { severities: [] }, sources: [{ type: "File", doc: 3 }], order: "Severity", known: null }]);
  });

  /** The source of ontology 3 with two problems; `input` answers what is typed, `found` says what the core counts. */
  async function countedSource(input: () => unknown, found: () => { id: string; severity: string }[]) {
    stubRangeLayout();
    mockIPC((cmd) => {
      if (cmd === "open_source") return { editor: 1, view: source(false) };
      if (cmd === "input_text") return input();
      if (cmd === "problem_groups") return { revision: 5, stand: 1, partial: false, groups: found().map(({ id, severity }) => ({ key: { type: "Severity", severity }, ids: [id] })) };
      return null;
    }, { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTool = () => {};
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active)!;
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => ws?.sources.size === 1);
    return {
      /** The pill's place, over the text: nothing stands above the text. */
      over: () => {
        expect([...document.querySelector(".src")!.children].map((part) => part.classList[0])).toEqual(["body"]);
        return document.querySelector(".src > .body > .over");
      },
      pill: () => document.querySelector(".src .pill")?.textContent ?? null,
      checking: () => document.querySelector(".src .busy") !== null,
      type: () => ws!.sources.get(tab.id)!.dispatch({ changes: { from: 0, insert: "x" } }),
    };
  }

  it("the_pill_keeps_its_place_and_its_numbers_while_the_user_types", async () => {
    let answer!: (value: unknown) => void;
    let found = [{ id: "one", severity: "Error" }, { id: "two", severity: "Error" }];
    const shown = await countedSource(() => new Promise((resolve) => (answer = resolve)), () => found);
    await until(() => shown.pill() === "2");
    const over = shown.over();
    expect(over).not.toBeNull();
    expect(shown.checking()).toBe(false);
    shown.type();
    await tick();
    expect([shown.over(), shown.pill(), shown.checking()]).toEqual([over, "2", true]);
    await until(() => answer !== undefined);
    expect([shown.over(), shown.pill(), shown.checking()]).toEqual([over, "2", true]);
    found = found.slice(1);
    answer({ applied: true, version: 6, joined: [], resync: null, message: null, diagnostics: [], drafts: null });
    await until(() => shown.pill() === "1" && !shown.checking());
    expect(shown.over()).toBe(over);
  });

  it("the_pill_stays_after_input_that_was_refused", async () => {
    const refused = { applied: false, version: 5, joined: [], resync: null, message: foreign("Expected a dot"), diagnostics: [], drafts: null };
    const shown = await countedSource(() => refused, () => [{ id: "one", severity: "Error" }]);
    await until(() => shown.pill() === "1");
    shown.type();
    await until(() => document.querySelector(".cm-not-taken") !== null);
    // The core has the text before: its numbers hold, nothing is being checked.
    await until(() => !shown.checking());
    expect(shown.pill()).toBe("1");
  });

  it("a_text_without_problems_shows_nothing_of_the_pill_and_keeps_no_room", async () => {
    const shown = await countedSource(() => null, () => []);
    await new Promise((resolve) => setTimeout(resolve, 200));
    expect(shown.over()).toBeNull();
    expect(shown.pill()).toBeNull();
  });

  /** The source of the entity Machine, which has two problems with a place to go to and an information. */
  async function entitySource(openTool: ((id: string) => void) | null) {
    stubRangeLayout();
    const problem = (id: string, severity: string) => ({ id, rule: "r", severity, anchor: { type: "Entity", doc: 3, iri: "http://e/Machine" }, counted: true });
    mockIPC((cmd) => {
      if (cmd === "view_entity_source") return { revision: 5, iri: "http://e/Machine", text: "Class: Machine", lines: [{ doc: null, editable: true }], highlights: [], folds: [], documents: [] };
      if (cmd === "view_problems") return { revision: 5, partial: false, problems: [problem("one", "Error"), problem("info", "Info"), problem("two", "Warning"), problem("two", "Warning")] };
      return null;
    }, { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTool = openTool as typeof ws.openTool;
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    const tab = ws.tab(ws.active)!;
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector(".src .pill") !== null);
    const press = (name: string) => document.querySelector<HTMLButtonElement>(`.src [aria-label="${name}"]`)!.click();
    return { tab, press };
  }

  it("the_arrows_of_the_pill_walk_through_the_problems_of_an_entity_in_its_source", async () => {
    const opened: string[] = [];
    const { press } = await entitySource((id) => opened.push(id));
    const asked = () => ws!.problemGoal?.ids;
    const walked = [];
    for (const way of ["Next Problem", "Next Problem", "Next Problem", "Previous Problem"]) {
      press(way);
      walked.push(asked());
    }
    expect(walked).toEqual([["one"], ["two"], ["one"], ["two"]]);
    expect(opened).toEqual(Array(4).fill("problems"));
  });

  it("in_an_editor_window_the_problems_of_an_entity_are_shown_in_its_view", async () => {
    const { tab, press } = await entitySource(null);
    press("Next Problem");
    await tick();
    expect(tab.mode).toBe("editor");
    expect(ws!.pendingReveal).toMatchObject({ tab: tab.id, ids: ["one"], anchor: { type: "Entity", iri: "http://e/Machine" } });
  });

  it("other_document_change_keeps_colors", async () => {
    let asked = 0;
    mockIPC(
      (cmd, args) => {
        if (cmd === "open_source") return { editor: 1, view: source(false) };
        if (cmd === "source_decorations") {
          asked++;
          // The version of document 3's text, which another document's change leaves as it is.
          return { version: 5, doc: (args as { doc: number }).doc, highlights: [{ from: 0, to: 7, capture: "keyword" }], folds: [], broken: [], problems: [], provisional: false };
        }
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector(".cm-kw") !== null);
    const before = asked;
    // Document 4 changes, at a later revision; then the problems change and the colors are asked for again.
    await emitCore("ModelChanged", { ...mapped(), revision: 9, texts: [4], changed_docs: [4], rerender: false });
    await emitCore("DiagnosticsChanged", { revision: 9, added: [], removed: [], changed: [], all: true });
    await until(() => asked > before);
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(document.querySelector(".cm-kw")).not.toBeNull();
  });

  it("two_views_type_in_turn_without_loss", async () => {
    let text = "abc";
    let version = 5;
    let editors = 0;
    const opened: number[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "open_source") {
          const a = args as { editor: number | null };
          const editor = a.editor ?? ++editors;
          opened.push(editor);
          return { editor, view: { ...source(false), text, version } };
        }
        if (cmd === "input_text") {
          const input = (args as { input: { editor: number; seq: number; edits: { from: number; to: number; text: string }[] } }).input;
          for (const e of [...input.edits].reverse()) text = text.slice(0, e.from) + e.text + text.slice(e.to);
          version++;
          void emitCore("ModelChanged", { ...mapped(), revision: version, texts: [3], changed_docs: [3], rerender: false, input: { editor: input.editor, seq: input.seq } });
          return { diagnostics: [], seq: input.seq, version, applied: true, resync: null, joined: [], drafts: [], message: null };
        }
        if (cmd === "source_decorations") return { version, highlights: [], folds: [], broken: [], problems: [], provisional: false };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    const other = { ...tab, id: `${tab.id}-right` };
    ws.tabs = [...ws.tabs, other];
    const left = document.createElement("div");
    const right = document.createElement("div");
    document.body.append(left, right);
    mountTest(SourceEditor, { target: left, props: { ws, tab } });
    mountTest(SourceEditor, { target: right, props: { ws, tab: other } });
    await until(() => ws?.sources.size === 2);
    const a = ws.sources.get(tab.id);
    const b = ws.sources.get(other.id);
    if (!a || !b) throw new Error("no editors");
    a.dispatch({ changes: { from: 3, insert: "A" } });
    await until(() => b.state.doc.toString() === "abcA");
    // B types with its own first number; A must not take it for its own input.
    b.dispatch({ changes: { from: 0, insert: "B" } });
    await until(() => a.state.doc.toString() === "BabcA");
    a.dispatch({ changes: { from: 5, insert: "C" } });
    await until(() => text === "BabcAC");
    await until(() => b.state.doc.toString() === "BabcAC");
  });

  it("source_text_shows_while_mapping_and_becomes_editable", async () => {
    const answer = { current: source(true) };
    mockIPC(
      (cmd) => {
        if (cmd === "open_source") return { editor: 1, view: answer.current };
        if (cmd === "source_decorations") return { version: answer.current.version, highlights: [], folds: [], broken: [] };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });

    // The text as it was read, read-only, with the reason in the bar.
    await until(() => (document.querySelector(".cm-content")?.textContent ?? "").includes(":A a"));
    expect(document.querySelector(".src-bar")?.textContent).toContain("being mapped");
    expect(document.querySelector(".cm-content")?.getAttribute("contenteditable")).toBe("false");

    // Mapped: loaded anew, editable, no bar, without switching modes.
    answer.current = source(false);
    await emitCore("ModelChanged", mapped());
    await until(() => document.querySelector(".src-bar") === null);
    expect(document.querySelector(".cm-content")?.getAttribute("contenteditable")).toBe("true");
  });

  /** The editor below popups that `pin` takes. */
  const withPopups = (pin: Parameters<typeof setPopupContext>[0]["pin"]) =>
    ((anchor: never, props: never) => {
      setPopupContext({ revision: () => 0, tagClass: () => "", showAt: () => undefined, pin });
      return (SourceEditor as unknown as (anchor: never, props: never) => object)(anchor, props);
    }) as unknown as typeof SourceEditor;

  /** The source of the tab with `:A` in line 2 marked by the problem d1 (with a fix); `lookUp` answers its
   *  lookup. */
  async function markedSource(
    lookUp: () => unknown,
    other: (cmd: string, args: unknown) => unknown = () => null,
    { pinned = [], origins = [], more = [] }: { pinned?: (string[] | null)[]; origins?: (HTMLElement | undefined)[]; more?: { from: number; to: number; severity: string; ids: string[] }[] } = {},
  ) {
    const from = TEXT.indexOf(":A a");
    mockIPC(
      (cmd, args) => {
        if (cmd === "open_source") return { editor: 1, view: source(false) };
        if (cmd === "source_decorations") {
          return { version: 5, highlights: [], folds: [], broken: [], problems: [{ from, to: from + 2, severity: "Warning", ids: ["d1"] }, ...more] };
        }
        if (cmd === "diagnostics_by_id") return lookUp();
        return other(cmd, args);
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    mountTest(withPopups((_, ids, _position, origin) => {
      pinned.push(ids);
      origins.push(origin);
    }), { target: document.body, props: { ws, tab }, context: new Map() });
    await until(() => document.querySelector("[data-problems]") !== null);
    return document.querySelector<HTMLElement>("[data-problems]")!;
  }

  const rightClick = (element: HTMLElement) =>
    element.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));

  const declare = (fix: string) => ({
    id: "d1",
    rule: "owl.undeclared-entity",
    severity: "Warning",
    locations: [],
    message: foreign("A is not declared"),
    detail: null,
    related: [],
    fixes: [{ title: foreign(fix), kind: { type: "Change", components: 1 }, key: "k", name: "k" }],
    suppressible: true,
  });

  it("source_offers_the_actions_of_its_problems", async () => {
    const mark = await markedSource(() => [declare("Declare A")]);

    // Right click on the mark: its fixes and the rest of the menu.
    rightClick(mark);
    await until(() => (document.body.textContent ?? "").includes("Declare A"));
    expect(document.body.textContent).toContain("Configure Rule");
    expect(document.body.textContent).toContain("Copy Message");
    expect(document.body.textContent).not.toContain("Go to Source");

    // The caret where there is no problem: Show Quick Fixes is off and says why, Alt+Enter does nothing.
    const content = document.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    expect(quickFixes.enabled?.(null)).toEqual(msg("problems-none-here"));
    content.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: true, bubbles: true, cancelable: true }));
    await tick();
    expect(ws?.notifications.balloons ?? []).toEqual([]);
  });

  it("the_caret_on_a_mark_applies_the_first_fix_of_its_problem", async () => {
    const applied: unknown[] = [];
    await markedSource(
      () => [declare("Declare A")],
      (cmd, args) => {
        if (cmd === "preview_quick_fix") return { files: [], revision: 5, label: foreign("Fix"), added: [], removed: [], other: [], warnings: [], confirm: false };
        if (cmd === "apply_quick_fix") applied.push(args);
        return null;
      },
    );
    const content = document.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    EditorView.findFromDOM(content)!.dispatch({ selection: { anchor: TEXT.indexOf(":A a") + 1 } });
    expect(quickFixes.enabled?.(null)).toBe(true);
    // Edit › Apply First Quick Fix: the place the key also reaches (jsdom lays out no text for the editor's keys).
    applyFirstFix.run?.(null);
    await until(() => applied.length === 1);
    expect(applied[0]).toMatchObject({ id: "d1", fix: "k" });
  });

  it("the_source_popup_opens_at_the_pressed_stroke_or_bulb_but_at_the_text_for_keys", async () => {
    stubRangeLayout();
    const origins: (HTMLElement | undefined)[] = [];
    await markedSource(
      () => [declare("Declare A")],
      (cmd) => cmd === "source_problem_marks" ? [{ line: 2, at: 0.5, severity: "Warning" }] : null,
      { origins },
    );
    await until(() => document.querySelector(".ovs-mark") !== null);
    const stroke = document.querySelector<HTMLElement>(".ovs-mark")!;
    stroke.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    await until(() => origins.length === 1);
    expect(origins[0]).toBe(stroke);
    await until(() => document.querySelector(".cm-lineNumbers .fix-bulb") !== null);
    expect(document.querySelector(".ovs-mark")).toBe(stroke);
    const bulb = document.querySelector<HTMLElement>(".cm-lineNumbers .fix-bulb")!;
    bulb.click();
    await until(() => origins.length === 2);
    expect(origins[1]).toBe(bulb);
    pressAt(document.querySelector<HTMLElement>(".cm-content")!, { key: "Enter", code: "Enter", altKey: true });
    expect(origins).toHaveLength(3);
    expect(origins[2]).toBeUndefined();
  });

  it("the_line_of_the_caret_shows_the_bulb_of_its_fix", async () => {
    stubRangeLayout();
    let fix = true;
    const pinned: (string[] | null)[] = [];
    await markedSource(() => [{ ...declare("Declare A"), ...(fix ? {} : { fixes: [] }) }], undefined, { pinned });
    const editor = EditorView.findFromDOM(document.querySelector<HTMLElement>(".cm-content")!)!;
    const bulb = () => document.querySelector<HTMLElement>(".cm-lineNumbers .fix-bulb");
    expect(bulb()).toBeNull();
    // Anywhere in the line, not only on the mark; the number gives way.
    editor.dispatch({ selection: { anchor: TEXT.indexOf("Class> .") } });
    await until(() => bulb() !== null);
    expect(bulb()!.closest(".cm-gutterElement")?.textContent).toBe("");
    bulb()!.click();
    await until(() => pinned.length === 1);
    expect(pinned).toEqual([["d1"]]);
    editor.dispatch({ selection: { anchor: 0 } });
    expect(bulb()).toBeNull();
    // Input takes it away until the core knows the text.
    editor.dispatch({ selection: { anchor: TEXT.indexOf(":A a") } });
    await until(() => bulb() !== null);
    editor.dispatch({ changes: { from: 0, insert: "#\n" } });
    expect(bulb()).toBeNull();
    fix = false;
    editor.dispatch({ selection: { anchor: TEXT.indexOf(":A a") + 3 } });
    await new Promise((resolve) => setTimeout(resolve, 200));
    expect(bulb()).toBeNull();
  });

  it("the_bulb_stands_for_the_whole_line_and_its_popup_begins_at_the_caret", async () => {
    stubRangeLayout();
    const pinned: (string[] | null)[] = [];
    // The problem at the caret has no fix, the one before it in the line has.
    const at = TEXT.indexOf("Class> .");
    await markedSource(
      () => [{ ...declare("None"), id: "d2", fixes: [] }, declare("Declare A")],
      undefined,
      { pinned, more: [{ from: at, to: at + 5, severity: "Warning", ids: ["d2"] }] },
    );
    const editor = EditorView.findFromDOM(document.querySelector<HTMLElement>(".cm-content")!)!;
    editor.dispatch({ selection: { anchor: at + 1 } });
    await until(() => document.querySelector(".fix-bulb") !== null);
    pressAt(editor.contentDOM, { key: "Enter", code: "Enter", altKey: true });
    expect(pinned).toEqual([["d2", "d1"]]);
    applyFirstFix.run?.(null);
    await until(() => pinned.length === 2);
    expect(pinned[1]).toEqual(["d2", "d1"]);
  });

  it.each(["pointerdown", "keydown", "wheel"])("a_menu_on_its_way_does_not_open_once_the_user_went_on: %s", async (type) => {
    let answer!: (value: unknown) => void;
    const mark = await markedSource(() => new Promise((resolve) => (answer = resolve)));
    rightClick(mark);
    await until(() => answer !== undefined);
    const content = document.querySelector<HTMLElement>(".cm-content")!;
    content.dispatchEvent(type === "keydown" ? new KeyboardEvent(type, { key: "x", bubbles: true }) : new Event(type, { bubbles: true }));
    answer([declare("Declare A")]);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(document.querySelector(".menu-pop")).toBeNull();
  });

  /** The source editor with a field beside it, and an answer of `cmd` that waits for `answer`. */
  async function waitingJump(cmd: string) {
    stubRangeLayout();
    let answer!: (value: unknown) => void;
    await markedSource(() => [], (asked) => (asked === cmd ? new Promise((resolve) => (answer = resolve)) : null));
    const field = document.body.appendChild(document.createElement("input"));
    return {
      field,
      asked: () => answer !== undefined,
      answer: async (value: unknown) => {
        answer(value);
        await new Promise((resolve) => setTimeout(resolve, 20));
      },
      goOn: () => {
        field.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
        field.focus();
      },
    };
  }

  it("a_late_answer_to_f2_leaves_the_focus_where_the_user_went", async () => {
    const jump = await waitingJump("source_next_problem");
    pressAt(document.querySelector(".cm-content"), { key: "F2", code: "F2", keyCode: 113 });
    await until(jump.asked);
    jump.goOn();
    await jump.answer({ from: 1, to: 4, severity: "Error", ids: ["d1"] });
    expect(document.activeElement).toBe(jump.field);
  });

  it("a_late_place_in_the_source_leaves_the_focus_where_the_user_went", async () => {
    const jump = await waitingJump("source_place");
    ws!.revealProblem({ view: { type: "Ontology", doc: 3 }, anchor: null, ids: ["d1"], file: null, text: { id: "d1", related: null } });
    await until(jump.asked);
    // A modifier alone is no way on.
    pressAt(jump.field, { key: "Shift" });
    expect(ws!.pendingReveal).not.toBeNull();
    jump.goOn();
    await jump.answer({ type: "At", from: 1, to: 4, version: 5 });
    expect(document.activeElement).toBe(jump.field);
    expect(ws!.pendingReveal).toBeNull();
  });

  it("the_popup_of_a_jump_does_not_follow_a_click_outside_the_text", async () => {
    stubRangeLayout();
    const pinned: (string[] | null)[] = [];
    let hold = false;
    let release: (() => void) | undefined;
    const from = TEXT.indexOf(":A a");
    const mark = { from, to: from + 2, severity: "Warning", ids: ["d1"] };
    mockIPC((cmd) => {
      if (cmd === "open_source") return { editor: 1, view: source(false) };
      if (cmd === "source_next_problem") return (hold = true), mark;
      const part = { version: 5, highlights: [], folds: [], broken: [], problems: [mark] };
      if (cmd === "source_decorations") return hold ? new Promise((resolve) => (release = () => resolve(part))) : part;
      if (cmd === "diagnostics_by_id") return [];
      return null;
    }, { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active)!;
    tab.mode = "source";
    mountTest(withPopups((_, ids) => void pinned.push(ids)), { target: document.body, props: { ws, tab }, context: new Map() });
    await until(() => document.querySelector("[data-problems]") !== null);
    pressAt(document.querySelector(".cm-content"), { key: "F2", code: "F2", keyCode: 113 });
    await until(() => release !== undefined);
    document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    release!();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(pinned).toEqual([]);
  });

  it("the_menu_of_a_mark_asked_for_last_wins", async () => {
    // The first lookup answers after the second.
    let release: (value: unknown) => void = () => {};
    const answers = [new Promise((resolve) => (release = resolve)), Promise.resolve([declare("Newer Fix")])];
    const mark = await markedSource(() => answers.shift() ?? []);
    rightClick(mark);
    rightClick(mark);
    await until(() => (document.body.textContent ?? "").includes("Newer Fix"));
    release([declare("Older Fix")]);
    await tick();
    await tick();
    expect(document.body.textContent).not.toContain("Older Fix");
  });

  it("a_failing_lookup_for_the_menu_of_a_mark_is_reported", async () => {
    const mark = await markedSource(() => {
      throw new Error("Problem Gone");
    });
    rightClick(mark);
    await until(() => ws?.error === "Problem Gone");
  });

  it("text_being_mapped_asks_for_its_colors_again_once_they_can_be_had", async () => {
    let asked = 0;
    mockIPC(
      (cmd) => {
        if (cmd === "open_source") return { editor: 1, view: source(true) };
        if (cmd === "source_decorations") {
          asked += 1;
          return { version: 4, highlights: [], folds: [], broken: [], problems: [], provisional: true };
        }
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => asked > 0);
    const before = asked;

    // Another document's colors: not this editor's.
    await emitCore("ProvisionalColors", { doc: 7 });
    await new Promise((resolve) => setTimeout(resolve, 120));
    expect(asked).toBe(before);

    await emitCore("ProvisionalColors", { doc: 3 });
    await until(() => asked > before);
  });

  it("a_character_typed_by_its_number_moves_no_line", async () => {
    mockIPC((cmd) => (cmd === "open_source" ? { editor: 1, view: source(false) } : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => ws?.sources.size === 1);
    const view = ws.sources.get(tab.id);
    if (!view) throw new Error("no editor");
    const lines = view.state.doc.toString();
    for (const [key, code] of [["ArrowDown", "Numpad2"], ["ArrowUp", "Numpad8"], ["ArrowLeft", "Numpad4"]]) {
      expect(pressAt(view.contentDOM, { key, code, altKey: true }).defaultPrevented, code).toBe(false);
    }
    expect(view.state.doc.toString()).toBe(lines);
    // The arrow keys themselves move the line.
    expect(pressAt(view.contentDOM, { key: "ArrowDown", code: "ArrowDown", altKey: true }).defaultPrevented).toBe(true);
    expect(view.state.doc.toString()).not.toBe(lines);
  });

  it.each([false, true])("the_popup_of_a_jump_does_not_follow_once_the_user_scrolled_on: %s", async (scrolled) => {
    Range.prototype.getClientRects ??= () => [] as unknown as DOMRectList;
    let marks: (() => void) | undefined;
    const mark = { from: 1, to: 4, severity: "Error", ids: ["d1"] };
    const part = (problems: unknown[]) => ({ version: 5, doc: 3, highlights: [], folds: [], broken: [], problems, provisional: false });
    let jumped = false;
    mockIPC(
      (cmd) => {
        if (cmd === "open_source") return { editor: 1, view: source(false) };
        if (cmd === "source_next_problem") return (jumped = true), mark;
        if (cmd === "source_decorations") return jumped ? new Promise((resolve) => (marks = () => resolve(part([mark])))) : part([]);
        if (cmd === "diagnostics_by_id") return [];
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active)!;
    tab.mode = "source";
    const pinned: string[] = [];
    mountTest(withPopups((element) => void pinned.push(element.dataset.problems ?? "")), { target: document.body, props: { ws, tab }, context: new Map() });
    await until(() => document.querySelector(".cm-content") !== null);
    const content = document.querySelector(".cm-content")!;
    content.dispatchEvent(new KeyboardEvent("keydown", { key: "F2", code: "F2", keyCode: 113, bubbles: true, cancelable: true }));
    await until(() => marks !== undefined);
    if (scrolled) content.dispatchEvent(new WheelEvent("wheel", { deltaY: 300, bubbles: true }));
    marks!();
    await until(() => document.querySelector("[data-problems]") !== null);
    expect(pinned).toEqual(scrolled ? [] : ["d1"]);
  });

  it("f2_and_shift_f2_go_to_the_problems_of_the_text", async () => {
    const asked: boolean[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "open_source") return { editor: 1, view: source(false) };
        if (cmd === "source_next_problem") asked.push((args as { forward: boolean }).forward);
        if (cmd === "source_decorations") return { version: 5, doc: 3, highlights: [], folds: [], broken: [], problems: [], provisional: false };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active)!;
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector(".cm-content") !== null);
    for (const shiftKey of [false, true]) {
      const event = new KeyboardEvent("keydown", { key: "F2", code: "F2", keyCode: 113, shiftKey, bubbles: true, cancelable: true });
      document.querySelector(".cm-content")!.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(true);
    }
    await until(() => asked.length === 2);
    expect(asked).toEqual([true, false]);
  });
});
