import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import EditorArea from "./EditorArea.svelte";
import { Workspace } from "./workspace.svelte";
import { cleanUp, mountTest } from "../../test/helpers";


afterEach(() => cleanUp());

function area(ws: Workspace) {
  mockIPC(() => null, { shouldMockEvents: true });
  mockWindows("main");
  mountTest(EditorArea, { target: document.body, props: { ws } });
  flushSync();
}

describe("editor area", () => {
  it("empty_group_shows_hints", () => {
    const ws = new Workspace();
    const toggle = vi.fn();
    ws.shell = { maximized: () => false, toggleMaximized: toggle, selectInProject: vi.fn(), selectFileInProject: vi.fn(), selectInEntities: vi.fn() };
    area(ws);
    // No bar, hints in the middle; a double click there maximizes the editor.
    expect(document.querySelector(".etabs")).toBeNull();
    const empty = document.querySelector<HTMLElement>("[data-group] .empty");
    expect([...(empty?.querySelectorAll("dt") ?? [])].map((d) => d.textContent)).toEqual(["Entities", "Project", "Filter a Tool Window", "Reopen Closed Tab"]);
    expect(empty?.textContent).toContain("Drag Entities or Files Here to Open Them");
    empty?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(toggle).toHaveBeenCalledOnce();
  });

  it("drag_entity_row_into_editor", () => {
    const ws = new Workspace();
    area(ws);
    expect(ws.editorDrop).not.toBeNull();
    // A row released on the empty group opens there; on a bar, at the gap; at a side, in a new group.
    ws.editorDrop?.drop({ type: "move", group: "g1", index: 0 }, [{ target: { type: "entity", iri: "http://e/Machine" }, title: "Machine", kind: "Class" }]);
    expect(ws.editors.group("g1")?.tabs).toEqual(["iri:http://e/Machine"]);
    expect(ws.tab("iri:http://e/Machine")?.title).toBe("Machine");
    ws.editorDrop?.drop({ type: "move", group: "g1", index: 0 }, [{ target: { type: "entity", iri: "http://e/Asset" }, title: "Asset", kind: "Class" }]);
    expect(ws.editors.group("g1")?.tabs).toEqual(["iri:http://e/Asset", "iri:http://e/Machine"]);
    ws.editorDrop?.drop({ type: "split", group: "g1", side: "right" }, [{ target: { type: "entity", iri: "http://e/Machine" }, title: "Machine", kind: "Class" }]);
    expect(ws.editors.groups.length).toBe(2);
    expect(ws.tab(ws.editors.group("g2")?.tabs[0] ?? null)?.key).toBe("iri:http://e/Machine");
    // Released on a group that shows it already: that tab becomes active.
    ws.editorDrop?.drop({ type: "move", group: "g1", index: 2 }, [{ target: { type: "entity", iri: "http://e/Machine" }, title: "Machine", kind: "Class" }]);
    expect(ws.editors.group("g1")?.tabs).toEqual(["iri:http://e/Asset", "iri:http://e/Machine"]);
    expect(ws.active).toBe("iri:http://e/Machine");
  });
});
