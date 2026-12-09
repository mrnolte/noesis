// The context menus of the views: what was right-clicked, as a
// target, and the entries it gets. The entries name an action; the view runs it. An entry that does not work right
// now is greyed out and says why in its tooltip.

import type { EntityKindDto, WideTables } from "../api/bindings";
import { belowLabel } from "../tools/menus";
import type { HoverTarget } from "../popup/hover.svelte";
import { wideTablesMenu, type MenuEntry } from "../shell/menu";

/** What a statement row offers (its buttons and fields). */
export interface RowInfo {
  canEdit: boolean;
  canAnnotate: boolean;
  canDelete: boolean;
  /** A read-only row copies into the current ontology. */
  canCopyTo: boolean;
  /** A row of an axiom of an editable document moves to another ontology. */
  canMove: boolean;
  /** Its text as the row shows it. */
  text: string;
  /** For an annotation: its value as text. */
  value: string | null;
  /** For an annotation: whether its value type can change. */
  canChangeType: boolean;
}

/** Whether a row can move up or down in its group; `reason` says why not. */
export interface Order {
  up: boolean;
  down: boolean;
  reason: string | null;
}

export type MenuTarget =
  | { type: "row"; key: string; info: RowInfo; order: Order | null }
  | {
      type: "import";
      key: string;
      iri: string;
      doc: number | null;
      catalog: string | null;
      web: boolean;
      cached: boolean;
      editable: boolean;
      order: Order | null;
    }
  | { type: "indirect"; key: string; iri: string; doc: number | null; importDoc: number }
  | { type: "prefix"; key: string; name: string; namespace: string; editable: boolean; builtIn: boolean; order: Order | null }
  /** The IRI line of an ontology (its two IRIs) or of an entity (`IRI`, not editable here). */
  | {
      type: "iri";
      key: string;
      which: "Ontology IRI" | "Version IRI" | "IRI";
      value: string | null;
      editable: boolean;
      pinned: boolean | null;
      /** The entity of an entity view's IRI line: „New Subclass…“ there. */
      entity?: { kind: EntityKindDto; name: string } | null;
    }
  | { type: "path"; path: string; relative: string | null; doc: number | null }
  | { type: "catalog"; path: string }
  | { type: "title"; id: string; open: boolean; add: string | null; addId?: string; foldable?: boolean }
  | { type: "reference"; target: HoverTarget; iri: string | null; name: string; kind?: EntityKindDto | null }
  | { type: "pill"; doc: number; current: boolean }
  /** Several selected rows: `editable` of them in editable documents. */
  | { type: "selection"; keys: string[]; count: number; editable: number; text: string; noun: string }
  | { type: "prefixSelection"; count: number; editable: boolean; text: string }
  | { type: "empty"; wide: WideTables };

export type MenuAction =
  | { type: "edit"; key: string; part?: "name" | "value" | "version" }
  | { type: "annotate"; key: string }
  | { type: "valueType"; key: string }
  | { type: "copyTo"; key: string }
  | { type: "delete"; key: string }
  | { type: "move"; key: string; step: -1 | 1 }
  | { type: "copy"; text: string }
  | { type: "copyIri"; target: HoverTarget }
  | { type: "open"; target: HoverTarget }
  | { type: "openRight"; target: HoverTarget }
  | { type: "openFile"; path: string }
  | { type: "browser"; href: string }
  | { type: "refresh"; key: string }
  | { type: "importPaths"; key: string }
  | { type: "pin"; on: boolean }
  | { type: "focusProject"; doc: number | null; path: string }
  | { type: "reveal"; path: string }
  | { type: "add"; id: string }
  | { type: "fold"; id: string; open: boolean }
  | { type: "foldAll"; open: boolean }
  | { type: "wide"; mode: WideTables }
  | { type: "makeCurrent"; doc: number }
  | { type: "deleteRows" }
  | { type: "copyRows" }
  | { type: "moveRows"; keys: string[] }
  | { type: "newBelow"; iri: string; kind: EntityKindDto; name: string };

const separator: MenuEntry = { kind: "separator" };

function item(label: string, run: () => void, extra: { shortcut?: string; disabled?: boolean; title?: string } = {}): MenuEntry {
  return { kind: "item", label, run, ...extra };
}

/** Separators only between non-empty parts. */
function parts(...list: MenuEntry[][]): MenuEntry[] {
  return list.filter((p) => p.length > 0).flatMap((p, i) => (i === 0 ? p : [separator, ...p]));
}

function moves(key: string, order: Order | null, act: (action: MenuAction) => void, explain = true): MenuEntry[] {
  if (order === null) return [];
  const why = explain ? (order.reason ?? undefined) : undefined;
  return [
    item("Move Up", () => act({ type: "move", key, step: -1 }), { shortcut: "Alt+↑", disabled: !order.up, title: order.up ? undefined : why }),
    item("Move Down", () => act({ type: "move", key, step: 1 }), { shortcut: "Alt+↓", disabled: !order.down, title: order.down ? undefined : why }),
  ];
}

/** The entries of the context menu of `target`; running one calls `act`. */
export function menuEntries(target: MenuTarget, act: (action: MenuAction) => void): MenuEntry[] {
  switch (target.type) {
    case "row": {
      const { key, info } = target;
      return parts(
        [
          item("Edit", () => act({ type: "edit", key }), { shortcut: "Enter", disabled: !info.canEdit, title: info.canEdit ? undefined : "Read-Only" }),
          ...(info.canAnnotate ? [item("Add Annotation", () => act({ type: "annotate", key }))] : []),
          ...(info.value !== null
            ? [item("Change Value Type…", () => act({ type: "valueType", key }), { disabled: !info.canChangeType, title: info.canChangeType ? undefined : "Read-Only" })]
            : []),
        ],
        [
          item("Copy", () => act({ type: "copy", text: info.text }), { shortcut: "Ctrl+C" }),
          ...(info.value !== null ? [item("Copy Value", () => act({ type: "copy", text: info.value ?? "" }))] : []),
          ...(info.canCopyTo ? [item("Copy to Current Ontology", () => act({ type: "copyTo", key }))] : []),
          ...(info.canMove ? [item("Move to Ontology…", () => act({ type: "moveRows", keys: [key] }))] : []),
        ],
        moves(key, target.order, act),
        info.canDelete ? [item("Delete", () => act({ type: "delete", key }), { shortcut: "Del" })] : [],
      );
    }
    case "import": {
      const { key, iri } = target;
      const open: HoverTarget = target.doc !== null ? { type: "doc", doc: target.doc } : { type: "entity", iri };
      return parts(
        [
          item("Open Ontology", () => act({ type: "open", target: open }), { disabled: target.doc === null, title: target.doc === null ? "Not Loaded" : undefined }),
          ...(target.catalog !== null ? [item("Open Resolving Catalog", () => act({ type: "openFile", path: target.catalog ?? "" }))] : []),
          item("Open in Browser", () => act({ type: "browser", href: iri })),
          ...(target.web && target.cached ? [item("Refresh", () => act({ type: "refresh", key }))] : []),
        ],
        [
          item("Edit", () => act({ type: "edit", key }), { shortcut: "Enter", disabled: !target.editable, title: target.editable ? undefined : "Read-Only" }),
          item("Copy Import IRI", () => act({ type: "copy", text: iri })),
        ],
        moves(key, target.order, act, false),
        target.editable ? [item("Remove Import", () => act({ type: "delete", key }), { shortcut: "Del" })] : [],
      );
    }
    case "indirect":
      return [
        item("Open Ontology", () => act({ type: "open", target: { type: "doc", doc: target.doc ?? 0 } }), {
          disabled: target.doc === null,
          title: target.doc === null ? "Not Loaded" : undefined,
        }),
        item("Show Import Paths", () => act({ type: "importPaths", key: target.key })),
        separator,
        item("Copy IRI", () => act({ type: "copy", text: target.iri })),
      ];
    case "prefix": {
      const { key } = target;
      const can = target.editable && !target.builtIn;
      const why = target.builtIn ? "Built-In: Predefined by the Format" : "Read-Only";
      return parts(
        [item("Edit", () => act({ type: "edit", key, part: "value" }), { shortcut: "Enter", disabled: !can, title: can ? undefined : why })],
        [
          item("Copy Name", () => act({ type: "copy", text: `${target.name}:` })),
          item("Copy Namespace", () => act({ type: "copy", text: target.namespace })),
        ],
        moves(key, target.order, act),
        can ? [item("Delete", () => act({ type: "delete", key }), { shortcut: "Del" })] : [],
      );
    }
    case "iri": {
      const { key, value } = target;
      const none = value === null ? `No ${target.which}` : undefined;
      return parts(
        [
          item("Copy", () => act({ type: "copy", text: value ?? "" }), { disabled: value === null, title: none }),
          ...(target.which === "IRI"
            ? []
            : [
                item("Edit", () => act({ type: "edit", key, part: target.which === "Version IRI" ? "version" : "value" }), {
                  disabled: !target.editable,
                  title: target.editable ? undefined : "Read-Only",
                }),
              ]),
          ...(target.pinned !== null
            ? [item(target.pinned ? "Unpin" : "Pin", () => act({ type: "pin", on: !target.pinned }), { title: "Keep the IRI Line at the Top" })]
            : []),
        ],
        [item("Open in Browser", () => act({ type: "browser", href: value ?? "" }), { disabled: value === null, title: none })],
        target.entity && value !== null && belowLabel(target.entity.kind) !== null
          ? [
              item(belowLabel(target.entity.kind) ?? "", () =>
                act({ type: "newBelow", iri: value, kind: target.entity?.kind ?? "Class", name: target.entity?.name ?? value }),
              ),
            ]
          : [],
      );
    }
    case "path":
      return parts(
        [
          item("Focus in Project View", () => act({ type: "focusProject", doc: target.doc, path: target.path }), {
            disabled: target.relative === null,
            title: target.relative === null ? "Not in the Project Folder" : undefined,
          }),
          item("Reveal in Explorer", () => act({ type: "reveal", path: target.path })),
        ],
        [
          item("Copy Path", () => act({ type: "copy", text: target.path })),
          item("Copy Relative Path", () => act({ type: "copy", text: target.relative ?? "" }), {
            disabled: target.relative === null,
            title: target.relative === null ? "Not in the Project Folder" : undefined,
          }),
        ],
      );
    case "catalog":
      return [
        item("Open Catalog", () => act({ type: "openFile", path: target.path })),
        item("Focus in Project View", () => act({ type: "focusProject", doc: null, path: target.path })),
        item("Reveal in Explorer", () => act({ type: "reveal", path: target.path })),
      ];
    case "title":
      return parts(
        target.add !== null ? [item(`Add ${target.add}`, () => act({ type: "add", id: target.addId ?? target.id }))] : [],
        [
          ...(target.foldable === false ? [] : [item(target.open ? "Collapse" : "Expand", () => act({ type: "fold", id: target.id, open: !target.open }))]),
          item("Expand All", () => act({ type: "foldAll", open: true })),
          item("Collapse All", () => act({ type: "foldAll", open: false })),
        ],
      );
    case "reference": {
      const ref = target.target;
      const below = target.kind && target.iri ? belowLabel(target.kind) : null;
      return parts(
        [item("Open", () => act({ type: "open", target: ref })), item("Open to the Right", () => act({ type: "openRight", target: ref }))],
        below !== null && target.kind && target.iri
          ? [item(below, () => act({ type: "newBelow", iri: target.iri ?? "", kind: target.kind as EntityKindDto, name: target.name }))]
          : [],
        [
          item("Copy IRI", () => act({ type: "copyIri", target: ref })),
          item("Copy Short Name", () => act({ type: "copy", text: target.name })),
        ],
      );
    }
    case "pill":
      return [
        item("Open Ontology", () => act({ type: "open", target: { type: "doc", doc: target.doc } })),
        item("Make Current Ontology", () => act({ type: "makeCurrent", doc: target.doc }), {
          disabled: target.current,
          title: target.current ? "It Is the Current Ontology" : undefined,
        }),
      ];
    case "selection": {
      const { count, editable, noun } = target;
      const readOnly = count - editable;
      const mixed = "Some Rows Are Read-Only";
      return parts(
        [
          item(`Copy Selected ${count} ${noun}`, () => act({ type: "copy", text: target.text }), { shortcut: "Ctrl+C" }),
          ...(readOnly > 0
            ? [
                item(`Copy Selected ${count} ${noun} to Current Ontology`, () => act({ type: "copyRows" }), {
                  disabled: editable > 0,
                  title: editable > 0 ? "Some Rows Are Editable" : undefined,
                }),
              ]
            : []),
          item(`Move Selected ${count} ${noun} to Ontology…`, () => act({ type: "moveRows", keys: target.keys }), {
            disabled: readOnly > 0,
            title: readOnly > 0 ? mixed : undefined,
          }),
        ],
        [
          item(`Delete Selected ${count} ${noun}`, () => act({ type: "deleteRows" }), {
            shortcut: "Del",
            disabled: readOnly > 0,
            title: readOnly > 0 ? mixed : undefined,
          }),
        ],
      );
    }
    case "prefixSelection":
      return [
        item(`Copy Selected ${target.count} Prefixes`, () => act({ type: "copy", text: target.text }), { shortcut: "Ctrl+C" }),
        item(`Delete Selected ${target.count} Prefixes`, () => act({ type: "deleteRows" }), { shortcut: "Del", disabled: !target.editable, title: target.editable ? undefined : "Read-Only or Built-In" }),
      ];
    case "empty":
      return [
        item("Expand All", () => act({ type: "foldAll", open: true })),
        item("Collapse All", () => act({ type: "foldAll", open: false })),
        separator,
        wideTablesMenu(target.wide, (mode) => act({ type: "wide", mode })),
      ];
  }
}
