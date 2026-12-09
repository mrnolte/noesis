import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import type { ModelChanged, SourceView } from "../api/bindings";
import { Workspace } from "../shell/workspace.svelte";
import SourceEditor from "./SourceEditor.svelte";
import { cleanUp, emitCore, mountTest, until } from "../../test/helpers";
import { shownAt } from "../fixtures";

let ws: Workspace | null = null;

afterEach(() => cleanUp({ afterUnmount: () => {
  ws?.stop();
  ws = null;
} }));

const TEXT = "@prefix : <http://e/a#> .\n:A a <http://www.w3.org/2002/07/owl#Class> .\n";

function source(partial: boolean): SourceView {
  return {
    revision: partial ? 4 : 5,
    partial,
    doc: { id: 3, name: "a.ttl", path: shownAt("/p/a.ttl"), editable: true, dirty: false, origin: { type: "Project" } } as SourceView["doc"],
    format: "Turtle",
    language: "turtle",
    text: TEXT,
    editable: !partial,
    reason: partial ? "The source text is being mapped; you can edit it once that is done" : null,
  };
}

function mapped(): ModelChanged {
  return {
    revision: 5,
    label: "Map Source Text",
    changed_docs: [],
    changed_iris: [],
    headers: [],
    prefixes: [],
    texts: [3],
    saved: [],
    current_ontology: false,
    current: null,
    documents_added: [],
    documents_removed: [],
    documents_moved: [],
    undo_forgotten: [],
    axioms: { added: [], removed: [], replaced: [] },
    rerender: true,
    input: null,
  };
}

describe("source editor", () => {
  it("source_text_shows_while_mapping_and_becomes_editable", async () => {
    const answer = { current: source(true) };
    mockIPC(
      (cmd) => {
        if (cmd === "view_source") return answer.current;
        if (cmd === "source_decorations") return { revision: answer.current.revision, highlights: [], folds: [], broken: [] };
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });

    // The text as it was read, read-only, with the reason in the bar.
    await until(() => (document.querySelector(".cm-content")?.textContent ?? "").includes(":A a"));
    expect(document.querySelector(".src-bar")?.textContent).toContain("being mapped");
    expect(document.querySelector(".cm-content")?.getAttribute("contenteditable")).toBe("false");

    // Mapped: loaded anew, editable, no bar, without switching modes.
    answer.current = source(false);
    await emitCore("ModelChanged", mapped());
    await until(() => document.querySelector(".src-bar") === null);
    expect(document.querySelector(".cm-content")?.getAttribute("contenteditable")).toBe("true");
  });

  it("source_offers_the_actions_of_its_problems", async () => {
    // `:A` in line 2 is marked with one problem that has a fix.
    const from = TEXT.indexOf(":A a");
    const diagnostic = {
      id: "d1",
      rule: "owl.undeclared-entity",
      severity: "Warning",
      locations: [],
      message: [{ type: "Text", value: "A is not declared" }],
      detail: [],
      related: [],
      fixes: [{ title: [{ type: "Text", value: "Declare A" }], kind: { type: "Change", components: 1 } }],
      suppressible: true,
    };
    mockIPC(
      (cmd) => {
        if (cmd === "view_source") return source(false);
        if (cmd === "source_decorations") {
          return { revision: 5, highlights: [], folds: [], broken: [], problems: [{ from, to: from + 2, severity: "Warning", ids: ["d1"] }] };
        }
        if (cmd === "diagnostics_by_id") return [diagnostic];
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 5, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => document.querySelector("[data-problems]") !== null);

    // Right click on the mark: its fixes and the rest of the menu.
    const mark = document.querySelector<HTMLElement>("[data-problems]");
    mark?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
    await until(() => (document.body.textContent ?? "").includes("Declare A"));
    expect(document.body.textContent).toContain("Suppress Here");
    expect(document.body.textContent).toContain("Disable Rule owl.undeclared-entity");

    // Alt+Enter where there is none: a note, nothing else.
    const content = document.querySelector<HTMLElement>(".cm-content");
    content?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: true, bubbles: true, cancelable: true }));
    await until(() => (ws?.notifications.balloons ?? []).some((n) => n.text === "No Problems Here"));
  });

  it("text_being_mapped_asks_for_its_colors_again_once_they_can_be_had", async () => {
    let asked = 0;
    mockIPC(
      (cmd) => {
        if (cmd === "view_source") return source(true);
        if (cmd === "source_decorations") {
          asked += 1;
          return { revision: 4, highlights: [], folds: [], broken: [], problems: [], provisional: true };
        }
        return null;
      },
      { shouldMockEvents: true },
    );
    mockWindows("main");
    ws = new Workspace();
    ws.listen();
    ws.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active);
    if (!tab) throw new Error("no tab");
    tab.mode = "source";
    mountTest(SourceEditor, { target: document.body, props: { ws, tab } });
    await until(() => asked > 0);
    const before = asked;

    // Another document's colors: not this editor's.
    await emitCore("ProvisionalColors", { doc: 7 });
    await new Promise((resolve) => setTimeout(resolve, 120));
    expect(asked).toBe(before);

    await emitCore("ProvisionalColors", { doc: 3 });
    await until(() => asked > before);
  });
});
