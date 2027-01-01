import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync } from "svelte";
import { cleanUp, mountTest, pressAt, projectShell, uiSettingsOf, windowKeys } from "../../test/helpers";
import type { RecentProject } from "../api/bindings";
import { shownAt } from "../fixtures";
import { uiSettings } from "../settings.svelte";
import FieldBox from "../row/FieldBox.svelte";
import type { MenuEntry } from "../shell/menu";
import { Workspace } from "../shell/workspace.svelte";
import { ToolLayout } from "../tools/layout.svelte";
import { type AnyAction, defineAction, definedActions, type Enabled, keyText, nameOf, normalKey, parseKey, type Platform } from "./action";
import type { Moving, ProjectWindow } from "./context";
import { RESERVED, dispatch } from "./keymap";
import { type LayoutItem, entries } from "./menus";
import { enterPlace, leavePlace } from "./place.svelte";
import { app } from "./platform.svelte";
import { ALL_ACTIONS, APP_ACTIONS, appActions, mainMenu, windowContext, shortcutList } from "./registry";
import { type MenuTarget } from "../view/menus";
import { VIEW_KEY_ACTIONS, VIEW_MENUS, targetEntries, viewMenuContext } from "./row";
import MenuList from "../shell/MenuList.svelte";
import ShortcutsDialog from "./ShortcutsDialog.svelte";
import { FOCUS_MENU, TAB_MENU, barContext } from "./tab";
import { foreign } from "../i18n/i18n.svelte";

/** The actions of the app: those defined before any test defines its own. */
const APP_DEFINED = [...definedActions()];

beforeEach(() => {
  app.info = { version: "1.2.3", platform: "windows", developer: false };
});
afterEach(() => cleanUp());

function recent(path: string, missing = false): RecentProject {
  return { path, name: path.split("/").pop() ?? path, folder: true, opened_ms: 0, missing };
}

/** A project window with the ontology tabs `o0`, `o1` (the last one active). */
function setup(calls: [string, unknown][] = []) {
  mockIPC((cmd, args) => {
    calls.push([cmd, args]);
    return cmd === "user_settings_file" ? "/home/u/.config/noesis/settings.toml" : null;
  });
  const ws = new Workspace();
  ws.project = {
    revision: 1,
    root: "/p",
    documents: [0, 1].map((id) => ({ id, path: shownAt(`/p/o${id}.ttl`, "/p"), key: `o${id}.ttl`, name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } })),
    current: 0,
    name: "p",
    has_settings: true,
  };
  ws.openTab({ type: "ontology", doc: 0 }, "o0", "Ontology");
  ws.openTab({ type: "ontology", doc: 1 }, "o1", "Ontology");
  ws.shell = projectShell();
  const opening = { choose: vi.fn(), pick: vi.fn(), closeProject: vi.fn() };
  const own: ProjectWindow = {
    layout: new ToolLayout(),
    opening: opening as unknown as ProjectWindow["opening"],
    recent: [recent("/a"), recent("/gone", true)],
    current: "/a",
    toggleTool: vi.fn(),
    show: vi.fn(),
  };
  return { ws, own, opening };
}

const none: Moving = { count: 0, noun: "axiom", run: () => {} };

function menu(ws: Workspace, own: ProjectWindow | null, label: string, moving?: Moving): MenuEntry[] {
  const ctx = windowContext(ws, own);
  const top = mainMenu(moving ? { ...ctx, moving } : ctx).find((m) => m.label === label);
  if (!top) throw new Error(`no menu ${label}`);
  return top.items;
}

function find(list: MenuEntry[], label: string): MenuEntry {
  const entry = list.find((e) => e.kind !== "separator" && e.label === label);
  if (!entry) throw new Error(`no entry ${label} in ${JSON.stringify(list.map((e) => (e.kind === "separator" ? "-" : e.label)))}`);
  return entry;
}

function item(list: MenuEntry[], label: string): Extract<MenuEntry, { kind: "item" }> {
  const entry = find(list, label);
  if (entry.kind !== "item") throw new Error(`${label} is no item`);
  return entry;
}

const labels = (list: MenuEntry[]) => list.map((e) => (e.kind === "separator" ? "-" : e.label));

const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", { cancelable: true, ...init });

const order = { up: true, down: false, reason: foreign("At the End") };
const info = { canEdit: true, canAnnotate: true, canDelete: true, canCopyTo: true, canMove: true, text: "t", value: "v", canChangeType: true };
/** One target of each kind a view has, with all it can offer. */
const TARGETS: MenuTarget[] = [
  { type: "row", key: "r", info, order, noun: "axiom" },
  { type: "import", key: "i", iri: "http://e/i", doc: 1, catalog: "/p/c.xml", web: true, cached: true, editable: true, order },
  { type: "indirect", key: "x", iri: "http://e/x", doc: 1, importDoc: 0 },
  { type: "prefix", key: "p", name: "e", namespace: "http://e/", editable: true, builtIn: false, order },
  { type: "iri", key: "ids", which: "ontology", value: "http://e/o", editable: true, pinned: false, entity: { kind: "Class", name: "O" } },
  { type: "path", path: "/p/o0.ttl", relative: "o0.ttl", doc: 0 },
  { type: "catalog", path: "/p/c.xml", relative: "c.xml" },
  { type: "title", id: "s", open: true, add: "Annotations" },
  { type: "reference", target: { type: "entity", iri: "http://e/A" }, iri: "http://e/A", name: "e:A", kind: "Class" },
  { type: "pill", doc: 0, current: false },
  { type: "selection", keys: ["r"], count: 2, editable: 1, noun: "axiom" },
  { type: "prefixSelection", count: 2, editable: true, text: "t" },
  { type: "empty" },
];

describe("main menu", () => {
  it("lists_the_menus_of_the_app", () => {
    const { ws, own } = setup();
    expect(mainMenu(windowContext(ws, own)).map((m) => m.label)).toEqual([
      "File",
      "Edit",
      "View",
      "Navigate",
      "Refactor",
      "Tools",
      "Window",
      "Help",
    ]);
    expect(labels(menu(ws, own, "File"))).toEqual([
      "New",
      "-",
      "Open…",
      "Recent Projects",
      "Rename Project…",
      "Close Project",
      "-",
      "Save",
      "Save All",
      "-",
      "Settings…",
      "-",
      "Exit",
    ]);
    const created = find(menu(ws, own, "File"), "New");
    expect(created.kind === "submenu" && labels(created.items)).toEqual(["Entity…", "-", "Ontology…", "Folder…", "Text File…", "Catalog…"]);
    expect(labels(menu(ws, own, "Help"))).toEqual(["Documentation", "Keyboard Shortcuts", "Show Log in Explorer", "-", "About Noesis"]);
  });

  it("refactor_move_axioms_follows_the_rows", () => {
    const { ws, own } = setup();
    expect(item(menu(ws, own, "Refactor"), "Move Axioms to Ontology…")).toMatchObject({ disabled: true, title: "Select Rows of Editable Axioms" });
    const run = vi.fn();
    const three = item(menu(ws, own, "Refactor", { ...none, count: 3, run }), "Move 3 Axioms to Ontology…");
    expect(three.disabled).toBe(false);
    three.run();
    expect(run).toHaveBeenCalledOnce();
  });

  it("rename_project_needs_settings_of_its_own", () => {
    const { ws, own } = setup();
    const rename = item(menu(ws, own, "File"), "Rename Project…");
    expect(rename.disabled).toBe(false);
    rename.run();
    expect(ws.dialog.current).toEqual({ type: "renameProject" });
    if (ws.project) ws.project = { ...ws.project, has_settings: false };
    expect(item(menu(ws, own, "File"), "Rename Project…")).toMatchObject({ disabled: true, title: "A Single File Has No Project Settings" });
  });

  it("disables_what_has_nothing_to_act_on", () => {
    const { ws, own } = setup();
    ws.closeTabs(ws.tabs.map((t) => t.id));
    expect(item(menu(ws, own, "File"), "Save")).toMatchObject({ disabled: true, title: "No Ontology or Text Tab" });
    expect(item(menu(ws, own, "Edit"), "Undo")).toMatchObject({ disabled: true, title: "Nothing to Undo", shortcut: "Ctrl+Z" });
    expect(item(menu(ws, own, "Edit"), "Redo")).toMatchObject({ disabled: true, shortcut: "Ctrl+Y" });
    expect(item(menu(ws, own, "Edit"), "Find…")).toMatchObject({ disabled: true, title: "No Filterable Tool Window" });
    expect(item(menu(ws, own, "Edit"), "Show Quick Fixes")).toMatchObject({ disabled: true, title: "Nothing in Focus" });
    expect(item(menu(ws, own, "View"), "Expand All").disabled).toBe(true);
  });

  it("recent_projects_in_the_file_menu", async () => {
    const calls: [string, unknown][] = [];
    const { ws, own, opening } = setup(calls);
    const sub = find(menu(ws, own, "File"), "Recent Projects");
    if (sub.kind !== "submenu") throw new Error("not a submenu");
    const [current, gone] = sub.items;
    expect(current.kind === "item" && current.checked).toBe("✓");
    expect(gone.kind === "item" && [gone.disabled, gone.shortcut]).toEqual([true, "Not Found"]);
    if (current.kind === "item") current.run();
    expect(opening.pick).toHaveBeenCalledWith("/a", "a");
    // Not the project of the window; a missing one may go.
    expect(current.kind === "item" && current.remove).toBeUndefined();
    expect(gone.kind === "item" && gone.remove?.title).toBe("Remove from Recent Projects");
    if (gone.kind === "item") gone.remove?.run();
    await vi.waitFor(() => expect(calls).toContainEqual(["forget_recent", { path: "/gone" }]));
    own.recent = [];
    expect(find(menu(ws, own, "File"), "Recent Projects")).toMatchObject({ disabled: true });
  });

  it("tool_windows_in_the_view_menu", () => {
    const { ws, own } = setup();
    own.layout.show("entities");
    const entities = item(menu(ws, own, "View"), "Entities");
    expect([entities.checked, entities.shortcut]).toEqual(["✓", "Alt+1"]);
    const project = item(menu(ws, own, "View"), "Project");
    expect(project.shortcut).toBe("Alt+2");
    project.run();
    expect(own.toggleTool).toHaveBeenCalledWith("project");
    item(menu(ws, own, "Window"), "Hide All Tool Windows").run();
    expect(own.layout.tools.entities.visible).toBe(false);
  });

  it("switches_in_menus_are_told_apart_from_choices", () => {
    const { ws, own } = setup();
    own.layout.show("entities");
    own.layout.hide("project");
    mountTest(MenuList, { target: document.body, props: { entries: menu(ws, own, "View"), label: "View", left: 0, top: 0, onclose: () => {} } });
    const told = (label: string) => {
      const entry = [...document.querySelectorAll<HTMLElement>(".menu-pop .mi")].find((e) => e.querySelector(".t")?.textContent === label);
      return [entry?.getAttribute("role"), entry?.getAttribute("aria-checked")];
    };
    expect(told("Entities")).toEqual(["menuitemcheckbox", "true"]);
    expect(told("Project")).toEqual(["menuitemcheckbox", "false"]);
    expect(told("Focus Mode")).toEqual(["menuitemcheckbox", "false"]);
    expect(told("Islands Dark")[0]).toBe("menuitemradio");
    expect(told("Expand All")).toEqual(["menuitem", null]);
  });

  it("restore_default_layout_leaves_the_focus_mode", () => {
    const { ws, own } = setup();
    own.layout.hideAll();
    ws.toggleFocus();
    item(menu(ws, own, "View"), "Restore Default Layout").run();
    expect(ws.focusMode).toBe(false);
    expect(own.layout.tools.project.visible).toBe(true);
    ws.project = null;
    expect(item(menu(ws, own, "View"), "Restore Default Layout").disabled).toBe(true);
  });

  it("close_project_works_while_a_project_opens_and_exit_reports_a_failure", async () => {
    const { ws, own, opening } = setup();
    ws.project = null;
    ws.opening = true;
    const close = item(menu(ws, own, "File"), "Close Project");
    expect(close.disabled).toBe(false);
    close.run();
    expect(opening.closeProject).toHaveBeenCalledOnce();
    ws.opening = false;
    expect(item(menu(ws, own, "File"), "Close Project")).toMatchObject({ disabled: true, title: "No Project" });
    mockIPC((cmd) => {
      if (cmd === "exit") throw new Error("Cannot Exit");
      return null;
    });
    item(menu(ws, own, "File"), "Exit").run();
    await vi.waitFor(() => expect(ws.error).toBe("Cannot Exit"));
  });

  it("window_menu_acts_on_the_tabs", () => {
    const { ws, own } = setup();
    expect(item(menu(ws, own, "Window"), "Maximize Editor").shortcut).toBe("Ctrl+Shift+F12");
    expect(item(menu(ws, own, "Window"), "Previous Editor Tab").shortcut).toBe("Ctrl+Shift+Tab");
    expect(item(menu(ws, own, "Window"), "Reopen Closed Tab")).toMatchObject({ shortcut: "Ctrl+Shift+T", disabled: true });
    item(menu(ws, own, "Window"), "Close Tab").run();
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:0"]);
    expect(item(menu(ws, own, "Window"), "Reopen Closed Tab").disabled).toBe(false);
  });

  it("theme_in_the_view_menu", async () => {
    const { ws, own } = setup();
    const calls: unknown[] = [];
    mockIPC((cmd, args) => void calls.push([cmd, args]));
    uiSettings.current = uiSettingsOf({ theme: "Light" });
    expect(item(menu(ws, own, "View"), "Islands Light").checked).toBe("●");
    item(menu(ws, own, "View"), "Islands Dark").run();
    await vi.waitFor(() => expect(calls).toContainEqual(["change_ui_setting", { change: { theme: "Dark" } }]));
  });

  it("an_editor_window_has_no_project_entries", () => {
    const { ws } = setup();
    ws.shell = null;
    expect(labels(menu(ws, null, "File"))).toEqual(["New", "-", "Rename Project…", "-", "Save", "Save All", "-", "Settings…"]);
  });
});

describe("one register for every place", () => {
  it("inline_lists_stand_under_their_heading_and_show_why_they_are_off", () => {
    const list = (enabled: Enabled, items: MenuEntry[], shown = true) =>
      defineAction<unknown>({ id: "test.list", name: foreign("List"), group: foreign("Test"), scope: "app", enabled: () => enabled, shown: () => shown, items: () => items });
    const one: MenuEntry = { kind: "item", label: "One", run: () => {} };
    const sub: MenuEntry = { kind: "submenu", label: "Sub", items: [one] };
    const after = defineAction<unknown>({ id: "test.after", name: foreign("After"), group: foreign("Test"), scope: "app", run: () => {} });
    const show = (...items: LayoutItem<unknown>[]) => labels(entries({ keys: [], items }, null));
    // An empty or hidden list leaves the heading before it for the next entry.
    expect(show({ heading: foreign("Before") }, { inline: list(true, []), heading: foreign("Own") }, after)).toEqual(["Before", "After"]);
    expect(show({ heading: foreign("Before") }, { inline: list(true, [one], false), heading: foreign("Own") }, after)).toEqual(["Before", "After"]);
    // With entries its own heading stands over them; without one, an earlier heading does.
    expect(show({ heading: foreign("Before") }, { inline: list(true, [one]), heading: foreign("Own") })).toEqual(["Own", "One"]);
    expect(show({ heading: foreign("Before") }, { inline: list(true, [one]) })).toEqual(["Before", "One"]);
    // A separator stands between entries only.
    expect(show(after, "-", { inline: list(true, [one]) })).toEqual(["After", "-", "One"]);
    // Off: every entry grey, its tooltip why.
    const off = entries({ keys: [], items: [{ inline: list(foreign("Not Now"), [one, sub]) }] }, null);
    expect(off).toMatchObject([
      { label: "One", disabled: true, title: "Not Now", action: "test.list" },
      { label: "Sub", disabled: true, title: "Not Now" },
    ]);
  });

  it("every_menu_entry_names_an_action", () => {
    const { ws, own } = setup();
    const ids = new Set(ALL_ACTIONS.map((a) => a.id));
    const check = (list: MenuEntry[]) => {
      for (const entry of list) {
        if (entry.kind === "separator" || entry.kind === "heading") continue;
        expect(entry.action, entry.label).toBeDefined();
        expect(ids.has(entry.action ?? ""), entry.action).toBe(true);
        if (entry.kind === "submenu") check(entry.items);
      }
    };
    for (const m of mainMenu(windowContext(ws, own))) check(m.items);
    for (const id of ["doc:0", "doc:1"]) {
      check(entries(TAB_MENU, { ...barContext(ws, ws.tab(id)), tabs: [], group: ws.editors.focused }));
      check(entries(FOCUS_MENU, barContext(ws, ws.tab(id))));
    }
    // Every kind of target of a view, with all it can offer.
    expect(new Set(TARGETS.map((t) => t.type))).toEqual(new Set(Object.keys(VIEW_MENUS)));
    for (const target of TARGETS) {
      const list = targetEntries(viewMenuContext(ws, ws.tab("doc:1"), target, () => {}));
      expect(list.length, target.type).toBeGreaterThan(0);
      check(list);
    }
  });

  it("every_action_has_a_place", () => {
    // Each action the app defines stands in a menu layout, and the layouts name no other: keys and buttons reach only
    // actions that a menu also reaches.
    const placeless = APP_DEFINED.filter((a) => !ALL_ACTIONS.includes(a)).map((a) => a.id);
    expect(placeless).toEqual([]);
    const undefinedInLayouts = ALL_ACTIONS.filter((a) => !APP_DEFINED.includes(a)).map((a) => a.id);
    expect(undefinedInLayouts).toEqual([]);
    // Only the benchmark belongs to the development build alone.
    const developer = ALL_ACTIONS.filter((a) => a.developer).map((a) => a.id);
    expect(developer).toEqual(["dev.dataViewBench"]);
  });

  it("the_keys_of_rows_leave_other_targets_alone", () => {
    const { ws } = setup();
    const acted: unknown[] = [];
    for (const target of TARGETS) {
      const kind = target.type;
      const ctx = viewMenuContext(ws, ws.tab("doc:1"), target, (a) => acted.push(a));
      for (const action of VIEW_KEY_ACTIONS) {
        if (VIEW_MENUS[kind].items.includes(action)) continue;
        expect(action.shown?.(ctx), `${action.id} on ${kind}`).toBe(false);
        expect(action.title?.(ctx, "windows") ?? action.name).toBe(action.name);
        action.run?.(ctx);
      }
    }
    expect(acted).toEqual([]);
  });

  it("catalog_functions_are_reachable", () => {
    // Each function of the app reached by a menu or a key, with its actions. Drags, popups, filters, the switch of
    // the Language window and settings without a menu are reached otherwise.
    const catalog: [string, string[]][] = [
      ["open a project or file", ["file.open", "file.recent"]],
      ["rename and close the project, exit", ["file.renameProject", "file.closeProject", "file.exit"]],
      ["theme, about, measurement", ["view.theme", "help.about", "dev.dataViewBench"]],
      ["save, undo, redo", ["file.save", "file.saveAll", "edit.undo", "edit.redo"]],
      ["close tabs", ["tab.close", "tab.closeOthers", "tab.closeLeft", "tab.closeRight", "tab.closeUnmodified", "tab.closeReadOnly", "tab.closeAll"]],
      ["reopen, next and previous tab", ["tab.reopenClosed", "tab.next", "tab.previous"]],
      ["pin, preview, split, move tabs", ["tab.pin", "tab.openPreview", "tab.keepOpen", "tab.splitRight", "tab.splitDown", "tab.moveToOpposite", "tab.moveToNewWindow"]],
      ["copy the IRI or path of a tab, select it in a tool window", ["tab.copyIri", "file.copyPath", "file.selectInProject", "entity.selectInEntities"]],
      ["layout of the window", ["window.maximizeEditor", "tab.toggleSource", "window.hideAllTools", "view.restoreLayout", "view.focusMode"]],
      ["tool windows", ["view.tool.entities", "view.tool.project", "view.tool.problems", "tool.viewMode", "tool.moveTo", "tool.toggleSize", "tool.hide", "edit.find"]],
      ["rows of a view", ["row.edit", "row.annotate", "row.valueType", "row.copy", "row.copyValue", "row.copyToCurrent", "axioms.move", "row.moveUp", "row.moveDown", "row.delete"]],
      ["sections and tables", ["section.add", "section.fold", "view.expandAll", "view.collapseAll", "view.rowOrder", "view.wideTables", "view.compactEmptySections", "view.markDeclared", "view.filterByOntology"]],
      ["references and IRIs", ["reference.open", "entity.openRight", "iri.copy", "reference.copyShortName", "iri.pin", "iri.openInBrowser"]],
      ["imports and ontologies", ["ontology.open", "catalog.open", "import.showPaths", "import.refresh", "ontology.makeCurrent", "file.reveal"]],
      ["entities", ["file.newEntity", "entity.newBelow", "entity.newOfKind", "tree.open", "tree.copyIris", "tree.delete"]],
      ["files", ["file.newOntology", "file.newFolder", "file.newTextFile", "file.newCatalog", "file.copyRelativePath"]],
      ["problems", ["nav.nextProblem", "nav.previousProblem", "edit.quickFixes", "edit.applyFirstFix", "problem.goToSource", "problem.configureRule", "problem.suppressHere", "problem.suppressInFile", "problem.disableRule", "problem.editRule", "problem.learnMore", "problem.copyMessage"]],
      ["settings, help, offline", ["file.settings", "help.documentation", "help.shortcuts", "help.showLog", "cache.offline"]],
    ];
    const ids = new Set(ALL_ACTIONS.map((a) => a.id));
    const missing = catalog.flatMap(([what, list]) => list.filter((id) => !ids.has(id)).map((id) => `${what}: ${id}`));
    expect(missing).toEqual([]);
  });

  it("every_action_id_is_its_own", () => {
    const ids = ALL_ACTIONS.map((a) => a.id);
    expect(ids.filter((id, i) => ids.indexOf(id) !== i)).toEqual([]);
    for (const id of ids) expect(id).toMatch(/^[a-z]+(\.[a-zA-Z]+)+$/);
  });

  it("no_shortcut_is_bound_twice", () => {
    const bound = new Map<string, string>();
    for (const action of ALL_ACTIONS) {
      for (const k of action.keys ?? []) {
        const at = `${action.scope} ${normalKey(k)}`;
        expect(bound.get(at), `${action.id} and ${bound.get(at)} both take ${at}`).toBeUndefined();
        bound.set(at, action.id);
        expect(RESERVED[action.scope].map(normalKey), `${action.id} takes a reserved key`).not.toContain(normalKey(k));
      }
    }
    // A key of the whole window is in no inner scope, neither bound nor reserved.
    const inner = (["view", "tree", "tool"] as const).flatMap((scope) => [
      ...RESERVED[scope].map(normalKey),
      ...ALL_ACTIONS.filter((a) => a.scope === scope).flatMap((a) => (a.keys ?? []).map(normalKey)),
    ]);
    for (const action of ALL_ACTIONS.filter((a) => a.scope === "app")) {
      for (const k of action.keys ?? []) expect(inner, action.id).not.toContain(normalKey(k));
    }
  });

  it("same_action_has_the_same_title_everywhere", () => {
    const { ws, own } = setup();
    const tabTitles = labels(entries(TAB_MENU, { ...barContext(ws, ws.tab("doc:1")), tabs: [], group: ws.editors.focused }));
    const navigate = labels(menu(ws, own, "Navigate"));
    expect(tabTitles).toContain("Select in Project Window");
    expect(navigate).toContain("Select in Project Window");
    ws.openTab({ type: "entity", iri: "http://e/A" }, "A", "Class");
    expect(labels(menu(ws, own, "Navigate"))).toContain("Select in Entities Window");
    // The menus of a view name them the same.
    const view = (target: MenuTarget) => labels(targetEntries(viewMenuContext(ws, ws.tab("doc:1"), target, () => {})));
    expect(view({ type: "path", path: "/p/o0.ttl", relative: "o0.ttl", doc: 0 })).toContain("Select in Project Window");
    const canMove = { canEdit: true, canAnnotate: false, canDelete: false, canCopyTo: false, canMove: true, text: "t", value: null, canChangeType: false };
    expect(view({ type: "row", key: "r", info: canMove, order: null, noun: "axiom" })).toContain("Move Axiom to Ontology…");
    expect(view({ type: "selection", keys: ["a", "b"], count: 2, editable: 2, noun: "annotation" })).toContain("Move 2 Annotations to Ontology…");
    // One move, three counts.
    const move = (count: number) => labels(menu(ws, own, "Refactor", { ...none, count }))[0];
    expect([move(0), move(1), move(3)]).toEqual(["Move Axioms to Ontology…", "Move Axiom to Ontology…", "Move 3 Axioms to Ontology…"]);
    // Reveal names the file manager of the system.
    const reveal = ALL_ACTIONS.find((a) => a.id === "file.reveal") as AnyAction;
    expect((["windows", "macos", "linux"] as const).map((p) => nameOf(reveal, p))).toEqual([
      "Reveal in Explorer",
      "Reveal in Finder",
      "Reveal in File Manager",
    ]);
  });

  it("select_in_project_window_shows_the_file_of_a_text_tab", () => {
    const { ws, own } = setup();
    ws.openTab({ type: "file", path: "docs/a.md" }, "a.md", "File");
    item(menu(ws, own, "Navigate"), "Select in Project Window").run();
    expect(ws.shell?.selectFileInProject).toHaveBeenCalledWith(ws.absolute("docs/a.md"));
    // An ontology tab selects its document.
    ws.openTab({ type: "ontology", doc: 0 }, "o0", "Ontology");
    item(menu(ws, own, "Navigate"), "Select in Project Window").run();
    expect(ws.shell?.selectInProject).toHaveBeenCalledWith(0);
  });

  it("shortcuts_show_per_platform", () => {
    expect(keyText("Mod+S", "windows")).toBe("Ctrl+S");
    expect(keyText("Mod+S", "macos")).toBe("⌘S");
    expect(keyText("Alt+1", "linux")).toBe("Alt+1");
    expect(keyText("Alt+1", "macos")).toBe("⌥1");
    expect(keyText("Mod+Shift+F12", "macos")).toBe("⇧⌘F12");
    expect(keyText("Ctrl+Tab", "macos")).toBe("⌃⇥");
    expect(keyText("Delete", "windows")).toBe("Del");
    expect(keyText("Delete", "macos")).toBe("⌦");
    expect(keyText("Escape", "macos")).toBe("⎋");
    expect(keyText("Escape", "linux")).toBe("Esc");
    expect(keyText("Alt+ArrowUp", "windows")).toBe("Alt+↑");
    expect(keyText("Alt+ArrowUp", "macos")).toBe("⌥↑");
  });

  it("menus_show_the_keys_of_the_system", () => {
    const { ws, own } = setup();
    app.info = { ...app.info, platform: "macos" };
    expect(item(menu(ws, own, "File"), "Save All").shortcut).toBe("⌘S");
  });

  it("on_macos_command_is_mod_and_control_a_key_of_its_own", () => {
    const { ws, own } = setup();
    app.info = { ...app.info, platform: "macos" };
    // There ⌘ is Mod and Ctrl a key of its own: ⌘⇧T reopens, Ctrl+Shift+T does not; Ctrl+Tab stays Ctrl.
    const ctx = () => windowContext(ws, own);
    ws.closeTab("doc:1");
    expect(dispatch(key({ key: "t", code: "KeyT", ctrlKey: true, shiftKey: true }), "app", ctx, APP_ACTIONS)).toBe(false);
    expect(dispatch(key({ key: "t", code: "KeyT", metaKey: true, shiftKey: true }), "app", ctx, APP_ACTIONS)).toBe(true);
    expect(ws.tabs.length).toBe(2);
    expect(dispatch(key({ key: "Tab", code: "Tab", ctrlKey: true }), "app", ctx, APP_ACTIONS)).toBe(true);
  });

  it.each(["Tab", "Unidentified"])("ctrl_shift_tab_goes_to_the_previous_tab: as %s", (name) => {
    const { ws, own } = setup();
    ws.openTab({ type: "file", path: "notes.md" });
    expect(dispatch(key({ key: name, code: "Tab", ctrlKey: true, shiftKey: true }), "app", () => windowContext(ws, own), APP_ACTIONS)).toBe(true);
    expect(ws.active).toBe("doc:1");
  });

  it("focus_mode_has_its_shortcut", () => {
    const { ws, own } = setup();
    expect(item(menu(ws, own, "View"), "Focus Mode").shortcut).toBe("Ctrl+Shift+F11");
    const ctx = windowContext(ws, own);
    expect(dispatch(key({ key: "F11", code: "F11", ctrlKey: true, shiftKey: true }), "app", () => ctx, APP_ACTIONS)).toBe(true);
    expect(ws.focusMode).toBe(true);
  });
});

describe("keys of the window", () => {
  it("keymap_runs_only_enabled_actions_in_scope", async () => {
    const calls: [string, unknown][] = [];
    const { ws, own } = setup(calls);
    const steps = () => calls.map(([cmd]) => cmd).filter((cmd) => cmd === "undo" || cmd === "redo");
    const ctx = () => windowContext(ws, own);
    // Nothing to undo: the key stays with the page.
    const first = key({ key: "z", code: "KeyZ", ctrlKey: true });
    expect(dispatch(first, "app", () => ctx(), APP_ACTIONS)).toBe(false);
    expect(first.defaultPrevented).toBe(false);
    ws.undoState = { revision: 1, undo: foreign("Edit"), redo: foreign("Edit"), undo_len: 1, redo_len: 1 };
    // On every layout by the letter it types; Ctrl+Shift+Z redoes too.
    for (const init of [
      { key: "z", code: "KeyZ" },
      { key: "Z", code: "KeyZ", shiftKey: true },
      { key: "y", code: "KeyY" },
      { key: "я", code: "KeyZ" },
      { key: "z", code: "KeyW" },
    ]) {
      dispatch(key({ ctrlKey: true, ...init }), "app", () => ctx(), APP_ACTIONS);
    }
    expect(dispatch(key({ key: "w", code: "KeyZ", ctrlKey: true }), "app", () => ctx(), APP_ACTIONS)).toBe(false);
    await vi.waitFor(() => expect(steps()).toEqual(["undo", "redo", "redo", "undo", "undo"]));
    // A key of another scope does nothing here.
    expect(dispatch(key({ key: "Delete" }), "app", () => ctx(), APP_ACTIONS)).toBe(false);
  });

  it("a_window_without_tabs_of_its_own_leaves_the_tab_keys_alone", () => {
    const { ws } = setup();
    const ctx = windowContext(ws, null);
    const close = key({ key: "F4", ctrlKey: true });
    expect(dispatch(close, "app", () => ctx, appActions(false))).toBe(false);
    expect(dispatch(key({ key: "Tab", ctrlKey: true }), "app", () => ctx, appActions(false))).toBe(false);
    expect(close.defaultPrevented).toBe(false);
    expect(ws.tabs.length).toBe(2);
    expect(dispatch(key({ key: "F4", ctrlKey: true }), "app", () => windowContext(ws, null), appActions(true))).toBe(true);
    expect(ws.tabs.map((t) => t.id)).toEqual(["doc:0"]);
  });

  it("ctrl_alt_shortcuts_match_by_place_not_by_altgr_character", () => {
    const { ws, own } = setup();
    const ctx = windowContext(ws, own);
    // Ctrl+Alt+E is the key at E, whatever Option types there on macOS; AltGr+E types „€“ and is no shortcut.
    expect(dispatch(key({ key: "€", code: "KeyE", ctrlKey: true, altKey: true, modifierAltGraph: true }), "app", () => ctx, APP_ACTIONS)).toBe(false);
    expect(ws.tab("doc:1")?.mode).toBe("editor");
    expect(dispatch(key({ key: "€", code: "KeyE", ctrlKey: true, altKey: true }), "app", () => ctx, APP_ACTIONS)).toBe(true);
    expect(ws.tab("doc:1")?.mode).toBe("source");
    // Alt+1 by the place of the digit, also where it types another sign.
    expect(dispatch(key({ key: "&", code: "Digit1", altKey: true }), "app", () => ctx, APP_ACTIONS)).toBe(true);
    expect(own.toggleTool).toHaveBeenCalledWith("entities");
  });

  describe("undo and save in a text field", () => {
    /** Ctrl+Z and Ctrl+S at `at()`, in a window that hears its keys as the app does: what they did. */
    async function undoAndSave(at: () => HTMLElement) {
      const calls: [string, unknown][] = [];
      const { ws, own } = setup(calls);
      ws.undoState = { revision: 1, undo: foreign("Edit"), redo: null, undo_len: 1, redo_len: 0 };
      const saved = vi.spyOn(ws.saving, "saveAll").mockResolvedValue(true as never);
      windowKeys(ws, own);
      const field = at();
      pressAt(field, { key: "z", code: "KeyZ", ctrlKey: true });
      expect(calls.map(([cmd]) => cmd)).not.toContain("undo");
      pressAt(field, { key: "s", code: "KeyS", ctrlKey: true });
      return saved;
    }

    it("a_filter_or_search_keeps_undo_but_save_runs", async () => {
      expect(await undoAndSave(() => document.body.appendChild(document.createElement("input")))).toHaveBeenCalledOnce();
    });

    it("a_field_of_a_view_keeps_undo_but_save_runs", async () => {
      const saved = await undoAndSave(() => {
        mountTest(FieldBox, { target: document.body, props: { editing: true, text: "Machine", editable: true, label: "Label", onopen: () => ({ doc: null, commit: async () => null }) } });
        flushSync();
        return document.querySelector<HTMLElement>('[contenteditable="plaintext-only"]')!;
      });
      expect(saved, "saved with Ctrl+S").toHaveBeenCalledOnce();
    });
  });

  describe("keys that type a character", () => {
    /** The places that take text: an open field of a view, a plain one and the source. */
    const PLACES: Record<string, () => HTMLElement> = {
      field: () => {
        mountTest(FieldBox, { target: document.body, props: { editing: true, text: "Machine", editable: true, label: "Label", onopen: () => ({ doc: null, commit: async () => null }) } });
        flushSync();
        return document.querySelector<HTMLElement>('[contenteditable="plaintext-only"]')!;
      },
      input: () => document.body.appendChild(document.createElement("input")),
      source: () => {
        const source = document.body.appendChild(document.createElement("div"));
        source.className = "cm-editor";
        return source.appendChild(document.createElement("div"));
      },
    };

    for (const [name, place] of Object.entries(PLACES)) {
      it(`a_character_typed_by_its_number_opens_no_tool_window: ${name}`, () => {
        const { ws, own } = setup();
        windowKeys(ws, own);
        const field = place();
        for (const digit of "0123456789") expect(pressAt(field, { key: digit, code: `Numpad${digit}`, altKey: true }).defaultPrevented, digit).toBe(false);
        expect(own.toggleTool).not.toHaveBeenCalled();
        expect(pressAt(field, { key: "1", code: "Digit1", altKey: true }).defaultPrevented).toBe(true);
      });

      it(`option_and_a_digit_type_a_character_on_macos: ${name}`, () => {
        app.info = { ...app.info, platform: "macos" };
        const { ws, own } = setup();
        windowKeys(ws, own);
        expect(pressAt(place(), { key: "¡", code: "Digit1", altKey: true }).defaultPrevented).toBe(false);
        expect(own.toggleTool).not.toHaveBeenCalled();
        expect(pressAt(document.body, { key: "¡", code: "Digit1", altKey: true }).defaultPrevented).toBe(true);
      });
    }

    /** What a key of an action is as an event on `platform`. */
    function eventOf(text: string, platform: Platform, more: KeyboardEventInit = {}): KeyboardEvent {
      const k = parseKey(text);
      const code = /^[A-Z]$/.test(k.key) ? `Key${k.key}` : /^[0-9]$/.test(k.key) ? `Digit${k.key}` : k.key;
      const mac = platform === "macos";
      return key({ key: k.key, code, altKey: k.alt, shiftKey: k.shift, metaKey: k.mod && mac, ctrlKey: k.ctrl || (k.mod && !mac), ...more });
    }

    /** The keys of all actions that run while `target` has the focus on `platform`. */
    function runningIn(target: HTMLElement, platform: Platform, more: (text: string) => KeyboardEventInit | null): string[] {
      app.info = { ...app.info, platform };
      return ALL_ACTIONS.flatMap((action) =>
        (action.keys ?? []).filter((text) => {
          const init = more(text);
          if (init === null) return false;
          const event = eventOf(text, platform, init);
          target.dispatchEvent(event);
          const run = vi.fn();
          return dispatch(event, action.scope, () => ({}) as never, [{ ...action, run, enabled: undefined, shown: undefined }]);
        }),
      );
    }

    it("no_key_of_an_action_that_types_a_character_runs_in_text", () => {
      const input = document.body.appendChild(document.createElement("input"));
      const printable = (text: string) => parseKey(text).key.length === 1;
      for (const platform of ["windows", "linux", "macos"] as const) {
        // Alone or with Shift, and on macOS with Option, a key with a sign types one.
        const types = (text: string) => {
          const k = parseKey(text);
          return printable(text) && !k.mod && !k.ctrl && (!k.alt || platform === "macos");
        };
        expect(runningIn(input, platform, (text) => (types(text) ? {} : null)), platform).toEqual([]);
        // AltGr is Ctrl+Alt to the page.
        const altGr = (text: string) => (printable(text) && parseKey(text).alt ? { ctrlKey: true, altKey: true, modifierAltGraph: true } : null);
        expect(runningIn(input, platform, altGr), `${platform}, AltGr`).toEqual([]);
      }
      // The keypad gives its digits, or without Num Lock what else its keys do.
      const keypad: Record<string, string> = { ArrowUp: "Numpad8", ArrowDown: "Numpad2", ArrowLeft: "Numpad4", ArrowRight: "Numpad6", Home: "Numpad7", End: "Numpad1" };
      const byNumber = (text: string) => {
        const k = parseKey(text);
        const code = /^[0-9]$/.test(k.key) ? `Numpad${k.key}` : keypad[k.key];
        return k.alt && code ? { code } : null;
      };
      expect(ALL_ACTIONS.flatMap(({ keys }) => keys ?? []).filter((text) => byNumber(text) !== null).length).toBeGreaterThan(3);
      expect(runningIn(document.body, "windows", byNumber)).toEqual([]);
      // Told by the page's keys apart from AltGr, these stay: they switch to the source and back while the caret is in it.
      expect(runningIn(input, "windows", (text) => (printable(text) && parseKey(text).mod && parseKey(text).alt ? {} : null))).toEqual(["Mod+Alt+S", "Mod+Alt+E"]);
    });
  });

  it("window_keys_work_in_text_fields_and_the_source_editor", () => {
    const { ws, own } = setup();
    const field = document.body.appendChild(document.createElement("input"));
    const source = document.body.appendChild(document.createElement("div"));
    source.className = "cm-editor";
    const line = source.appendChild(document.createElement("div"));
    for (const target of [field, line]) {
      const at = (init: KeyboardEventInit) => {
        const event = key({ bubbles: true, ...init });
        target.dispatchEvent(event);
        return dispatch(event, "app", () => windowContext(ws, own), APP_ACTIONS);
      };
      expect(at({ key: "Tab", code: "Tab", ctrlKey: true })).toBe(true);
      expect(at({ key: "1", code: "Digit1", altKey: true })).toBe(true);
      // The field's own: its find, its quick fixes.
      expect(at({ key: "f", code: "KeyF", ctrlKey: true })).toBe(false);
      expect(at({ key: "Enter", code: "Enter", altKey: true })).toBe(false);
    }
    expect(own.toggleTool).toHaveBeenCalledTimes(2);
  });

  it("a_tool_window_leaves_focus_mode_and_settings_to_its_project_window", () => {
    const { ws } = setup();
    const ctx = windowContext(ws, null);
    expect(dispatch(key({ key: "F11", code: "F11", ctrlKey: true, shiftKey: true }), "app", () => ctx, appActions(false))).toBe(false);
    expect(dispatch(key({ key: "s", code: "KeyS", ctrlKey: true, altKey: true }), "app", () => ctx, appActions(false))).toBe(false);
    expect(ws.focusMode).toBe(false);
  });

  it("find_and_quick_fixes_act_only_while_their_place_has_the_focus", () => {
    const { ws, own } = setup();
    const run = vi.fn();
    const place = { find: run };
    const tool = document.body.appendChild(document.createElement("section"));
    const field = tool.appendChild(document.createElement("button"));
    const elsewhere = document.body.appendChild(document.createElement("button"));
    const menuButton = document.body.appendChild(document.createElement("button"));
    menuButton.dataset.menuButton = "main";
    tool.addEventListener("focusin", () => enterPlace(place, tool));
    const findItem = () => item(menu(ws, own, "Edit"), "Find…");
    field.focus();
    expect(findItem().disabled).toBe(false);
    // The main menu takes the focus; Find… still acts on the tool window.
    menuButton.focus();
    findItem().run();
    expect(run).toHaveBeenCalledOnce();
    // Elsewhere, nothing to find in.
    elsewhere.focus();
    expect(findItem()).toMatchObject({ disabled: true, title: "No Filterable Tool Window" });
    field.focus();
    expect(findItem().disabled).toBe(false);
    leavePlace(place);
    expect(findItem().disabled).toBe(true);
  });

  it("project_window_keys_open_maximize_and_step", () => {
    const { ws, own, opening } = setup();
    const ctx = () => windowContext(ws, own);
    expect(dispatch(key({ key: "o", code: "KeyO", ctrlKey: true }), "app", ctx, APP_ACTIONS)).toBe(true);
    expect(opening.choose).toHaveBeenCalledOnce();
    expect(dispatch(key({ key: "F12", code: "F12", ctrlKey: true, shiftKey: true }), "app", ctx, APP_ACTIONS)).toBe(true);
    expect(ws.shell?.toggleMaximized).toHaveBeenCalledOnce();
    // F2 only where a view steps through its problems; else the key stays with the page.
    const stepped: boolean[] = [];
    const f2 = key({ key: "F2", code: "F2" });
    expect(dispatch(f2, "app", ctx, APP_ACTIONS)).toBe(false);
    expect(f2.defaultPrevented).toBe(false);
    ws.steppers.set("doc:1", (forward) => void stepped.push(forward));
    expect(dispatch(key({ key: "F2", code: "F2" }), "app", ctx, APP_ACTIONS)).toBe(true);
    expect(dispatch(key({ key: "F2", code: "F2", shiftKey: true }), "app", ctx, APP_ACTIONS)).toBe(true);
    expect(stepped).toEqual([true, false]);
    // An editor or tool window has no Open….
    expect(dispatch(key({ key: "o", code: "KeyO", ctrlKey: true }), "app", () => windowContext(ws, null), APP_ACTIONS)).toBe(false);
  });

  it("developer_actions_hide_outside_the_development_build", () => {
    const { ws, own } = setup();
    expect(labels(menu(ws, own, "Tools"))).toEqual(["Work Offline"]);
    app.info = { ...app.info, developer: true };
    expect(labels(menu(ws, own, "Tools"))).toEqual(["Work Offline", "Data View Benchmark"]);
    item(menu(ws, own, "Tools"), "Data View Benchmark").run();
    expect(own.show).toHaveBeenCalledWith("bench");
    // A key of one runs only there.
    const ran = vi.fn();
    const measure = defineAction<unknown>({ id: "dev.measure", name: foreign("Measure"), group: foreign("Tools"), keys: ["F9"], scope: "app", developer: true, run: ran });
    expect(dispatch(key({ key: "F9", code: "F9" }), "app", () => null, [measure])).toBe(true);
    app.info = { ...app.info, developer: false };
    expect(dispatch(key({ key: "F9", code: "F9" }), "app", () => null, [measure])).toBe(false);
    expect(ran).toHaveBeenCalledOnce();
  });
});

describe("settings, help and tools", () => {
  it("work_offline_switches_the_setting", async () => {
    const { ws, own } = setup();
    const calls: unknown[] = [];
    mockIPC((cmd, args) => void calls.push([cmd, args]));
    uiSettings.current = uiSettingsOf({ offline: false });
    const offline = item(menu(ws, own, "Tools"), "Work Offline");
    expect(offline.checked).toBe("");
    offline.run();
    await vi.waitFor(() => expect(calls).toContainEqual(["change_ui_setting", { change: { offline: true } }]));
    uiSettings.current = uiSettingsOf({ offline: true });
    expect(item(menu(ws, own, "Tools"), "Work Offline").checked).toBe("✓");
  });

  it("wide_tables_in_any_menu_changes_the_one_setting", async () => {
    const { ws, own } = setup();
    const calls: unknown[] = [];
    mockIPC((cmd, args) => void calls.push([cmd, args]));
    uiSettings.current = uiSettingsOf({ wideTables: "Wrap" });
    const fromMain = find(menu(ws, own, "View"), "Wide Tables");
    const fromTab = find(entries(TAB_MENU, { ...barContext(ws, ws.tab("doc:1")), tabs: [], group: ws.editors.focused }), "Wide Tables");
    const fromFocus = find(entries(FOCUS_MENU, barContext(ws, ws.tab("doc:1"))), "Wide Tables");
    for (const sub of [fromMain, fromTab, fromFocus]) {
      if (sub.kind !== "submenu") throw new Error("not a submenu");
      expect(item(sub.items, "Wrap to View Width").checked).toBe("●");
    }
    if (fromTab.kind === "submenu") item(fromTab.items, "Scroll Whole View").run();
    await vi.waitFor(() => expect(calls).toContainEqual(["change_ui_setting", { change: { wideTables: "Whole" } }]));
  });

  it("the_order_of_rows_in_any_menu_changes_the_one_setting", async () => {
    const { ws, own } = setup();
    const calls: unknown[] = [];
    mockIPC((cmd, args) => void calls.push([cmd, args]));
    const menus = () => [
      menu(ws, own, "View"),
      entries(TAB_MENU, { ...barContext(ws, ws.tab("doc:1")), tabs: [], group: ws.editors.focused }),
      entries(FOCUS_MENU, barContext(ws, ws.tab("doc:1"))),
    ];
    for (const [now, label, next] of [
      ["Custom", "Custom", "Document"],
      ["Document", "As in the Document", "Custom"],
    ] as const) {
      uiSettings.current = uiSettingsOf({ rowOrder: now });
      for (const all of menus()) {
        const sub = find(all, "Order of Rows");
        if (sub.kind !== "submenu") throw new Error("not a submenu");
        expect(sub.items.flatMap((e) => (e.kind === "item" && e.checked ? [e.label] : []))).toEqual([label]);
        calls.length = 0;
        item(sub.items, next === "Custom" ? "Custom" : "As in the Document").run();
        await vi.waitFor(() => expect(calls).toContainEqual(["change_ui_setting", { change: { rowOrder: next } }]));
      }
    }
  });

  it("settings_opens_the_settings_dialog", () => {
    const { ws, own } = setup([]);
    expect(item(menu(ws, own, "File"), "Settings…").shortcut).toBe("Ctrl+Alt+S");
    expect(ws.settingsOpen).toBe(false);
    item(menu(ws, own, "File"), "Settings…").run();
    expect(ws.settingsOpen).toBe(true);
  });

  it("documentation_opens_the_website", async () => {
    app.info = { ...app.info, developer: true };
    const calls: [string, unknown][] = [];
    const { ws, own } = setup(calls);
    const entry = item(menu(ws, own, "Help"), "Documentation");
    expect(entry.title).toBe("http://127.0.0.1:4321/noesis/");
    entry.run();
    await vi.waitFor(() => expect(calls).toContainEqual(["open_link", { href: "http://127.0.0.1:4321/noesis/" }]));
  });

  it("without_a_published_website_documentation_opens_the_repository", async () => {
    const calls: [string, unknown][] = [];
    const { ws, own } = setup(calls);
    const entry = item(menu(ws, own, "Help"), "Documentation");
    expect(entry.title).toBe("https://github.com/mrnolte/noesis");
    entry.run();
    await vi.waitFor(() => expect(calls).toContainEqual(["open_link", { href: "https://github.com/mrnolte/noesis" }]));
  });

  it("the_log_opens_in_the_file_manager", async () => {
    const calls: [string, unknown][] = [];
    const { ws, own } = setup(calls);
    const entries = menu(ws, own, "Help");
    mountTest(MenuList, { target: document.body, props: { entries, label: "Help", left: 0, top: 0, onclose: () => {} } });
    flushSync();
    document.querySelector<HTMLButtonElement>("button.mi")!.focus();
    for (let n = 0; n < 2; n++) pressAt(document.activeElement as HTMLElement, { key: "ArrowDown" });
    expect(document.activeElement?.textContent).toContain("Show Log in Explorer");
    // Native activation of the focused button by Enter.
    (document.activeElement as HTMLButtonElement).click();
    await vi.waitFor(() => expect(calls.map(([cmd]) => cmd)).toContain("reveal_log"));
  });

  it("shortcuts_dialog_filters_by_name_and_key", async () => {
    mountTest(ShortcutsDialog, { target: document.body, props: { onclose: () => {} } });
    flushSync();
    const rows = () => [...document.querySelectorAll('[role="listitem"] .name')].map((e) => e.textContent);
    expect(rows()).toContain("Save All");
    const filter = document.querySelector<HTMLInputElement>('input[aria-label="Filter"]');
    if (!filter) throw new Error("no filter");
    filter.value = "ctrl+shift+f12";
    filter.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect(rows()).toEqual(["Maximize Editor / Restore Layout"]);
  });

  it("shortcuts_list_every_bound_action", () => {
    const list = shortcutList(ALL_ACTIONS, "windows");
    const bound = ALL_ACTIONS.filter((a) => a.keys && !a.developer).map((a) => a.id);
    expect(list.flatMap((g) => g.rows.map((r) => r.id)).sort()).toEqual(bound.sort());
    expect(list.find((g) => g.group === "Edit")?.rows.find((r) => r.id === "edit.redo")?.keys).toEqual(["Ctrl+Y", "Ctrl+Shift+Z"]);
    // A filter by name or by key.
    expect(shortcutList(ALL_ACTIONS, "windows", "save").flatMap((g) => g.rows.map((r) => r.name))).toEqual(["Save All"]);
    expect(shortcutList(ALL_ACTIONS, "windows", "F12").flatMap((g) => g.rows.map((r) => r.id))).toEqual(["window.maximizeEditor"]);
  });
});
