import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, tick } from "svelte";
import { EditorView } from "@codemirror/view";
import { undo } from "@codemirror/commands";
import { afterEach, describe, expect, it } from "vitest";
import type { TextBlock } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import EditorArea from "../shell/EditorArea.svelte";
import { restoreTabs, windowPart } from "../shell/persist.svelte";
import { transferOf } from "../shell/transfer";
import { Workspace } from "../shell/workspace.svelte";
import { cleanUp, mountTest, pressAt, stubRangeLayout, until, windowKeys } from "../../test/helpers";

// jsdom has no Web Animations; Svelte asks an element for its running ones when it goes.
if (typeof Element.prototype.getAnimations !== "function") Element.prototype.getAnimations = () => [];

afterEach(() => cleanUp());

const FILES: Record<string, string> = { "notes.md": "# Notes\none\ntwo\n", "other.MD": "# Other\n", "plain.txt": "plain" };

/** A project with `FILES`, whose Markdown is one paragraph with the text asked about. */
function project(answer: (text: string) => unknown = (text) => [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text, bold: false, italic: false }] } satisfies TextBlock]) {
  mockIPC(
    (cmd, args) => {
      const { path, text } = args as { path: string; text: string };
      if (cmd === "read_file") {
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

async function opened(ws: Workspace, path: string) {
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
    const tab = await opened(ws, "notes.md");
    expect(views()).toEqual({ text: true, rendered: false, divider: false });
    choice("Rendered")!.click();
    await until(() => document.querySelector(".page .rt") !== null);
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
    const tab = await opened(ws, "notes.md");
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

  it("the_focus_goes_with_the_view", async () => {
    stubRangeLayout();
    const ws = project();
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await opened(ws, "notes.md");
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
    const plain = await opened(ws, "plain.txt");
    expect(choice("Rendered")).toBeNull();
    ws.toggleMode();
    expect(plain).toMatchObject({ mode: "editor", fileView: "source" });
    ws.active = (await opened(ws, "other.MD")).id;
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
    const answers: ((blocks: TextBlock[]) => void)[] = [];
    const ws = project(() => new Promise((resolve) => answers.push(resolve)));
    mountTest(EditorArea, { target: document.body, props: { ws } });
    const tab = await opened(ws, "notes.md");
    ws.setFileView(tab, "both");
    await until(() => answers.length === 1);
    ws.texts.edit("notes.md", "newer");
    await until(() => answers.length === 2);
    const block = (text: string): TextBlock[] => [{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text, bold: false, italic: false }] }];
    answers[1](block("newer"));
    await until(() => document.querySelector(".page .rt")?.textContent === "newer");
    answers[0](block("older"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(document.querySelector(".page .rt")?.textContent).toBe("newer");
  });
});
