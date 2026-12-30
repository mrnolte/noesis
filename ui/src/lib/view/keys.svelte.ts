// Selection and keys of a view tab: which rows can be selected, presses with Ctrl/Shift, the arrow keys, Delete.

import { eventKey, offered } from "../actions/action";
import { actionFor, dispatch, inText } from "../actions/keymap";
import { VIEW_KEY_ACTIONS, type ViewMenuContext } from "../actions/row";
import { commands, type AxiomIdDto, type Message, type Row } from "../api/bindings";
import { call } from "../api/core";
import type { coreActions } from "./context";
import { focusable, type Item } from "./flatten";
import { menuKey } from "../shell/keys";
import { nounOf, type MenuTarget } from "./menus";
import { axiomKey, pending } from "./model";
import { FILL, type ViewState } from "./state.svelte";
import { partKey } from "./stops";
import { msg } from "../i18n/i18n.svelte";

type Entry = Extract<Item, { type: "entry" }>;
/** The commands of one step. */
type Commands = Parameters<ReturnType<typeof coreActions>["run"]>[1];

/** Whether `item` can be selected: a row of an axiom, also one whose content is still to come. */
export function selectable(item: Item | undefined): item is Entry & { entry: { type: "row" } } {
  return item?.type === "entry" && item.entry.type === "row";
}

/** Whether `item` is a prefix, which selects among the prefixes. */
export function prefixSelectable(item: Item | undefined): item is Entry & { entry: { type: "prefix" } } {
  return item?.type === "entry" && item.entry.type === "prefix";
}

/** The text of `row` as it shows. */
const textOf = (row: Row): string => row.tokens.map((t) => t.text).join("");

/** Whether the row of `it` is an annotation; one still to come is what the first loaded row of its group is. */
function isAnnotation(it: Entry & { entry: { type: "row" } }): boolean {
  const loaded = pending(it.entry.row) ? it.group.entries.find((entry) => entry.type === "row" && !pending(entry.row)) : it.entry;
  return loaded?.type === "row" && loaded.row.annotation !== null;
}

/** What the keys reach beyond the selection. */
export interface KeyActions {
  /** Runs commands as one step (deleted rows leave at once). */
  run(label: Message, list: Commands): Promise<boolean>;
  /** Opens the context menu of `element` (`null`: the view's), at `point` or beside the element. */
  openMenu(element: HTMLElement | null, point: { x: number; y: number } | null): void;
  /** Opens or shuts the section or group `id`. */
  toggleFold(id: string): void;
  /** What a key at `element` acts on: its targets, the selection first, each with its view. */
  keyContexts(element: Element): ViewMenuContext[];
}

export class ViewKeys {
  /** When the keyboard opened a menu: the `contextmenu` the key also sends is not a second one. */
  keyboardMenu = 0;

  constructor(
    private readonly s: ViewState,
    private readonly act: KeyActions,
  ) {}

  /** The keys of the selectable rows in the order of the list. */
  readonly selectableKeys = $derived.by(() => this.s.items.filter((it) => selectable(it) || prefixSelectable(it)).map((it) => it.key));

  /** The keys a selection that holds `item` spans: the prefixes, else the rows of axioms. */
  private keysFor(item: Item | undefined): string[] {
    return this.s.items.filter(prefixSelectable(item) ? prefixSelectable : selectable).map((it) => it.key);
  }

  /** Whether actions take the selection, which then shows, and not the row in focus: one rule for keys, menus, Move
   *  Axioms and dragging. */
  readonly marked = $derived.by(() => this.s.selection.stands(this.s.current.focus));

  /** The rows of the selection, in the order of the list. */
  readonly selectedRows = (): Row[] => {
    const keys = new Set(this.s.selection.keys);
    return this.s.items.flatMap((it) => (selectable(it) && keys.has(it.key) ? [it.entry.row] : []));
  };

  /** The texts of the selected rows, one per line; at once if all are there, as a web view may take text for the
   *  clipboard only while it handles the key or click. */
  readonly selectedText = (): string | Promise<string> => {
    const list = this.selectedRows();
    return list.some(pending) ? this.textOnceThere(list) : list.map(textOf).join("\n");
  };

  /** The texts of `list`; what is still to come of them is asked for, a page at a time. */
  private async textOnceThere(list: Row[]): Promise<string> {
    const ref = this.s.viewRef();
    const missing = list.filter(pending).map((row) => row.id);
    const came = new Map<string, Row>();
    for (let at = 0; ref !== null && at < missing.length; at += FILL) {
      const answer = await call(commands.viewRows(ref, missing.slice(at, at + FILL)));
      for (const row of answer.rows) came.set(axiomKey(row.id), row);
    }
    // One deleted meanwhile has no text any more.
    return list.flatMap((row) => (pending(row) ? (came.get(axiomKey(row.id)) ?? []) : row)).map(textOf).join("\n");
  }

  /** A press with Ctrl/Cmd or Shift on a row selects; Ctrl/Cmd on a reference opens it as before. */
  readonly onpress = (event: MouseEvent, item: Item) => {
    const { selection, current } = this.s;
    // The pill of a row acts on the selection it is part of.
    if ((!selectable(item) && !prefixSelectable(item)) || (event.target as Element).closest("button.ont")) return;
    const ctrl = event.ctrlKey || event.metaKey;
    if (!ctrl && !event.shiftKey) {
      // So does its value type.
      if ((event.target as Element).closest(".vtt") && selection.has(item.key) && this.typedTogether()) return;
      selection.only(item.key);
      return;
    }
    const target = event.target as Element;
    if (ctrl && !event.shiftKey && target.closest("[data-ref],[data-doc],a")) return;
    event.preventDefault();
    event.stopPropagation();
    if (!this.keysFor(item).includes(selection.focus ?? "")) selection.clear();
    selection.press(item.key, { ctrl, shift: event.shiftKey }, this.keysFor(item));
    current.focus = item.key;
    (event.currentTarget as HTMLElement).focus();
  };

  /** The rows of editable axioms „Move Axioms“ takes: the selection, else the row in focus. */
  readonly movableIds = (): AxiomIdDto[] => {
    if (!this.s.live) return [];
    const focused = this.s.items.find((it) => it.key === this.s.current.focus);
    const taken = this.marked ? this.selectedRows() : selectable(focused) ? [focused.entry.row] : [];
    return taken.filter((row) => row.provenance.editable).map((row) => row.id);
  };

  /** The ids a move of `row` takes: the editable rows of the selection if `row` is one of them, else `row`. */
  readonly moveIdsOf = (row: Row): AxiomIdDto[] => {
    const key = this.s.items.find((it) => selectable(it) && it.entry.row === row)?.key;
    if (key !== undefined && this.marked && this.s.selection.has(key)) return this.selectedRows().filter((r) => r.provenance.editable).map((r) => r.id);
    return [row.id];
  };

  /** Whether the value types of the selected rows change together: all are annotations that may change. */
  private typedTogether(): boolean {
    if (!this.marked) return false;
    const target = this.selectionTarget();
    return target.type === "selection" && target.count > 1 && target.noun === "annotation" && target.editable === target.count && target.typed !== false;
  }

  /** The annotations whose value type changes with that of `row`: the selection it is in, else itself. */
  readonly typedWith = (row: Row): AxiomIdDto[] => {
    const ids = this.typedTogether() ? this.selectedRows().map((r) => r.id) : [];
    return ids.some((id) => axiomKey(id) === axiomKey(row.id)) ? ids : [row.id];
  };

  /** Whether the document of the view is an ontology that may change. */
  private editableOntology(): boolean {
    const target = this.s.target;
    return this.s.live && target.type === "ontology" && (this.s.ws.documents.get(target.doc)?.editable ?? false);
  }

  /** The selected prefixes, in the order of the list. */
  private selectedPrefixes() {
    return this.s.items.filter(prefixSelectable).filter((it) => this.s.selection.has(it.key));
  }

  /** Deletes the selected rows as one step. */
  readonly deleteSelected = () => {
    const { selection, target } = this.s;
    if (!this.s.live) return;
    const prefixes = this.selectedPrefixes();
    if (prefixes.length && prefixes.every((it) => !it.entry.prefix.built_in) && target.type === "ontology" && this.editableOntology()) {
      void this.act.run(msg("undo-delete-prefixes", { count: prefixes.length }), prefixes.map((it) => ({ type: "RemovePrefix" as const, doc: target.doc, prefix: it.entry.prefix.name })));
      selection.clear();
      return;
    }
    const list = this.selectedRows().filter((row) => row.provenance.editable);
    if (list.length === 0) return;
    void this.act.run(
      list.length === 1 && textOf(list[0]) ? msg("undo-delete", { name: textOf(list[0]) }) : msg("undo-delete-rows", { count: list.length }),
      list.map((row) => ({ type: "RemoveComponent" as const, id: row.id })),
    );
    selection.clear();
  };

  /** What the context menu offers for the selection. */
  readonly selectionTarget = (): MenuTarget => {
    const { selection, items } = this.s;
    const prefixes = this.selectedPrefixes();
    if (prefixes.length)
      return {
        type: "prefixSelection",
        count: prefixes.length,
        editable: this.editableOntology() && prefixes.every((it) => !it.entry.prefix.built_in),
        text: prefixes.map((it) => `${it.entry.prefix.name}: ${it.entry.prefix.namespace}`).join("\n"),
      };
    const list = this.selectedRows();
    const editable = list.filter((row) => row.provenance.editable).length;
    const chosen = new Set(selection.keys);
    const noun = nounOf(
      items.flatMap((it) => (selectable(it) && chosen.has(it.key) ? [{ gca: it.group.id === "gca", annotation: isAnnotation(it) }] : [])),
    );
    return {
      type: "selection",
      keys: [...selection.keys],
      count: list.length,
      editable,
      noun,
      // Opened by a key, the focus may be on a row beside the selection.
      at: this.s.current.focus !== null && chosen.has(this.s.current.focus) ? this.s.current.focus : null,
      typed: list.every((row) => row.annotation?.value.value_type.type !== "Anonymous"),
    };
  };

  /** The keys of the view: menus, the parts of a row, the selection, the focus, the actions on rows, and Enter on a section or group. */
  readonly onkeydown = (event: KeyboardEvent) => {
    const s = this.s;
    const { selection, current, items } = s;
    if (event.key === "Escape" && s.ws.rejected.length > 0) s.ws.rejected = [];
    if (s.editing.key !== null || inText(event.target)) return;
    if (menuKey(event)) {
      event.preventDefault();
      const active = document.activeElement;
      this.keyboardMenu = performance.now();
      this.act.openMenu(active instanceof HTMLElement && s.list?.element()?.contains(active) ? active : null, null);
      return;
    }
    if (partKey(event, (part) => this.act.openMenu(part, null))) return;
    const index = s.indexOf(current.focus);
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && event.shiftKey && !event.altKey) {
      // Shift+↑/↓ widens the selection over the rows of axioms.
      event.preventDefault();
      if (selection.focus !== current.focus && (selectable(items[index]) || prefixSelectable(items[index]))) selection.only(items[index].key);
      const next = selection.extend(event.key === "ArrowDown" ? 1 : -1, this.keysFor(items[index]));
      const at = s.indexOf(next);
      if (at >= 0) void s.focusAt(at);
      return;
    }
    if (eventKey(event) === "Mod+A") {
      if (inText(event.target)) return;
      event.preventDefault();
      selection.all(this.keysFor(items[index]));
      return;
    }
    if (event.key === "Escape" && this.marked) {
      event.preventDefault();
      if (current.focus !== null && selection.has(current.focus)) selection.only(current.focus);
      else selection.clear();
      return;
    }
    // The keys of the actions on rows: Edit, Copy, Move Up/Down, Delete. The first target that offers the action has
    // the key, also where it is off (a selection with read-only rows deletes none, not the row in focus). Text
    // selected with the pointer copies as the browser copies it.
    // The field check comes before: there a key that is off stays with the field instead of being taken.
    const action = event.defaultPrevented ? undefined : actionFor(event, "view", VIEW_KEY_ACTIONS);
    const selected = window.getSelection();
    const copiesText =
      action?.id === "row.copy" && selected?.isCollapsed === false && event.currentTarget instanceof Node && event.currentTarget.contains(selected.anchorNode);
    if (action && !copiesText && event.target instanceof Element && !(action.inText === "skip" && inText(event.target))) {
      const ctx = this.act.keyContexts(event.target).find((c) => offered(action, c));
      if (ctx) {
        if (!dispatch(event, "view", () => ctx, [action])) event.preventDefault();
        return;
      }
    }
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && !event.altKey) {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      for (let i = index + step; i >= 0 && i < items.length; i += step) {
        if (focusable(items[i])) {
          void s.focusAt(i);
          if (selectable(items[i]) || prefixSelectable(items[i])) selection.only(items[i].key);
          else selection.clear();
          break;
        }
      }
    } else if (event.key === "Enter" && !event.altKey && !event.shiftKey && !event.ctrlKey && !event.metaKey && index >= 0) {
      // Enter on a section or group opens or shuts it, as on a branch of a tree.
      const item = items[index];
      const id = item.type === "section" && item.foldable ? item.id : item.type === "group" && item.foldable ? item.group.id : null;
      if (id !== null) {
        this.act.toggleFold(id);
        event.preventDefault();
      }
    }
  };
}
