// The entries of every menu, as TitleBar, MenuList and the popups show them.

import type { RecentProject, RowOrder, Severity, WideTables } from "../api/bindings";
import { t } from "../i18n/i18n.svelte";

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
      /** A switch by itself, not one of several choices. */
      toggle?: boolean;
      /** A sign before the label, in the color of `tone` where it stands for a severity; its check mark follows the label. */
      icon?: string;
      tone?: Severity;
      disabled?: boolean;
      /** A project avatar before the label, for this name. */
      avatar?: string;
      /** A kind badge before the label, as tabs show it: its letter and the kind for its color. */
      badge?: { letter: string; kind: string };
      /** The tooltip. */
      title?: string;
      /** The label is cut and `title` has all of it: a screen reader says that too, and it shows also to the keys. */
      cut?: boolean;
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
      /** A sign before the label. */
      icon?: string;
      disabled?: boolean;
      /** The tooltip; why it is off, while it is. */
      title?: string;
      items: MenuEntry[];
    }
  | { kind: "heading"; label: string; title?: string }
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
    shortcut: project.missing ? t("not-found") : project.path,
    checked: project.path === current ? "✓" : "",
    disabled: project.missing,
    remove: forget && project.path !== current ? { title: t("welcome-remove"), run: () => forget(project) } : undefined,
    run: () => open(project),
  }));
}

/** The entries of a choice, `current` marked. */
function choices<T>(current: T, set: (value: T) => void, all: [label: string, value: T, title: string][]): MenuEntry[] {
  return all.map(([label, value, title]) => ({ kind: "item", label, title, checked: current === value ? "●" : "", run: () => set(value) }));
}

/** The entries of „Wide Tables“: in the View menu and the ⋮ menu of a tab bar. */
export function wideTablesMenu(current: WideTables, set: (mode: WideTables) => void): MenuEntry[] {
  return choices(current, set, [
    [t("wide-tables-scroll"), "Scroll", t("wide-tables-scroll-tip")],
    [t("wide-tables-wrap"), "Wrap", t("wide-tables-wrap-tip")],
    [t("wide-tables-whole"), "Whole", t("wide-tables-whole-tip")],
  ]);
}

/** The entries of „Order of Rows“, at the same places. */
export function rowOrderMenu(current: RowOrder, set: (order: RowOrder) => void): MenuEntry[] {
  return choices(current, set, [
    [t("row-order-custom"), "Custom", t("row-order-custom-tip")],
    [t("row-order-document"), "Document", t("row-order-document-tip")],
  ]);
}
