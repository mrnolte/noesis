import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { dragging } from "../drag/drag.svelte";
import EditorArea from "./EditorArea.svelte";
import { tabOf, transferOf } from "./transfer";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest, noticeText, until } from "../../test/helpers";


afterEach(() => cleanUp());

describe("tabs between windows", () => {
  it("tab_transfer_keeps_target_title_and_mode", () => {
    const ws = new Workspace();
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    const transfer = transferOf(tab, ws.session.fieldEdits);
    expect(transfer).toMatchObject({ target: { type: "Entity", iri: "http://e/Machine", name: "Machine", kind: "Class" }, mode: "source", unsaved: null });
    expect(tabOf(transfer)).toMatchObject({ target: { type: "entity", iri: "http://e/Machine" }, title: "Machine", kind: "Class", mode: "source", unsaved: null });
    expect(tabOf({ target: { type: "Ontology", doc: 3 }, mode: "editor", unsaved: null })).toEqual({ target: { type: "ontology", doc: 3 }, mode: "editor", unsaved: null, view: null });
  });

  it("transfer_keeps_folding_and_scroll", () => {
    const ws = new Workspace();
    ws.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.folding.collapsed = new Set(["description"]);
    tab.folding.expanded = new Set(["r:3:86"]);
    tab.scrollTop = 240;
    tab.focus = "r:3:86";
    // Into another window of the project: the same core, the same row keys.
    const other = new Workspace();
    const opened = tabOf(transferOf(tab, ws.session.fieldEdits));
    other.openTab(opened.target, opened.title, opened.kind);
    const moved = other.tab(other.active);
    if (!moved) throw new Error("no tab");
    other.receivedView(moved.id, opened.view);
    expect([...moved.folding.collapsed]).toEqual(["description"]);
    expect([...moved.folding.expanded]).toEqual(["r:3:86"]);
    expect([moved.scrollTop, moved.focus]).toEqual([240, "r:3:86"]);
  });

  it("a_row_of_an_annotation_is_named_for_the_other_window_as_the_core_knows_it", async () => {
    const [here, there] = [new Workspace(), new Workspace()];
    /** An own change of `ws` at `revision` gives the annotation `before` the mark `after`. */
    const change = (ws: Workspace, revision: number, before: string, after: string) =>
      ws.session.fieldEdits.inTurn("axiom:3:86", async () => ({ revision, label: null, effect: true, changed_docs: [3], created: [], renamed: [{ axiom: { doc: 3, key: 86 }, before, after }] }));
    await change(here, 5, "alpha", "zeta");
    await change(there, 6, "zeta", "omega");
    here.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    const tab = here.tab(here.active)!;
    tab.folding.expanded = new Set(["r:3:86", "n:3:86:alpha"]);
    tab.focus = "n:3:86:alpha";
    const sent = transferOf(tab, here.session.fieldEdits);
    expect(sent.view?.expanded).toEqual(["r:3:86", "n:3:86:zeta"]);
    expect(sent.view?.focus).toBe("n:3:86:zeta");
    // Named there by its own changes: at a revision with them the annotation is one it knows by another mark.
    there.revision = 6;
    there.openTab({ type: "entity", iri: "http://e/Machine" }, "Machine", "Class");
    const moved = there.tab(there.active)!;
    there.receivedView(moved.id, { ...sent.view!, expanded: ["n:3:86:omega"], focus: "n:3:86:omega" });
    expect([...moved.folding.expanded]).toEqual(["n:3:86:zeta"]);
    expect(moved.focus).toBe("n:3:86:zeta");
  });

  it("tab_from_another_window_opens_here", async () => {
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "claim_tab_drop") return 10_000;
      if (cmd === "answer_tab_drop") answers.push(args);
      return null;
    }, { shouldMockEvents: true });
    mockWindows("editor-main-1");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    mountTest(EditorArea, { target: document.body, props: { ws } });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 20));
    // Dragged over this window: the picture shows here.
    await emit("tab-drag-event", { title: "Machine", kind: "Class", at: { x: 10, y: 10 } });
    await until(() => dragging.item?.title === "Machine");
    // Released: the tab opens here, in its mode; the picture goes.
    await emit("tab-drop-event", { id: 1, tab: { target: { type: "Entity", iri: "http://e/Machine", name: "Machine", kind: "Class" }, mode: "source" }, at: { x: 10, y: 10 } });
    await until(() => ws.tabs.length === 1);
    expect(ws.active).toBe("iri:http://e/Machine");
    expect(ws.tab(ws.active)?.mode).toBe("source");
    expect(dragging.item).toBeNull();
    await until(() => answers.length === 1);
    expect(answers).toEqual([{ id: 1, answer: "Accepted" }]);
  });

  it("a_delayed_claim_does_not_open_a_tab_after_the_transfer_expires", async () => {
    let grant!: (remaining: number) => void;
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "claim_tab_drop") return new Promise((resolve) => (grant = resolve));
      if (cmd === "answer_tab_drop") answers.push(args);
      return null;
    }, { shouldMockEvents: true });
    mockWindows("editor-main-1");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    mountTest(EditorArea, { target: document.body, props: { ws } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    const clock = vi.spyOn(performance, "now").mockReturnValue(0);
    try {
      await emit("tab-drop-event", {
        id: 3,
        tab: { target: { type: "File", path: "draft.md" }, mode: "editor", unsaved: { text: "draft", saved: "", hash: "h" } },
        at: { x: 10, y: 10 },
      });
      await until(() => grant !== undefined);
      clock.mockReturnValue(11_000);
      grant(10_000);
      await until(() => answers.length === 1);
      expect(ws.tabs).toHaveLength(0);
      expect(ws.texts.get("draft.md")).toBeUndefined();
      expect(answers).toEqual([{ id: 3, answer: "Unavailable" }]);
    } finally {
      clock.mockRestore();
    }
  });

  it("an_adopted_draft_is_accepted_even_if_reporting_unsaved_text_fails", async () => {
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "claim_tab_drop") return 10_000;
      if (cmd === "answer_tab_drop") {
        answers.push(args);
        return true;
      }
      if (cmd === "set_unsaved_text") throw new Error("Window unavailable");
      return null;
    }, { shouldMockEvents: true });
    mockWindows("editor-main-1");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    mountTest(EditorArea, { target: document.body, props: { ws } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    await emit("tab-drop-event", {
      id: 4,
      tab: { target: { type: "File", path: "draft.md" }, mode: "editor", unsaved: { text: "draft", saved: "", hash: "h" } },
      at: { x: 10, y: 10 },
    });
    await until(() => answers.length === 1);
    expect(answers).toEqual([{ id: 4, answer: "Accepted" }]);
    expect(ws.tabs).toHaveLength(1);
    expect(ws.texts.get("draft.md")?.text).toBe("draft");
  });

  it("a_tab_whose_origin_stopped_waiting_stays_in_both_windows_and_says_so", async () => {
    mockIPC((cmd) => {
      if (cmd === "claim_tab_drop") return 10_000;
      if (cmd === "answer_tab_drop") return false;
      return null;
    }, { shouldMockEvents: true });
    mockWindows("editor-main-1");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    mountTest(EditorArea, { target: document.body, props: { ws } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    await emit("tab-drop-event", {
      id: 5,
      tab: { target: { type: "File", path: "draft.md" }, mode: "editor", unsaved: { text: "draft", saved: "", hash: "h" } },
      at: { x: 10, y: 10 },
    });
    await until(() => ws.notice !== null);
    expect(noticeText(ws)).toBe("draft.md Also Stays in the Other Window");
    expect(ws.tabs).toHaveLength(1);
    expect(ws.texts.get("draft.md")?.text).toBe("draft");
  });

  it("a_drop_that_opens_no_tab_leaves_no_draft_behind", async () => {
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "claim_tab_drop") return 10_000;
      if (cmd === "answer_tab_drop") {
        answers.push(args);
        return true;
      }
      return null;
    }, { shouldMockEvents: true });
    mockWindows("editor-main-1");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    vi.spyOn(ws, "openTab").mockImplementation(() => {});
    mountTest(EditorArea, { target: document.body, props: { ws } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    await emit("tab-drop-event", {
      id: 6,
      tab: { target: { type: "File", path: "draft.md" }, mode: "editor", unsaved: { text: "draft", saved: "", hash: "h" } },
      at: { x: 10, y: 10 },
    });
    await until(() => answers.length === 1);
    expect(answers).toEqual([{ id: 6, answer: "Unavailable" }]);
    expect(ws.texts.get("draft.md")).toBeUndefined();
  });

  it("the_destination_replies_with_conflict_and_retains_its_draft", async () => {
    const answers: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "claim_tab_drop") return 10_000;
      if (cmd === "answer_tab_drop") answers.push(args);
      return null;
    }, { shouldMockEvents: true });
    mockWindows("editor-main-1");
    const ws = new Workspace();
    ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: true };
    ws.texts.seed("draft.md", { text: "First draft", saved: "", hash: "h" });
    ws.openTab({ type: "file", path: "draft.md" });
    mountTest(EditorArea, { target: document.body, props: { ws } });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 20));
    await emit("tab-drop-event", {
      id: 2,
      tab: { target: { type: "File", path: "draft.md" }, mode: "editor", unsaved: { text: "Second draft", saved: "", hash: "h" } },
      at: { x: 10, y: 10 },
    });
    await until(() => answers.length === 1);
    expect(ws.texts.get("draft.md")?.text).toBe("First draft");
    expect(ws.tabs).toHaveLength(1);
    expect(answers).toEqual([{ id: 2, answer: "ConflictingText" }]);
  });
});
