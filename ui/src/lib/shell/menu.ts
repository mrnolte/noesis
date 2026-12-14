// The entries of every menu, as TitleBar, MenuList and the popups show them.

import type { RecentProject, WideTables } from "../api/bindings";

/** A menu entry: an action, a submenu, a heading or a separator. */
export type MenuEntry =
  | {
      kind: "item";
      /** The action it belongs to, where it comes from a menu of actions (an entry of a list: the action of the list). */
      action?: string;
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
  | {
      kind: "submenu";
      action?: string;
      label: string;
      disabled?: boolean;
      /** The tooltip; why it is off, while it is. */
      title?: string;
      items: MenuEntry[];
    }
  | { kind: "heading"; label: string }
  | { kind: "separator" };

/** A menu of the menu bar. */
export interface Menu {
  label: string;
  items: MenuEntry[];
}

/** The recent projects as entries: the current one checked, missing ones not openable; each but the current one
 *  with an × that removes it from the list. */
export function recentEntries(
  recent: RecentProject[],
  current: string | null,
  open: (project: RecentProject) => void,
  forget?: (project: RecentProject) => void,
): MenuEntry[] {
  return recent.map((project) => ({
    kind: "item",
    label: project.name,
    avatar: project.name,
    title: project.path,
    shortcut: project.missing ? "Not Found" : project.path,
    checked: project.path === current ? "✓" : "",
    disabled: project.missing,
    remove: forget && project.path !== current ? { title: "Remove from Recent Projects", run: () => forget(project) } : undefined,
    run: () => open(project),
  }));
}

/** The submenu „Wide Tables“: in the View menu and the ⋮ menu of
 *  a tab bar. */
export function wideTablesMenu(current: WideTables, set: (mode: WideTables) => void): MenuEntry {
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
    items: [
      choice("Scroll Each Table", "Scroll", "A table wider than the view scrolls sideways on its own"),
      choice("Wrap to View Width", "Wrap", "Cells wrap; tables are as wide as the view"),
      choice("Scroll Whole View", "Whole", "The view is as wide as its widest table and scrolls as a whole"),
    ],
  };
}
