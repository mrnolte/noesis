import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { ProjectInfo } from "../lib/api/bindings";
import { answerFor, invalidateAnswers, setPopupFrom } from "../lib/popup/answers";
import ToolPage from "../tool/ToolPage.svelte";
import EditorPage from "./EditorPage.svelte";
import { cleanUp, mountTest, until } from "../test/helpers";

afterEach(async () => {
  await cleanUp();
  setPopupFrom(() => null);
});

const project: ProjectInfo = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };

/** The core of a project window whose current ontology is 3; `asked` hears from where references are looked up. */
function core(asked: (from: unknown) => void, startup: Record<string, unknown>): string[] {
  const calls: string[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push(cmd);
      switch (cmd) {
        case "view_reference":
          asked((args as { from: unknown }).from);
          return { iri: "http://e/A" };
        case "project_info":
          return project;
        case "undo_state":
          return { revision: 5, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        case "stream_state":
          return { seq: 0, tasks: { revision: 5, tasks: [] } };
        default:
          return startup[cmd] ?? null;
      }
    },
    { shouldMockEvents: true },
  );
  return calls;
}

describe("windows of a project", () => {
  it("popups_of_an_editor_window_look_up_references_from_the_current_ontology", async () => {
    let from: unknown = "not asked";
    const calls = core((f) => (from = f), { editor_startup: { owner: "main", drop_id: null, part: null, tabs: [] } });
    mockWindows("editor-1");
    mountTest(EditorPage, { target: document.body });
    // Started: it has the project.
    await until(() => calls.includes("ready"));
    invalidateAnswers();
    await answerFor({ type: "entity", iri: "http://e/A" }, 5);
    expect(from).toBe(3);
  });

  it("popups_of_a_tool_window_look_up_references_from_the_current_ontology", async () => {
    let from: unknown = "not asked";
    const calls = core((f) => (from = f), { tool_startup: { id: "classes", slot: "lt" } });
    mockWindows("tool-main-classes");
    mountTest(ToolPage, { target: document.body });
    await until(() => calls.includes("ready"));
    invalidateAnswers();
    await answerFor({ type: "entity", iri: "http://e/A" }, 5);
    expect(from).toBe(3);
  });
});
