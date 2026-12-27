import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import EditorArea from "../shell/EditorArea.svelte";
import SaveDialogs from "../shell/SaveDialogs.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { folderOf, TextBuffers } from "./textbuffers.svelte";
import { cleanUp, emitCore, mountTest, until } from "../../test/helpers";
import type { Message } from "../api/bindings";
import { foreign, worded } from "../i18n/i18n.svelte";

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
            if (text === undefined) throw { code: "NotFound", message: foreign("gone"), rejection: null, field: null, unsaved: null };
            return { path: a.path, text, hash: this.hash(a.path) };
          }
          case "write_file": {
            if (a.expected.hash !== this.version(a.path).hash) {
              throw { code: "Conflict", message: foreign("changed"), rejection: null, field: null, unsaved: null, disk: this.version(a.path) };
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
          case "paths_below": {
            const { paths, roots } = args as unknown as { paths: string[]; roots: string[] };
            return paths.map((p) => roots.some((r) => p === r || p.startsWith(`${r}/`)));
          }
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

  it("a_file_that_is_no_utf8_is_named_when_it_does_not_open", async () => {
    const told: unknown[] = [];
    const host = { notify: (notice: unknown) => told.push(notice), report: () => {}, askConflict: () => {}, changed: () => {}, shows: () => true };
    mockIPC((cmd) => {
      if (cmd === "read_file") throw { code, message: foreign("x"), rejection: null, field: null, unsaved: null };
      return null;
    });
    let code = "NotUtf8";
    const texts = new TextBuffers(host);
    // The clicks of a double click.
    for (let click = 0; click < 3; click++) expect(await texts.open("docs/latin.md")).toBe(false);
    expect(told.map((notice) => worded((notice as { text: Message }).text))).toEqual(["Cannot Open latin.md: Not UTF-8 Text"]);
    await texts.open("docs/other.md");
    expect(told).toHaveLength(2);
    // Another reason is news, and the silence ends though the clicks go on.
    code = "Binary";
    await texts.open("docs/other.md");
    expect(told).toHaveLength(3);
    const now = vi.spyOn(performance, "now");
    const start = performance.now();
    for (const later of [600, 1200]) {
      now.mockReturnValue(start + later);
      await texts.open("docs/other.md");
    }
    now.mockRestore();
    expect(told).toHaveLength(4);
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
    ws.saving.closeRequested({ attempt: 1, unsaved: [], lost: [], texts: ["other.md"], ask: true });
    expect(ws.saving.dialog).toMatchObject({ type: "unsaved", attempt: 1, docs: [], files: ["docs/notes.md", "other.md"] });
  });

  it("the_editor_of_a_text_is_named_after_its_file", async () => {
    const disk = new Disk();
    disk.files.set("notes/a.txt", "hello");
    const ws = workspace(disk);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    await ws.openFile("notes/a.txt");
    await until(() => editors().length === 1);
    expect(editors()[0].getAttribute("aria-label")).toBe("a.txt");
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

  it("the_text_of_a_settings_file_outside_the_project_follows_a_change_of_the_settings", async () => {
    const disk = new Disk();
    disk.files.set("/u/settings.toml", "one");
    disk.files.set("/u/mine.toml", "mine");
    const ws = workspace(disk);
    await ws.listen();
    await ws.openFile("/u/settings.toml");
    await ws.openFile("/u/mine.toml");
    ws.texts.edit("/u/mine.toml", "mine, changed");
    disk.files.set("/u/settings.toml", "two");
    disk.files.set("/u/mine.toml", "theirs");
    await emitCore("SettingsChanged", { keys: [], layers: ["cache.offline"] });
    await until(() => ws.texts.get("/u/settings.toml")?.text === "two");
    // Text with changes of its own stays and asks when it is saved.
    await until(() => ws.texts.get("/u/mine.toml")?.external !== null);
    expect(ws.texts.get("/u/mine.toml")?.text).toBe("mine, changed");
    ws.stop();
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
    ws.filesChanged(["docs"], []);
    await until(() => ws.texts.get("docs/n.md")?.text === "two");
    expect(ws.texts.get("docs/n.md")?.dirty).toBe(false);
    expect(ws.texts.get("docs/m.md")?.text).toBe("mine, changed");
    expect(ws.texts.get("docs/m.md")?.external).toEqual({ hash: "h:theirs" });
    expect(ws.saving.dialog).toBeNull();
    // Back as it was read: no conflict is left; changed again, there is one.
    disk.files.set("docs/m.md", "mine");
    ws.filesChanged(["docs"], []);
    await until(() => ws.texts.get("docs/m.md")?.external === null);
    disk.files.set("docs/m.md", "theirs");
    ws.filesChanged(["docs"], []);
    await until(() => ws.texts.get("docs/m.md")?.external !== null);
    // „Reload“ takes the text on disk.
    await ws.saving.reloadText("docs/m.md");
    expect(ws.texts.get("docs/m.md")?.text).toBe("theirs");
    expect(ws.texts.get("docs/m.md")?.dirty).toBe(false);
    // Deleted: the tab stays; saving writes it anew without asking.
    disk.files.delete("docs/n.md");
    ws.filesChanged(["docs"], []);
    await until(() => ws.texts.get("docs/n.md")?.hash === null);
    expect(ws.tabs.some((t) => t.key === "file:docs/n.md")).toBe(true);
    ws.texts.edit("docs/n.md", "three");
    expect(await ws.texts.save("docs/n.md")).toBe(true);
    expect(disk.files.get("docs/n.md")).toBe("three");
    // Gone, then made again by another program before its event: saving does not overwrite it, it asks.
    disk.files.delete("docs/n.md");
    ws.filesChanged(["docs"], []);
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

/** Another program deletes `path` while its text tab is open; returns once the tab knows. */
async function deletedElsewhere(ws: Workspace, disk: Disk, path: string) {
  disk.files.delete(path);
  ws.filesChanged([folderOf(path) ?? ""], []);
  await until(() => ws.texts.get(path)?.hash === null);
}

describe("text tab of a deleted file", () => {
  it("a_file_deleted_elsewhere_is_marked_unsaved_and_saving_creates_it_again", async () => {
    const disk = new Disk();
    disk.files.set("docs/n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("docs/n.md");
    const id = ws.active ?? "";
    await deletedElsewhere(ws, disk, "docs/n.md");
    expect(ws.tab(id)).toMatchObject({ dirty: true, gone: true });
    await vi.waitFor(() => expect(disk.unsavedText.at(-1)).toEqual(["docs/n.md"]));
    expect(await ws.saving.saveAll()).toBe(true);
    expect(disk.writes).toEqual([{ path: "docs/n.md", text: "one", expected: null }]);
    expect(ws.tab(id)).toMatchObject({ dirty: false, gone: false });
    await vi.waitFor(() => expect(disk.unsavedText.at(-1)).toEqual([]));
  });

  it("closing_the_tab_of_a_file_deleted_elsewhere_asks", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("n.md");
    const id = ws.active ?? "";
    await deletedElsewhere(ws, disk, "n.md");
    ws.closeTab(id);
    expect(ws.saving.dialog).toMatchObject({ type: "closeText", path: "n.md" });
    ws.saving.dismiss();
    expect(ws.texts.get("n.md")?.text).toBe("one");
    ws.closeTab(id);
    await ws.saving.answerCloseText(true);
    expect(disk.files.get("n.md")).toBe("one");
    expect(ws.tab(id)).toBeUndefined();
  });

  it("the_tab_and_the_question_say_that_the_file_is_gone", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    const ws = workspace(disk);
    mountTest(EditorArea, { target: document.body, props: { ws } });
    mountTest(SaveDialogs, { target: document.body, props: { ws } });
    await ws.openFile("n.md");
    ws.duplicateSplit(ws.active ?? "", "right");
    await deletedElsewhere(ws, disk, "n.md");
    flushSync();
    const tabs = [...document.querySelectorAll('[role="tab"]')];
    expect(tabs.length).toBeGreaterThan(0);
    for (const tab of tabs) {
      expect(tab.getAttribute("title")).toBe("n.md (Deleted on Disk)");
      expect(tab.querySelector(".dirty")?.getAttribute("aria-label")).toBe("Deleted on Disk, Not Saved");
    }
    ws.saving.show({ type: "closeText", path: "n.md", proceed: async () => {} });
    flushSync();
    expect(document.querySelector('[role="dialog"]')?.getAttribute("aria-label")).toBe("n.md Deleted on Disk");
  });

  it("a_folder_deleted_elsewhere_marks_the_texts_below_it", async () => {
    const disk = new Disk();
    disk.files.set("a/b/n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("a/b/n.md");
    disk.files.clear();
    // The folder alone is named, by the folder that held it.
    ws.filesChanged([""], []);
    await until(() => ws.tab(ws.active)?.dirty === true);
  });

  it("a_file_that_comes_back_replaces_an_unchanged_text_without_asking", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("n.md");
    await deletedElsewhere(ws, disk, "n.md");
    disk.files.set("n.md", "two");
    ws.filesChanged([""], []);
    await until(() => ws.texts.get("n.md")?.text === "two");
    expect(ws.tab(ws.active)).toMatchObject({ dirty: false, gone: false });
    // Changed here meanwhile, but back as it was read: nothing on disk to decide about.
    await deletedElsewhere(ws, disk, "n.md");
    ws.texts.edit("n.md", "mine");
    disk.files.set("n.md", "two");
    ws.filesChanged([""], []);
    await until(() => ws.texts.get("n.md")?.hash === "h:two");
    expect(ws.texts.get("n.md")).toMatchObject({ text: "mine", external: null });
  });

  it("a_file_deleted_in_noesis_closes_its_tab_without_asking", async () => {
    // The step's own event first, or the watcher's before it.
    for (const seen of [false, true]) {
      const disk = new Disk();
      disk.files.set("docs/n.md", "one");
      const ws = workspace(disk);
      await ws.openFile("docs/n.md");
      if (seen) await deletedElsewhere(ws, disk, "docs/n.md");
      disk.files.delete("docs/n.md");
      ws.filesChanged([""], ["docs/n.md"]);
      await until(() => ws.tabs.length === 0);
      expect(ws.saving.dialog).toBeNull();
      expect(ws.texts.unsaved()).toEqual([]);
      expect(disk.writes).toEqual([]);
      // Undo brings the file back; its tab can open again.
      disk.files.set("docs/n.md", "one");
      ws.reopenClosed();
      await until(() => ws.texts.get("docs/n.md")?.text === "one");
      ws.session.end();
    }
  });

  it("own_changes_to_a_file_deleted_in_noesis_are_asked_about", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("n.md");
    ws.texts.edit("n.md", "mine");
    disk.files.delete("n.md");
    ws.filesChanged([""], ["n.md"]);
    await until(() => ws.saving.dialog !== null);
    expect(ws.saving.dialog).toMatchObject({ type: "closeText", path: "n.md" });
    expect(ws.texts.get("n.md")?.text).toBe("mine");
  });

  it("the_preview_of_a_file_deleted_in_noesis_leaves_nothing_unsaved", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    disk.files.set("m.md", "two");
    const ws = workspace(disk);
    ws.enterFocus();
    await ws.selectFile("m.md");
    await ws.selectFile("n.md");
    await deletedElsewhere(ws, disk, "n.md");
    ws.filesChanged([""], ["n.md"]);
    await until(() => ws.focusTab?.target.type === "file" && ws.focusTab.target.path === "m.md");
    await until(() => ws.texts.get("n.md") === undefined);
    expect(ws.texts.unsaved()).toEqual([]);
  });

  it("own_changes_to_a_deleted_file_that_only_the_focus_mode_shows_are_asked_about", async () => {
    // Alone, after another text, or with a tab of it behind.
    for (const before of [[], ["m.md"], ["tab"]]) {
      const disk = new Disk();
      disk.files.set("n.md", "one");
      disk.files.set("m.md", "two");
      const ws = workspace(disk);
      if (before[0] === "tab") await ws.openFile("n.md");
      ws.enterFocus();
      if (before[0] === "m.md") await ws.selectFile("m.md");
      await ws.selectFile("n.md");
      ws.texts.edit("n.md", "mine");
      disk.files.delete("n.md");
      ws.filesChanged([""], ["n.md"]);
      await until(() => ws.saving.dialog !== null);
      expect(ws.saving.dialog).toMatchObject({ type: "closeText", path: "n.md" });
      ws.saving.dismiss();
      expect(ws.tabs.map((t) => t.key)).toEqual(["file:n.md"]);
      expect(ws.texts.get("n.md")?.text).toBe("mine");
      ws.closeTab(ws.tabs[0].id);
      await ws.saving.answerCloseText(false);
      expect(ws.texts.unsaved()).toEqual([]);
      ws.session.end();
    }
  });

  it("the_text_of_a_file_deleted_elsewhere_keeps_a_tab_when_the_preview_goes_on", async () => {
    for (const focus of [false, true]) {
      const disk = new Disk();
      disk.files.set("n.md", "one");
      disk.files.set("m.md", "two");
      const ws = workspace(disk);
      if (focus) ws.enterFocus();
      await ws.selectFile("n.md");
      if (!focus) ws.openPreview();
      // The editor of the tab loads it.
      await ws.texts.open("n.md");
      await deletedElsewhere(ws, disk, "n.md");
      await ws.selectFile("m.md");
      const shown = ws.tab(ws.active);
      expect(shown?.key).toBe("file:m.md");
      const kept = ws.tabs.find((t) => t.key === "file:n.md");
      expect(kept).toMatchObject({ preview: false, dirty: true, gone: true });
      ws.closeTab(kept?.id ?? "");
      expect(ws.saving.dialog).toMatchObject({ type: "closeText", path: "n.md" });
      ws.session.end();
    }
  });

  it("changes_nothing_shows_get_a_tab_when_their_file_is_deleted_elsewhere", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    disk.files.set("m.md", "two");
    const ws = workspace(disk);
    ws.enterFocus();
    await ws.selectFile("n.md");
    ws.texts.edit("n.md", "mine");
    await ws.selectFile("m.md");
    expect(ws.tabs).toEqual([]);
    await deletedElsewhere(ws, disk, "n.md");
    await until(() => ws.tabs.length > 0);
    expect(ws.tabs).toMatchObject([{ key: "file:n.md", dirty: true, gone: true }]);
    expect(ws.focusTab?.key).toBe("file:m.md");
  });

  it("a_saved_text_that_nothing_shows_any_more_is_let_go", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    disk.files.set("m.md", "two");
    const ws = workspace(disk);
    ws.enterFocus();
    await ws.selectFile("n.md");
    ws.texts.edit("n.md", "mine");
    await ws.selectFile("m.md");
    // Saved by itself: no one asked for it.
    await ws.texts.save("n.md", null, true);
    await until(() => ws.texts.get("n.md")?.writing == null);
    expect(disk.files.get("n.md")).toBe("mine");
    expect(ws.texts.paths()).toEqual(["m.md"]);
    disk.files.delete("n.md");
    ws.filesChanged([""], []);
    await until(() => ws.tabs.length === 0);
    expect(ws.texts.unsaved()).toEqual([]);
  });

  it("a_file_deleted_while_reload_reads_it_is_marked_at_once", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("n.md");
    ws.texts.edit("n.md", "mine");
    disk.files.delete("n.md");
    await ws.texts.reload("n.md");
    expect(ws.tab(ws.active)).toMatchObject({ dirty: true, gone: true });
    expect(ws.texts.get("n.md")?.text).toBe("mine");
    expect(ws.error).toBe("gone");
  });

  it("a_file_made_again_with_other_content_is_not_shown_as_deleted", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("n.md");
    ws.texts.edit("n.md", "mine");
    await deletedElsewhere(ws, disk, "n.md");
    expect(ws.tab(ws.active)).toMatchObject({ dirty: true, gone: true });
    disk.files.set("n.md", "theirs");
    ws.filesChanged([""], []);
    await until(() => ws.texts.get("n.md")?.external !== null);
    expect(ws.tab(ws.active)).toMatchObject({ dirty: true, gone: false });
    // Back as it was read: nothing is left to decide.
    disk.files.set("n.md", "one");
    ws.filesChanged([""], []);
    await until(() => ws.texts.get("n.md")?.external === null);
    expect(ws.texts.get("n.md")).toMatchObject({ text: "mine", hash: "h:one" });
  });

  it("a_tab_stays_if_its_file_is_deleted_while_it_moves", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("n.md");
    const tab = ws.tab(ws.active)!;
    const stays = await ws.transfer(tab, () => deletedElsewhere(ws, disk, "n.md"));
    expect(stays).toBe(true);
    expect(ws.texts.get("n.md")?.text).toBe("one");
  });

  it("the_unchanged_text_of_a_deleted_file_gives_way_to_changes_from_another_window", async () => {
    const disk = new Disk();
    disk.files.set("n.md", "one");
    const ws = workspace(disk);
    await ws.openFile("n.md");
    await deletedElsewhere(ws, disk, "n.md");
    expect(ws.texts.receive("n.md", { text: "other", saved: "older", hash: null })).toBe(false);
    expect(ws.texts.receive("n.md", { text: "typed there", saved: "one", hash: null })).toBe(true);
    expect(ws.texts.get("n.md")).toMatchObject({ text: "typed there", saved: "one", hash: null });
  });
});
