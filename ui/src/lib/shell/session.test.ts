import { shownAt } from "../fixtures";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { ProjectInfo, SaveReport } from "../api/bindings";
import { type TabTarget, Workspace } from "./workspace.svelte";
import { foreign } from "../i18n/i18n.svelte";

const workspaces: Workspace[] = [];

afterEach(async () => {
  for (const w of workspaces) w.stop();
  workspaces.length = 0;
  await new Promise((resolve) => setTimeout(resolve, 10));
  clearMocks();
});

const project: ProjectInfo = {
  root: "/a",
  name: "a",
  revision: 1,
  current: 0,
  has_settings: true,
  documents: [{ id: 0, path: shownAt("/a/a.ttl"), key: "a.ttl", name: "a", format: "Turtle", keeps_text: true, origin: { type: "Project" } }],
};

function opened(): Workspace {
  const w = new Workspace();
  w.adopt(project);
  workspaces.push(w);
  return w;
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

describe("project session", () => {
  it("closing_ends_selection_focus_history_and_dialogs_of_the_project", async () => {
    mockIPC((cmd) => (cmd === "request_close" ? true : cmd === "close_project" ? 2 : null));
    const w = opened();
    const old: TabTarget = { type: "entity", iri: "urn:old" };
    w.select(old);
    w.openTab(old);
    w.enterFocus();
    w.openTab({ type: "entity", iri: "urn:other" });
    w.requestDelete(["urn:old"], ["Old"]);
    w.requestMove([{ doc: 0, key: 1 }]);
    expect(await w.close()).toBe(true);
    expect(w.project).toBeNull();
    expect(w.selection).toBeNull();
    expect(w.dialog.current).toBeNull();
    expect(w.focusBack).toEqual([]);
    w.focusGoBack();
    expect(w.focusTab).toBeNull();
    // The focus mode is the window's: it stays on.
    expect(w.focusMode).toBe(true);
  });

  it("a_document_answer_after_close_does_not_come_back", async () => {
    const answer = deferred<unknown>();
    mockIPC((cmd) => (cmd === "view_document" ? answer.promise : cmd === "request_close" ? true : cmd === "close_project" ? 2 : null));
    const w = opened();
    const pending = w.loadCurrent();
    await w.close();
    answer.resolve({ revision: 1, doc: { id: 0, name: "Old", path: "/a/a.ttl", editable: true, dirty: true, gone: false } });
    await pending;
    expect(w.project).toBeNull();
    expect(w.documents.size).toBe(0);
  });

  it("the_latest_file_selection_wins_over_an_older_answer", async () => {
    const a = deferred<unknown>();
    const b = deferred<unknown>();
    mockIPC((cmd, args) => (cmd === "read_file" ? ((args as { path: string }).path === "a.txt" ? a.promise : b.promise) : null));
    const w = opened();
    const first = w.selectFile("a.txt");
    const second = w.selectFile("b.txt");
    b.resolve({ text: "b", hash: "b" });
    await second;
    expect(w.selection?.target).toEqual({ type: "file", path: "b.txt" });
    a.resolve({ text: "a", hash: "a" });
    await first;
    expect(w.selection?.target).toEqual({ type: "file", path: "b.txt" });
  });

  it("a_save_answer_after_close_asks_nothing", async () => {
    const report = deferred<SaveReport>();
    mockIPC((cmd) => (cmd === "save_all" ? report.promise : cmd === "request_close" ? true : cmd === "close_project" ? 2 : null));
    const w = opened();
    const ended = w.session;
    const saving = ended.saving.saveAll();
    await w.close();
    report.resolve({ saved: [], failed: [{ doc: 0, code: "ExternallyChanged", message: foreign("changed") }] } as unknown as SaveReport);
    await saving;
    expect(ended.saving.dialog).toBeNull();
    expect(ended.externallyChanged).toEqual([]);
    expect(w.saving.dialog).toBeNull();
  });
});
