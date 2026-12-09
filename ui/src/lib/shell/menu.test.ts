import { describe, expect, it, vi } from "vitest";
import type { RecentProject } from "../api/bindings";
import { mainMenu, type MenuActions, type MenuContext, type MenuEntry } from "./menu";

function actions(): MenuActions {
  return {
    open: vi.fn(),
    openRecent: vi.fn(),
    forgetRecent: vi.fn(),
    closeProject: vi.fn(),
    renameProject: vi.fn(),
    save: vi.fn(),
    saveAll: vi.fn(),
    exit: vi.fn(),
    undo: vi.fn(),
    redo: vi.fn(),
    setTheme: vi.fn(),
    nextProblem: vi.fn(),
    previousProblem: vi.fn(),
    nextTab: vi.fn(),
    previousTab: vi.fn(),
    reopenClosedTab: vi.fn(),
    maximizeEditor: vi.fn(),
    openPreviewTab: vi.fn(),
    toggleFocusMode: vi.fn(),
    toggleTool: vi.fn(),
    hideAllTools: vi.fn(),
    restoreDefaultLayout: vi.fn(),
    setWideTables: vi.fn(),
    about: vi.fn(),
    dataViewBench: vi.fn(),
    newEntity: vi.fn(),
    moveAxioms: vi.fn(),
  };
}

function recent(path: string, missing = false): RecentProject {
  return { path, name: path.split("/").pop() ?? path, folder: true, opened_ms: 0, missing };
}

function context(parts: Partial<MenuContext> = {}): MenuContext {
  return {
    hasProject: true,
    hasSettings: true,
    activeDoc: 0,
    undo: "Edit",
    redo: null,
    theme: "System",
    recent: [recent("/a"), recent("/gone", true)],
    current: "/a",
    tools: [
      { id: "entities", title: "Entities", shortcut: "Alt+1", visible: true },
      { id: "project", title: "Project", shortcut: "Alt+2", visible: false },
    ],
    reopenable: false,
    maximized: false,
    wideTables: "Scroll",
    focusMode: false,
    activeFile: null,
    movable: 0,
    actions: actions(),
    ...parts,
  };
}

function find(entries: MenuEntry[], label: string): MenuEntry {
  for (const entry of entries) {
    if (entry.kind !== "separator" && entry.label === label) return entry;
  }
  throw new Error(`no entry ${label} in ${JSON.stringify(entries.map((e) => (e.kind === "separator" ? "-" : e.label)))}`);
}

function menu(ctx: MenuContext, label: string): MenuEntry[] {
  const top = mainMenu(ctx).find((m) => m.label === label);
  if (!top) throw new Error(`no menu ${label}`);
  return top.items;
}

describe("refactor menu", () => {
  it("refactor_move_axioms_follows_the_rows", () => {
    const none = find(menu(context(), "Refactor"), "Move Axioms to Ontology…");
    expect(none).toMatchObject({ disabled: true, title: "Select Rows of Editable Axioms" });
    const ctx = context({ movable: 3 });
    const three = find(menu(ctx, "Refactor"), "Move 3 Axioms to Ontology…");
    expect(three).toMatchObject({ disabled: false });
    if (three.kind === "item") three.run();
    expect(ctx.actions.moveAxioms).toHaveBeenCalled();
    const create = find(menu(ctx, "File"), "New Entity…");
    if (create.kind === "item") create.run();
    expect(ctx.actions.newEntity).toHaveBeenCalled();
  });
});

describe("main menu", () => {
  it("lists only what is built", () => {
    expect(mainMenu(context()).map((m) => m.label)).toEqual(["File", "Edit", "View", "Navigate", "Refactor", "Window", "Help"]);
    const file = menu(context(), "File").map((e) => (e.kind === "separator" ? "-" : e.label));
    expect(file).toEqual(["New Entity…", "-", "Open…", "Recent Projects", "Rename Project…", "Close Project", "-", "Save", "Save All", "-", "Exit"]);
  });

  it("rename_project_in_the_file_menu", () => {
    const ctx = context();
    const rename = find(menu(ctx, "File"), "Rename Project…");
    expect(rename.kind === "item" && rename.disabled).toBe(false);
    if (rename.kind === "item") rename.run();
    expect(ctx.actions.renameProject).toHaveBeenCalledOnce();
    // A project opened as a single file has no name of its own.
    const single = find(menu(context({ hasSettings: false }), "File"), "Rename Project…");
    expect(single.kind === "item" && single.disabled).toBe(true);
  });

  it("save_all_calls_the_workspace", () => {
    const ctx = context();
    const saveAll = find(menu(ctx, "File"), "Save All");
    expect(saveAll.kind === "item" && saveAll.shortcut).toBe("Ctrl+S");
    if (saveAll.kind === "item") saveAll.run();
    expect(ctx.actions.saveAll).toHaveBeenCalledOnce();
  });

  it("disables what has nothing to act on", () => {
    const ctx = context({ activeDoc: null, undo: null });
    const save = find(menu(ctx, "File"), "Save");
    expect(save.kind === "item" && save.disabled).toBe(true);
    const undo = find(menu(ctx, "Edit"), "Undo");
    expect(undo.kind === "item" && undo.disabled).toBe(true);
    const redo = find(menu(ctx, "Edit"), "Redo");
    expect(redo.kind === "item" && redo.disabled).toBe(true);
  });

  it("recent_projects_in_the_file_menu", () => {
    const ctx = context();
    const sub = find(menu(ctx, "File"), "Recent Projects");
    if (sub.kind !== "submenu") throw new Error("not a submenu");
    const [current, gone] = sub.items;
    expect(current.kind === "item" && current.checked).toBe("✓");
    expect(gone.kind === "item" && gone.disabled).toBe(true);
    expect(gone.kind === "item" && gone.shortcut).toBe("Not Found");
    if (current.kind === "item") current.run();
    expect(ctx.actions.openRecent).toHaveBeenCalledWith("/a");
    const empty = find(menu(context({ recent: [] }), "File"), "Recent Projects");
    expect(empty.kind === "submenu" && empty.disabled).toBe(true);
  });

  it("recent_entry_can_be_removed", () => {
    const ctx = context();
    const sub = find(menu(ctx, "File"), "Recent Projects");
    if (sub.kind !== "submenu") throw new Error("not a submenu");
    const [current, gone] = sub.items;
    // Not the project of the window; a missing one too.
    expect(current.kind === "item" && current.remove).toBeUndefined();
    if (gone.kind !== "item" || !gone.remove) throw new Error("no remove");
    expect(gone.remove.title).toBe("Remove from Recent Projects");
    gone.remove.run();
    expect(ctx.actions.forgetRecent).toHaveBeenCalledWith(gone.title);
  });

  it("tool_windows_in_view_and_window_menus", () => {
    const ctx = context();
    const entities = find(menu(ctx, "View"), "Entities");
    const project = find(menu(ctx, "View"), "Project");
    expect(entities.kind === "item" && [entities.checked, entities.shortcut]).toEqual(["✓", "Alt+1"]);
    expect(project.kind === "item" && [project.checked, project.shortcut]).toEqual(["", "Alt+2"]);
    if (project.kind === "item") project.run();
    expect(ctx.actions.toggleTool).toHaveBeenCalledWith("project");
    const hide = find(menu(ctx, "Window"), "Hide All Tool Windows");
    if (hide.kind === "item") hide.run();
    expect(ctx.actions.hideAllTools).toHaveBeenCalledOnce();
  });

  it("restore_default_layout_in_view_menu", () => {
    const ctx = context();
    const restore = find(menu(ctx, "View"), "Restore Default Layout");
    if (restore.kind === "item") restore.run();
    expect(ctx.actions.restoreDefaultLayout).toHaveBeenCalledOnce();
    expect(find(menu(context({ hasProject: false }), "View"), "Restore Default Layout")).toMatchObject({ disabled: true });
  });

  it("window_menu_tab_entries", () => {
    const ctx = context();
    const maximize = find(menu(ctx, "Window"), "Maximize Editor");
    expect(maximize.kind === "item" && maximize.shortcut).toBe("Ctrl+Shift+F12");
    if (maximize.kind === "item") maximize.run();
    expect(ctx.actions.maximizeEditor).toHaveBeenCalledOnce();
    expect(find(menu(context({ maximized: true }), "Window"), "Restore Layout").kind).toBe("item");
    const previous = find(menu(ctx, "Window"), "Previous Editor Tab");
    expect(previous.kind === "item" && previous.shortcut).toBe("Ctrl+Shift+Tab");
    // Nothing closed yet: Reopen does nothing.
    const reopen = find(menu(ctx, "Window"), "Reopen Closed Tab");
    expect(reopen.kind === "item" && [reopen.shortcut, reopen.disabled]).toEqual(["Ctrl+Shift+T", true]);
    const again = find(menu(context({ reopenable: true }), "Window"), "Reopen Closed Tab");
    expect(again.kind === "item" && again.disabled).toBe(false);
    const preview = find(menu(ctx, "Window"), "Open Preview Tab");
    if (preview.kind === "item") preview.run();
    expect(ctx.actions.openPreviewTab).toHaveBeenCalledOnce();
  });

  it("theme_in_the_view_menu", () => {
    const ctx = context({ theme: "Light" });
    const light = find(menu(ctx, "View"), "Islands Light");
    expect(light.kind === "item" && light.checked).toBe("●");
    const dark = find(menu(ctx, "View"), "Islands Dark");
    if (dark.kind === "item") dark.run();
    expect(ctx.actions.setTheme).toHaveBeenCalledWith("Dark");
  });
});
