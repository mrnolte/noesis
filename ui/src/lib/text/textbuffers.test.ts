import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import EditorArea from "../shell/EditorArea.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { folderOf } from "./textbuffers.svelte";
import { cleanUp, mountTest, until } from "../../test/helpers";


// jsdom has no Web Animations; Svelte asks an element for its running ones when it goes.
if (typeof Element.prototype.getAnimations !== "function") Element.prototype.getAnimations = () => [];

afterEach(() => cleanUp());

/** Files on a pretend disk, with a hash per version, and what the UI asked of the core. */
class Disk {
  files = new Map<string, string>();
  writes: { path: string; text: string; expected: string | null }[] = [];
  unsavedText: string[][] = [];
  settled: unknown[] = [];

  /** The version of `path` as the core gives it. */
  version(path: string): { hash: string | null } {
    return { hash: this.files.has(path) ? this.hash(path) : null };
  }

  hash(path: string): string {
    return `h:${this.files.get(path)}`;
  }

  mock() {
    mockIPC(
      (cmd, args) => {
        const a = args as { path: string; text: string; expected: { hash: string | null }; files: string[] };
        switch (cmd) {
          case "read_file": {
            const text = this.files.get(a.path);
            if (text === undefined) throw { code: "NotFound", message: "gone", rejection: null, field: null, unsaved: null };
            return { path: a.path, text, hash: this.hash(a.path) };
          }
          case "write_file": {
            if (a.expected.hash !== this.version(a.path).hash) {
              throw { code: "Conflict", message: "changed", rejection: null, field: null, unsaved: null, disk: this.version(a.path) };
            }
            this.writes.push({ path: a.path, text: a.text, expected: a.expected.hash });
            this.files.set(a.path, a.text);
            return this.hash(a.path);
          }
          case "answer_settle":
            this.settled.push(args);
            return null;
          case "set_unsaved_text":
            this.unsavedText.push(a.files);
            return null;
          case "save_all":
            return { saved: [], failed: [] };
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
  }
}

function workspace(disk: Disk): Workspace {
  disk.mock();
  const ws = new Workspace();
  ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
  return ws;
}

/** The CodeMirror editors of the text tabs, as they show. */
function editors(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>(".cm-content")];
}

describe("text tab", () => {
  it("settling_distinguishes_edits_to_the_same_unsaved_text", async () => {
    const disk = new Disk();
    disk.files.set("notes.md", "one");
    const ws = workspace(disk);
    await ws.openFile("notes.md");
    ws.texts.edit("notes.md", "two");
    await ws.saving.settleRequested(1);
    await ws.saving.settleRequested(2);
    ws.texts.edit("notes.md", "three");
    await ws.saving.settleRequested(3);
    const versions = disk.settled.map((reply) => (reply as { versions: number[][] }).versions);
    expect(versions[1]).toEqual(versions[0]);
    expect(versions[2]).not.toEqual(versions[0]);
  });

  it("back_from_a_missing_file_in_the_focus_mode_the_text_takes_edits", async () => {
    const disk = new Disk();
    disk.files.set("a.md", "first");
    disk.files.set("b.md", "second");
    const ws = workspace(disk);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    ws.enterFocus();
    const editor = () => {
      const content = editors()[0];
      return content ? EditorView.findFromDOM(content) : null;
    };
    const shows = (text: string) => until(() => editor()?.state.doc.toString() === text);
    await ws.openFile("a.md");
    await shows("first");
    await ws.openFile("b.md");
    await shows("second");
    disk.files.delete("a.md");
    ws.focusGoBack();
    await until(() => document.querySelector('[role="alert"]') !== null);
    // Still the text of the other file, whose buffer went: nothing typed here could be saved.
    editor()?.dispatch({ changes: { from: 0, insert: "lost " } });
    expect(editor()?.state.doc.toString()).toBe("second");
    ws.focusGoForward();
    await until(() => ws.texts.get("b.md") !== undefined);
    await shows("second");
    editor()?.dispatch({ changes: { from: 0, insert: "my " } });
    expect(ws.texts.unsaved()).toEqual(["b.md"]);
    expect(await ws.saving.saveAll()).toBe(true);
    expect(disk.files.get("b.md")).toBe("my second");
  });

  it("undo_during_a_write_keeps_the_last_tab_and_transfers_the_confirmed_base", async () => {
    const ws = workspace(new Disk());
    let finish!: (hash: string) => void;
    const writing = new Promise<string>((resolve) => { finish = resolve; });
    mockIPC((cmd) => cmd === "write_file" ? writing : null);
    ws.texts.seed("a", { text: "one", saved: "zero", hash: "h0" });
    ws.openTab({ type: "file", path: "a" });
    const tab = ws.tab(ws.active)!;
    const saved = ws.texts.save("a");
    ws.texts.edit("a", "zero");
    ws.closeTab(tab.id);
    expect(ws.saving.dialog?.type).toBe("closeText");
    ws.saving.dismiss();
    const send = vi.fn().mockResolvedValue(null);
    const moving = ws.transfer(tab, send);
    expect(send).not.toHaveBeenCalled();
    finish("h1");
    await saved;
    expect(await moving).toBe(false);
    expect(send).toHaveBeenCalledWith(expect.objectContaining({
      unsaved: { text: "zero", saved: "one", hash: "h1" },
    }));
  });

  it("text_tab_dirty_save_and_close_asks", async () => {
    const disk = new Disk();
    disk.files.set("docs/notes.md", "one");
    const ws = workspace(disk);
    await ws.openFile("docs/notes.md");
    const id = ws.active ?? "";
    expect(ws.tab(id)?.title).toBe("notes.md");
    expect(ws.tab(id)?.dirty).toBe(false);
    // Typed: the dot, and the app knows that closing must ask, and about which file.
    ws.texts.edit("docs/notes.md", "two");
    expect(ws.tab(id)?.dirty).toBe(true);
    await vi.waitFor(() => expect(disk.unsavedText).toEqual([["docs/notes.md"]]));
    expect(ws.saving.dialog).toBeNull();
    // Closing its last tab asks; Cancel keeps it.
    ws.closeTab(id);
    expect(ws.saving.dialog).toMatchObject({ type: "closeText", path: "docs/notes.md" });
    expect(ws.tab(id)).toBeDefined();
    ws.saving.dismiss();
    expect(ws.tab(id)).toBeDefined();
    // Save All saves it with the hash it was read with; the dot goes.
    expect(await ws.saving.saveAll()).toBe(true);
    expect(disk.writes).toEqual([{ path: "docs/notes.md", text: "two", expected: "h:one" }]);
    expect(ws.tab(id)?.dirty).toBe(false);
    await vi.waitFor(() => expect(disk.unsavedText).toEqual([["docs/notes.md"], []]));
    // Changed on disk meanwhile, and typed again: saving asks „Overwrite“ or „Reload“.
    disk.files.set("docs/notes.md", "theirs");
    ws.texts.edit("docs/notes.md", "three");
    expect(await ws.texts.save("docs/notes.md")).toBe(false);
    expect(ws.saving.dialog).toMatchObject({ type: "textConflict", path: "docs/notes.md", disk: { hash: "h:theirs" } });
    // Changed once more while the question shows: „Overwrite“ was for the version before, so it asks again.
    disk.files.set("docs/notes.md", "theirs, again");
    await ws.saving.overwrite("docs/notes.md", { hash: "h:theirs" });
    expect(disk.files.get("docs/notes.md")).toBe("theirs, again");
    expect(ws.saving.dialog).toMatchObject({ type: "textConflict", disk: { hash: "h:theirs, again" } });
    await ws.saving.overwrite("docs/notes.md", { hash: "h:theirs, again" });
    expect(disk.files.get("docs/notes.md")).toBe("three");
    expect(disk.writes.at(-1)?.expected).toBe("h:theirs, again");
    // Closing with changes, „Don't Save“: it closes, the text goes; nothing is written.
    ws.texts.edit("docs/notes.md", "four");
    ws.closeTab(id);
    await ws.saving.answerCloseText(false);
    expect(ws.tab(id)).toBeUndefined();
    expect(ws.texts.get("docs/notes.md")).toBeUndefined();
    expect(disk.files.get("docs/notes.md")).toBe("three");
    // The window's question before closing names the text files too.
    await ws.openFile("docs/notes.md");
    ws.texts.edit("docs/notes.md", "five");
    ws.saving.closeRequested({ attempt: 1, unsaved: [], texts: ["other.md"], ask: true });
    expect(ws.saving.dialog).toMatchObject({ type: "unsaved", attempt: 1, docs: [], files: ["docs/notes.md", "other.md"] });
  });

  it("text_tabs_of_same_file_share_buffer", async () => {
    const disk = new Disk();
    disk.files.set("a.txt", "hello");
    const ws = workspace(disk);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    await ws.openFile("a.txt");
    const first = ws.active ?? "";
    // A second tab of the file beside it: the same text.
    const second = ws.duplicateSplit(first, "right") ?? "";
    flushSync();
    await until(() => editors().length === 2);
    expect(editors().map((e) => e.textContent)).toEqual(["hello", "hello"]);
    // Typed in the buffer (as one editor does): both editors show it, both tabs have the dot.
    ws.texts.edit("a.txt", "hello world");
    await until(() => editors().every((e) => e.textContent === "hello world"));
    expect([ws.tab(first)?.dirty, ws.tab(second)?.dirty]).toEqual([true, true]);
    // Closing one of them does not ask: the other still shows the text.
    ws.closeTab(second);
    expect(ws.saving.dialog).toBeNull();
    expect(ws.texts.get("a.txt")?.text).toBe("hello world");
    // A text tab has no switch to the source view.
    expect(document.querySelector('[aria-label="Source Text"]')).toBeNull();
    ws.toggleMode();
    expect(ws.tab(first)?.mode).toBe("editor");
    // Moved to another window, it takes its unsaved text along.
    const tab = ws.tab(first);
    if (!tab) throw new Error("no tab");
    const send = vi.fn(async () => { throw new Error("Window unavailable"); });
    await ws.transfer(tab, send);
    expect(send).toHaveBeenCalledWith(expect.objectContaining({
      target: { type: "File", path: "a.txt" },
      mode: "editor",
      unsaved: { text: "hello world", saved: "hello", hash: "h:hello" },
    }));
  });

  it.each([
    ["a\nb", "a!\nb\nc"],
    ["a\nb\n", "a!\nb\nc\n"],
    ["a\r\nb", "a!\r\nb\r\nc"],
    ["a\r\nb\r\n", "a!\r\nb\r\nc\r\n"],
    ["a\rb\r", "a!\rb\rc\r"],
    // Mixed: new lines take the first line break, the others stay.
    ["a\r\nb\nd", "a!\r\nb\r\nc\nd"],
    ["a\nb\r\nd\r\n", "a!\nb\nc\r\nd\r\n"],
  ])("typing_and_saving_keeps_the_line_breaks_of_%j", async (before, after) => {
    const disk = new Disk();
    disk.files.set("a.txt", before);
    const ws = workspace(disk);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    await ws.openFile("a.txt");
    flushSync();
    await until(() => editors().length === 1);
    const view = EditorView.findFromDOM(editors()[0]);
    if (!view) throw new Error("no editor");
    view.dispatch({ changes: { from: 1, insert: "!" }, userEvent: "input.type" });
    view.dispatch({ changes: { from: 4, insert: "\nc" }, userEvent: "input.type" });
    expect(await ws.saving.saveAll()).toBe(true);
    expect(disk.files.get("a.txt")).toBe(after);
  });

  it("text_tab_reloads_when_unchanged_on_disk", async () => {
    const disk = new Disk();
    disk.files.set("docs/n.md", "one");
    disk.files.set("docs/m.md", "mine");
    disk.files.set("far.md", "far");
    const ws = workspace(disk);
    await ws.openFile("docs/n.md");
    await ws.openFile("docs/m.md");
    ws.texts.edit("docs/m.md", "mine, changed");
    // Both change on disk: the one without changes of its own takes it silently; the other keeps its text and
    // asks when saved.
    disk.files.set("docs/n.md", "two");
    disk.files.set("docs/m.md", "theirs");
    ws.filesChanged(["docs"]);
    await until(() => ws.texts.get("docs/n.md")?.text === "two");
    expect(ws.texts.get("docs/n.md")?.dirty).toBe(false);
    expect(ws.texts.get("docs/m.md")?.text).toBe("mine, changed");
    expect(ws.texts.get("docs/m.md")?.external).toEqual({ hash: "h:theirs" });
    expect(ws.saving.dialog).toBeNull();
    // Back as it was read: no conflict is left; changed again, there is one.
    disk.files.set("docs/m.md", "mine");
    ws.filesChanged(["docs"]);
    await until(() => ws.texts.get("docs/m.md")?.external === null);
    disk.files.set("docs/m.md", "theirs");
    ws.filesChanged(["docs"]);
    await until(() => ws.texts.get("docs/m.md")?.external !== null);
    // „Reload“ takes the text on disk.
    await ws.saving.reloadText("docs/m.md");
    expect(ws.texts.get("docs/m.md")?.text).toBe("theirs");
    expect(ws.texts.get("docs/m.md")?.dirty).toBe(false);
    // Deleted: the tab stays; saving writes it anew without asking.
    disk.files.delete("docs/n.md");
    ws.filesChanged(["docs"]);
    await until(() => ws.texts.get("docs/n.md")?.hash === null);
    expect(ws.tabs.some((t) => t.key === "file:docs/n.md")).toBe(true);
    ws.texts.edit("docs/n.md", "three");
    expect(await ws.texts.save("docs/n.md")).toBe(true);
    expect(disk.files.get("docs/n.md")).toBe("three");
    // Gone, then made again by another program before its event: saving does not overwrite it, it asks.
    disk.files.delete("docs/n.md");
    ws.filesChanged(["docs"]);
    await until(() => ws.texts.get("docs/n.md")?.hash === null);
    disk.files.set("docs/n.md", "made again");
    ws.texts.edit("docs/n.md", "four");
    expect(await ws.texts.save("docs/n.md")).toBe(false);
    expect(disk.files.get("docs/n.md")).toBe("made again");
    expect(ws.saving.dialog).toMatchObject({ type: "textConflict", path: "docs/n.md", disk: { hash: "h:made again" } });
    ws.saving.dismiss();
    // Other folders are not read again.
    expect(folderOf("docs/n.md")).toBe("docs");
    expect(folderOf("n.md")).toBe("");
    expect(folderOf("C:/elsewhere/far.md")).toBeNull();
    expect(folderOf("/elsewhere/far.md")).toBeNull();
    expect(folderOf("x:notes.md")).toBe("");
    // Reopen Closed Tab skips a file that is gone.
    ws.closeTab(ws.tabs.find((t) => t.key === "file:docs/m.md")?.id ?? "");
    await ws.openFile("far.md");
    ws.closeTab(ws.active ?? "");
    disk.files.delete("far.md");
    ws.reopenClosed();
    await until(() => ws.tabs.some((t) => t.key === "file:docs/m.md"));
    expect(ws.tabs.some((t) => t.key === "file:far.md")).toBe(false);
  });
});
