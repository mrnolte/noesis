// Main menu data consumed by TitleBar and MenuList.

import type { RecentProject, Theme, WideTables } from "../api/bindings";

/** A menu entry: an action, a submenu, a heading or a separator. */
export type MenuEntry =
  | {
      kind: "item";
      label: string;
      /** The keys, or a hint such as „Not Found“, right-aligned. */
      shortcut?: string;
      /** „✓“ for a toggle, „●“ for a choice. */
      checked?: string;
      disabled?: boolean;
      /** A project avatar before the label, for this name. */
      avatar?: string;
      /** A kind badge before the label, as tabs show it: its letter and the kind for its color. */
      badge?: { letter: string; kind: string };
      /** The tooltip. */
      title?: string;
      /** A second action on an × at the end of the entry, shown on hover or focus (or with Del), e.g. „Remove from
       *  Recent Projects“; the menu stays open. */
      remove?: { title: string; run: () => void };
      /** The menu stays open when it is chosen (it opens a popup beside the menu, e.g. „Choose Ontologies…“). */
      keepOpen?: boolean;
      run: () => void;
    }
  | { kind: "submenu"; label: string; disabled?: boolean; items: MenuEntry[] }
  | { kind: "heading"; label: string }
  | { kind: "separator" };

/** A menu of the menu bar. */
export interface Menu {
  label: string;
  items: MenuEntry[];
}

/** What the menu entries do. */
export interface MenuActions {
  open(): void;
  openRecent(path: string): void;
  /** Removes a project from the recent projects. */
  forgetRecent(path: string): void;
  closeProject(): void;
  /** File ▸ Rename Project…. */
  renameProject(): void;
  save(): void;
  saveAll(): void;
  exit(): void;
  undo(): void;
  redo(): void;
  setTheme(theme: Theme): void;
  nextProblem(): void;
  previousProblem(): void;
  nextTab(): void;
  /** Window ▸ Previous Editor Tab, Reopen Closed Tab, Maximize Editor. */
  previousTab(): void;
  reopenClosedTab(): void;
  maximizeEditor(): void;
  /** Window ▸ Open Preview Tab. */
  openPreviewTab(): void;
  /** View ▸ Focus Mode: enters or exits it. */
  toggleFocusMode(): void;
  /** Shows or hides a tool window (View ▸ Tool Windows, Alt+n). */
  toggleTool(id: string): void;
  hideAllTools(): void;
  /** View ▸ Restore Default Layout: tool windows, Maximize Editor and the focus mode as by default. */
  restoreDefaultLayout(): void;
  /** View ▸ Wide Tables. */
  setWideTables(mode: WideTables): void;
  setCompactEmptySections?(on: boolean): void;
  /** View ▸ Mark Declared Entities. */
  setMarkDeclared?(on: boolean): void;
  about(): void;
  dataViewBench(): void;
  /** File ▸ New Entity…. */
  newEntity(): void;
  /** Refactor ▸ Move Axioms to Ontology…. */
  moveAxioms(): void;
}

/** The state the menu shows. */
export interface MenuContext {
  hasProject: boolean;
  /** Whether the project has settings of its own (name, rules, suppressions): not one opened as a single file. */
  hasSettings: boolean;
  /** The document of the active tab, if it is an ontology tab. */
  activeDoc: number | null;
  /** The file of the active tab, if it is a text tab. */
  activeFile: string | null;
  /** What Undo and Redo would undo or redo, if anything. */
  undo: string | null;
  redo: string | null;
  theme: Theme;
  recent: RecentProject[];
  /** The project of this window. */
  current: string | null;
  /** The tool windows with their shortcut and whether they show. */
  tools: { id: string; title: string; shortcut: string | null; visible: boolean }[];
  /** Whether a closed tab can open again. */
  reopenable: boolean;
  /** Whether the editor is maximized: all tool windows hidden by „Maximize Editor“. */
  maximized: boolean;
  /** Whether the focus mode is on. */
  focusMode: boolean;
  /** How tables wider than the view show. */
  wideTables: WideTables;
  compactEmptySections?: boolean;
  markDeclared?: boolean;
  /** View ▸ Filter by Ontology: the entries that set taxonomy and axiom filters of all views. */
  filterEntries?: MenuEntry[];
  /** How many rows of editable axioms the active view would move (its selection or focused row). */
  movable: number;
  actions: MenuActions;
}

const separator: MenuEntry = { kind: "separator" };

/** The recent projects as entries: the current one checked, missing ones not openable; each but the current one
 *  with an × that removes it from the list. */
export function recentEntries(
  recent: RecentProject[],
  current: string | null,
  open: (path: string) => void,
  forget?: (path: string) => void,
): MenuEntry[] {
  return recent.map((project) => ({
    kind: "item",
    label: project.name,
    avatar: project.name,
    title: project.path,
    shortcut: project.missing ? "Not Found" : project.path,
    checked: project.path === current ? "✓" : "",
    disabled: project.missing,
    remove: forget && project.path !== current ? { title: "Remove from Recent Projects", run: () => forget(project.path) } : undefined,
    run: () => open(project.path),
  }));
}

/** The submenu „Wide Tables“: in the View menu and the ⋮ menu of
 *  a tab bar. */
export function wideTablesMenu(current: WideTables, set: (mode: WideTables) => void, disabled = false): MenuEntry {
  const choice = (label: string, mode: WideTables, title: string): MenuEntry => ({
    kind: "item",
    label,
    title,
    checked: current === mode ? "●" : "",
    run: () => set(mode),
  });
  return {
    kind: "submenu",
    label: "Wide Tables",
    disabled,
    items: [
      choice("Scroll Each Table", "Scroll", "A table wider than the view scrolls sideways on its own"),
      choice("Wrap to View Width", "Wrap", "Cells wrap; tables are as wide as the view"),
      choice("Scroll Whole View", "Whole", "The view is as wide as its widest table and scrolls as a whole"),
    ],
  };
}

/** The main menu for `ctx`. */
export function mainMenu(ctx: MenuContext): Menu[] {
  const a = ctx.actions;
  const theme = (label: string, value: Theme): MenuEntry => ({
    kind: "item",
    label,
    checked: ctx.theme === value ? "●" : "",
    run: () => a.setTheme(value),
  });
  return [
    {
      label: "File",
      items: [
        { kind: "item", label: "New Entity…", disabled: !ctx.hasProject, run: a.newEntity },
        separator,
        { kind: "item", label: "Open…", shortcut: "Ctrl+O", run: a.open },
        { kind: "submenu", label: "Recent Projects", disabled: ctx.recent.length === 0, items: recentEntries(ctx.recent, ctx.current, a.openRecent, a.forgetRecent) },
        { kind: "item", label: "Rename Project…", disabled: !ctx.hasSettings, run: a.renameProject },
        { kind: "item", label: "Close Project", disabled: !ctx.hasProject, run: a.closeProject },
        separator,
        { kind: "item", label: "Save", disabled: ctx.activeDoc === null && ctx.activeFile === null, run: a.save },
        { kind: "item", label: "Save All", shortcut: "Ctrl+S", disabled: !ctx.hasProject, run: a.saveAll },
        separator,
        { kind: "item", label: "Exit", run: a.exit },
      ],
    },
    {
      label: "Edit",
      items: [
        { kind: "item", label: "Undo", shortcut: "Ctrl+Z", disabled: ctx.undo === null, run: a.undo },
        { kind: "item", label: "Redo", shortcut: "Ctrl+Y", disabled: ctx.redo === null, run: a.redo },
      ],
    },
    {
      label: "View",
      items: [
        { kind: "heading", label: "Tool Windows" },
        ...ctx.tools.map(
          (tool): MenuEntry => ({
            kind: "item",
            label: tool.title,
            shortcut: tool.shortcut ?? undefined,
            checked: tool.visible ? "✓" : "",
            disabled: !ctx.hasProject,
            run: () => a.toggleTool(tool.id),
          }),
        ),
        separator,
        { kind: "item", label: "Focus Mode", checked: ctx.focusMode ? "✓" : "", disabled: !ctx.hasProject, run: a.toggleFocusMode },
        { kind: "item", label: "Restore Default Layout", disabled: !ctx.hasProject, run: a.restoreDefaultLayout },
        wideTablesMenu(ctx.wideTables, a.setWideTables, !ctx.hasProject),
        { kind: "item", label: "Compact Empty Sections", checked: ctx.compactEmptySections ? "✓" : "", disabled: !ctx.hasProject, run: () => a.setCompactEmptySections?.(!ctx.compactEmptySections) },
        { kind: "item", label: "Mark Declared Entities", title: "Bold: declared in the current ontology; italic: in none of its import closure", checked: ctx.markDeclared ? "✓" : "", disabled: !ctx.hasProject, run: () => a.setMarkDeclared?.(!ctx.markDeclared) },
        { kind: "submenu", label: "Filter by Ontology", disabled: !ctx.hasProject, items: ctx.filterEntries ?? [] },
        separator,
        { kind: "heading", label: "Appearance" },
        theme("Islands Dark", "Dark"),
        theme("Islands Light", "Light"),
        theme("Sync with System", "System"),
      ],
    },
    {
      label: "Navigate",
      items: [
        { kind: "item", label: "Next Problem", shortcut: "F2", disabled: !ctx.hasProject, run: a.nextProblem },
        { kind: "item", label: "Previous Problem", shortcut: "Shift+F2", disabled: !ctx.hasProject, run: a.previousProblem },
      ],
    },
    {
      label: "Refactor",
      items: [
        {
          kind: "item",
          label: ctx.movable > 1 ? `Move ${ctx.movable} Axioms to Ontology…` : "Move Axioms to Ontology…",
          disabled: ctx.movable === 0,
          title: ctx.movable === 0 ? "Select Rows of Editable Axioms" : undefined,
          run: a.moveAxioms,
        },
      ],
    },
    {
      label: "Window",
      items: [
        { kind: "item", label: "Hide All Tool Windows", disabled: !ctx.hasProject, run: a.hideAllTools },
        {
          kind: "item",
          label: ctx.maximized ? "Restore Layout" : "Maximize Editor",
          shortcut: "Ctrl+Shift+F12",
          disabled: !ctx.hasProject,
          run: a.maximizeEditor,
        },
        separator,
        { kind: "item", label: "Next Editor Tab", shortcut: "Ctrl+Tab", disabled: !ctx.hasProject, run: a.nextTab },
        { kind: "item", label: "Previous Editor Tab", shortcut: "Ctrl+Shift+Tab", disabled: !ctx.hasProject, run: a.previousTab },
        { kind: "item", label: "Reopen Closed Tab", shortcut: "Ctrl+Shift+T", disabled: !ctx.reopenable, run: a.reopenClosedTab },
        { kind: "item", label: "Open Preview Tab", disabled: !ctx.hasProject, run: a.openPreviewTab },
      ],
    },
    {
      label: "Help",
      items: [
        { kind: "item", label: "About Noesis", run: a.about },
        { kind: "item", label: "Data View Benchmark", disabled: !ctx.hasProject, run: a.dataViewBench },
      ],
    },
  ];
}
