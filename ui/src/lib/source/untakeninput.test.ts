// Typed source the core does not take stays in the editor, marked, and is said like a refused command; the next
// change takes it along.

import { shownAt } from "../fixtures";
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { EditorView } from "@codemirror/view";
import { afterEach, beforeAll, describe, expect, it, onTestFinished, vi } from "vitest";
import type { InputDto, InputResult } from "../api/bindings";
import { flushSync } from "svelte";
import EditorArea from "../shell/EditorArea.svelte";
import { Workspace, type Tab } from "../shell/workspace.svelte";
import SourceEditor from "./SourceEditor.svelte";
import { untakenRanges } from "./untaken";
import { draftsOf, removeDraft } from "./drafts";
import { cleanUp, emitCore, mountTest, unmountTest, until } from "../../test/helpers";
import { foreign, worded } from "../i18n/i18n.svelte";

// The editor measures text when it scrolls to a selection; jsdom lays nothing out.
beforeAll(() => {
  const empty = { length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] };
  Range.prototype.getClientRects ??= () => empty as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect ??= () => new DOMRect();
  // Svelte asks an element for its running animations when it goes.
  Element.prototype.getAnimations ??= () => [];
});

let ws: Workspace | null = null;
afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
      editorId = 1;
      lock = null;
      openSource = null;
      streamAt = null;
    },
  }),
);

const TEXT = "Class: A\n";

/** The id the core gives the editor; a test changes it to have the editor loaded anew. */
let editorId = 1;
/** Why the core keeps the document read-only now; `null`: it is editable. */
let lock: string | null = null;
/** Answers `open_source` in place of the text above, if a test sets it. */
let openSource: (() => unknown) | null = null;
/** The number of the core's last event, if a test sets it. */
let streamAt: number | null = null;

function source(doc: number) {
  return {
    version: 5,
    partial: false,
    doc: { id: doc, name: "a", path: "/p/a.omn", editable: lock === null, dirty: false },
    format: "Manchester",
    language: "manchester",
    text: TEXT,
    editable: lock === null,
    reason: lock === null ? null : foreign(lock),
  };
}

const refused = (input: InputDto, message: string): InputResult => ({
  diagnostics: [],
  seq: input.seq,
  version: input.base,
  applied: false,
  resync: null,
  joined: [],
  drafts: [],
  message: foreign(message),
});

const taken = (input: InputDto): InputResult => ({
  diagnostics: [],
  seq: input.seq,
  version: input.base + 1,
  applied: true,
  resync: null,
  joined: [],
  drafts: [],
  message: null,
});

/** The source editor of document 3 in project `/p`, alone or (`area`) in the editor area; `input` answers what goes
 *  out; `unsaved` has what the app was told is unsaved text. */
async function editor(input: (input: InputDto) => unknown, area = false, readFile?: () => unknown) {
  const sent: InputDto[] = [];
  const unsaved: string[][] = [];
  const windowCommands: string[] = [];
  mockWindows("main");
  mockIPC(
    (cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      if (cmd === "open_editor_window" || cmd === "drop_tab") windowCommands.push(cmd);
      if (cmd === "set_unsaved_text") unsaved.push(a.files as string[]);
      if (cmd === "open_source") return openSource ? openSource() : { editor: editorId, view: source(3) };
      if (cmd === "stream_state") return streamAt === null ? null : { seq: streamAt, tasks: { revision: 5, tasks: [] }, followed: null };
      if (cmd === "project_info") return ws?.project;
      if (cmd === "read_file" && readFile) return readFile();
      if (cmd === "save_all") return { revision: 6, saved: [], failed: [] };
      if (cmd === "input_text") {
        sent.push(a.input as InputDto);
        return input(a.input as InputDto);
      }
      return null;
    },
    { shouldMockEvents: true },
  );
  const w = new Workspace();
  ws = w;
  w.project = {
    revision: 5,
    root: "/p",
    documents: [{ id: 3, path: shownAt("/p/a.omn"), key: "a.omn", name: "a", format: "Manchester Syntax", keeps_text: true, origin: { type: "Project" } }],
    current: 3,
    name: "p",
    has_settings: false,
  };
  w.openTab({ type: "ontology", doc: 3 });
  const tab = w.tab(w.active) as Tab;
  tab.mode = "source";
  const mounted = area
    ? mountTest(EditorArea, { target: document.body, props: { ws: w } })
    : mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
  await until(() => w.sources.size === 1);
  const view = w.sources.get(tab.id) as EditorView;
  return { w, tab, view, sent, mounted, unsaved, windowCommands };
}

describe("source input the core does not take", () => {
  it("refused_input_stays_marked_says_why_and_the_message_selects_it", async () => {
    let refuse = true;
    const { w, view, sent, unsaved } = await editor((input) => (refuse ? refused(input, "Unknown class") : taken(input)));
    view.dispatch({ changes: { from: 8, insert: " X" } });
    await until(() => sent.length === 1);
    await until(() => w.error !== "");
    // The text stays as typed, the range is marked, and the message says why.
    expect(view.state.doc.toString()).toBe("Class: A X\n");
    expect(w.error).toBe("Input Not Taken: Unknown class");
    expect(untakenRanges(view.state)).toEqual([{ from: 8, to: 10 }]);
    expect(document.querySelector(".cm-not-taken")?.textContent).toBe(" X");
    // Open input, not saved: closing asks.
    expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
    await until(() => unsaved.length === 1);
    expect(unsaved).toEqual([["/p/a.omn"]]);
    // The message leads to the place and selects it.
    const error = w.notifications.balloons[0];
    expect(worded(error.actions[0].label)).toBe("Show");
    w.notifications.run(error.id, error.actions[0]);
    expect(view.state.selection.main).toMatchObject({ from: 8, to: 10 });
    // Typing in front moves the mark; the corrected text goes out with it, in one, and the mark ends.
    refuse = false;
    view.dispatch({ changes: { from: 0, insert: "\u{1F600}" } });
    expect(untakenRanges(view.state)).toEqual([{ from: 10, to: 12 }]);
    await until(() => sent.length === 2);
    expect(sent[1].base).toBe(5);
    expect(sent[1].edits).toEqual([
      { from: 0, to: 0, text: "\u{1F600}" },
      { from: 8, to: 8, text: " X" },
    ]);
    await until(() => untakenRanges(view.state).length === 0);
    expect(w.untakenPaths()).toEqual([]);
    // Taken on the resend: the app no longer counts it as unsaved.
    await until(() => unsaved.length === 2);
    expect(unsaved[1]).toEqual([]);
  });

  it("switching_mode_before_input_is_refused_keeps_the_source_text", async () => {
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true);
    view.dispatch({ changes: { from: 8, insert: " X" } });
    tab.mode = "editor";
    flushSync();
    expect(w.sources.get(tab.id)).toBe(view);
    await until(() => tab.untaken === true);
    expect(view.state.doc.toString()).toBe("Class: A X\n");
  });
  it("switching_to_the_editor_keeps_the_source_text_not_taken", async () => {
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true);
    view.dispatch({ changes: { from: 8, insert: " X" } });
    await until(() => tab.untaken === true);
    tab.mode = "editor";
    flushSync();
    // The same editor, hidden, with the text; back in the source it is there as typed.
    expect(w.sources.get(tab.id)).toBe(view);
    tab.mode = "source";
    flushSync();
    expect(w.sources.get(tab.id)?.state.doc.toString()).toBe("Class: A X\n");
    expect(w.notifications.list.map((n) => worded(n.text))).not.toContain("Input Not Taken Discarded: a.omn");
    // From the editor, the message's Show brings the source to the front with the text selected.
    tab.mode = "editor";
    flushSync();
    const error = w.notifications.list.find((n) => worded(n.text) === "Input Not Taken: Unknown class");
    error?.actions[0].run();
    flushSync();
    expect(tab.mode).toBe("source");
    expect(view.state.selection.main).toMatchObject({ from: 8, to: 10 });
  });

  it("input_that_did_not_arrive_stays_says_why_and_goes_out_once_with_the_next_change", async () => {
    let fail = true;
    const { w, view, sent } = await editor((input) => {
      if (fail) throw new Error("Connection lost");
      return taken(input);
    });
    view.dispatch({ changes: { from: 8, insert: "!" } });
    await until(() => w.error !== "");
    expect(w.error).toContain("Input Not Taken");
    expect(view.state.doc.toString()).toBe("Class: A!\n");
    expect(untakenRanges(view.state)).toEqual([{ from: 8, to: 9 }]);
    fail = false;
    view.dispatch({ changes: { from: 9, insert: "?" } });
    await until(() => sent.length === 2);
    expect(sent[1].edits).toEqual([{ from: 8, to: 8, text: "!?" }]);
    await until(() => untakenRanges(view.state).length === 0);
  });

  it("closing_before_input_is_refused_keeps_the_source_until_the_user_decides", async () => {
    const { w, tab, view, sent } = await editor((input) => refused(input, "Unknown class"), true);
    view.dispatch({ changes: { from: 8, insert: " \u{1F600}" } });
    w.closeTab(tab.id);
    flushSync();
    expect(w.sources.get(tab.id)).toBe(view);
    await until(() => w.saving.dialog?.type === "closeUntaken");
    w.saving.dismiss();
    expect(w.tab(tab.id)).toBe(tab);
    expect(view.state.doc.toString()).toBe("Class: A \u{1F600}\n");
    w.closeTab(tab.id);
    await until(() => w.saving.dialog?.type === "closeUntaken");
    w.saving.answerCloseUntaken();
    await until(() => w.sources.size === 0 && w.inputs.size === 0);
    expect(sent).toHaveLength(1);
  });

  it("a_tab_closes_after_its_hidden_source_input_is_accepted", async () => {
    let answer: (() => void) | undefined;
    const { w, tab, view } = await editor((input) => new Promise((resolve) => {
      answer = () => resolve(taken(input));
    }), true);
    view.dispatch({ changes: { from: 8, insert: " X" } });
    tab.mode = "editor";
    flushSync();
    w.closeTab(tab.id);
    await until(() => answer !== undefined);
    answer?.();
    await until(() => w.tab(tab.id) === undefined);
  });

  it("previous_confirmation_does_not_discard_new_source_input", async () => {
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true);
    view.dispatch({ changes: { from: 8, insert: " X" } });
    await until(() => tab.untaken === true);
    w.closeTab(tab.id);
    await until(() => w.saving.dialog?.type === "closeUntaken");
    view.dispatch({ changes: { from: 10, insert: "!" } });
    w.saving.answerCloseUntaken();
    flushSync();
    expect(w.sources.get(tab.id)).toBe(view);
    expect(view.state.doc.toString()).toBe("Class: A X!\n");
  });

  it("entering_focus_protects_an_inactive_source_editor", async () => {
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true);
    w.openTab({ type: "entity", iri: "http://e/B" }, "B", "Class");
    view.dispatch({ changes: { from: 8, insert: " X" } });
    w.enterFocus();
    flushSync();
    expect(w.focusMode).toBe(false);
    await until(() => w.saving.dialog?.type === "closeUntaken");
    w.saving.dismiss();
    expect(w.sources.get(tab.id) === view).toBe(true);
  });

  it("cancelling_a_preview_retarget_keeps_the_target_and_draft", async () => {
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true);
    tab.preview = true;
    view.dispatch({ changes: { from: 8, insert: " X" } });
    w.select({ type: "entity", iri: "http://e/B" });
    expect(tab.target).toEqual({ type: "ontology", doc: 3 });
    await until(() => w.saving.dialog?.type === "closeUntaken");
    w.saving.dismiss();
    expect(w.selection).toBeNull();
    expect(view.state.doc.toString()).toBe("Class: A X\n");
  });

  it("starting_a_file_selection_invalidates_a_pending_preview_discard", async () => {
    let read!: (value: { path: string; text: string; hash: string }) => void;
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true,
      () => new Promise((resolve) => (read = resolve)));
    tab.preview = true;
    view.dispatch({ changes: { from: 8, insert: " X" } });
    w.select({ type: "entity", iri: "http://e/B" });
    await until(() => w.saving.dialog?.type === "closeUntaken");
    const selecting = w.selectFile("notes.md");
    await until(() => read !== undefined);
    w.saving.answerCloseUntaken();
    flushSync();
    expect(w.sources.get(tab.id) === view).toBe(true);
    expect(tab.target).toEqual({ type: "ontology", doc: 3 });
    read({ path: "notes.md", text: "notes", hash: "h" });
    await selecting;
    w.saving.dismiss();
  });

  it("removing_a_document_reports_discarded_debounced_input", async () => {
    const { w, tab, view, sent } = await editor((input) => refused(input, "Unknown class"), true);
    view.dispatch({ changes: { from: 8, insert: " X" } });
    (w as unknown as { forget(docs: number[]): void }).forget([3]);
    flushSync();
    expect(w.tab(tab.id)).toBeUndefined();
    expect(w.notifications.list.map((notice) => worded(notice.text))).toContain("Input Not Taken Discarded: a.omn");
    expect(sent).toEqual([]);
  });

  it("closing_a_split_does_not_discard_text_typed_while_its_neighbour_answers", async () => {
    let answer!: () => void;
    const { w, tab, view } = await editor((input) => new Promise((resolve) => {
      answer = () => resolve(refused(input, "Unknown class"));
    }), true);
    const file = w.openAt({ type: "file", path: "notes.txt" }, { group: "g1", side: "right" })!;
    w.texts.seed("notes.txt", { text: "saved", saved: "saved", hash: "h" });
    flushSync();
    await until(() => w.sources.has(tab.id));
    const moved = w.sources.get(tab.id) ?? view;
    moved.dispatch({ changes: { from: 8, insert: " X" } });
    w.closeTab(file);
    await until(() => answer !== undefined);
    w.texts.edit("notes.txt", "more typing");
    answer();
    await until(() => w.saving.dialog?.type === "closeUntaken" || !w.sourceInputs.get(tab.id)?.hasPending());
    if (w.saving.dialog?.type === "closeUntaken") w.saving.answerCloseUntaken();
    expect(w.tab(file)).toBeDefined();
    expect(w.texts.get("notes.txt")?.text).toBe("more typing");
  });

  it("a_failed_reopen_keeps_a_split_while_its_sibling_has_a_source_draft", async () => {
    let failRead!: () => void;
    const read = new Promise((_resolve, reject) => {
      failRead = () => reject(new Error("file missing"));
    });
    const { w, tab } = await editor((input) => refused(input, "Unknown class"), true, () => read);
    const another = w.openAt({ type: "entity", iri: "http://e/B" }, { group: "g1", side: "right" })!;
    const group = w.editors.position(another)!.group;
    const file = w.openAt({ type: "file", path: "missing.txt" }, { group, index: 1 })!;
    w.closeTab(file);
    expect(w.reopenClosed()).toBe(file);
    w.closeTab(another);
    flushSync();
    await until(() => w.sources.has(tab.id));
    const source = w.sources.get(tab.id)!;
    source.dispatch({ changes: { from: 8, insert: " X" } });
    await until(() => tab.untaken === true);
    failRead();
    await until(() => w.tab(file) === undefined);
    expect(w.sources.get(tab.id) === source).toBe(true);
    expect(source.state.doc.toString()).toBe("Class: A X\n");
  });

  it("splitting_a_group_protects_the_source_of_another_tab_in_it", async () => {
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true);
    w.openTab({ type: "entity", iri: "http://e/B" }, "B", "Class");
    view.dispatch({ changes: { from: 8, insert: " X" } });
    w.duplicateSplit("iri:http://e/B", "right");
    expect(w.editors.groups).toHaveLength(1);
    await until(() => w.saving.dialog?.type === "closeUntaken");
    w.saving.dismiss();
    expect(w.sources.get(tab.id) === view).toBe(true);
  });

  it("moving_a_source_to_a_new_window_waits_for_discard_confirmation", async () => {
    const { w, tab, view, windowCommands } = await editor((input) => refused(input, "Unknown class"), true);
    view.dispatch({ changes: { from: 8, insert: " X" } });
    document.querySelector<HTMLButtonElement>('[aria-label="Tab Actions"]')!.click();
    flushSync();
    Array.from(document.querySelectorAll<HTMLButtonElement>(".menu-pop .mi"))
      .find((button) => button.textContent?.includes("Move to New Window"))?.click();
    await until(() => w.saving.dialog?.type === "closeUntaken");
    expect(windowCommands).toEqual([]);
    w.saving.dismiss();
    expect(w.tab(tab.id)).toBe(tab);
    expect(view.state.doc.toString()).toBe("Class: A X\n");
  });

  it("a_failed_window_transfer_keeps_refused_input", async () => {
    const { w, tab, view, sent } = await editor(() => { throw new Error("Input transport failed"); }, true);
    view.dispatch({ changes: { from: 8, insert: " \u{1F600}" } });
    let transfers = 0;
    const moving = w.transfer(tab, async () => {
      transfers++;
      throw new Error("Window transport failed");
    });
    await until(() => w.saving.dialog?.type === "closeUntaken");
    expect(transfers).toBe(0);
    w.saving.answerCloseUntaken();
    expect(await moving).toBe(true);
    expect(transfers).toBe(1);
    expect(sent).toHaveLength(1);
    expect(w.sources.get(tab.id) === view).toBe(true);
    expect(view.state.doc.toString()).toBe("Class: A \u{1F600}\n");
  });

  it("typing_during_transfer_keeps_the_original_source_tab", async () => {
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true);
    view.dispatch({ changes: { from: 8, insert: " X" } });
    let arrived: (() => void) | undefined;
    const moving = w.transfer(tab, () => new Promise<void>((resolve) => (arrived = resolve)));
    await until(() => w.saving.dialog?.type === "closeUntaken");
    w.saving.answerCloseUntaken();
    await until(() => arrived !== undefined);
    view.dispatch({ changes: { from: 10, insert: "!" } });
    arrived?.();
    expect(await moving).toBe(true);
    flushSync();
    expect(w.sources.get(tab.id) === view).toBe(true);
    expect(view.state.doc.toString()).toBe("Class: A X!\n");
  });

  it("explicitly_discarding_untaken_input_says_it_was_discarded", async () => {
    const { w, tab, view } = await editor((input) => refused(input, "Unknown class"), true);
    view.dispatch({ changes: { from: 8, insert: " X" } });
    w.closeTab(tab.id);
    await until(() => w.saving.dialog?.type === "closeUntaken");
    w.saving.answerCloseUntaken();
    await until(() => w.inputs.size === 0);
    expect(w.notifications.list.map((n) => worded(n.text))).toContain("Input Not Taken Discarded: a.omn");
    expect(w.untakenPaths()).toEqual([]);
  });
});

describe("drafts of the source editor", () => {
  it("applying_a_moved_draft_uses_its_visible_position", async () => {
    const { view } = await editor((input) => ({
      ...refused(input, "Conflict"), resync: "Class: B\n", drafts: [{ at: 8, text: "X", deleted: "" }],
    }));
    view.dispatch({ changes: { from: 8, insert: "X" } });
    await until(() => document.querySelector(".cm-draft") !== null);
    view.dispatch({ changes: { from: 0, insert: "# note\n" } });
    expect(draftsOf(view.state)[0].at).toBe(15);
    document.querySelector<HTMLButtonElement>(".cm-draft button")!.click();
    expect(view.state.doc.toString()).toBe("# note\nClass: BX\n");
  });

  it("the_buttons_of_equal_drafts_act_on_their_own_and_end_with_it", async () => {
    const { view } = await editor((input) => ({
      ...refused(input, "Conflict"), resync: "Class: B\n", drafts: [{ at: 5, text: "X", deleted: "" }, { at: 8, text: "X", deleted: "" }],
    }));
    view.dispatch({ changes: { from: 8, insert: "X" } });
    await until(() => document.querySelectorAll(".cm-draft").length === 2);
    const buttons = () => [...document.querySelectorAll<HTMLButtonElement>(".cm-draft button")];
    const [, , , applySecond, , discardSecond] = buttons();
    view.dispatch({ changes: { from: 0, insert: "# note\n" } });
    applySecond.click();
    expect(view.state.doc.toString()).toBe("# note\nClass: BX\n");
    expect(draftsOf(view.state).map((d) => d.at)).toEqual([12]);
    // Buttons held from before the draft went do nothing.
    applySecond.click();
    discardSecond.click();
    expect(view.state.doc.toString()).toBe("# note\nClass: BX\n");
    expect(draftsOf(view.state)).toHaveLength(1);
  });

  it("a_draft_keeps_the_whole_character_when_emoji_share_a_surrogate", async () => {
    const { view } = await editor((input) => ({
      ...refused(input, "No base"), resync: "Class: 😁\n", drafts: null,
    }));
    view.dispatch({ changes: { from: 7, to: 8, insert: "😀" } });
    await until(() => draftsOf(view.state).length === 1);
    expect(draftsOf(view.state)[0]).toMatchObject({ at: 7, text: "😀", deleted: "😁" });
  });

  it("a_change_from_another_editor_during_input_is_loaded_after_the_answer", async () => {
    let finish!: () => void;
    const { w, view, sent } = await editor((input) => new Promise<InputResult>((resolve) => {
      finish = () => resolve(taken(input));
    }));
    await w.listen();
    view.dispatch({ changes: { from: 8, insert: "X" } });
    await until(() => sent.length === 1);
    const changed = (revision: number, id: number) => emitCore("ModelChanged", {
      revision, label: foreign("Typing"), changed_docs: [3], changed_iris: [], headers: [], prefixes: [], texts: [3], saved: [],
      current_ontology: false, current: null, documents_added: [], documents_removed: [], documents_moved: [], undo_forgotten: [],
      axioms: { added: [], removed: [], replaced: [] }, rerender: false, input: { editor: id, seq: 1 },
    });
    await changed(6, sent[0].editor);
    openSource = () => ({ editor: editorId, view: { ...source(3), version: 7, text: "Class: AXY\n" } });
    await changed(7, sent[0].editor + 1);
    expect(w.revision).toBe(7);
    finish();
    await w.session.settle();
    await vi.waitFor(() => expect(view.state.doc.toString()).toBe("Class: AXY\n"));
  });

  it("draft_actions_apply_copy_discard", async () => {
    let answer = 0;
    // The core took nothing: the class name collided with another change; it returns its text and the draft.
    const { w, view, sent } = await editor((input) =>
      ++answer === 1
        ? { ...refused(input, "The text changed where you typed"), resync: "Class: B\n", drafts: [{ at: 8, text: "AX", deleted: "A" }, { at: 0, text: "", deleted: "Class" }] }
        : taken(input),
    );
    const copied: string[] = [];
    const clipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text: string) => void copied.push(text) }, configurable: true });
    onTestFinished(() => {
      if (clipboard) Object.defineProperty(navigator, "clipboard", clipboard);
      else Reflect.deleteProperty(navigator, "clipboard");
    });
    view.dispatch({ changes: { from: 7, to: 8, insert: "AX" } });
    await until(() => document.querySelectorAll(".cm-draft").length === 2);
    // The editor shows the core's text; the drafts stand where they go, and count as input not taken.
    expect(view.state.doc.toString()).toBe("Class: B\n");
    expect([...document.querySelectorAll(".cm-draft-label")].map((l) => l.textContent)).toEqual(["Deleted: Class", "Your Input: AX"]);
    expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
    const draftOf = (label: string) => [...document.querySelectorAll(".cm-draft")].find((d) => d.textContent?.startsWith(label)) as HTMLElement;
    const button = (label: string, action: string) =>
      [...draftOf(label).querySelectorAll("button")].find((b) => b.textContent === action) as HTMLButtonElement;
    expect([...draftOf("Your Input").querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Apply Again", "Copy", "Discard"]);
    button("Your Input", "Copy").click();
    await until(() => copied.length === 1);
    expect(copied).toEqual(["AX"]);
    // Applied again: typed anew at its place, it goes out like any input.
    button("Your Input", "Apply Again").click();
    expect(view.state.doc.toString()).toBe("Class: BAX\n");
    await until(() => sent.length === 2);
    expect(sent[1].edits).toEqual([{ from: 8, to: 8, text: "AX" }]);
    // The deleted text is still there, at the start: it could go; discarding ends the last draft.
    expect(button("Deleted", "Apply Again").disabled).toBe(false);
    button("Deleted", "Discard").click();
    await until(() => document.querySelectorAll(".cm-draft").length === 0);
    await until(() => w.untakenPaths().length === 0);
  });

  it("text_typed_while_the_core_answers_becomes_a_draft", async () => {
    let release: (result: unknown) => void = () => undefined;
    const { view } = await editor(
      (input) => new Promise((resolve) => (release = () => resolve({ ...refused(input, "The text changed where you typed"), resync: "Class: B\n", drafts: [] }))),
    );
    view.dispatch({ changes: { from: 7, to: 8, insert: "C" } });
    await new Promise((resolve) => setTimeout(resolve, 200));
    // Typed while the input is out: it does not get lost when the editor takes the core's text.
    view.dispatch({ changes: { from: 0, to: 5, insert: "Individual" } });
    release(null);
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    expect(view.state.doc.toString()).toBe("Class: B\n");
    expect(document.querySelector(".cm-draft-label")?.textContent).toBe("Your Input: Individual");
  });

  it("save_all_reports_incomplete_when_the_core_resyncs_the_input", async () => {
    // Saved right after typing: the input goes first, and the core cannot place it.
    const { w, view } = await editor((input) => ({ ...refused(input, "The text changed where you typed"), resync: "Class: B\n", drafts: [{ at: 8, text: "X", deleted: "" }] }));
    view.dispatch({ changes: { from: 8, insert: "X" } });
    expect(await w.saving.saveAll()).toBe(false);
    expect(document.querySelectorAll(".cm-draft").length).toBe(1);
    expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
  });

  it("where_the_core_placed_nothing_the_difference_becomes_the_draft", async () => {
    const { view } = await editor((input) => ({ ...refused(input, "The editor text is older than the core's"), resync: "Class: B\n", drafts: null }));
    view.dispatch({ changes: { from: 7, to: 8, insert: "Car" } });
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    expect(view.state.doc.toString()).toBe("Class: B\n");
    expect(document.querySelector(".cm-draft-label")?.textContent).toBe("Your Input: Car");
    // Applied again, it takes the place of what the core has there.
    (document.querySelector(".cm-draft button") as HTMLButtonElement).click();
    expect(view.state.doc.toString()).toBe("Class: Car\n");
  });

  it("drafts_stay_when_the_editor_loads_its_text_anew", async () => {
    const { w, view } = await editor((input) => ({ ...refused(input, "The text changed where you typed"), resync: "Class: B\n", drafts: [{ at: 8, text: "X", deleted: "" }] }));
    w.listen();
    view.dispatch({ changes: { from: 8, insert: "X" } });
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    // The core no longer has the editor: it loads its text anew, and the draft comes along.
    editorId = 2;
    await emitCore("ModelChanged", {
      revision: 7, label: foreign("External Change"), changed_docs: [3], changed_iris: [], headers: [], prefixes: [], texts: [3], saved: [],
      current_ontology: false, current: null, documents_added: [], documents_removed: [], documents_moved: [], undo_forgotten: [],
      axioms: { added: [], removed: [], replaced: [] }, rerender: false, input: null,
    });
    const tabId = w.active ?? "";
    await until(() => (w.sources.get(tabId) ?? view) !== view);
    const next = w.sources.get(tabId) as EditorView;
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    expect(next.state.doc.toString()).toBe(TEXT);
    expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
    // Carried over, nothing was discarded.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(w.notifications.balloons.map((b) => worded(b.text)).filter((t) => t.includes("Discarded"))).toEqual([]);
  });

  it("locking_and_unlocking_reach_the_open_editor", async () => {
    lock = "Locked by the project settings";
    const { w, view, sent } = await editor(taken);
    w.listen();
    expect(view.state.readOnly).toBe(true);
    expect(document.querySelector(".src-bar")?.textContent).toBe(lock);
    // Unlocked in the settings: the text stays, the editor that shows it takes input now.
    lock = null;
    await emitCore("ModelChanged", relocked(7));
    await until(() => !view.state.readOnly);
    expect(w.sources.get(w.active ?? "")).toBe(view);
    expect(document.querySelector(".src-bar")).toBeNull();
    view.dispatch({ changes: { from: 8, insert: " X" }, userEvent: "input.type" });
    await until(() => sent.length === 1);
    // Locked again: no further input.
    lock = "Locked by the project settings";
    await emitCore("ModelChanged", relocked(8));
    await until(() => view.state.readOnly);
    expect(document.querySelector(".src-bar")?.textContent).toBe(lock);
  });

  it("a_draft_survives_locking_rebuilding_and_unlocking", async () => {
    let answer = 0;
    const { w, view, sent } = await editor((input) =>
      ++answer === 1
        ? { ...refused(input, "The text changed where you typed"), resync: TEXT, drafts: [{ at: 8, text: " X", deleted: "" }] }
        : taken(input),
    );
    w.listen();
    view.dispatch({ changes: { from: 8, insert: " X" }, userEvent: "input.type" });
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    const apply = () =>
      [...document.querySelectorAll<HTMLButtonElement>(".cm-draft button")].find((b) => b.textContent === "Apply Again") as HTMLButtonElement;
    // Locked: the draft stays, still counts as input not taken, and cannot go out.
    lock = "Locked by the project settings";
    await emitCore("ModelChanged", relocked(7));
    await until(() => view.state.readOnly);
    expect(document.querySelectorAll(".cm-draft").length).toBe(1);
    expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
    expect(apply().disabled).toBe(true);
    // Rebuilt while locked (the core's editor ended): the draft comes along and still counts.
    editorId = 2;
    await emitCore("ModelChanged", { ...relocked(8), changed_docs: [3], texts: [3], documents_moved: [] });
    const tabId = w.active ?? "";
    await until(() => (w.sources.get(tabId) ?? view) !== view);
    const rebuilt = w.sources.get(tabId) as EditorView;
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    expect(rebuilt.state.readOnly).toBe(true);
    expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
    // Unlocked: applied again, it goes out.
    lock = null;
    await emitCore("ModelChanged", relocked(9));
    await until(() => !rebuilt.state.readOnly);
    expect(apply().disabled).toBe(false);
    apply().click();
    await until(() => sent.length === 2);
    expect(sent[1].edits).toEqual([{ from: 8, to: 8, text: " X" }]);
    await until(() => w.untakenPaths().length === 0);
    expect(w.notifications.balloons.map((b) => worded(b.text)).filter((t) => t.includes("Discarded"))).toEqual([]);
  });

  it("input_on_its_way_when_the_lock_comes_is_kept_as_a_draft", async () => {
    let release: () => void = () => undefined;
    const { w, view, sent } = await editor((input) =>
      lock === null
        ? taken(input)
        : new Promise((resolve) => {
            release = () => resolve({ ...refused(input, "The document is read-only"), resync: TEXT, drafts: [{ at: 8, text: " X", deleted: "" }] });
          }),
    );
    w.listen();
    lock = "The document is read-only";
    view.dispatch({ changes: { from: 8, insert: " X" }, userEvent: "input.type" });
    await until(() => sent.length === 1);
    // Nothing more can be typed, also before the answer.
    await emitCore("ModelChanged", relocked(7));
    await until(() => view.state.readOnly);
    release();
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    expect(view.state.doc.toString()).toBe(TEXT);
    expect(await w.saving.saveAll()).toBe(false);
    lock = null;
    await emitCore("ModelChanged", relocked(8));
    await until(() => !view.state.readOnly);
    ([...document.querySelectorAll(".cm-draft button")].find((b) => b.textContent === "Apply Again") as HTMLButtonElement).click();
    expect(await w.saving.saveAll()).toBe(true);
    expect(sent[1].edits).toEqual([{ from: 8, to: 8, text: " X" }]);
  });

  it("refused_input_becomes_a_draft_when_the_locked_editor_is_rebuilt", async () => {
    const { w, view } = await editor((input) => refused(input, "Unknown class"));
    w.listen();
    view.dispatch({ changes: { from: 8, insert: " X" }, userEvent: "input.type" });
    await until(() => untakenRanges(view.state).length === 1);
    lock = "The document is read-only";
    editorId = 2;
    await emitCore("ModelChanged", relocked(7));
    const tabId = w.active ?? "";
    await until(() => (w.sources.get(tabId) ?? view) !== view);
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    expect(document.querySelector(".cm-draft-label")?.textContent).toBe("Your Input: X");
    expect(w.sources.get(tabId)?.state.doc.toString()).toBe(TEXT);
    expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(w.notifications.balloons.map((b) => worded(b.text)).filter((t) => t.includes("Discarded"))).toEqual([]);
  });

  it("input_on_its_way_when_the_editor_is_rebuilt_becomes_a_draft", async () => {
    let fail: () => void = () => undefined;
    const { w, view, sent } = await editor(() => new Promise((_, reject) => (fail = () => reject(new Error("The source editor is closed")))));
    w.listen();
    view.dispatch({ changes: { from: 8, insert: " X" }, userEvent: "input.type" });
    await until(() => sent.length === 1);
    lock = "The document is read-only";
    editorId = 2;
    await emitCore("ModelChanged", relocked(7));
    await until(() => document.querySelectorAll(".cm-draft").length === 1);
    fail();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(document.querySelector(".cm-draft-label")?.textContent).toBe("Your Input: X");
    expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
    expect(w.notifications.balloons.map((b) => worded(b.text))).toEqual([]);
  });

  it("a_late_text_does_not_take_back_input_the_core_took_since", async () => {
    const { w, view, sent } = await editor(taken);
    w.listen();
    let answer: (opened: unknown) => void = () => undefined;
    openSource = () => new Promise((resolve) => (answer = resolve));
    await emitCore("ModelChanged", relocked(7));
    const older = { editor: editorId, view: source(3) };
    view.dispatch({ changes: { from: 8, insert: " X" }, userEvent: "input.type" });
    await until(() => sent.length === 1);
    await until(() => w.sourceInputs.get(w.active ?? "")?.hasPending() === false);
    answer(older);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(view.state.doc.toString()).toBe("Class: A X\n");
  });

  describe("built anew after a missed event", () => {
    /** Event 6 does not arrive: the window takes the state of the core again, and its page drops its views. */
    async function miss(w: Workspace, mounted: Record<string, unknown>) {
      streamAt = 5;
      await w.listen();
      streamAt = 7;
      await emit("core-event", { seq: 7, event: { type: "ProjectRenamed", payload: { name: "p" } } });
      await until(() => w.resyncs === 1);
      await unmountTest(mounted);
    }

    /** `miss`, and the page builds the editor of `tab` anew. */
    async function rebuild(w: Workspace, tab: Tab, mounted: Record<string, unknown>) {
      await miss(w, mounted);
      // Until its text is there, closing asks about what it held.
      expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
      expect(tab.untaken).toBe(true);
      mountTest(SourceEditor, { target: document.body, props: { ws: w, tab } });
      await until(() => w.sources.has(tab.id));
      return w.sources.get(tab.id) as EditorView;
    }
    const discarded = (w: Workspace) => w.notifications.balloons.map((b) => worded(b.text)).filter((t) => t.includes("Discarded"));

    it("drafts_come_along", async () => {
      const { w, tab, view, mounted } = await editor((input) => ({ ...refused(input, "The text changed where you typed"), resync: TEXT, drafts: [{ at: 8, text: "X", deleted: "" }] }));
      view.dispatch({ changes: { from: 8, insert: "X" } });
      await until(() => document.querySelectorAll(".cm-draft").length === 1);
      const next = await rebuild(w, tab, mounted);
      await until(() => document.querySelectorAll(".cm-draft").length === 1);
      expect(next.state.doc.toString()).toBe(TEXT);
      expect(document.querySelector(".cm-draft-label")?.textContent).toBe("Your Input: X");
      expect(w.untakenPaths()).toEqual(["/p/a.omn"]);
      expect(discarded(w)).toEqual([]);
      // The draft is the new editor's alone.
      next.dispatch({ effects: removeDraft.of(draftsOf(next.state)[0].id) });
      await until(() => w.untakenPaths().length === 0);
      expect(tab.untaken).toBe(false);
    });

    it("refused_input_becomes_a_draft", async () => {
      const { w, tab, view, sent, mounted } = await editor((input) => refused(input, "Unknown class"));
      view.dispatch({ changes: { from: 8, insert: " X" } });
      await until(() => untakenRanges(view.state).length === 1);
      await rebuild(w, tab, mounted);
      await until(() => document.querySelectorAll(".cm-draft").length === 1);
      expect(document.querySelector(".cm-draft-label")?.textContent).toBe("Your Input: X");
      expect(sent.length).toBe(1);
      expect(discarded(w)).toEqual([]);
    });

    it("input_the_core_took_meanwhile_is_no_draft", async () => {
      let typed = false;
      openSource = () => ({ editor: editorId, view: typed ? { ...source(3), text: "Class: A X\n", version: 6 } : source(3) });
      const { w, tab, view, sent, mounted } = await editor(() => new Promise(() => undefined));
      view.dispatch({ changes: { from: 8, insert: " X" } });
      await until(() => sent.length === 1);
      typed = true;
      const next = await rebuild(w, tab, mounted);
      expect(next.state.doc.toString()).toBe("Class: A X\n");
      expect(draftsOf(next.state)).toEqual([]);
      expect(w.untakenPaths()).toEqual([]);
      expect(tab.untaken).toBe(false);
    });

    it("a_tab_discarded_meanwhile_brings_nothing_back", async () => {
      const { w, tab, view, mounted } = await editor((input) => refused(input, "Unknown class"), true);
      view.dispatch({ changes: { from: 8, insert: " X" } });
      await until(() => untakenRanges(view.state).length === 1);
      await miss(w, mounted);
      w.closeTab(tab.id);
      await until(() => w.saving.dialog?.type === "closeUntaken");
      w.saving.answerCloseUntaken();
      await until(() => w.tabs.length === 0);
      expect(w.untakenPaths()).toEqual([]);
    });
  });

  it("a_late_answer_about_a_lock_does_not_undo_a_newer_one", async () => {
    const answers: ((view: unknown) => void)[] = [];
    const { w, view } = await editor(taken);
    w.listen();
    openSource = () => new Promise((resolve) => answers.push(resolve));
    await emitCore("ModelChanged", relocked(7));
    await emitCore("ModelChanged", relocked(8));
    await until(() => answers.length === 2);
    answers[1]({ editor: editorId, view: source(3) });
    answers[0]({ editor: editorId, view: { ...source(3), editable: false, reason: "The document is read-only" } });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(view.state.readOnly).toBe(false);
    expect(document.querySelector(".src-bar")).toBeNull();
  });
});

/** The event of the document 3 locked or unlocked in the settings at `revision`: its text stays. */
function relocked(revision: number) {
  return {
    revision, label: foreign("Settings"), changed_docs: [], changed_iris: [], headers: [], prefixes: [], texts: [], saved: [],
    current_ontology: false, current: null, documents_added: [], documents_removed: [], documents_moved: [3],
    undo_forgotten: [], axioms: { added: [], removed: [], replaced: [] }, rerender: true, input: null,
  };
}
