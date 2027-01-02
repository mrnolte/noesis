import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { EditorView } from "@codemirror/view";
import { undo } from "@codemirror/commands";
import * as edit from "../actions/edit";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { TextBlock } from "../api/bindings";
import { foreign, worded } from "../i18n/i18n.svelte";
import EditorArea from "../shell/EditorArea.svelte";
import { restoreTabs, windowPart } from "../shell/persist.svelte";
import { transferOf } from "../shell/transfer";
import { Workspace } from "../shell/workspace.svelte";
import { cleanUp, mountTest, noticeText, pressAt, stubRangeLayout, until, windowKeys } from "../../test/helpers";

// jsdom has no Web Animations; Svelte asks an element for its running ones when it goes.
if (typeof Element.prototype.getAnimations !== "function") Element.prototype.getAnimations = () => [];

afterEach(() => cleanUp());
beforeEach(() => {
  disk = undefined;
  answers = {};
  calls = [];
});

const FILES: Record<string, string> = { "notes.md": "# Notes\none\ntwo\n", "other.MD": "# Other\n", "plain.txt": "plain" };

/** What is on disk in place of `notes.md`; `null`: it is gone. */
let disk: { text: string; hash: string } | null | undefined;
/** Answers of a test to further commands. */
let answers: Record<string, (args: Record<string, string>) => unknown> = {};
/** The commands about rendering, in order. */
let calls: { cmd: string; view: string }[] = [];

/** A project with `FILES`, whose Markdown is one paragraph with the text asked about. */
function project(answer: (text: string) => unknown = (text) => [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text, bold: false, italic: false }] } satisfies TextBlock]) {
  mockIPC(
    (cmd, args) => {
      const { path, text } = args as { path: string; text: string };
      if (cmd.endsWith("markdown") || cmd === "markdown_file") calls.push({ cmd, view: (args as { view: string }).view });
      if (cmd in answers) return answers[cmd](args as Record<string, string>);
      if (cmd === "read_file") {
        if (path === "notes.md" && disk) return { path, ...disk };
        if (path === "notes.md" && disk === null) throw { code: "NotFound", message: foreign("gone"), rejection: null, field: null, unsaved: null };
        if (path in FILES) return { path, text: FILES[path], hash: `h:${path}` };
        throw { code: "NotFound", message: foreign("gone"), rejection: null, field: null, unsaved: null };
      }
      if (cmd === "markdown_file") return answer(text);
      if (cmd === "find_axioms") return [];
      return null;
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  const ws = new Workspace();
  ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
  return ws;
}

const shown = (selector: string) => {
  const element = document.querySelector<HTMLElement>(selector);
  return element !== null && element.closest("[hidden]") === null;
};
const views = () => ({ text: shown(".cm-editor"), rendered: shown(".page"), divider: shown('.file [role="separator"]') });
const choice = (label: string) => document.querySelector<HTMLButtonElement>(`[role="group"][aria-label="View"] button[aria-label="${label}"]`);
const editor = () => EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement)!;

async function openedFile(ws: Workspace, path: string) {
  await ws.openFile(path);
  flushSync();
  await until(() => document.querySelector(".cm-editor") !== null);
  return ws.tab(ws.active)!;
}

describe("the file of a tab", () => {
  it("markdown_files_switch_between_source_rendered_and_both", async () => {
    stubRangeLayout();
    const ws = project();
    windowKeys(ws);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    expect(views()).toEqual({ text: true, rendered: false, divider: false });
    choice("Rendered")!.click();
    await until(() => document.querySelector(".page .doc") !== null);
    expect(views()).toEqual({ text: false, rendered: true, divider: false });
    expect(document.querySelector(".page")?.textContent).toContain("one");
    choice("Source Text and Rendered")!.click();
    flushSync();
    expect(views()).toEqual({ text: true, rendered: true, divider: true });
    expect(choice("Source Text and Rendered")?.getAttribute("aria-pressed")).toBe("true");
    // The keys go between the text and the rendered view.
    const key = { key: "e", code: "KeyE", ctrlKey: true, altKey: true };
    pressAt(document.body, key);
    flushSync();
    expect(tab.fileView).toBe("rendered");
    pressAt(document.body, key);
    flushSync();
    expect(views()).toEqual({ text: true, rendered: false, divider: false });
    // A place in the text shows the text; beside the rendered view it shows already.
    ws.setFileView(tab, "rendered");
    await ws.openFile("notes.md", 2);
    flushSync();
    expect(tab.fileView).toBe("source");
    expect(editor().state.doc.lineAt(editor().state.selection.main.head).number).toBe(2);
    ws.setFileView(tab, "both");
    await ws.openFile("notes.md", 3);
    expect(tab.fileView).toBe("both");
  });

  it("switching_the_view_keeps_the_undo_steps_of_the_text", async () => {
    stubRangeLayout();
    const ws = project();
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    const view = editor();
    view.dispatch({ changes: { from: 0, insert: "typed " }, selection: { anchor: 2, head: 5 }, userEvent: "input.type" });
    for (const next of ["rendered", "both", "rendered", "source"] as const) {
      ws.setFileView(tab, next);
      flushSync();
      await tick();
      expect(editor(), next).toBe(view);
      expect(ws.texts.get("notes.md")?.text, next).toBe("typed # Notes\none\ntwo\n");
      expect(ws.tab(tab.id)?.dirty, next).toBe(true);
      if (next !== "source") await until(() => document.querySelector(".page")?.textContent?.includes("typed") === true);
    }
    expect(view.state.selection.main).toMatchObject({ anchor: 2, head: 5 });
    expect(undo(view)).toBe(true);
    expect(ws.texts.get("notes.md")?.text).toBe(FILES["notes.md"]);
  });

  it("undo_and_redo_in_the_rendered_view_only_change_the_file", async () => {
    stubRangeLayout();
    const ws = project();
    windowKeys(ws);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    editor().dispatch({ changes: { from: 0, insert: "typed " }, userEvent: "input.type" });
    ws.setFileView(tab, "rendered");
    flushSync();
    const at = choice("Rendered")!;
    at.focus();
    expect(edit.undo.enabled?.({ ws })).toBe(true);
    pressAt(at, { key: "z", code: "KeyZ", ctrlKey: true });
    expect(ws.texts.get("notes.md")?.text).toBe(FILES["notes.md"]);
    ws.undoState = { revision: 1, undo: foreign("Edit"), redo: null, undo_len: 1, redo_len: 0 };
    expect(edit.undo.enabled?.({ ws })).not.toBe(true);
    expect(edit.redo.enabled?.({ ws })).toBe(true);
    edit.redo.run?.({ ws });
    expect(ws.texts.get("notes.md")?.text).toBe("typed " + FILES["notes.md"]);
  });

  it("the_focus_goes_with_the_view", async () => {
    stubRangeLayout();
    const ws = project();
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    editor().focus();
    ws.setFileView(tab, "rendered");
    flushSync();
    await tick();
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Rendered");
    ws.setFileView(tab, "source");
    flushSync();
    await tick();
    expect(document.activeElement).toBe(editor().contentDOM);
    // On a button of the switch it stays there.
    choice("Rendered")!.focus();
    choice("Rendered")!.click();
    flushSync();
    await tick();
    expect(document.activeElement).toBe(choice("Rendered"));
  });

  it("only_markdown_files_have_a_switch", async () => {
    stubRangeLayout();
    const ws = project();
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const plain = await openedFile(ws, "plain.txt");
    expect(choice("Rendered")).toBeNull();
    ws.toggleMode();
    expect(plain).toMatchObject({ mode: "editor", fileView: "source" });
    ws.active = (await openedFile(ws, "other.MD")).id;
    flushSync();
    expect(choice("Rendered")).not.toBeNull();
  });

  it("the_view_of_a_file_goes_with_its_tab", async () => {
    const ws = project();
    await ws.openFile("notes.md");
    const tab = ws.tab(ws.active)!;
    ws.setFileView(tab, "both");
    // Another window, a copy beside it, a closed tab, the focus mode.
    expect(transferOf(tab, ws.session.fieldEdits).mode).toBe("both");
    const copy = ws.duplicateSplit(tab.id, "right")!;
    expect(ws.tab(copy)?.fileView).toBe("both");
    ws.closeTab(copy);
    ws.setFileView(tab, "rendered");
    ws.closeTab(tab.id);
    expect(ws.tab(ws.reopenClosed())?.fileView).toBe("rendered");
    ws.enterFocus();
    await until(() => ws.focusTab !== null);
    expect(ws.focusTab?.fileView).toBe("rendered");
    await ws.exitFocus();
    // The next start.
    const part = (await windowPart(ws, null))!;
    expect(part.tabs?.map((saved) => saved.mode)).toEqual(["rendered"]);
    const again = project();
    await restoreTabs(again, part);
    expect(again.tabs.map((it) => it.fileView)).toEqual(["rendered"]);
  });

  it.each([["editor"], ["source"], ["unknown"], [undefined]])("a_kept_file_tab_with_the_mode_%s_shows_its_text", async (mode) => {
    const ws = project();
    await ws.openFile("notes.md");
    const part = (await windowPart(ws, null))!;
    const again = project();
    await restoreTabs(again, { ...part, tabs: part.tabs!.map((tab) => ({ ...tab, mode: mode as string })) });
    expect(again.tabs.map(({ mode, fileView }) => [mode, fileView])).toEqual([["editor", "source"]]);
  });

  it("a_late_answer_does_not_show_an_older_text", async () => {
    stubRangeLayout();
    const waiting: ((blocks: TextBlock[]) => void)[] = [];
    const ws = project(() => new Promise((resolve) => waiting.push(resolve)));
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "both");
    await until(() => waiting.length === 1);
    ws.texts.edit("notes.md", "newer");
    await until(() => waiting.length === 2);
    const block = (text: string): TextBlock[] => [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text, bold: false, italic: false }] }];
    waiting[1](block("newer"));
    await until(() => document.querySelector(".page .doc")?.textContent === "newer");
    waiting[0](block("older"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(document.querySelector(".page .doc")?.textContent).toBe("newer");
  });

  const says = (text: string): TextBlock[] => [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text, bold: false, italic: false }] }];
  const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

  it("the_rendered_view_follows_unsaved_text", async () => {
    stubRangeLayout();
    const asked: string[] = [];
    let answer: (text: string) => unknown = says;
    const ws = project((text) => (asked.push(text), answer(text)));
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "both");
    await until(() => document.querySelector(".page .doc") !== null);
    const page = document.querySelector<HTMLElement>(".page")!;
    page.scrollTop = 40;
    // What is typed in one go is asked about once, and the old state stays until the new one is there.
    let done = (_: TextBlock[]) => {};
    answer = () => new Promise<TextBlock[]>((resolve) => (done = resolve));
    for (const text of ["n", "ne", "new"]) ws.texts.edit("notes.md", text);
    await until(() => asked.length === 2);
    expect(asked[1]).toBe("new");
    expect(page.textContent).toContain("one");
    done(says("new"));
    await until(() => page.textContent === "new");
    expect(document.querySelector(".page")).toBe(page);
    expect(page.scrollTop).toBe(40);
    expect(ws.tab(tab.id)?.dirty).toBe(true);
  });

  it("a_file_without_text_says_so", async () => {
    stubRangeLayout();
    const ws = project(() => []);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    ws.setFileView(await openedFile(ws, "notes.md"), "rendered");
    await until(() => document.querySelector(".page")?.textContent === "No Text to Show");
  });

  it("a_document_too_large_to_render_offers_its_source_in_place_of_the_old_view", async () => {
    stubRangeLayout();
    const ws = project((text) => {
      if (text === "large") throw { code: "Internal", message: { id: "error-markdown-too-large", args: {} }, rejection: null, field: null, unsaved: null };
      return says(text);
    });
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "rendered");
    await until(() => shown(".page .doc"));
    ws.texts.edit("notes.md", "large");
    ws.pendingAnchor = { tab: tab.id, path: "notes.md", anchor: "missing" };
    await until(() => shown(".file .note"));
    expect(ws.pendingAnchor).toBeNull();
    expect(shown(".page .doc")).toBe(false);
    const source = document.querySelector<HTMLButtonElement>(".file .note button")!;
    expect(source.textContent).toBe("Source Text");
    source.focus();
    source.click();
    await until(() => document.activeElement === editor().contentDOM);
    expect(tab.fileView).toBe("source");
    expect(editor().state.doc.toString()).toBe("large");
  });

  it("stepping_to_a_problem_reveals_its_source_from_the_rendered_view", async () => {
    stubRangeLayout();
    const ws = project();
    answers.text_problems = () => ({
      hash: "h:notes.md", revision: 1, partial: false,
      problems: [8, 12].map((from) => ({ id: String(from), rule: "rule", severity: "Error", line: 2, range: { from, to: from + 3 } })),
    });
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    await until(() => !!document.querySelector("[data-problems]"));
    for (const forward of [true, false]) {
      ws.setFileView(tab, "rendered");
      await tick();
      ws.stepProblem(forward);
      await tick();
      expect(tab.fileView).toBe("source");
      const { from, to } = editor().state.selection.main;
      expect(editor().state.sliceDoc(from, to)).toBe(forward ? "one" : "two");
      expect(document.activeElement).toBe(editor().contentDOM);
    }
    ws.setFileView(tab, "both");
    await tick();
    ws.stepProblem(true);
    expect(tab.fileView).toBe("both");
    ws.texts.edit("notes.md", "changed");
    await until(() => !document.querySelector("[data-problems]"));
    ws.setFileView(tab, "rendered");
    await tick();
    ws.stepProblem(true);
    expect(tab.fileView).toBe("rendered");
  });

  it("a_cancelled_rendering_leaves_the_source_usable", async () => {
    stubRangeLayout();
    let cancelled = true;
    const ws = project((text) => {
      if (cancelled) throw { code: "Cancelled", message: foreign("cancelled"), rejection: null, field: null, unsaved: null };
      return says(text);
    });
    mountTest(EditorArea, { target: document.body, props: { ws } });
    ws.setFileView(await openedFile(ws, "notes.md"), "both");
    await until(() => document.querySelector('.file .note') !== null);
    const note = document.querySelector<HTMLElement>('.file .note')!;
    expect(note.textContent).toContain("Rendering Cancelled");
    editor().dispatch({ changes: { from: 0, insert: "x" }, userEvent: "input.type" });
    expect(ws.texts.get("notes.md")?.text).toBe(`x${FILES["notes.md"]}`);
    cancelled = false;
    const retry = note.querySelector("button")!;
    expect(retry.textContent).toBe("Retry");
    retry.focus();
    retry.click();
    await until(() => document.querySelector(".page .doc") !== null);
    expect(document.querySelector('.file .note')).toBeNull();
    expect(document.activeElement).toBe(document.querySelector(".page"));
  });

  it("a_rendering_nobody_waits_for_is_cancelled", async () => {
    stubRangeLayout();
    const ws = project(() => new Promise(() => {}));
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "rendered");
    await until(() => calls.some((it) => it.cmd === "markdown_file"));
    expect(calls.some((it) => it.cmd === "cancel_markdown")).toBe(false);
    ws.setFileView(tab, "source");
    await until(() => calls.some((it) => it.cmd === "cancel_markdown"));
    const view = (cmd: string) => calls.find((it) => it.cmd === cmd)?.view;
    expect(view("cancel_markdown")).toBe(view("markdown_file"));
  });

  it("a_conflict_shows_in_the_rendered_view", async () => {
    stubRangeLayout();
    const ws = project(says);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "rendered");
    ws.texts.edit("notes.md", "mine");
    await until(() => document.querySelector(".page")?.textContent === "mine");
    disk = { text: "theirs", hash: "h:theirs" };
    await ws.texts.filesChanged([""]);
    expect(await ws.texts.save("notes.md")).toBe(false);
    expect(ws.saving.dialog).toMatchObject({ type: "textConflict", path: "notes.md" });
    expect(document.querySelector(".page")?.textContent).toBe("mine");
    await ws.texts.reload("notes.md");
    await until(() => document.querySelector(".page")?.textContent === "theirs");
  });

  it("the_text_of_a_deleted_file_stays_rendered", async () => {
    stubRangeLayout();
    const ws = project(says);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "rendered");
    ws.texts.edit("notes.md", "mine");
    await until(() => document.querySelector(".page")?.textContent === "mine");
    disk = null;
    await ws.texts.filesChanged([""]);
    expect(ws.texts.get("notes.md")?.gone).toBe(true);
    expect(ws.tab(tab.id)?.dirty).toBe(true);
    await pause(20);
    expect(document.querySelector(".page")?.textContent).toBe("mine");
  });

  it("a_closed_project_takes_no_late_answer", async () => {
    stubRangeLayout();
    const waiting: ((blocks: TextBlock[]) => void)[] = [];
    const ws = project(() => new Promise((resolve) => waiting.push(resolve)));
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "rendered");
    await until(() => waiting.length === 1);
    ws.closeTab(tab.id);
    flushSync();
    expect(calls.some((it) => it.cmd === "cancel_markdown")).toBe(true);
    waiting[0](says("late"));
    await pause(20);
    expect(document.body.textContent).not.toContain("late");
  });

  /** `notes.md` rendered with one link to `href`, which the core says leads to `target`. */
  async function linked(href: string, target: unknown) {
    stubRangeLayout();
    const opened: unknown[] = [];
    const ws = project((text) => [
      { type: "Heading", gap: 0, level: 1, anchor: "part", runs: [{ type: "Text", text, bold: false, italic: false }] },
      { type: "Paragraph", gap: 0, runs: [{ type: "Link", text: "go", href }] },
    ]);
    answers = {
      markdown_link: (args) => {
        expect(args).toEqual({ path: "notes.md", href });
        if (target instanceof Error) throw { code: "NotFound", message: foreign(target.message), rejection: null, field: null, unsaved: null };
        return target;
      },
      file_target: ({ path }) => ({ type: "Text", path }),
      open_link: (args) => (opened.push(args.href), null),
    };
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "rendered");
    await until(() => document.querySelector('.page [role="link"]') !== null);
    const seen: (string | undefined)[] = [];
    Element.prototype.scrollIntoView = function (this: HTMLElement) {
      seen.push(this.dataset.anchor);
    };
    document.querySelector<HTMLElement>('.page [role="link"]')!.click();
    return { ws, tab, opened, seen };
  }

  it("a_section_link_waits_for_the_latest_text_and_forgets_superseded_destinations", async () => {
    stubRangeLayout();
    const link = { type: "Paragraph", gap: 0, runs: [{ type: "Link", text: "go", href: "#new" }] };
    const waiting: ((value: unknown[]) => void)[] = [];
    const ws = project((text) => text === FILES["notes.md"] ? [link] : new Promise((resolve) => waiting.push(resolve)));
    answers.markdown_link = () => ({ type: "Section", anchor: "new" });
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await openedFile(ws, "notes.md");
    ws.setFileView(tab, "both");
    const click = () => document.querySelector<HTMLElement>('.page [role="link"]')!.click();
    await until(() => shown('.page [role="link"]'));
    ws.texts.edit("notes.md", "first");
    click();
    await until(() => waiting.length === 1);
    expect(ws.notice).toBeNull();
    ws.texts.edit("notes.md", "second");
    waiting[0]([]);
    await until(() => waiting.length === 2);
    expect(ws.pendingAnchor?.anchor).toBe("new");
    const heading = { type: "Heading", gap: 0, level: 1, anchor: "new", runs: [] };
    Element.prototype.scrollIntoView = () => {};
    waiting[1]([heading, link]);
    await until(() => document.activeElement?.getAttribute("data-anchor") === "new");
    expect(ws.pendingAnchor).toBeNull();
    ws.texts.edit("notes.md", "third");
    click();
    await until(() => waiting.length === 3);
    ws.setFileView(tab, "source");
    expect(ws.pendingAnchor).toBeNull();
    waiting[2]([]);
    ws.setFileView(tab, "rendered");
    await until(() => waiting.length === 4);
    waiting[3]([]);
    await until(() => document.querySelector(".page .none") !== null);
    expect(ws.notice).toBeNull();
    ws.pendingAnchor = { tab: tab.id, path: "notes.md", anchor: "missing" };
    await until(() => ws.pendingAnchor === null);
    expect(noticeText(ws)).toContain("No Heading");
  });

  it("a_link_opens_a_file_a_heading_or_the_browser", async () => {
    const file = await linked("other.MD", { type: "File", path: "other.MD", anchor: null });
    await until(() => file.ws.tab(file.ws.active)?.target.type === "file" && file.ws.tab(file.ws.active)?.id !== file.tab.id);
    expect(file.ws.tab(file.ws.active)).toMatchObject({ target: { path: "other.MD" }, fileView: "source" });
    await cleanUp();
    const place = await linked("other.MD#part", { type: "File", path: "other.MD", anchor: "part" });
    await until(() => place.seen.length === 1);
    expect(place.ws.tab(place.ws.active)).toMatchObject({ target: { path: "other.MD" }, fileView: "rendered" });
    await cleanUp();
    const section = await linked("#part", { type: "Section", anchor: "part" });
    await until(() => section.seen.length === 1);
    expect(section.ws.active).toBe(section.tab.id);
    await cleanUp();
    const web = await linked("https://e.org", { type: "Web", href: "https://e.org" });
    await until(() => web.opened.length === 1);
    expect(web.opened).toEqual(["https://e.org"]);
  });

  it("a_link_that_leads_nowhere_says_why", async () => {
    const file = await linked("gone.md", new Error("gone.md does not exist"));
    await until(() => file.ws.notifications.list.length === 1);
    expect(worded(file.ws.notifications.list[0].text)).toBe("gone.md does not exist");
    expect(file.ws.tabs.length).toBe(1);
    await cleanUp();
    const section = await linked("#no", { type: "Section", anchor: "no" });
    await until(() => section.ws.notice !== null);
    expect(noticeText(section.ws)).toContain("No Heading “no” in notes.md");
  });
});
