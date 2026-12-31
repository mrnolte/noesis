import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { ProjectInfo } from "../lib/api/bindings";
import { answerFor, invalidateAnswers, setPopupFrom } from "../lib/popup/answers";
import ToolPage from "../tool/ToolPage.svelte";
import EditorPage from "./EditorPage.svelte";
import { foreign } from "../lib/i18n/i18n.svelte";
import { cleanUp, mountTest, until } from "../test/helpers";

afterEach(async () => {
  await cleanUp();
  setPopupFrom(() => null);
});

const project: ProjectInfo = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };

/** The core of a project window whose current ontology is 3; `asked` hears from where references are looked up,
 *  `goal` what it is to select. */
function core(asked: (from: unknown) => void, startup: Record<string, unknown>, goal: (goal: unknown) => void = () => {}): string[] {
  const calls: string[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push(cmd);
      switch (cmd) {
        case "view_reference":
          asked((args as { from: unknown }).from);
          return { iri: "http://e/A", annotations: [], axioms: [] };
        case "select_in_project_window":
          return goal((args as { goal: unknown }).goal);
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
    const calls = core((f) => (from = f), { tool_startup: { id: "classes", slot: "lt", owner: "main", active: null } });
    mockWindows("tool-main-1");
    mountTest(ToolPage, { target: document.body });
    await until(() => calls.includes("ready"));
    invalidateAnswers();
    await answerFor({ type: "entity", iri: "http://e/A" }, 5);
    expect(from).toBe(3);
  });

  /** The tool window of the classes A and B; its project window shows A when the window asks what to start with. */
  function classesTool(onStartup: () => Promise<void>, id = "classes", kind = "Class", taken: () => unknown = () => null) {
    const node = (name: string) => ({ iri: `http://e/${name}`, name, shown: { text: name, lang: null }, kind, imported: false, origin: "Current", children: 0 });
    const entity = (name: string) => ({ type: "Entity", iri: `http://e/${name}`, name, kind });
    const calls: string[] = [];
    mockIPC(
      async (cmd, args) => {
        calls.push(cmd);
        if (cmd === "project_info") return project;
        if (cmd === "undo_state") return { revision: 5, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        if (cmd === "stream_state") return { seq: 0, tasks: { revision: 5, tasks: [] } };
        if (cmd === "entity_path") {
          const { iri, only } = args as { iri: string; only: string | null };
          return only !== null && only !== kind ? null : { kind, path: [iri], places: [iri === "http://e/A" ? 0 : 1] };
        }
        if (cmd === "entity_kinds") return { revision: 5, kinds: [{ kind, count: 2 }] };
        if (cmd === "take_tool_goal") return taken();
        if (cmd === "entity_children") return { revision: 5, total: 2, offset: 0, nodes: [node("A"), node("B")] };
        if (cmd !== "tool_startup") return null;
        await onStartup();
        return { id, slot: "lt", owner: "main", active: entity("A") };
      },
      { shouldMockEvents: true },
    );
    mockWindows("tool-main-1");
    mountTest(ToolPage, { target: document.body });
    return { calls, entity };
  }
  /** The class „Locate“ selects: the one the active tab of the project window shows. */
  async function located() {
    const locate = () => document.querySelector<HTMLButtonElement>('button[aria-label="Locate Current Entity"]');
    await until(() => locate()?.disabled === false && document.querySelectorAll('[role="treeitem"]').length > 0);
    locate()?.click();
    const selected = () => [...document.querySelectorAll('[role="treeitem"][aria-selected="true"]')].map((row) => row.textContent?.trim());
    await until(() => selected().length > 0);
    return selected();
  }

  it("a_tool_window_starts_with_the_active_tab_of_its_project_window", async () => {
    classesTool(async () => {});
    expect(await located()).toEqual([expect.stringContaining("A")]);
  });

  it("a_change_of_the_active_tab_while_a_tool_window_starts_counts", async () => {
    const tool = classesTool(() => emit("active-target-event", { target: tool.entity("B") }));
    expect(await located()).toEqual([expect.stringContaining("B")]);
  });

  it("a_list_of_one_kind_in_its_own_window_locates_its_entity", async () => {
    // The kind of the active tab comes along: the button of a list of another kind than classes works too.
    classesTool(async () => {}, "individuals", "NamedIndividual");
    expect(await located()).toEqual([expect.stringContaining("A")]);
  });

  it("a_tab_is_selected_in_the_entities_window_that_shows_and_one_that_starts", async () => {
    const entity = (name: string, root = "/p") => ({ project: root, goal: { type: "Entity", iri: `http://e/${name}` } });
    let goal: unknown = entity("A");
    const selected = () => [...document.querySelectorAll('[role="treeitem"][aria-selected="true"]')].map((row) => row.textContent?.trim()).join();
    // Told while the window does not know yet which list it has.
    classesTool(() => emit("tool-goal-event", null), "entities", "Class", () => {
      const taken = goal;
      goal = null;
      return taken;
    });
    await until(() => selected().includes("A"));
    goal = entity("B");
    await emit("tool-goal-event", null);
    await until(() => selected().includes("B"));
    // Another project came meanwhile: nothing of it.
    goal = entity("A", "/other");
    await emit("tool-goal-event", null);
    await until(() => goal === null);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(selected()).toContain("B");
  });

  it("a_tab_of_an_editor_window_leads_to_the_lists_of_its_project_window", async () => {
    const asked: unknown[] = [];
    const entity = { target: { type: "Entity", iri: "http://e/A" }, title: "A", kind: "Class", mode: "editor", text: null, view: null };
    core(() => {}, { editor_startup: { owner: "main", drop_id: null, part: null, tabs: [entity] } }, (goal) => asked.push(goal));
    mockWindows("editor-1");
    mountTest(EditorPage, { target: document.body });
    await until(() => document.querySelector('button[aria-label="Tab Actions"]') !== null);
    document.querySelector<HTMLButtonElement>('button[aria-label="Tab Actions"]')?.click();
    const entries = () => [...document.querySelectorAll<HTMLElement>('[role^="menuitem"]')];
    await until(() => entries().length > 0);
    // Nothing to maximize there: it has no tool windows.
    expect(entries().map((e) => e.textContent?.trim()).join("|")).not.toContain("Maximize Editor");
    entries().find((e) => e.textContent?.includes("Select in Entities"))?.click();
    await until(() => asked.length === 1);
    expect(asked).toEqual([{ project: "/p", goal: { type: "Entity", iri: "http://e/A" } }]);
  });

  it("problems_asked_for_reach_a_window_that_shows_and_one_that_starts", async () => {
    const problem = (id: string, root = "/p") => ({ project: root, goal: { type: "Problems", ids: [id] } });
    let goal: unknown = problem("a");
    const asked: string[][] = [];
    mockIPC(
      async (cmd, args) => {
        if (cmd === "project_info") return project;
        if (cmd === "undo_state") return { revision: 5, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        if (cmd === "stream_state") return { seq: 0, tasks: { revision: 5, tasks: [] } };
        if (cmd === "tool_startup") {
          // Told while the window does not know its project yet.
          await emit("tool-goal-event", null);
          return { id: "problems", slot: "b", owner: "main", active: null };
        }
        if (cmd === "problem_summary") return { revision: 5, stand: 1, partial: false, positioned: true, failed: null, groups: [] };
        if (cmd === "problem_spot") {
          asked.push((args as { ids: string[] }).ids);
          return { revision: 5, stand: 1, spot: { type: "Hidden", by: ["Text"] } };
        }
        if (cmd === "take_tool_goal") {
          const taken = goal;
          goal = null;
          return taken;
        }
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("tool-main-1");
    mountTest(ToolPage, { target: document.body });
    await until(() => asked.length === 1);
    goal = problem("b");
    await emit("tool-goal-event", null);
    await until(() => asked.length === 2);
    expect(asked).toEqual([["a"], ["b"]]);
    // Another project came meanwhile: not its problems.
    goal = problem("c", "/other");
    await emit("tool-goal-event", null);
    await until(() => goal === null);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(asked).toHaveLength(2);
  });

  it("a_problems_window_of_its_own_lists_what_a_pill_counted", async () => {
    const counted = (ids: string[], title: string, root = "/p") => ({ project: root, goal: { type: "Counted", ids, title } });
    let goal: unknown = counted(["a", "b"], "Machine");
    const found = (id: string) => ({ id, rule: "r", severity: "Warning", locations: [], message: foreign(`Problem ${id}`), detail: null, related: [], fixes: [], suppressible: true });
    mockIPC(
      (cmd, args) => {
        if (cmd === "project_info") return project;
        if (cmd === "undo_state") return { revision: 5, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        if (cmd === "stream_state") return { seq: 0, tasks: { revision: 5, tasks: [] } };
        if (cmd === "tool_startup") return { id: "problems", slot: "b", owner: "main", active: null };
        if (cmd === "problem_summary") return { revision: 5, stand: 1, partial: false, positioned: true, failed: null, groups: [] };
        if (cmd === "problem_spot") return { revision: 5, stand: 1, spot: { type: "Hidden", by: ["Text"] } };
        if (cmd === "diagnostics_by_id") return (args as { ids: string[] }).ids.map(found);
        if (cmd === "problem_groups") {
          const ids = (args as { sources: { ids: string[] }[] }).sources[0].ids;
          return { revision: 5, stand: 1, partial: false, groups: [{ key: { type: "All" }, entity: null, counts: { error: 0, warning: ids.length, weak_warning: 0, info: 0 }, ids }] };
        }
        if (cmd === "take_tool_goal") {
          const taken = goal;
          goal = null;
          return taken;
        }
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("tool-main-1");
    mountTest(ToolPage, { target: document.body });
    const rows = () => [...document.querySelectorAll(".pr > .msg")].map((row) => row.textContent);
    const chip = () => document.querySelector(".fchip .fl")?.textContent ?? null;
    await until(() => rows().length === 2);
    expect([rows(), chip()]).toEqual([["Problem a", "Problem b"], "Machine"]);
    goal = counted(["c"], "Asset");
    await emit("tool-goal-event", null);
    await until(() => chip() === "Asset" && rows().length === 1);
    // Another project came meanwhile: not its problems.
    goal = counted(["a"], "Other", "/other");
    await emit("tool-goal-event", null);
    await until(() => goal === null);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(chip()).toBe("Asset");
    // One problem to go to can be any: the filter ends.
    goal = { project: "/p", goal: { type: "Problems", ids: ["x"] } };
    await emit("tool-goal-event", null);
    await until(() => chip() === null);
  });

  it("a_tool_window_that_cannot_start_closes_instead_of_staying_hidden", async () => {
    const calls: string[] = [];
    mockIPC(
      (cmd) => {
        calls.push(cmd);
        if (cmd === "tool_startup") return { id: "classes", slot: "lt", owner: "main", active: null };
        if (cmd === "project_info") return Promise.reject(new Error("no project"));
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("tool-main-1");
    mountTest(ToolPage, { target: document.body });
    await until(() => calls.includes("plugin:window|close"));
    expect(calls).not.toContain("ready");
  });

  it("an_editor_window_with_nothing_left_to_show_closes_instead_of_showing_empty", async () => {
    const part = { tabs: [{ id: "t", target: { type: "Ontology", path: "gone.ttl" }, title: "gone", kind: "Ontology" }] };
    const calls = core(() => {}, { editor_startup: { owner: "main", drop_id: null, part, tabs: [] } });
    mockWindows("editor-1");
    mountTest(EditorPage, { target: document.body });
    await until(() => calls.includes("plugin:window|close"));
    expect(calls).not.toContain("ready");
  });
});
