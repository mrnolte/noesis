import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import App from "./App.svelte";
import { mfgView, shownAt } from "./lib/fixtures";
import { cleanUp, mountTest, until } from "./test/helpers";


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
    await until(() => document.querySelector('[role="status"]') === null);
  });
});
