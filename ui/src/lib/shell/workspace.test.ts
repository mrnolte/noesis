import { shownAt } from "../fixtures";
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ModelChanged, ProjectInfo, StreamState, TaskStatusDto, UndoStateDto } from "../api/bindings";
import { uniqueNames, Workspace } from "./workspace.svelte";
import { emitCore, noticeText, until } from "../../test/helpers";
import { foreign, msg, worded } from "../i18n/i18n.svelte";

let ws: Workspace | null = null;

afterEach(async () => {
  ws?.stop();
  ws = null;
  await new Promise((resolve) => setTimeout(resolve, 10));
  clearMocks();
});

it("local_notices_hide_arguments_and_do_not_repeat_core_errors", async () => {
  const { CoreError, Refused } = await import("../api/core");
  const { uiSettings } = await import("../settings.svelte");
  const { uiSettingsOf } = await import("../../test/helpers");
  const logged: unknown[] = [];
  mockWindows("main");
  mockIPC((cmd, args) => { if (cmd === "log_ui_error") logged.push(args); });
  ws = new Workspace();
  const previous = uiSettings.current;
  try {
    for (const language of ["English", "German"] as const) {
      uiSettings.current = uiSettingsOf({ language });
      const text = msg("notify-still-opening", { name: "secret" });
      ws.notify({ kind: "warning", text });
      ws.report(new Refused(text));
      ws.report(new CoreError({ message: text, diagnostics: [] } as unknown as import("../api/bindings").ErrorDto));
    }
    await until(() => logged.length >= 4);
    expect(logged).toEqual(["Warning", "Refused", "Warning", "Refused"].map((type) =>
      ({ error: { type, id: "notify-still-opening" } })));
  } finally {
    uiSettings.current = previous;
  }
});

function project(revision: number, root: string, docs: number[]): ProjectInfo {
  return {
    revision,
    root,
    documents: docs.map((id) => ({ id, path: shownAt(`${root}/o${id}.ttl`), key: `o${id}.ttl`, name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } })),
    current: docs[0] ?? null,
    name: root.split("/").pop() ?? root,
    has_settings: true,
  };
}

function undoState(revision: number, undo: string | null): UndoStateDto {
  return { revision, undo: undo === null ? null : foreign(undo), redo: null, undo_len: undo ? 1 : 0, redo_len: 0 };
}

/** An external change at `revision` with `parts` set. */
function externalChange(revision: number, parts: Partial<ModelChanged>): ModelChanged {
  return {
    revision,
    label: msg("undo-external-change"),
    changed_docs: [],
    changed_iris: [],
    headers: [],
    prefixes: [],
    texts: [],
    saved: [],
    current_ontology: false,
    current: null,
    documents_added: [],
    documents_removed: [],
    documents_moved: [],
    undo_forgotten: [],
    axioms: { added: [], removed: [], replaced: [] },
    rerender: false,
    input: null,
    ...parts,
  };
}

/** A workspace with the project `/a` (documents 0 and 1) open, two tabs and an undo step. */
function opened(): Workspace {
  const w = new Workspace();
  w.project = project(4, "/a", [0, 1]);
  w.revision = 6;
  w.current = 0;
  w.know([{ id: 0, name: "o0", path: shownAt("/a/o0.ttl"), editable: true, dirty: false, gone: false }]);
  w.openTab({ type: "ontology", doc: 0 });
  w.openTab({ type: "entity", iri: "http://example.org/A" });
  w.undoState = undoState(6, "Edit");
  return w;
}

describe("workspace", () => {
  it.each([
    ["reopening_a_tab", (w: Workspace) => w.reopenClosed()],
    ["the_preview", (w: Workspace) => w.openPreview()],
    ["open_to_the_right", (w: Workspace) => w.openToTheRight({ type: "entity", iri: "http://example.org/B" })],
    ["a_split", (w: Workspace) => w.duplicateSplit(w.active!, "right")],
    ["another_group", (w: Workspace) => w.focusGroup(w.editors.groups.find((g) => g.id !== w.editors.focused)!.id)],
  ])("a_slow_jump_does_not_win_over_where_the_user_went_since: %s", (name, go) => {
    mockIPC(() => null);
    const w = (ws = opened());
    if (name === "reopening_a_tab") w.closeTab(w.active!);
    if (name === "another_group") w.duplicateSplit(w.active!, "right");
    const jump = w.session.places.next();
    w.pendingLine = { tab: w.active!, path: "a.md", line: 3 };
    go(w);
    expect(jump.current).toBe(false);
    expect(w.pendingLine).toBeNull();
  });

  it("a_click_in_the_group_with_the_focus_keeps_the_jump_there", () => {
    const w = (ws = opened());
    const jump = w.session.places.next();
    w.focusGroup(w.editors.focused);
    expect(jump.current).toBe(true);
  });

  it("the_text_of_a_file_no_tab_shows_goes_again", async () => {
    mockIPC((cmd) => (cmd === "read_file" ? { path: "a.md", text: "notes", hash: "h" } : null));
    const w = (ws = opened());
    // Without a preview tab, a click in the tree selects only.
    await w.selectFile("a.md");
    expect(w.selection?.target).toEqual({ type: "file", path: "a.md" });
    expect(w.texts.paths()).toEqual([]);
    // In its own window the Project tool window leaves showing the file to the project window.
    w.redirectSelect = () => {};
    await w.selectFile("a.md");
    expect(w.texts.paths()).toEqual([]);
    w.redirectSelect = null;
    w.openPreview();
    await w.texts.open("a.md");
    await w.selectFile("a.md");
    expect(w.texts.paths()).toEqual(["a.md"]);
  });

  it("one_listener_that_fails_keeps_no_other_from_hearing", async () => {
    mockIPC(() => null, { shouldMockEvents: true });
    mockWindows("main");
    const w = (ws = opened());
    w.listen();
    const errors: string[] = [];
    vi.stubGlobal("reportError", (error: Error) => errors.push(error.message));
    const heard: string[] = [];
    const both = (name: string, on: (listener: () => void) => () => void) => {
      on(() => {
        throw new Error(name);
      });
      on(() => heard.push(name));
    };
    both("model", (l) => w.subscribe(l));
    both("names", (l) => w.onNames(l));
    both("index", (l) => w.onIndexReady(l));
    both("diagnostics", (l) => w.onDiagnostics(l));
    await emitCore("ModelChanged", externalChange(7, { current_ontology: true, current: 1 }));
    await emitCore("NamesChanged", { revision: 7 });
    await emitCore("EntityIndexReady", { revision: 7 });
    await emitCore("DiagnosticsChanged", { revision: 7, added: [], removed: [], changed: [], all: true });
    await until(() => heard.length === 4);
    vi.unstubAllGlobals();
    expect(heard).toEqual(["model", "names", "index", "diagnostics"]);
    // What the window does after telling them is done too, and the errors reach the log of the app.
    expect(w.current).toBe(1);
    expect(errors).toEqual(heard);
  });

  it("a_view_hears_nothing_once_its_tab_is_closed", async () => {
    mockIPC(() => null, { shouldMockEvents: true });
    mockWindows("main");
    const w = (ws = opened());
    w.listen();
    const [gone, stays] = w.tabs.map((tab) => tab.id);
    const heard: string[] = [];
    w.subscribe(() => heard.push("gone"), gone);
    w.subscribe(() => heard.push("stays"), stays);
    await emitCore("ModelChanged", externalChange(7, { changed_docs: [0] }));
    await until(() => heard.length === 2);
    // The tab closes with its document; its view is still in the page when the change is told.
    await emitCore("ModelChanged", externalChange(8, { documents_removed: [0] }));
    await until(() => heard.length > 2);
    expect(heard).toEqual(["gone", "stays", "stays"]);
  });

  it("close_resets_the_window_and_keeps_the_revision", async () => {
    const calls: unknown[] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      return cmd === "request_close" ? true : cmd === "close_project" ? 9 : null;
    });
    ws = opened();
    expect(await ws.close()).toBe(true);
    // Its windows agreed first; then what is unsaved may go.
    expect(calls).toEqual([
      ["request_close", {}],
      ["close_project", { discardUnsaved: true }],
    ]);
    expect(ws.project).toBeNull();
    expect(ws.tabs).toEqual([]);
    expect(ws.active).toBeNull();
    expect(ws.current).toBeNull();
    expect(ws.documents.size).toBe(0);
    expect(ws.undoState?.undo).toBeNull();
    // The revision does not go back.
    expect(ws.revision).toBe(9);
  });

  it("refused_close_keeps_the_project", async () => {
    const calls: string[] = [];
    // „Cancel“ in a window of the project.
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === "request_close" ? false : null;
    });
    ws = opened();
    expect(await ws.close()).toBe(false);
    expect(ws.project?.root).toBe("/a");
    expect(ws.tabs.length).toBe(2);
    expect(calls).toEqual(["request_close"]);
    expect(ws.error).toBe("");
  });

  it("cancel_while_switching_keeps_the_project", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return cmd === "request_close" ? false : null;
    });
    ws = opened();
    const ended: unknown[] = [];
    expect(await ws.open("/b", true, (outcome) => ended.push(outcome))).toEqual({ type: "stayed" });
    expect(ended).toEqual([{ type: "stayed" }]);
    expect(calls).toEqual(["request_close"]);
    expect(ws.project?.root).toBe("/a");
    expect(ws.tabs.length).toBe(2);
  });

  it("switching_drops_answers_about_the_old_project", async () => {
    let undo = undoState(12, null);
    const opens: unknown[] = [];
    mockIPC(
      (cmd, args) => {
        switch (cmd) {
          case "request_close":
            return true;
          case "open_project":
            opens.push(args);
            return project(12, "/b", [5]);
          case "undo_state":
            return undo;
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    ws.listen();
    await ws.open("/b", true);
    expect(opens).toEqual([{ path: "/b", replace: true, discardUnsaved: true, languages: ["en-US", "en"] }]);
    expect(ws.project?.root).toBe("/b");
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:5"]);
    expect(ws.revision).toBe(12);
    // An answer that was under way about the old project arrives late: it is older and dropped.
    undo = undoState(6, "Edit");
    await ws.loadUndo();
    expect(ws.undoState?.revision).toBe(12);
    expect(ws.undoState?.undo).toBeNull();
    // The close event of the old project, late too: the new project stays.
    const close: ModelChanged = {
      revision: 7,
      label: foreign("Close a"),
      changed_docs: [0, 1],
      changed_iris: [],
      headers: [],
      prefixes: [],
      texts: [],
      saved: [],
      current_ontology: true,
      current: null,
      documents_added: [],
      documents_removed: [0, 1],
      documents_moved: [],
      undo_forgotten: [],
      axioms: { added: [], removed: [], replaced: [] },
      rerender: true,
      input: null,
    };
    await emitCore("ModelChanged", close);
    await tick();
    expect(ws.revision).toBe(12);
    expect(ws.project?.documents.map((d) => d.id)).toEqual([5]);
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:5"]);
  });

  it("undo_of_a_file_without_an_ontology_offers_redo", async () => {
    const made: UndoStateDto = undoState(6, "New File notes.md");
    const undone: UndoStateDto = { revision: 6, undo: null, redo: foreign("New File notes.md"), undo_len: 0, redo_len: 1 };
    let state = made;
    mockIPC(
      async (cmd) => {
        if (cmd === "undo") {
          state = undone;
          // The model stays as it is: only the files changed.
          await emitCore("FilesChanged", { folders: [""], removed: [] });
        }
        return cmd === "undo_state" ? state : null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    ws.listen();
    ws.undoState = made;
    await ws.step("undo");
    await until(() => ws?.undoState?.redo?.id === "foreign");
    expect(ws.undoState?.undo).toBeNull();
  });

  it("an_undo_state_asked_for_before_another_does_not_replace_it", async () => {
    const answers: ((state: UndoStateDto) => void)[] = [];
    mockIPC((cmd) => (cmd === "undo_state" ? new Promise((resolve) => answers.push(resolve)) : null));
    ws = opened();
    const before = ws.loadUndo();
    const after = ws.loadUndo();
    await until(() => answers.length === 2);
    // A step on files moves without a new revision, and the answers come the other way round.
    answers[1](undoState(6, null));
    await after;
    answers[0](undoState(6, "New File notes.md"));
    await before;
    expect(ws.undoState?.undo).toBeNull();
  });

  it("switching_shows_no_error_about_the_closed_project", async () => {
    let switched = false;
    mockIPC(
      async (cmd) => {
        switch (cmd) {
          case "request_close":
            return true;
          case "open_project":
            // The core closed the old project: its close event comes first, then the new project.
            await emitCore("ModelChanged", externalChange(7, { label: foreign("Close a"), documents_removed: [0, 1], current_ontology: true }));
            await new Promise((resolve) => setTimeout(resolve, 20));
            switched = true;
            return project(12, "/b", [5]);
          case "undo_state":
            if (!switched) throw { code: "NoProject", message: foreign("no project is open"), rejection: null, field: null, unsaved: null };
            return undoState(12, null);
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    ws.listen();
    await ws.open("/b", true);
    expect(ws.project?.root).toBe("/b");
    expect(ws.error).toBe("");
  });

  it("rename_and_renamed_event", async () => {
    const calls: unknown[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "rename_project") calls.push([cmd, args]);
        return cmd === "rename_project" ? ((args as { name: string | null }).name ?? "a") : null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    ws.listen();
    await ws.rename("  Acme  ");
    expect(ws.project?.name).toBe("Acme");
    // Empty: the folder's name again.
    await ws.rename(" ");
    expect(calls).toEqual([
      ["rename_project", { name: "Acme" }],
      ["rename_project", { name: null }],
    ]);
    expect(ws.projectName()).toBe("a");
    // Renamed elsewhere (another window, `git pull`).
    await emitCore("ProjectRenamed", { name: "Pulled" });
    await until(() => ws?.project?.name === "Pulled");
  });

  it("a_task_whose_end_the_window_missed_leaves_the_status_bar", async () => {
    const task = (id: number) => ({ id, parent: null, title: `Task ${id}` }) as unknown as TaskStatusDto;
    const states: StreamState[] = [
      { seq: 0, tasks: { revision: 6, tasks: [] }, followed: null },
      { seq: 3, tasks: { revision: 6, tasks: [] }, followed: null },
    ];
    mockIPC(
      (cmd) => {
        if (cmd === "stream_state") return states.shift();
        if (cmd === "project_info") return project(6, "/a", [0, 1]);
        if (cmd === "undo_state") return undoState(6, "Edit");
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    await ws.listen();
    await emit("core-event", { seq: 1, event: { type: "TaskProgress", payload: { type: "Queued", status: task(1) } } });
    expect(ws.tasks.map((t) => t.id)).toEqual([1]);
    // Event 2, the end of task 1, does not arrive; the next one shows the gap.
    await emit("core-event", { seq: 3, event: { type: "ProjectRenamed", payload: { name: "a" } } });
    await until(() => ws?.tasks.length === 0 && ws.resyncs === 1);
  });

  it("tasks_list_the_most_important_first_whatever_order_their_events_come_in", async () => {
    const task = (id: number, priority: TaskStatusDto["priority"]) =>
      ({ id, parent: null, title: `Task ${id}`, priority }) as unknown as TaskStatusDto;
    mockIPC((cmd) => (cmd === "stream_state" ? { seq: 0, tasks: { revision: 6, tasks: [] }, followed: null } : null), {
      shouldMockEvents: true,
    });
    mockWindows("main");
    ws = opened();
    await ws.listen();
    const queued = (seq: number, status: TaskStatusDto) =>
      emit("core-event", { seq, event: { type: "TaskProgress", payload: { type: "Queued", status } } });
    // An index starts before a save, then another index after it.
    await queued(1, task(1, "Low"));
    await queued(2, task(2, "High"));
    await queued(3, task(3, "Low"));
    expect(ws.tasks.map((t) => t.id)).toEqual([2, 1, 3]);
    // A change keeps the order; a raised priority moves the task up.
    await emit("core-event", { seq: 4, event: { type: "TaskProgress", payload: { type: "Changed", status: task(1, "Low") } } });
    expect(ws.tasks.map((t) => t.id)).toEqual([2, 1, 3]);
    await emit("core-event", { seq: 5, event: { type: "TaskProgress", payload: { type: "Changed", status: task(3, "High") } } });
    expect(ws.tasks.map((t) => t.id)).toEqual([2, 3, 1]);
  });

  it("a_missed_settings_change_is_offered_once_with_the_undo_still_valid", async () => {
    const moved = { id: 8, token: 8, moves: [{ from: { path: "/a/b.ttl", relative: "b.ttl" }, to: { path: "/a/c.ttl", relative: "c.ttl" } }], error: null };
    const states: StreamState[] = [
      { seq: 0, tasks: { revision: 6, tasks: [] }, followed: null },
      { seq: 3, tasks: { revision: 6, tasks: [] }, followed: moved },
    ];
    const undone: unknown[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "stream_state") return states.shift();
        if (cmd === "project_info") return project(6, "/a", [0, 1]);
        if (cmd === "undo_state") return undoState(6, "Edit");
        if (cmd === "undo_followed") undone.push(args);
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    await ws.listen();
    // Event 2, an earlier move with token 7, is lost; event 3 shows the gap and the state offers the move still valid.
    await emit("core-event", { seq: 3, event: { type: "EntriesFollowed", payload: moved } });
    await until(() => ws?.resyncs === 1);
    await emit("core-event", { seq: 3, event: { type: "EntriesFollowed", payload: moved } });
    const offered = ws.notifications.list.filter((n) => worded(n.text).startsWith("Settings Follow Moved"));
    expect(offered.map((n) => [worded(n.text), n.count])).toEqual([["Settings Follow Moved File: b.ttl → c.ttl", 1]]);
    offered[0]?.actions[0]?.run();
    await until(() => undone.length === 1);
    expect(undone).toEqual([{ token: 8 }]);
  });

  it("the_status_bar_starts_with_the_tasks_running_before_the_window_listened", async () => {
    const task = (id: number) => ({ id, parent: null, title: `Task ${id}` }) as unknown as TaskStatusDto;
    mockIPC((cmd) => (cmd === "stream_state" ? { seq: 7, tasks: { revision: 6, tasks: [task(4)] }, followed: null } : null), {
      shouldMockEvents: true,
    });
    mockWindows("main");
    ws = opened();
    await ws.listen();
    expect(ws.tasks.map((t) => t.id)).toEqual([4]);
  });

  it("a_current_ontology_chosen_in_another_window_shows_here", async () => {
    const requested: number[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "view_document") {
          const doc = (args as { doc: number }).doc;
          requested.push(doc);
          return { revision: 7, doc: { id: doc, name: `o${doc}`, path: `/a/o${doc}.ttl`, editable: true, dirty: false, gone: false } };
        }
        return cmd === "undo_state" ? undoState(7, "Edit") : null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    await ws.listen();
    await emitCore("ModelChanged", { ...externalChange(7, { current_ontology: true, current: 1 }), label: foreign("Set Current Ontology") });
    const w = ws;
    await until(() => w.current === 1 && requested.includes(1));
    expect(requested).not.toContain(0);
  });

  it("a_late_answer_to_choosing_the_current_ontology_keeps_a_newer_choice", async () => {
    let answer!: (applied: unknown) => void;
    mockIPC(
      (cmd) => {
        if (cmd === "execute") return new Promise((resolve) => (answer = resolve));
        if (cmd === "view_document") return { revision: 8, doc: { id: 1, name: "o1", path: "/a/o1.ttl", editable: true, dirty: false, gone: false } };
        return cmd === "undo_state" ? undoState(8, "Edit") : null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    await ws.listen();
    const choosing = ws.setCurrent(0);
    // Another window chose document 1 meanwhile; its event comes before this answer.
    await emitCore("ModelChanged", { ...externalChange(8, { current_ontology: true, current: 1 }), label: foreign("Set Current Ontology") });
    const w = ws;
    await until(() => w.current === 1);
    answer({ revision: 7 });
    await choosing;
    expect(w.current).toBe(1);
  });

  it("removed_documents_close_their_tabs", async () => {
    mockIPC((cmd) => (cmd === "undo_state" ? undoState(8, null) : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = opened();
    ws.listen();
    await emitCore("ModelChanged", {
      revision: 8,
      label: foreign("Close a"),
      changed_docs: [0, 1],
      changed_iris: [],
      headers: [],
      prefixes: [],
      texts: [],
      saved: [],
      current_ontology: true,
      current: null,
      documents_added: [],
      documents_removed: [0, 1],
      documents_moved: [],
      undo_forgotten: [],
      axioms: { added: [], removed: [], replaced: [] },
      rerender: true,
      input: null,
    } satisfies ModelChanged);
    const w = ws;
    await until(() => w.revision === 8);
    expect(w.tabs.map((t) => t.id)).toEqual(["iri:http://example.org/A"]);
    expect(w.current).toBeNull();
    expect(w.documents.size).toBe(0);
    expect(w.project?.documents).toEqual([]);
  });
  it("undo_cleared_state_after_external_change", async () => {
    let undo = undoState(6, "Edit");
    mockIPC((cmd) => (cmd === "undo_state" ? undo : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = opened();
    ws.listen();
    undo = undoState(7, null);
    await emitCore("ModelChanged", externalChange(7, { undo_forgotten: [0] }));
    const w = ws;
    await until(() => w.undoState?.revision === 7);
    expect(w.undoState?.undo).toBeNull();
    expect(w.undoForgotten).toEqual([0]);
    // The next external change without forgotten steps clears the notice.
    await emitCore("ModelChanged", externalChange(8, {}));
    await until(() => w.revision === 8);
    expect(w.undoForgotten).toEqual([]);
  });

  it("steps_that_went_with_another_ontology_are_noted_with_whose_they_were", async () => {
    mockIPC((cmd) => (cmd === "undo_state" ? undoState(7, null) : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = opened();
    ws.listen();
    await emitCore("ModelChanged", externalChange(7, { documents_removed: [1], undo_forgotten: [0] }));
    const w = ws;
    await until(() => w.notice !== null);
    expect(noticeText(w)).toBe("Undo Steps Removed: o0.ttl");
  });

  it("silent_external_change_is_noted_in_the_status_bar", async () => {
    mockIPC((cmd) => (cmd === "undo_state" ? undoState(7, "Edit") : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = opened();
    ws.listen();
    await emitCore("ModelChanged", externalChange(7, { changed_docs: [0] }));
    const w = ws;
    await until(() => w.notice !== null);
    expect(w.notice?.kind).toBe("info");
    expect(noticeText(w)).toBe("External Changes Applied: o0.ttl");
    w.dismissNotice();
    expect(w.notice).toBeNull();
  });

  it("a_file_that_came_from_outside_is_named_once_by_its_name", async () => {
    mockIPC(
      (cmd) => {
        if (cmd === "undo_state") return undoState(7, "Edit");
        if (cmd === "project_info") return project(7, "/a", [0, 1, 6]);
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    ws.listen();
    // A new file is added and changed at once: it is named after the project knows it.
    await emitCore("ModelChanged", externalChange(7, { changed_docs: [6], documents_added: [6] }));
    const w = ws;
    await until(() => w.notice !== null);
    expect(noticeText(w)).toBe("External Changes Applied: o6.ttl");
  });

  it("an_import_noesis_fetched_itself_is_no_external_change", async () => {
    let docs = [0, 1, 6];
    let revision = 7;
    mockIPC(
      (cmd) => {
        if (cmd === "undo_state") return undoState(revision, "Edit");
        if (cmd !== "project_info") return null;
        const now = project(revision, "/a", docs);
        now.documents[2].origin = { type: "Web", iri: "http://e/six", fetched: 0 } as never;
        return now;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    const w = ws;
    ws.listen();
    await emitCore("ModelChanged", externalChange(7, { documents_added: [6] }));
    await until(() => w.project?.documents.length === 3);
    expect(w.notifications.list).toEqual([]);
    // Beside a file that did come from outside.
    docs = [0, 1, 6, 8];
    revision = 8;
    await emitCore("ModelChanged", externalChange(8, { documents_added: [8] }));
    await until(() => w.notice !== null);
    expect(noticeText(w)).toBe("External Changes Applied: o8.ttl");
  });

  it("an_import_from_the_web_in_place_of_a_file_that_went_is_told", async () => {
    mockIPC(
      (cmd) => {
        if (cmd === "undo_state") return undoState(7, "Edit");
        if (cmd !== "project_info") return null;
        const now = project(7, "/a", [0, 6]);
        now.documents[1].origin = { type: "Web", iri: "http://e/six", fetched: 0 } as never;
        return now;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    const w = ws;
    ws.listen();
    await emitCore("ModelChanged", externalChange(7, { documents_added: [6], documents_removed: [1] }));
    await until(() => w.notice !== null);
    expect(noticeText(w)).toBe("External Changes Applied: o6.ttl");
  });

  it("a_change_of_the_rights_alone_is_no_external_change_of_the_file", async () => {
    let now = project(7, "/a", [0, 1]);
    const loaded: number[] = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "undo_state") return undoState(7, "Edit");
        if (cmd === "project_info") return now;
        if (cmd === "view_document") loaded.push((args as { doc: number }).doc);
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    const w = ws;
    ws.listen();
    await emitCore("ModelChanged", externalChange(7, { documents_moved: [1] }));
    await until(() => loaded.includes(1));
    // A file renamed in the next change is named, the one before is not.
    now = project(8, "/a", [0, 1]);
    now.documents[0].path = shownAt("/a/renamed.ttl");
    await emitCore("ModelChanged", externalChange(8, { documents_moved: [0] }));
    await until(() => w.notice !== null);
    expect(w.notifications.list.map((n) => worded(n.text))).toEqual(["External Changes Applied: renamed.ttl"]);
  });

  it("cleared_undo_history_is_noted_in_the_status_bar", async () => {
    mockIPC((cmd) => (cmd === "undo_state" ? undoState(7, null) : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = opened();
    ws.listen();
    await emitCore("ModelChanged", externalChange(7, { changed_docs: [0], undo_forgotten: [0] }));
    const w = ws;
    await until(() => w.notice !== null);
    expect(noticeText(w)).toBe("External Changes Applied: o0.ttl; Undo History Cleared");
  });

  it("a_changed_undo_depth_shows_in_the_undo_menu", async () => {
    let state = undoState(7, "Edit");
    mockIPC((cmd) => (cmd === "undo_state" ? state : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = opened();
    ws.listen();
    await ws.loadUndo();
    expect(ws.undoState?.undo).toEqual(foreign("Edit"));
    // Undo turned off: the history goes without a change of the model.
    state = { revision: 7, undo: null, redo: null, undo_len: 0, redo_len: 0 };
    await emitCore("SettingsChanged", { keys: ["editor.undo_depth"], layers: ["editor.undo_depth"] });
    const w = ws;
    await until(() => w.undoState?.undo === null);
  });

  it("externally_changed_documents_are_kept_until_reloaded", async () => {
    mockIPC((cmd) => (cmd === "undo_state" ? undoState(7, "Edit") : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = opened();
    ws.listen();
    await emitCore("ExternallyChanged", { revision: 6, changed: [{ doc: 1, disk: { hash: "h1" } }], resolved: [] });
    const w = ws;
    await until(() => w.externallyChanged.includes(1));
    // Reloaded at last („take the external changes“): no longer pending.
    await emitCore("ModelChanged", externalChange(7, { changed_docs: [1] }));
    await until(() => w.externallyChanged.length === 0);
  });

  it("added_and_moved_documents_update_the_project", async () => {
    const after = project(9, "/a", [0, 1, 2]);
    after.documents[1].path = shownAt("/a/renamed.ttl");
    mockIPC(
      (cmd, args) => {
        if (cmd === "project_info") return after;
        if (cmd === "view_document") {
          const doc = (args as { doc: number }).doc;
          return {
            revision: 9,
            doc: { id: doc, name: doc === 1 ? "renamed" : `o${doc}`, path: after.documents[doc].path, editable: true, dirty: false, gone: false },
            ontology_iri: null,
            version_iri: null,
            format: "Turtle",
            components: 1,
          };
        }
        return cmd === "undo_state" ? undoState(9, null) : null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    ws.openTab({ type: "ontology", doc: 1 });
    ws.listen();
    await emitCore("ModelChanged", externalChange(9, { documents_added: [2], documents_moved: [1] }));
    const w = ws;
    await until(() => w.project?.documents.length === 3);
    expect(w.project?.documents[1].path.path).toBe("/a/renamed.ttl");
    await until(() => w.tab("doc:1")?.title === "renamed");
  });
});

describe("names of documents", () => {
  it("every_document_is_told_apart_by_name", () => {
    const names = uniqueNames(
      new Map([
        [1, { name: "bfo", path: "/p/imports/bfo-core.owl" }],
        [2, { name: "bfo", path: "/p/imports/bfo-2020.owl" }],
        [3, { name: "mfg", path: "/p/ontologies/mfg.ttl" }],
        [4, { name: "content", path: "/cache/a1/content" }],
        [5, { name: "content", path: "/cache/b2/content" }],
      ]),
    );
    expect([...names.values()]).toEqual(["bfo (bfo-core)", "bfo (bfo-2020)", "mfg", "content (a1/content)", "content (b2/content)"]);
  });

  it("files_of_one_name_in_two_formats_are_told_apart", () => {
    const names = uniqueNames(
      new Map([
        [1, { name: "pizza", path: "/home/me/p/pizza.omn" }],
        [2, { name: "pizza", path: "/home/me/p/pizza.ttl" }],
      ]),
    );
    expect([...names.values()]).toEqual(["pizza (pizza.omn)", "pizza (pizza.ttl)"]);
  });

  it("documents_in_alike_folders_get_as_many_folders_as_tell_them_apart", () => {
    const names = uniqueNames(
      new Map([
        [1, { name: "content", path: "/cache/a/common/content" }],
        [2, { name: "content", path: "/cache/b/common/content" }],
        [3, { name: "content", path: "/cache/c/other/content" }],
      ]),
    );
    expect([...names.values()]).toEqual(["content (a/common/content)", "content (b/common/content)", "content (other/content)"]);
  });

  it("documents_on_windows_paths_and_at_one_path_are_named_by_their_path", () => {
    const names = uniqueNames(
      new Map([
        [1, { name: "content", path: "C:\\cache\\a\\content.ttl" }],
        [2, { name: "content", path: "C:\\cache\\b\\content.ttl" }],
        [3, { name: "same", path: "/p/x.ttl" }],
        [4, { name: "same", path: "/p/x.ttl" }],
      ]),
    );
    expect([...names.values()]).toEqual(["content (a/content)", "content (b/content)", "same (p/x)", "same (p/x)"]);
  });

  it("a_document_no_view_named_has_the_core_name", () => {
    const ws = new Workspace();
    ws.project = {
      revision: 1,
      root: "/p",
      documents: [
        { id: 1, path: shownAt("/cache/a1/content"), key: "/cache/a1/content", name: "time", format: "RDF/XML", keeps_text: true, origin: { type: "Project" } },
        { id: 2, path: shownAt("/cache/b2/content"), key: "/cache/b2/content", name: "prov", format: "RDF/XML", keeps_text: true, origin: { type: "Project" } },
      ],
      current: null,
      name: "p",
      has_settings: true,
    };
    expect([ws.ontologyName(1), ws.ontologyName(2)]).toEqual(["time", "prov"]);
  });
});

describe("what went without the window", () => {
  it("after_a_gap_in_the_events_the_window_shows_the_project_as_it_is_now", async () => {
    const states: StreamState[] = [
      { seq: 0, tasks: { revision: 6, tasks: [] }, followed: null },
      { seq: 3, tasks: { revision: 8, tasks: [] }, followed: null },
    ];
    let text = "before";
    mockIPC(
      (cmd) => {
        if (cmd === "stream_state") return states.shift();
        if (cmd === "project_info") return project(8, "/a", [1]);
        if (cmd === "undo_state") return undoState(8, null);
        if (cmd === "read_file") return { text, hash: text };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = opened();
    await ws.openFile("notes.md");
    await ws.listen();
    text = "after";
    // Lost: document 0 went, document 1 became the current one, and notes.md changed.
    await emit("core-event", { seq: 3, event: { type: "ProjectRenamed", payload: { name: "a" } } });
    await until(() => ws?.current === 1);
    expect(ws.revision).toBe(8);
    expect(ws.tabs.map((t) => t.key)).toEqual(["iri:http://example.org/A", "file:notes.md"]);
    await until(() => ws?.texts.get("notes.md")?.text === "after");
  });

  it("the_language_window_forgets_an_ontology_that_went", async () => {
    mockIPC((cmd) => (cmd === "request_close" ? true : cmd === "close_project" ? 9 : null), { shouldMockEvents: true });
    mockWindows("main");
    ws = opened();
    await ws.listen();
    ws.languageUi = { ...ws.languageUi, doc: 1, tab: "EL" };
    await emitCore("ModelChanged", externalChange(7, { documents_removed: [1] }));
    expect(ws.languageUi.doc).toBeNull();
    // What to show of the language is the window's.
    expect(ws.languageUi.tab).toBe("EL");
    ws.languageUi = { ...ws.languageUi, doc: 0 };
    expect(await ws.close()).toBe(true);
    expect(ws.languageUi.doc).toBeNull();
  });
});
