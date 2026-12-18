import { flushSync } from "svelte";
import { EditorView } from "@codemirror/view";
import { undo } from "@codemirror/commands";
import { afterEach, describe, expect, it } from "vitest";
import TextEditor from "./TextEditor.svelte";
import type { Tab, Workspace } from "../shell/workspace.svelte";
import { cleanUp, mountTest, until } from "../../test/helpers";
import { reactive } from "../../test/state.svelte";

afterEach(() => cleanUp());

/** A workspace whose files arrive when the test lets them. */
function workspace() {
  const texts: Record<string, string> = {};
  const waiting: Record<string, (ok: boolean) => void> = {};
  const ws = {
    texts: {
      open: (path: string) => new Promise<boolean>((resolve) => (waiting[path] = resolve)),
      get: (path: string) => (path in texts ? { text: texts[path] } : undefined),
      edit: () => undefined,
    },
    keepOpen: () => undefined,
  } as unknown as Workspace;
  const arrive = (path: string, text: string) => {
    texts[path] = text;
    waiting[path]?.(true);
  };
  return { ws, arrive, waiting };
}

describe("text editor", () => {
  it("crlf_text_file_keeps_its_line_breaks", async () => {
    const { ws, arrive } = workspace();
    const edited: string[] = [];
    (ws.texts as { edit: (path: string, text: string) => void }).edit = (_path, text) => edited.push(text);
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    // Mixed: the first line break is CRLF, so new lines take it; the lone LF stays.
    arrive("a.txt", "a\r\nb\nc");
    await until(() => target.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: view.state.doc.length, insert: "\nd" }, userEvent: "input" });
    view.dispatch({ changes: { from: 0, to: 1, insert: "A" }, userEvent: "input" });
    expect(edited).toEqual(["a\r\nb\nc\r\nd", "A\r\nb\nc\r\nd"]);
  });

  it.fails("undo_restores_the_original_break_in_a_mixed_file", async () => {
    const { ws, arrive } = workspace();
    const edited: string[] = [];
    (ws.texts as { edit: (path: string, text: string) => void }).edit = (_path, text) => edited.push(text);
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    mountTest(TextEditor, { target: document.body, props: { ws, tab } });
    flushSync();
    const original = "a\r\nb\nc";
    arrive("a.txt", original);
    await until(() => document.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 3, to: 4, insert: "" }, userEvent: "delete" });
    expect(edited.at(-1)).toBe("a\r\nbc");
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe("a\nb\nc");
    expect(edited.at(-1)).toBe(original);
  });

  it("crlf_text_from_the_buffer_keeps_typing_in_place", async () => {
    const texts = reactive<Record<string, string>>({});
    const edited: string[] = [];
    const ws = {
      texts: {
        open: async (path: string) => path in texts,
        get: (path: string) => (path in texts ? { text: texts[path] } : undefined),
        edit: (_path: string, text: string) => edited.push(text),
      },
      keepOpen: () => undefined,
    } as unknown as Workspace;
    texts["a.txt"] = "a\r\nb";
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    await until(() => target.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    // Another tab or the disk changes the text; then typing here goes onto that text.
    texts["a.txt"] = "a\r\nb\r\nc";
    flushSync();
    expect(view.state.doc.toString()).toBe("a\nb\nc");
    view.dispatch({ changes: { from: 5, insert: "d" }, userEvent: "input" });
    expect(edited).toEqual(["a\r\nb\r\ncd"]);
  });

  it("a_buffer_update_right_after_a_join_wins", async () => {
    const texts = reactive<Record<string, string>>({});
    const ws = {
      texts: {
        open: async (path: string) => path in texts,
        get: (path: string) => (path in texts ? { text: texts[path] } : undefined),
        edit: (path: string, text: string) => (texts[path] = text),
      },
      keepOpen: () => undefined,
    } as unknown as Workspace;
    texts["a.txt"] = "a\rx\nb";
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    await until(() => target.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 2, to: 3, insert: "" }, userEvent: "delete" });
    // In the same tick another tab of the file replaces the text.
    texts["a.txt"] = "Q\r\nR";
    flushSync();
    await Promise.resolve();
    expect(view.state.doc.toString()).toBe("Q\nR");
  });

  it("joined_line_breaks_show_as_one_in_the_text_tab", async () => {
    const { ws, arrive } = workspace();
    const edited: string[] = [];
    (ws.texts as { edit: (path: string, text: string) => void }).edit = (_path, text) => edited.push(text);
    const tab = reactive({ id: "t", target: { type: "file", path: "a.txt" }, preview: false }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    arrive("a.txt", "a\rx\nb");
    await until(() => target.querySelector(".cm-editor") !== null);
    const view = EditorView.findFromDOM(target.querySelector(".cm-editor") as HTMLElement);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 2, to: 3, insert: "" }, userEvent: "delete" });
    await until(() => view.state.doc.lines === 2);
    expect(edited).toEqual(["a\r\nb"]);
    view.dispatch({ changes: { from: view.state.doc.length, insert: "c" }, userEvent: "input" });
    expect(edited[1]).toBe("a\r\nbc");
  });

  it("text_tab_shows_the_file_it_points_to_after_a_retarget_while_loading", async () => {
    const { ws, arrive, waiting } = workspace();
    const tab = reactive({ id: "preview", target: { type: "file", path: "a.md" }, preview: true }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    // The preview tab shows another file before the first one is there.
    (tab as { target: unknown }).target = { type: "file", path: "README.md" };
    flushSync();
    arrive("a.md", "a");
    await until(() => "README.md" in waiting);
    arrive("README.md", "# acme-mfg");
    await until(() => target.querySelector(".cm-content")?.textContent === "# acme-mfg");
    expect(target.querySelector(".wait")).toBeNull();
  });

  it("a_shown_text_and_then_a_file_that_cannot_open_ask_once_each", async () => {
    const { ws, arrive, waiting } = workspace();
    let asked = 0;
    const open = ws.texts.open;
    (ws.texts as { open: (path: string) => Promise<boolean> }).open = (path) => (asked++, open(path));
    const tab = reactive({ id: "preview", target: { type: "file", path: "a.md" }, preview: true }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    arrive("a.md", "a");
    await until(() => target.querySelector(".cm-content")?.textContent === "a");
    (tab as { target: unknown }).target = { type: "file", path: "b.bin" };
    flushSync();
    await until(() => "b.bin" in waiting);
    waiting["b.bin"](false);
    await until(() => target.querySelector('[role="alert"]') !== null);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(asked).toBe(2);
  });

  it("a_text_tab_that_could_not_load_tries_again_when_pointed_at_the_same_file", async () => {
    const { ws, arrive, waiting } = workspace();
    const tab = reactive({ id: "preview", target: { type: "file", path: "a.md" }, preview: true }) as unknown as Tab;
    const target = document.createElement("div");
    document.body.append(target);
    mountTest(TextEditor, { target, props: { ws, tab } });
    flushSync();
    // The first read fails (the file was not there yet).
    waiting["a.md"](false);
    await until(() => target.querySelector('[role="alert"]') !== null);
    delete waiting["a.md"];
    // Chosen again: the same file, now there.
    (tab as { target: unknown }).target = { type: "file", path: "a.md" };
    flushSync();
    await until(() => "a.md" in waiting);
    arrive("a.md", "now");
    await until(() => target.querySelector(".cm-content")?.textContent === "now");
    expect(target.querySelector('[role="alert"]')).toBeNull();
  });
});
