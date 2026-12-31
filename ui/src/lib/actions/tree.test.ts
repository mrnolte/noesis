import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanUp, stubClipboard } from "../../test/helpers";
import type { FileEntry } from "../api/bindings";
import type { MenuEntry } from "../shell/menu";
import { Workspace } from "../shell/workspace.svelte";
import { ToolLayout } from "../tools/layout.svelte";
import { entitiesContext, filesContext } from "../tools/treecontext";
import { dispatch } from "./keymap";
import { entries } from "./menus";
import { app } from "./platform.svelte";
import { ENTITY_MENU, FILE_MENU, KIND_MENU, NEW_FILE_MENU, TOOL_KEY_ACTIONS, TOOL_MENU, TREE_KEY_ACTIONS } from "./tree";

beforeEach(() => {
  app.info = { version: "", platform: "windows", developer: false };
});
afterEach(() => cleanUp());

const labels = (list: MenuEntry[]) =>
  list.map((e) => (e.kind === "separator" ? "—" : e.kind === "item" ? (e.disabled ? `(${e.label}: ${e.title})` : e.label) : `# ${e.label}`));

/** A workspace with a project in /p, for the menus of its trees. */
function workspace(settings = true): Workspace {
  mockIPC(() => null);
  const ws = new Workspace();
  ws.project = { revision: 1, root: "/p", documents: [], current: null, name: "p", has_settings: settings };
  return ws;
}

function file(path: string, folder = false): FileEntry {
  return { name: path, path, kind: folder ? "Folder" : "Other", doc: null, editable: true, current: false, new_file_folder: "", has_children: folder };
}

const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", { cancelable: true, ...init });

describe("menus of the trees", () => {
  it("entity_menu_one_and_many", () => {
    const ws = workspace();
    const requested = vi.spyOn(ws, "requestNewEntity").mockImplementation(() => {});
    const one = (kind: "Class" | "ObjectProperty" | "NamedIndividual") => entitiesContext(ws, [{ iri: "http://e/A", kind, name: "A" }]);
    expect(labels(entries(ENTITY_MENU, one("Class")))).toEqual(["Open", "Open to the Right", "—", "New Subclass…", "—", "Copy IRI", "—", "Delete…"]);
    expect(labels(entries(ENTITY_MENU, one("ObjectProperty")))).toContain("New Subproperty…");
    // Individuals and datatypes have no parent to make something below.
    expect(labels(entries(ENTITY_MENU, one("NamedIndividual")))).not.toContain("New Subclass…");
    // Several: no „New …“, the parent would not be clear.
    const many = entitiesContext(ws, [
      { iri: "http://e/A", kind: "Class", name: "A" },
      { iri: "http://e/B", kind: "Class", name: "B" },
    ]);
    expect(labels(entries(ENTITY_MENU, many))).toEqual(["Open 2 Entities", "—", "Copy 2 IRIs", "—", "Delete 2 Entities…"]);
    expect(labels(entries(KIND_MENU, { ws, kind: "DataProperty" }))).toEqual(["New Data Property…"]);
    const sub = entries(ENTITY_MENU, one("Class")).find((e) => e.kind === "item" && e.label === "New Subclass…");
    if (sub?.kind === "item") sub.run();
    expect(requested).toHaveBeenCalledWith({ type: "below", kind: "Class", parent: "http://e/A", name: "A" });
  });

  it("file_menu_one_and_many_and_the_root", async () => {
    const ws = workspace();
    expect(labels(entries(FILE_MENU, filesContext(ws, [file("a.ttl")], false)))).toEqual(["Open", "Reveal in Explorer", "—", "Copy Path", "—", "Delete…"]);
    const many = filesContext(ws, [file("a.ttl"), file("docs", true), file("b.ttl")], false);
    expect(labels(entries(FILE_MENU, many))).toEqual(["Open 2 Files", "—", "Copy 3 Paths", "—", "Delete 3 Files…"]);
    expect(labels(entries(FILE_MENU, filesContext(ws, [file("docs", true)], false)))[0]).toBe("(Open: Folders Do Not Open)");
    // Copy 3 Paths: absolute, one per line.
    const copied = stubClipboard();
    const copy = entries(FILE_MENU, many).find((e) => e.kind === "item" && e.label === "Copy 3 Paths");
    if (copy?.kind === "item") copy.run();
    await vi.waitFor(() => expect(copied).toEqual([[ws.absolute("a.ttl"), ws.absolute("docs"), ws.absolute("b.ttl")].join("\n")]));
    // The root of the project: rename it; a project of a single file has no name of its own.
    expect(labels(entries(FILE_MENU, filesContext(ws, [], true)))).toEqual(["Reveal in Explorer", "Rename Project…", "—", "Copy Path"]);
    expect(labels(entries(FILE_MENU, filesContext(workspace(false), [], true)))).toEqual(["Reveal in Explorer", "(Rename Project…: A Single File Has No Project Settings)", "—", "Copy Path"]);
  });

  it("new_file_menu_makes_the_kind_in_the_folder", () => {
    const ws = workspace();
    const menu = entries(NEW_FILE_MENU, { ws, folder: "docs" });
    expect(labels(menu)).toEqual(["Ontology…", "Folder…", "Text File…", "Catalog…"]);
    const catalog = menu[3];
    if (catalog.kind === "item") catalog.run();
    expect(ws.dialog.current).toEqual({ type: "newFile", value: { kind: "Catalog", folder: "docs" } });
  });
});

describe("keys of the trees and tool windows", () => {
  it("delete_and_shift_f6_act_on_the_selection", () => {
    const ws = workspace();
    const deleted = vi.spyOn(ws, "requestDelete").mockImplementation(() => {});
    const entities = entitiesContext(ws, [{ iri: "http://e/A", kind: "Class", name: "A" }]);
    expect(dispatch(key({ key: "Delete" }), "tree", () => entities, TREE_KEY_ACTIONS)).toBe(true);
    expect(deleted).toHaveBeenCalledWith(["http://e/A"], ["A"]);
    // Nothing selected: the key stays with the tree.
    expect(dispatch(key({ key: "Delete" }), "tree", () => entitiesContext(ws, []), TREE_KEY_ACTIONS)).toBe(false);
    // Shift+F6 renames the project at its root only, and only one with settings of its own.
    expect(dispatch(key({ key: "F6", shiftKey: true }), "tree", () => filesContext(ws, [file("a.ttl")], false), TREE_KEY_ACTIONS)).toBe(false);
    expect(dispatch(key({ key: "F6", shiftKey: true }), "tree", () => filesContext(ws, [], true), TREE_KEY_ACTIONS)).toBe(true);
    expect(ws.dialog.current).toEqual({ type: "renameProject" });
    const single = workspace(false);
    expect(dispatch(key({ key: "F6", shiftKey: true }), "tree", () => filesContext(single, [], true), TREE_KEY_ACTIONS)).toBe(false);
  });

  it("tool_window_menu_and_shift_escape", () => {
    const layout = new ToolLayout();
    layout.show("project");
    const tool = { layout, id: "project" as const };
    const menu = entries(TOOL_MENU, tool);
    expect(menu.find((e) => e.kind === "item" && e.label === "Hide")).toMatchObject({ shortcut: "Shift+Esc" });
    const lists = menu.filter((e) => e.kind === "submenu");
    expect(lists.map((e) => [e.label, e.items.filter((i) => i.kind === "item" && i.checked === "●").length])).toEqual([["View Mode", 1], ["Move To", 1]]);
    // Shift+Esc hides it, also from its filter field.
    const field = document.body.appendChild(document.createElement("input"));
    const event = new KeyboardEvent("keydown", { key: "Escape", shiftKey: true, bubbles: true, cancelable: true });
    field.dispatchEvent(event);
    expect(dispatch(event, "tool", () => tool, TOOL_KEY_ACTIONS)).toBe(true);
    expect(layout.tools.project.visible).toBe(false);
  });
});
