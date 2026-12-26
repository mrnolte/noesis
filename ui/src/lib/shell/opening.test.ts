import { shownAt } from "../fixtures";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { ErrorCode, ProjectInfo } from "../api/bindings";
import { Opening } from "./opening.svelte";
import { ToolLayout } from "../tools/layout.svelte";
import { keptState } from "./persist.svelte";
import { Workspace } from "./workspace.svelte";
import { emitCore, until } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";

let ws: Workspace | null = null;

afterEach(async () => {
  ws?.stop();
  ws = null;
  await new Promise((resolve) => setTimeout(resolve, 10));
  clearMocks();
});

function project(root: string): ProjectInfo {
  return { revision: 4, root, documents: [{ id: 0, path: shownAt(`${root}/o.ttl`), key: `o.ttl`, name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } }], current: 0, name: root.split("/").pop() ?? root, has_settings: true };
}

function error(code: ErrorCode, message: string = code) {
  return { code, message: foreign(message), rejection: null, field: null, unsaved: null };
}

type Answer = (args: Record<string, unknown>) => unknown;

/** Mocks the bridge: `answers` by command, every call recorded in `calls`. */
function bridge(answers: Record<string, Answer> = {}) {
  const calls: [string, unknown][] = [];
  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push([cmd, args]);
    const answer = answers[cmd];
    if (answer) return answer((args ?? {}) as Record<string, unknown>);
    if (cmd === "undo_state") return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
    // The windows of the project agree to close it.
    if (cmd === "request_close") return true;
    return null;
  });
  return calls;
}

function names(calls: [string, unknown][]) {
  return calls.map(([cmd]) => cmd).filter((cmd) => cmd !== "undo_state" && cmd !== "shows_project");
}

/** A window that shows the project in /a. */
function withProject(): Workspace {
  const w = new Workspace();
  w.project = project("/a");
  return w;
}

describe("opening", () => {
  it("the_state_the_app_holds_is_shown_when_the_first_read_failed", async () => {
    const part = {
      focus_mode: false,
      tabs: [{ id: "a", target: { type: "Entity", iri: "http://e/Kept" }, title: "Kept", kind: "Class", mode: "editor" }],
      groups: { root: { type: "Group", id: "g1" }, groups: [{ id: "g1", tabs: ["a"], active: "a" }], focused: "g1" },
    };
    // Another program held the file for a moment.
    let readable = false;
    bridge({
      open_project: () => {
        readable = true;
        return project("/a");
      },
      workspace_state: () => (readable ? part : null),
      find_axioms: () => [],
    });
    ws = new Workspace();
    ws.saved = keptState(ws, new ToolLayout());
    expect(await ws.open("/a")).toEqual({ type: "opened" });
    expect(ws.tabs.map((t) => t.title)).toEqual(["Kept"]);
  });

  it("what_was_shown_stays_when_the_app_holds_no_state", async () => {
    const part = { focus_mode: false, tabs: [{ id: "a", target: { type: "Entity", iri: "http://e/Kept" }, title: "Kept", kind: "Class" }] };
    const calls = bridge({
      open_project: () => project("/a"),
      workspace_state: (a) => (a.path === null ? null : part),
      find_axioms: () => [],
    });
    ws = new Workspace();
    ws.saved = keptState(ws, new ToolLayout());
    await ws.open("/a");
    expect(calls.filter(([cmd]) => cmd === "workspace_state").map(([, args]) => args)).toEqual([{ path: "/a" }, { path: null }]);
    expect(ws.tabs.map((t) => t.title)).toEqual(["Kept"]);
  });

  it("the_layout_changed_while_a_new_project_opens_stays", async () => {
    let finish: (info: ProjectInfo) => void = () => {};
    const calls = bridge({
      open_project: () => new Promise<ProjectInfo>((resolve) => (finish = resolve)),
      workspace_state: () => null,
    });
    const layout = new ToolLayout();
    ws = new Workspace();
    ws.saved = keptState(ws, layout);
    const opened = ws.open("/a");
    await until(() => names(calls).includes("open_project"));
    const before = layout.tools.entities.visible;
    layout.toggle("entities");
    finish(project("/a"));
    expect(await opened).toEqual({ type: "opened" });
    expect(layout.tools.entities.visible).toBe(!before);
  });

  it("a_new_project_does_not_take_over_the_layout_of_the_one_before", async () => {
    // The state of the new project could not be read ahead, and the app holds none.
    bridge({
      open_project: () => project("/a"),
      workspace_state: (a) => {
        if (a.path !== null) throw new Error("away");
        return null;
      },
    });
    const layout = new ToolLayout();
    const before = layout.tools.entities.visible;
    layout.toggle("entities");
    ws = new Workspace();
    ws.saved = keptState(ws, layout);
    await ws.open("/a");
    expect(layout.tools.entities.visible).toBe(before);
  });

  it("opening_a_project_asks_the_core_whether_it_is_open", async () => {
    // On a file system with case, /A is another project than the open /a; /a/./ is the same place.
    const calls = bridge({ shows_project: (a) => a.path === "/a/./" });
    ws = withProject();
    const opening = new Opening(ws);
    await opening.pick("/A");
    expect(opening.question?.path).toBe("/A");
    opening.answer("cancel");
    await opening.pick("/a/./");
    expect(opening.question).toBeNull();
    expect(calls.filter(([cmd]) => cmd === "shows_project").map(([, args]) => args)).toEqual([{ path: "/A" }, { path: "/a/./" }]);
  });

  it("open_asks_this_or_new_window_when_project_open", async () => {
    const calls = bridge();
    ws = withProject();
    const opening = new Opening(ws);
    await opening.pick("/b");
    expect(opening.question?.path).toBe("/b");
    expect(opening.question?.name).toBe("b");
    expect(names(calls)).toEqual([]);
    opening.answer("cancel");
    expect(opening.question).toBeNull();
    expect(names(calls)).toEqual([]);
  });

  it("this_window_replaces_current", async () => {
    const calls = bridge({ open_project: () => project("/b") });
    ws = withProject();
    const opening = new Opening(ws);
    await opening.pick("/b");
    await opening.answer("this");
    await until(() => ws?.project?.root === "/b");
    expect(calls).toContainEqual(["open_project", { path: "/b", replace: true, discardUnsaved: true, languages: ["en-US", "en"] }]);
    expect(names(calls)).not.toContain("close_project_window");
  });

  it("this_window_looks_like_a_new_window_at_once", async () => {
    // The core takes long to open /b; it closes /a first and says so.
    let finish: (info: ProjectInfo) => void = () => {};
    mockWindows("main");
    const looks: (string | null)[] = [];
    mockIPC(
      (cmd) => {
        if (cmd === "request_close") return true;
        if (cmd === "open_project") return new Promise<ProjectInfo>((resolve) => (finish = resolve));
        if (cmd === "undo_state") return { revision: 6, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        return null;
      },
      { shouldMockEvents: true },
    );
    ws = withProject();
    ws.listen();
    ws.saved = { before: async (path) => void looks.push(path), after: async () => false };
    ws.openTab({ type: "ontology", doc: 0 });
    const opened = ws.open("/b", true);
    await until(() => ws?.openingPath === "/b");
    expect(ws.project?.root).toBe("/a");
    await emitCore("ModelChanged", {
      revision: 5,
      label: foreign("Close a"),
      changed_docs: [],
      changed_iris: [],
      headers: [],
      prefixes: [],
      texts: [],
      saved: [],
      current_ontology: false,
      current: null,
      documents_added: [],
      documents_removed: [0],
      documents_moved: [],
      undo_forgotten: [],
      axioms: { added: [], removed: [], replaced: [] },
      rerender: false,
      input: null,
    });
    // Nothing of /a is left while /b opens; the kept layout of /b shows, asked for by its path: the app still holds
    // the state of /a.
    await until(() => ws?.project === null);
    expect(ws.tabs).toEqual([]);
    expect(ws.opening).toBe(true);
    expect(looks).toEqual(["/b"]);
    finish({ ...project("/b"), revision: 6 });
    await opened;
    // Opened, its own state is held: the tabs come from it.
    expect(looks).toEqual(["/b", null]);
    expect(ws.project?.root).toBe("/b");
    expect(ws.openingPath).toBeNull();
  });

  it("new_window_leaves_window_unchanged", async () => {
    const calls = bridge({ open_in_new_window: () => "project-1" });
    ws = withProject();
    const opening = new Opening(ws);
    await opening.pick("/b");
    await opening.answer("new");
    expect(calls).toContainEqual(["open_in_new_window", { path: "/b" }]);
    expect(names(calls)).not.toContain("open_project");
    expect(ws.project?.root).toBe("/a");
  });

  it("project_shown_elsewhere_only_focuses", async () => {
    const calls = bridge({ open_project: () => null, shows_project: (a) => a.path === "/a/" });
    ws = withProject();
    const opening = new Opening(ws);
    // The window's own project: nothing to ask, nothing to open.
    await opening.pick("/a/");
    expect(opening.question).toBeNull();
    expect(names(calls)).toEqual([]);
    // Another window shows it: that one came to the front, this one stays as it was.
    await opening.pick("/c");
    await opening.answer("this");
    expect(ws.project?.root).toBe("/a");
    expect(names(calls)).toEqual(["request_close", "open_project"]);
  });

  it("choose_opens_the_native_dialog", async () => {
    let chosen: string | null = null;
    const calls = bridge({ choose_project: () => chosen });
    ws = withProject();
    const opening = new Opening(ws);
    await opening.choose();
    expect(opening.question).toBeNull();
    chosen = "/b/o.ttl";
    await opening.choose();
    expect(opening.question?.name).toBe("o.ttl");
    expect(names(calls)).toEqual(["choose_project", "choose_project"]);
  });

  it("cancel_from_welcome_shows_welcome", async () => {
    const calls = bridge({
      open_project: () => {
        throw error("Cancelled");
      },
    });
    ws = new Workspace();
    const opening = new Opening(ws);
    await opening.start({ path: "/b", data_view_bench: false, origin: "Welcome" });
    await until(() => names(calls).includes("close_project_window"));
    expect(calls).toContainEqual(["close_project_window", { welcome: "Always", error: null }]);
  });

  it("cancel_after_this_window_shows_welcome", async () => {
    const calls = bridge({
      open_project: () => {
        throw error("Cancelled");
      },
    });
    ws = withProject();
    const opening = new Opening(ws);
    await opening.pick("/b");
    await opening.answer("this");
    await until(() => names(calls).includes("close_project_window"));
    expect(calls).toContainEqual(["close_project_window", { welcome: "Always", error: null }]);
  });

  it("cancel_in_new_window_closes_it", async () => {
    const calls = bridge({
      open_project: () => {
        throw error("Cancelled");
      },
    });
    ws = new Workspace();
    const opening = new Opening(ws);
    await opening.start({ path: "/b", data_view_bench: false, origin: "NewWindow" });
    await until(() => names(calls).includes("close_project_window"));
    expect(calls).toContainEqual(["close_project_window", { welcome: "Never", error: null }]);
  });

  it("cancel_button_cancels_the_opening", async () => {
    const calls = bridge({ close_project: () => 5 });
    ws = new Workspace();
    const opening = new Opening(ws);
    await opening.cancel();
    expect(calls).toContainEqual(["close_project", { discardUnsaved: true }]);
  });

  it("failed_opening_shows_welcome_with_the_error", async () => {
    const calls = bridge({
      open_project: () => {
        throw error("Io", "/b: access denied");
      },
    });
    ws = new Workspace();
    const opening = new Opening(ws);
    await opening.start({ path: "/b", data_view_bench: false, origin: "CommandLine" });
    await until(() => names(calls).includes("close_project_window"));
    expect(calls).toContainEqual(["close_project_window", { welcome: "Always", error: foreign("/b: access denied") }]);
  });

  it("close_project_shows_the_welcome_window", async () => {
    const calls = bridge({ close_project: () => 9 });
    ws = withProject();
    const opening = new Opening(ws);
    await opening.closeProject();
    expect(names(calls)).toEqual(["request_close", "close_project", "close_project_window"]);
    expect(calls).toContainEqual(["close_project_window", { welcome: "Always", error: null }]);
  });

  it("a_closing_window_takes_no_input_until_it_has_to_stay", async () => {
    let refuse: (reason: unknown) => void = () => {};
    const calls = bridge({ close_project: () => 9, close_project_window: () => new Promise((_, reject) => (refuse = reject)) });
    ws = withProject();
    const closing = new Opening(ws).closeProject();
    await until(() => names(calls).includes("close_project_window"));
    expect(document.body.hasAttribute("inert")).toBe(true);
    refuse(error("Internal", "no welcome window"));
    await closing;
    expect(document.body.hasAttribute("inert")).toBe(false);
    expect(ws.notifications.list.map((n) => n.kind)).toContain("error");
  });

  it("close_project_refused_keeps_the_window", async () => {
    // „Cancel“ in a window of the project.
    const calls = bridge({ request_close: () => false });
    ws = withProject();
    const opening = new Opening(ws);
    await opening.closeProject();
    expect(names(calls)).toEqual(["request_close"]);
    expect(ws.project?.root).toBe("/a");
  });

  it("a_second_project_does_not_take_over_a_window_that_still_opens_one", async () => {
    let finish: (info: ProjectInfo) => void = () => {};
    const calls = bridge({ open_project: () => new Promise<ProjectInfo>((resolve) => (finish = resolve)) });
    ws = new Workspace();
    const looks: (string | null)[] = [];
    ws.saved = { before: async (path) => void looks.push(path), after: async () => true };
    const opening = new Opening(ws);
    const started = opening.start({ path: "/a", data_view_bench: false, origin: "Welcome" });
    await until(() => names(calls).includes("open_project"));
    await opening.pick("/b");
    await opening.answer("this");
    expect(ws.opening).toBe(true);
    expect(ws.openingPath).toBe("/a");
    expect(looks).toEqual(["/a"]);
    expect(names(calls)).toEqual(["open_project"]);
    // The question stays: the other project can still open in a window of its own.
    expect(opening.question?.path).toBe("/b");
    await opening.answer("new");
    expect(calls).toContainEqual(["open_in_new_window", { path: "/b" }]);
    finish(project("/a"));
    await started;
    expect(ws.project?.root).toBe("/a");
  });

  it("a_workspace_refuses_a_second_opening_and_keeps_the_first", async () => {
    let finish: (info: ProjectInfo) => void = () => {};
    const calls = bridge({ open_project: () => new Promise<ProjectInfo>((resolve) => (finish = resolve)) });
    ws = new Workspace();
    const first = ws.open("/a");
    await until(() => names(calls).includes("open_project"));
    expect((await ws.open("/b", true)).type).toBe("kept");
    expect(ws.openingPath).toBe("/a");
    expect(ws.opening).toBe(true);
    finish(project("/a"));
    expect((await first).type).toBe("opened");
  });

  it("a_project_open_just_before_cancel_closes_with_its_window", async () => {
    let finish: (info: ProjectInfo) => void = () => {};
    const calls = bridge({
      open_project: () => new Promise<ProjectInfo>((resolve) => (finish = resolve)),
      close_project: () => 5,
    });
    ws = new Workspace();
    const opening = new Opening(ws);
    const started = opening.start({ path: "/a", data_view_bench: false, origin: "NewWindow" });
    await until(() => names(calls).includes("open_project"));
    const cancelled = opening.cancel();
    finish(project("/a"));
    await Promise.all([started, cancelled]);
    await until(() => names(calls).includes("close_project_window"));
    expect(calls).toContainEqual(["close_project_window", { welcome: "Never", error: null }]);
  });

  it("cancel_before_the_core_knows_the_opening_is_said_again_until_it_does", async () => {
    let finish: (reason: unknown) => void = () => {};
    let asked = 0;
    const calls = bridge({
      open_project: () => new Promise<ProjectInfo>((_, reject) => (finish = reject)),
      close_project: () => {
        asked += 1;
        if (asked < 3) throw error("NoProject");
        finish(error("Cancelled"));
        return 5;
      },
    });
    ws = new Workspace();
    const opening = new Opening(ws);
    const started = opening.start({ path: "/a", data_view_bench: false, origin: "NewWindow" });
    await until(() => names(calls).includes("open_project"));
    await Promise.all([started, opening.cancel()]);
    await until(() => names(calls).includes("close_project_window"));
    expect(asked).toBe(3);
    expect(ws.notifications.list).toEqual([]);
  });

  it("a_project_that_does_not_open_leaves_the_one_the_core_still_has", async () => {
    const calls = bridge({
      open_project: () => {
        throw error("Io", "/b: access denied");
      },
      project_info: () => project("/a"),
    });
    ws = withProject();
    const opening = new Opening(ws);
    await opening.pick("/b");
    await opening.answer("this");
    expect(ws.project?.root).toBe("/a");
    expect(names(calls)).not.toContain("close_project_window");
  });
});
