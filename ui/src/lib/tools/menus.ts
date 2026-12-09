// Selection-based tree menus; the owning tool executes their actions.

import type { EntityKindDto, NewFileKind } from "../api/bindings";
import type { MenuEntry } from "../shell/menu";
import type { NewEntityContext } from "../shell/workspace.svelte";

const separator: MenuEntry = { kind: "separator" };

/** An entity of a tree as the menu needs it. */
interface MenuEntity {
  iri: string;
  kind: EntityKindDto;
}

export type EntityMenuAction =
  | { type: "open" }
  | { type: "openRight" }
  | { type: "copyIris" }
  | { type: "newBelow"; kind: EntityKindDto }
  | { type: "delete" }
  | { type: "newOfKind"; kind: EntityKindDto };

/** The name of a kind in menus. */
export const KIND_NAMES: Record<EntityKindDto, string> = {
  Class: "Class",
  ObjectProperty: "Object Property",
  DataProperty: "Data Property",
  AnnotationProperty: "Annotation Property",
  NamedIndividual: "Individual",
  Datatype: "Datatype",
};

/** „New Subclass…“ for a class, „New Subproperty…“ for a property; nothing for individuals and datatypes. */
export function belowLabel(kind: EntityKindDto): string | null {
  if (kind === "Class") return "New Subclass…";
  if (kind === "ObjectProperty" || kind === "DataProperty" || kind === "AnnotationProperty") return "New Subproperty…";
  return null;
}

/** What „+“ in the head of an entity tree makes: below the focused entity if it
 *  is a class or property, another of its kind for an individual or datatype (kind fixed both times); without one
 *  `kind`, which the dialog lets the user change. */
export function newEntityContext(focused: (MenuEntity & { name: string }) | null, kind: EntityKindDto): NewEntityContext {
  if (focused === null) return { type: "any", kind };
  if (belowLabel(focused.kind) !== null) return { type: "below", kind: focused.kind, parent: focused.iri, name: focused.name };
  return { type: "kind", kind: focused.kind };
}

/** The title of „+“ for `context`. */
export function newEntityTitle(context: NewEntityContext): string {
  if (context.type === "below") return `New ${context.kind === "Class" ? "Subclass" : "Subproperty"} of ${context.name}`;
  return `New ${KIND_NAMES[context.kind]}`;
}

/** The menu of the selected entities `selected` (one or more). */
export function entityMenu(selected: MenuEntity[], act: (action: EntityMenuAction) => void): MenuEntry[] {
  const item = (label: string, action: EntityMenuAction): MenuEntry => ({ kind: "item", label, run: () => act(action) });
  if (selected.length === 0) return [];
  if (selected.length > 1) {
    return [
      item(`Open ${selected.length} in Tabs`, { type: "open" }),
      separator,
      item(`Copy ${selected.length} IRIs`, { type: "copyIris" }),
      separator,
      item(`Delete ${selected.length} Entities…`, { type: "delete" }),
    ];
  }
  const below = belowLabel(selected[0].kind);
  return [
    item("Open", { type: "open" }),
    item("Open to the Right", { type: "openRight" }),
    ...(below !== null ? [separator, item(below, { type: "newBelow", kind: selected[0].kind })] : []),
    separator,
    item("Copy IRI", { type: "copyIris" }),
    separator,
    item("Delete…", { type: "delete" }),
  ];
}

/** The menu of the row of a kind in the Entities tool window. */
export function kindMenu(kind: EntityKindDto, act: (action: EntityMenuAction) => void): MenuEntry[] {
  return [{ kind: "item", label: `New ${KIND_NAMES[kind]}…`, run: () => act({ type: "newOfKind", kind }) }];
}

/** A file of the Project tool window as the menu needs it. */
interface MenuFile {
  path: string;
  folder: boolean;
}

export type FileMenuAction = { type: "open" } | { type: "copyPaths" } | { type: "reveal" } | { type: "delete" };

/** The menu of the selected files and folders `selected`. */
export function fileMenu(selected: MenuFile[], act: (action: FileMenuAction) => void): MenuEntry[] {
  const item = (label: string, action: FileMenuAction, extra: Partial<MenuEntry> = {}): MenuEntry =>
    ({ kind: "item", label, run: () => act(action), ...extra }) as MenuEntry;
  const files = selected.filter((f) => !f.folder).length;
  if (selected.length === 0) return [];
  const many = selected.length > 1;
  return [
    item(many ? `Open ${files} Files` : "Open", { type: "open" }, files === 0 ? { disabled: true, title: "Folders Do Not Open" } : {}),
    ...(many ? [] : [item("Reveal in Explorer", { type: "reveal" })]),
    separator,
    item(many ? `Copy ${selected.length} Paths` : "Copy Path", { type: "copyPaths" }),
    separator,
    item(many ? `Delete ${selected.length} Files…` : "Delete…", { type: "delete" }),
  ];
}

/** The menu of „+“ in the Project tool window. */
export function newFileMenu(act: (kind: NewFileKind) => void): MenuEntry[] {
  const item = (label: string, kind: NewFileKind): MenuEntry => ({ kind: "item", label, run: () => act(kind) });
  return [item("Ontology…", "Ontology"), item("Folder…", "Folder"), item("Text File…", "Text"), item("Catalog…", "Catalog")];
}
