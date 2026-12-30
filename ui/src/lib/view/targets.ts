// What the context menu of a view tab acts on, and what its entries do. Without state of its own: the view hands in
// what it shows (`MenuView`) and what it can do (`MenuHost`).

import { commands, type EntityKindDto, type Row } from "../api/bindings";
import { worded } from "../i18n/i18n.svelte";
import { call } from "../api/core";
import { openFile, openTarget } from "../popup/links";
import type { HoverTarget } from "../popup/hover.svelte";
import type { TabTarget, Workspace } from "../shell/workspace.svelte";
import type { Item } from "./flatten";
import { prefixSelectable, selectable } from "./keys.svelte";
import { rowNoun, type MenuAction, type MenuTarget, type Order, type RowInfo } from "./menus";
import type { Arranged } from "./model";

/** What a view shows, as the menu needs it. */
export interface MenuView {
  ws: Workspace;
  view: Arranged | null;
  target: TabTarget;
  items: Item[];
  /** The menu information of the row in the DOM with the item key `key`. */
  rowInfo(key: string): RowInfo | undefined;
  orderFor(item: Item): Order | null;
  selection: { has(key: string): boolean; only(key: string): void };
  /** Whether actions take the selection rather than the row in focus. */
  marked(): boolean;
  /** What the menu offers for the selection. */
  selectionTarget(): MenuTarget;
}

/** What the entries of the menu can do in a view. */
export interface MenuHost {
  ws: Workspace;
  view: Arranged | null;
  target: TabTarget;
  items: Item[];
  /** Hands `what` to the row in the DOM with the item key `key`. */
  act(key: string, what: string): void;
  deleteSelected(): void;
  selectedRows(): Row[];
  /** The texts of the selected rows; a promise while some are still to come. */
  selectedText(): string | Promise<string>;
  moveRow(key: string, step: -1 | 1): void;
  addTo(id: string): void;
  toggleFold(id: string): void;
  /** Shows the popup of `target` beside `node`. */
  popupAt(node: HTMLElement, target: HoverTarget): void;
  /** The element of the list, to find rows in. */
  listElement(): HTMLElement | undefined;
}

/** The empty room of the view, as a target of its menu. */
export const EMPTY_TARGET: MenuTarget = { type: "empty" };

/** What `element` is part of, most specific first: a file path, a reference or an ontology pill, then its row. A row
 *  outside the selection is selected alone; opened by a key (`byKey`), the menu is that of the selection wherever the
 *  focus is. */
export function menuTargets(element: Element, v: MenuView, byKey = false): MenuTarget[] {
  const cell = element.closest<HTMLElement>(".cell[data-key]");
  const item = cell ? v.items.find((it) => it.key === cell.dataset.key) : undefined;
  if (!item) return [];
  const out: MenuTarget[] = [];
  const part = element.closest<HTMLElement>("[data-menu]");
  const path = part?.dataset.path;
  if (part?.dataset.menu === "catalog" && path) out.push({ type: "catalog", path, relative: part.dataset.relative || null });
  if (part?.dataset.menu === "path" && path) {
    out.push({ type: "path", path, relative: part.dataset.relative || null, doc: v.target.type === "ontology" ? v.target.doc : null });
  }
  // Rows of imports and prefixes have their own menu for their IRIs.
  const plain = item.type === "nested" || (item.type === "entry" && item.entry.type === "row");
  const pill = plain ? element.closest<HTMLElement>(".ont[data-doc]") : null;
  const reference = plain && !pill ? element.closest<HTMLElement>("[data-ref],[data-doc]") : null;
  if (pill) {
    const doc = Number(pill.dataset.doc);
    out.push({ type: "pill", doc, current: v.ws.current === doc });
  } else if (reference) {
    const ref = referenceOf(reference, v.ws);
    if (ref) out.push(ref);
  }
  // At the selection the menu acts on all of it; another row is selected alone.
  if (v.marked() && (byKey || v.selection.has(item.key))) {
    out.push(v.selectionTarget());
    return out;
  }
  if ((selectable(item) || prefixSelectable(item)) && !v.selection.has(item.key)) v.selection.only(item.key);
  const own = itemTarget(item, element, v);
  if (own) out.push(own);
  return out;
}

/** What a key at `element` acts on: the selection, then the row of `element` itself. Unlike the menu it selects
 *  nothing. */
export function keyTargets(element: Element, v: MenuView): MenuTarget[] {
  const cell = element.closest<HTMLElement>(".cell[data-key]");
  const item = cell ? v.items.find((it) => it.key === cell.dataset.key) : undefined;
  if (!item) return [];
  const out: MenuTarget[] = [];
  if (v.marked()) out.push(v.selectionTarget());
  const own = itemTarget(item, element, v);
  if (own) out.push(own);
  return out;
}

/** Whether Enter begins to edit a text of `item`; `editable`: the ontology of the view can change. */
export function enterEdits(item: Item, editable: boolean): boolean {
  if (item.type === "nested") return item.annotation.fields.length > 0;
  if (item.type !== "entry") return false;
  const { entry } = item;
  if (entry.type === "row") return item.group.id !== "usages" && entry.row.fields.length > 0;
  if (entry.type === "import") return editable && entry.imp.row.fields.length > 0;
  if (entry.type === "prefix") return editable && !entry.prefix.built_in;
  return entry.type === "ids" && editable;
}

/** The reference `element` shows: an entity by `data-ref`, a document by `data-doc`. */
export function referenceOf(element: HTMLElement, ws: Workspace): MenuTarget | null {
  if (element.dataset.ref) {
    const iri = element.dataset.ref;
    const kind = (element.dataset.kind as EntityKindDto | undefined) ?? null;
    return { type: "reference", target: { type: "entity", iri }, iri, name: element.textContent?.trim() || iri, kind };
  }
  const doc = Number(element.dataset.doc);
  if (!Number.isFinite(doc)) return null;
  return { type: "reference", target: { type: "doc", doc }, iri: null, name: ws.documents.get(doc)?.name ?? element.textContent?.trim() ?? "" };
}

/** The menu of `item` itself, at `element` within it. */
export function itemTarget(item: Item, element: Element, v: MenuView): MenuTarget | null {
  const { ws, view, target } = v;
  const editable = target.type === "ontology" && (ws.documents.get(target.doc)?.editable ?? false);
  switch (item.type) {
    case "section": {
      const groups = view?.sections.find((s) => s.id === item.id)?.groups;
      const bare =
        groups && groups.length === 1 && groups[0].bare ? groups[0] : item.id === "imports" && ws.compactEmptySections && groups?.every((group) => group.entries.length === 0) ? groups[0] : null;
      return { type: "title", id: item.id, addId: bare?.id, open: item.open, foldable: item.foldable, add: bare && bare.add !== null && bare.add !== "Characteristic" ? worded(item.title) : null };
    }
    case "group":
      return { type: "title", id: item.group.id, open: item.open, foldable: item.foldable, add: item.group.add !== null ? worded(item.group.title) : null };
    case "head":
      return view
        ? {
            type: "iri",
            key: item.key,
            which: "entity",
            value: view.head.iri,
            editable: false,
            pinned: ws.pinIri,
            entity: view.head.kind !== "Ontology" ? { kind: view.head.kind, name: view.head.title } : null,
          }
        : null;
    case "nested": {
      const info = v.rowInfo(item.key);
      return info ? { type: "row", key: item.key, info, order: null, noun: rowNoun({ gca: false, annotation: true }) } : null;
    }
    case "entry": {
      const entry = item.entry;
      if (entry.type === "row") {
        const info = v.rowInfo(item.key);
        const noun = rowNoun({ gca: item.group.id === "gca", annotation: entry.row.annotation !== null });
        return info ? { type: "row", key: item.key, info, order: v.orderFor(item), noun } : null;
      }
      if (entry.type === "import") {
        const source = entry.imp.source;
        return {
          type: "import",
          key: item.key,
          iri: entry.imp.iri,
          doc: entry.imp.resolved,
          catalog: source.type === "Catalog" ? source.catalog.path : null,
          web: source.type === "Web",
          cached: entry.imp.info.cached_ms !== null,
          editable,
          order: v.orderFor(item),
        };
      }
      if (entry.type === "indirect") {
        return { type: "indirect", key: item.key, iri: entry.imp.iri, doc: entry.imp.resolved, importDoc: target.type === "ontology" ? target.doc : 0 };
      }
      if (entry.type === "prefix") {
        const prefix = entry.prefix;
        return { type: "prefix", key: item.key, name: prefix.name, namespace: prefix.namespace, editable, builtIn: prefix.built_in, order: v.orderFor(item) };
      }
      if (entry.type === "ids") {
        if (element.closest(".obox")) return null;
        const lines = [...(element.closest(".iris")?.querySelectorAll(".iri") ?? [])];
        const line = element.closest(".iri");
        return line !== null && lines.indexOf(line) === 1
          ? { type: "iri", key: item.key, which: "version", value: entry.versionIri, editable, pinned: null }
          : { type: "iri", key: item.key, which: "ontology", value: entry.ontologyIri, editable, pinned: ws.pinIri };
      }
      return null;
    }
    default:
      return null;
  }
}

/** The tab a reference opens in: an ontology or an entity. */
export function tabTarget(ref: HoverTarget): TabTarget | null {
  if (ref.type === "doc") return { type: "ontology", doc: ref.doc };
  if (ref.type === "entity") return { type: "entity", iri: ref.iri };
  return null;
}

/** Does what the menu entry `action` says. */
export function runMenu(action: MenuAction, h: MenuHost) {
  const { ws } = h;
  const revision = h.view?.revision ?? ws.revision;
  switch (action.type) {
    case "edit":
      h.act(action.key, action.part === "name" ? "name" : action.part === "version" ? "version" : "edit");
      break;
    case "deleteRows":
      h.deleteSelected();
      break;
    case "copyRows": {
      const ids = h
        .selectedRows()
        .filter((row) => !row.provenance.editable)
        .map((row) => row.id);
      if (ids.length > 0) void call(commands.copyToCurrent(ids, revision)).catch((err) => ws.report(err));
      break;
    }
    case "moveRows": {
      const ids = action.keys.flatMap((key) => {
        const it = h.items.find((i) => i.key === key);
        return selectable(it) && it.entry.row.provenance.editable ? [it.entry.row.id] : [];
      });
      if (ids.length > 0) ws.requestMove(ids);
      break;
    }
    case "annotate":
    case "valueType":
    case "copyTo":
    case "delete":
    case "refresh":
      h.act(action.key, action.type);
      break;
    case "move":
      h.moveRow(action.key, action.step);
      break;
    case "copy":
      void ws.copyText(action.text);
      break;
    case "copySelected": {
      const { session } = ws;
      const selected = h.selectedText();
      if (typeof selected === "string") {
        void ws.copyText(selected);
        break;
      }
      void selected.then(
        (text) => session.alive && ws.copyText(text),
        (err) => session.alive && ws.report(err),
      );
      break;
    }
    case "copyIri": {
      const ref = action.target;
      if (ref.type === "entity") void ws.copyText(ref.iri);
      else if (ref.type === "doc") void ws.copyOntologyIri(ref.doc);
      break;
    }
    case "open":
      openTarget(ws, action.target);
      break;
    case "openRight": {
      const to = tabTarget(action.target);
      if (to) ws.openToTheRight(to);
      break;
    }
    case "openFile":
      openFile(ws, action.path);
      break;
    case "browser":
      // Asked for by name: also an IRI the project knows leaves the app.
      void call(commands.openLink(action.href)).catch((err) => ws.report(err));
      break;
    case "importPaths": {
      const node = h.listElement()?.querySelector<HTMLElement>(`.cell[data-key="${CSS.escape(action.key)}"] .via`);
      const it = h.items.find((i) => i.key === action.key);
      if (node && it?.type === "entry" && it.entry.type === "indirect" && h.target.type === "ontology") {
        h.popupAt(node, { type: "import", doc: h.target.doc, iri: it.entry.imp.iri });
      }
      break;
    }
    case "pin":
      ws.pinIri = action.on;
      break;
    case "add":
      h.addTo(action.id);
      break;
    case "fold":
      h.toggleFold(action.id);
      break;
    case "makeCurrent":
      void ws.setCurrent(action.doc);
      break;
  }
}
