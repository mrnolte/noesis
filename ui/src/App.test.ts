import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import App from "./App.svelte";
import { mfgView, shownAt } from "./lib/fixtures";
import { cleanUp, emitCore, mountTest, until } from "./test/helpers";
import { foreign } from "./lib/i18n/i18n.svelte";


afterEach(() => cleanUp());

describe("App", () => {
  it("renders the product name without a project", async () => {
    mockIPC(() => null, { shouldMockEvents: true });
    mockWindows("main");
    mountTest(App, { target: document.body });
    await tick();
    expect(document.body.textContent).toContain("Noesis");
  });

  it("project_from_the_command_line_opens_with_its_current_ontology", async () => {
    const calls: string[] = [];
    mockIPC(
      (cmd) => {
        calls.push(cmd);
        switch (cmd) {
          case "startup":
            return { path: "/p", data_view_bench: false };
          case "open_project":
            return {
              revision: 4,
              root: "/p",
              documents: [{ id: 3, path: shownAt("/p/ontologies/mfg.ttl"), origin: { type: "Project" } }],
              current: 3,
            };
          case "view_ontology":
            return mfgView(4);
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "entity_kinds":
            return { revision: 4, kinds: [{ kind: "Class", count: 0 }] };
          case "project_files":
            return { revision: 4, folder: "", entries: [] };
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    await until(() => document.querySelector('[role="tab"]') !== null);
    expect(calls).toContain("open_project");
    await until(() => (document.querySelector(".status")?.textContent ?? "").includes("mfg"));
    expect(document.querySelector('[role="tab"]')?.textContent).toContain("mfg");
  });

  it("a_detached_tool_of_another_project_opens_nothing", async () => {
    mockIPC(
      (cmd) => {
        switch (cmd) {
          case "startup":
            return { path: "/p", data_view_bench: false };
          case "open_project":
            return {
              revision: 4,
              root: "/p",
              documents: [{ id: 3, path: shownAt("/p/ontologies/mfg.ttl"), origin: { type: "Project" } }],
              current: 3,
            };
          case "view_ontology":
            return mfgView(4);
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "entity_kinds":
            return { revision: 4, kinds: [{ kind: "Class", count: 0 }] };
          case "project_files":
            return { revision: 4, folder: "", entries: [] };
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    const tabs = () => [...document.querySelectorAll('[role="tab"]')].map((tab) => tab.textContent ?? "");
    await until(() => tabs().length === 1);
    const entity = (name: string) => ({ type: "Entity", iri: `http://example.org/${name}`, name, kind: "Class" });
    // The project window changed its project after the click in the tool window.
    await emit("tool-open-event", { project: "/other", target: { type: "Tab", target: entity("Pump"), line: null } });
    await emit("tool-select-event", { project: "/other", target: entity("Motor") });
    await emit("tool-open-event", { project: "/p", target: { type: "Tab", target: entity("Valve"), line: null } });
    await until(() => tabs().length > 1);
    expect(tabs().filter((tab) => /Pump|Motor/.test(tab))).toEqual([]);
    expect(tabs().some((tab) => tab.includes("Valve"))).toBe(true);
  });

  it("the_benchmark_from_the_command_line_waits_for_the_open_project", async () => {
    let opened = () => {};
    const open = new Promise<void>((resolve) => (opened = resolve));
    let opening = false;
    mockIPC(
      async (cmd) => {
        switch (cmd) {
          case "startup":
            return { path: "/p", data_view_bench: true };
          case "open_project":
            opening = true;
            await open;
            return {
              revision: 4,
              root: "/p",
              documents: [{ id: 3, path: shownAt("/p/ontologies/mfg.ttl"), origin: { type: "Project" } }],
              current: 3,
            };
          case "view_ontology":
            return mfgView(4);
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "entity_kinds":
            return { revision: 4, kinds: [{ kind: "Class", count: 0 }] };
          case "project_files":
            return { revision: 4, folder: "", entries: [] };
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    const dialog = () => document.querySelector('[role="dialog"][aria-label="Data View Benchmark"]');
    await until(() => opening);
    await tick();
    expect(dialog()).toBeNull();
    opened();
    // Its own tab comes after the one opening shows, so the list it scrolls is in front.
    await until(() => dialog() !== null);
    await until(() => (document.querySelector('[role="tab"][aria-selected="true"]')?.textContent ?? "").includes("Big"));
  });

  it("showing_the_problems_window_focuses_it", async () => {
    // More problems than the list of a pill shows: its last line opens the Problems window.
    const goals: unknown[] = [];
    const problems = Array.from({ length: 51 }, (_, i) => ({ id: `d${i}`, rule: "r", severity: "Warning", anchor: { type: "Document", doc: 3 }, counted: true }));
    mockIPC(
      (cmd, args) => {
        if (cmd === "set_tool_goal") goals.push((args as { goal: unknown }).goal);
        switch (cmd) {
          case "startup":
            return { path: "/p", data_view_bench: false };
          case "open_project":
            return {
              revision: 4,
              root: "/p",
              documents: [{ id: 3, path: shownAt("/p/ontologies/mfg.ttl"), origin: { type: "Project" } }],
              current: 3,
            };
          case "view_ontology":
            return mfgView(4);
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "entity_kinds":
            return { revision: 4, kinds: [{ kind: "Class", count: 0 }] };
          case "project_files":
            return { revision: 4, folder: "", entries: [] };
          case "view_problems":
            return { revision: 4, partial: false, problems };
          case "problem_summary":
            return { revision: 4, stand: 1, partial: false, groups: [], failed: null };
          case "diagnostics_by_id":
            return (args as { ids: string[] }).ids.map((id) => ({
              id,
              rule: "r",
              severity: "Warning",
              locations: [],
              message: foreign(id),
              detail: null,
              related: [],
              fixes: [],
              suppressible: true,
            }));
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    await until(() => document.querySelector(".pp .pill .w") !== null);
    document.querySelector(".pp .wrap")?.dispatchEvent(new Event("pointerenter"));
    await until(() => document.querySelector(".pp .more") !== null);
    const inProblems = () => document.activeElement?.closest("[data-tool]")?.getAttribute("data-tool") === "problems";
    expect(inProblems()).toBe(false);
    document.querySelector<HTMLButtonElement>(".pp .more")?.click();
    await until(inProblems);
    // In a window of its own, hidden: that window opens and is told, none docked later.
    const change = (change: unknown) => emit("tool-change-event", { id: "problems", change });
    await change({ type: "Mode", mode: "window" });
    await tick();
    // The filter of the pill goes with it.
    expect(goals.splice(0)).toMatchObject([{ project: "/p", goal: { type: "Counted", title: "mfg" } }]);
    await change({ type: "Hide" });
    await tick();
    document.querySelector<HTMLButtonElement>(".pp .pill")?.click();
    await until(() => goals.length === 1);
    expect(goals[0]).toMatchObject({ project: "/p", goal: { type: "Counted", title: "mfg", ids: expect.arrayContaining(["d0", "d50"]) } });
  });

  /** A project window whose active tab shows the ontology 3 and whose trees list one class, once `listed`. */
  async function projectWindow(listed: Promise<void> = Promise.resolve()) {
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    const leaf = { iri: "http://e/CNC", name: "CNC", shown: { text: "CNC", lang: null }, kind: "Class", imported: false, origin: "Current", children: 0 };
    mockIPC(
      (cmd, args) => {
        calls.push({ cmd, args: args as Record<string, unknown> });
        switch (cmd) {
          case "startup":
            return { path: "/p", data_view_bench: false };
          case "open_project":
            return { revision: 4, root: "/p", documents: [{ id: 3, path: shownAt("/p/ontologies/mfg.ttl"), origin: { type: "Project" } }], current: 3 };
          case "view_ontology":
            return mfgView(4);
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "entity_kinds":
            return listed.then(() => ({ revision: 4, kinds: [{ kind: "Class", count: 1 }] }));
          case "entity_children":
            return { revision: 4, total: 1, offset: 0, nodes: [leaf] };
          case "entity_path":
            return { kind: "Class", path: ["http://e/CNC"], places: [0] };
          case "project_files":
            return { revision: 4, folder: "", entries: [] };
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    await until(() => document.querySelector('[role="tab"][aria-selected="true"]') !== null);
    return { calls, of: (cmd: string) => calls.filter((call) => call.cmd === cmd).map((call) => call.args) };
  }
  const entityGoal = (project: string) => ({ asked: { project, goal: { type: "Entity", iri: "http://e/CNC" } } });
  const selectedEntity = () => document.querySelector('[data-tool="entities"] [role="treeitem"][aria-selected="true"]')?.textContent ?? "";

  it("a_tab_of_an_editor_window_is_selected_in_the_project_window", async () => {
    const { of } = await projectWindow();
    // Another project came into this window meanwhile: nothing of it is selected.
    await emit("select-in-list-event", entityGoal("/other"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(of("entity_path")).toEqual([]);
    await emit("select-in-list-event", entityGoal("/p"));
    await until(() => selectedEntity().includes("CNC"));
  });

  it("a_tab_is_selected_in_a_list_in_its_own_window", async () => {
    const { calls, of } = await projectWindow();
    await emit("tool-change-event", { id: "entities", change: { type: "Mode", mode: "window" } });
    await until(() => of("open_tool_window").some((args) => args.id === "entities"));
    const opened = of("open_tool_window").length;
    // Its window is told and comes to the front.
    await emit("select-in-list-event", entityGoal("/p"));
    await until(() => of("open_tool_window").length === opened + 1);
    expect(of("set_tool_goal")).toEqual([{ goal: entityGoal("/p").asked }]);
    // Hidden, it opens and takes it as it starts.
    await emit("tool-change-event", { id: "entities", change: { type: "Hide" } });
    await tick();
    await emit("select-in-list-event", entityGoal("/p"));
    await until(() => of("open_tool_window").length === opened + 2);
    expect(of("set_tool_goal")).toEqual([{ goal: entityGoal("/p").asked }, { goal: entityGoal("/p").asked }]);
    expect(calls.findLastIndex((call) => call.cmd === "set_tool_goal")).toBeLessThan(calls.findLastIndex((call) => call.cmd === "open_tool_window"));
  });

  it("a_list_that_still_loads_selects_what_was_asked_though_the_project_changed", async () => {
    let answer: () => void = () => {};
    const waits = new Promise<void>((resolve) => (answer = resolve));
    const { of } = await projectWindow(waits);
    await emit("select-in-list-event", entityGoal("/p"));
    await tick();
    // Its name changed, not the project.
    await emitCore("ProjectRenamed", { name: "Plant" });
    await until(() => document.body.textContent?.includes("Plant") === true);
    expect(of("entity_path")).toEqual([]);
    answer();
    await until(() => selectedEntity().includes("CNC"));
  });

  it("status bar shows the format the core read", async () => {
    mockIPC(
      (cmd) => {
        switch (cmd) {
          case "startup":
            return { path: "/p", data_view_bench: false };
          case "open_project":
            // OWL/XML in an `.owl` file: the extension alone would say RDF/XML.
            return {
              revision: 4,
              root: "/p",
              documents: [{ id: 3, path: shownAt("/p/ontologies/mfg.owl"), origin: { type: "Project" }, name: "mfg", format: "OWL/XML" }],
              current: 3,
            };
          case "view_ontology":
            return mfgView(4);
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "entity_kinds":
            return { revision: 4, kinds: [{ kind: "Class", count: 0 }] };
          case "project_files":
            return { revision: 4, folder: "", entries: [] };
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    await until(() => document.querySelector('[title="File Format"]') !== null);
    expect(document.querySelector('[title="File Format"]')?.textContent).toBe("OWL/XML");
  });

  it("a_tool_window_whose_own_window_does_not_start_stays_in_the_project_window", async () => {
    mockIPC(
      (cmd) => {
        switch (cmd) {
          case "startup":
            return { path: "/p", data_view_bench: false };
          case "open_project":
            return { revision: 4, root: "/p", documents: [], current: null, name: "p", has_settings: true };
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "entity_kinds":
            return { revision: 4, kinds: [{ kind: "Class", count: 0 }] };
          case "project_files":
            return { revision: 4, folder: "", entries: [] };
          case "open_tool_window":
            return Promise.reject({ code: "Internal", message: foreign("Its Window Did Not Start") });
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    const project = () => document.querySelector('section[aria-label="Project"]');
    await until(() => project() !== null);
    document.querySelector<HTMLElement>('[aria-label="Project Options"]')?.click();
    await until(() => document.querySelector('[data-action="tool.viewMode"]') !== null);
    document.querySelector<HTMLElement>('[data-action="tool.viewMode"]')?.click();
    await tick();
    const entry = [...document.querySelectorAll<HTMLElement>('[data-action="tool.viewMode"]')].find((e) => e.textContent?.includes("Window"));
    entry?.click();
    await until(() => document.querySelector(".balloon") !== null);
    expect(document.querySelector(".balloon")?.textContent).toContain("Project Stays in the Project Window: Its Window Did Not Start");
    await until(() => project() !== null);
  });

  it("opening_shows_the_final_structure", async () => {
    let open = null as ((info: unknown) => void) | null;
    mockIPC(
      (cmd) => {
        switch (cmd) {
          case "startup":
            return { path: "/p/acme", data_view_bench: false };
          case "open_project":
            return new Promise((resolve) => (open = resolve));
          case "undo_state":
            return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
          case "entity_kinds":
            return { revision: 4, kinds: [{ kind: "Class", count: 0 }] };
          case "project_files":
            return { revision: 4, folder: "", entries: [] };
          default:
            return null;
        }
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    mountTest(App, { target: document.body });
    await until(() => open !== null);
    // Tool windows and the editor stand at their place with skeletons, the label and Cancel above.
    await until(() => document.querySelector('[role="status"]') !== null);
    expect(document.querySelector('[role="status"]')?.textContent).toContain("Opening acme…");
    expect(document.querySelectorAll(".skeleton").length).toBeGreaterThanOrEqual(2);
    expect(document.querySelector(".skeleton.late")).toBeNull();
    expect(document.querySelector('[role="progressbar"]')).not.toBeNull();
    open?.({ revision: 4, root: "/p/acme", documents: [], current: null, name: "acme", has_settings: true });
    await until(() => !document.body.textContent!.includes("Opening acme…"));
  });
});
