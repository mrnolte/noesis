// The actions of the trees of the tool windows (Entities, Project) and of the ⋮ menu of every tool window. A tree
// hands over its selection as a context (`TreeContext`): what opens, what goes, which file or entities it is.

import type { EntityKindDto } from "../api/bindings";
import { KINDS, belowLabel } from "../kinds";
import type { MenuEntry } from "../shell/menu";
import type { Workspace } from "../shell/workspace.svelte";
import { MODES, SLOTS, type ToolId, type ToolLayout } from "../tools/layout.svelte";
import { type Action, type Scope, defineAction } from "./action";
import * as files from "./file";
import { type MenuLayout, layoutActions } from "./menus";
import * as tab from "./tab";
import type { ShowsContext } from "./tab";

/** Selected rows an action takes all at once: how many, what they are (in the plural), and what it does. */
export interface Batch {
  count: number;
  /** `Entities`, `Files`. */
  noun: string;
  /** Why it cannot, where it cannot. */
  blocked?: string;
  run(): void;
}

/** `verb` with the count and the noun of `batch`; for one row the verb alone. */
function counted(verb: string, batch: Batch, suffix = ""): string {
  return batch.count === 1 ? `${verb}${suffix}` : `${verb} ${batch.count} ${batch.noun}${suffix}`;
}

/** An entity below which New Subclass (or Subproperty) makes one. */
export interface Below {
  iri: string;
  kind: EntityKindDto;
  name: string;
}

/** A place that may make an entity below another one. */
export interface BelowContext {
  ws: Workspace;
  below: Below | null;
}

/** New Subclass… or New Subproperty… below an entity: in a tree, at a reference and at the IRI of an entity view. */
export const newBelow = defineAction<BelowContext>({
  id: "entity.newBelow",
  name: "New Subclass or Subproperty…",
  title: (c) => (c.below && belowLabel(c.below.kind)) || "New Subclass or Subproperty…",
  group: "File",
  scope: "app",
  shown: (c) => c.below !== null && belowLabel(c.below.kind) !== null,
  run: (c) => {
    if (c.below) c.ws.requestNewEntity({ type: "below", kind: c.below.kind, parent: c.below.iri, name: c.below.name });
  },
});

/** A place that may open one entity in a group to the right: a tree, a reference. */
export interface OpenRightContext {
  openRight: (() => void) | null;
}

export const openToTheRight = defineAction<OpenRightContext>({
  id: "entity.openRight",
  name: "Open to the Right",
  group: "Navigate",
  scope: "app",
  shown: (c) => c.openRight !== null,
  run: (c) => c.openRight?.(),
});

/** The selection of a tree, as its menu and its keys see it; a tree gives what its rows can do. */
export interface TreeContext extends ShowsContext, BelowContext, OpenRightContext {
  opening: Batch | null;
  deleting: Batch | null;
  /** The IRIs of the selected entities. */
  iris?: string[];
  /** Whether the selection is the root of the Project tool window. */
  root?: boolean;
}

export const open = defineAction<TreeContext>({
  id: "tree.open",
  name: "Open",
  title: (c) => (c.opening ? counted("Open", c.opening) : "Open"),
  group: "Navigate",
  scope: "tree",
  shown: (c) => c.opening !== null,
  enabled: (c) => c.opening?.blocked ?? true,
  run: (c) => c.opening?.run(),
});

/** Copies the IRIs of the selected entities, one per line. One IRI of a view copies `iri.copy`, which also knows the
 *  ontology of a document. */
export const copyIris = defineAction<TreeContext>({
  id: "tree.copyIris",
  name: "Copy IRI",
  title: (c) => ((c.iris?.length ?? 0) > 1 ? `Copy ${c.iris?.length} IRIs` : "Copy IRI"),
  group: "Editor",
  scope: "tree",
  shown: (c) => (c.iris?.length ?? 0) > 0,
  run: (c) => void c.ws.copyText((c.iris ?? []).join("\n")),
});

export const remove = defineAction<TreeContext>({
  id: "tree.delete",
  name: "Delete…",
  title: (c) => (c.deleting ? counted("Delete", c.deleting, "…") : "Delete…"),
  group: "Editor",
  keys: ["Delete"],
  scope: "tree",
  inText: "skip",
  shown: (c) => c.deleting !== null,
  enabled: (c) => c.deleting?.blocked ?? true,
  run: (c) => c.deleting?.run(),
});

/** The row of a kind in the Entities tool window. */
export interface KindContext {
  ws: Workspace;
  kind: EntityKindDto;
}

export const newOfKind = defineAction<KindContext>({
  id: "entity.newOfKind",
  name: "New Entity of a Kind…",
  title: (c) => `New ${KINDS[c.kind].name}…`,
  group: "File",
  scope: "tree",
  run: (c) => c.ws.requestNewEntity({ type: "kind", kind: c.kind }),
});

/** The menu of the selected entities. */
export const ENTITY_MENU: MenuLayout<TreeContext> = {
  keys: ["tree", "app"],
  items: [open, openToTheRight, "-", newBelow, "-", copyIris, "-", remove],
};

/** The menu of the row of a kind; its one action has no key. */
export const KIND_MENU: MenuLayout<KindContext> = { keys: [], items: [newOfKind] };

/** The menu of the selected files and folders, and of the root of the Project tool window. */
export const FILE_MENU: MenuLayout<TreeContext> = {
  keys: ["tree", "app"],
  items: [open, files.reveal, files.renameProject, "-", tab.copyPath, "-", remove],
};

/** The menu of the button "+" in the Project tool window: what it makes in the selected folder; no keys. */
export const NEW_FILE_MENU: MenuLayout<files.NewFileContext> = {
  keys: [],
  items: [files.newOntology, files.newFolder, files.newTextFile, files.newCatalog],
};

/** A tool window, for its ⋮ menu and its keys. */
export interface ToolContext {
  layout: ToolLayout;
  id: ToolId;
}

export const viewMode = defineAction<ToolContext>({
  id: "tool.viewMode",
  name: "View Mode",
  group: "Tool Windows",
  scope: "tool",
  items: (c) =>
    MODES.map(([mode, label]): MenuEntry => ({
      kind: "item",
      label,
      checked: c.layout.tools[c.id].mode === mode ? "●" : "",
      run: () => c.layout.setMode(c.id, mode),
    })),
});

export const moveTo = defineAction<ToolContext>({
  id: "tool.moveTo",
  name: "Move To",
  group: "Tool Windows",
  scope: "tool",
  items: (c) => {
    const placed = c.layout.tools[c.id];
    return SLOTS.map(([slot, label]): MenuEntry => ({
      kind: "item",
      label,
      checked: placed.slot === slot && placed.mode !== "float" && placed.mode !== "window" ? "●" : "",
      run: () => c.layout.moveTo(c.id, slot),
    }));
  },
});

export const hide = defineAction<ToolContext>({
  id: "tool.hide",
  name: "Hide",
  group: "Tool Windows",
  keys: ["Shift+Escape"],
  scope: "tool",
  run: (c) => c.layout.hide(c.id),
});

/** The ⋮ menu of a tool window, after its own entries. */
export const TOOL_MENU: MenuLayout<ToolContext> = {
  keys: ["tool"],
  items: [{ inline: viewMode, heading: "View Mode" }, "-", { inline: moveTo, heading: "Move To" }, "-", hide],
};

/** The actions of `layouts` whose keys work in `scope`. */
function keyActions<C>(scope: Scope, ...layouts: MenuLayout<C>[]): Action<C>[] {
  return [...new Set(layouts.flatMap((layout) => layoutActions(layout)))].filter((a) => a.scope === scope && a.keys !== undefined);
}

/** The actions of a tree whose keys work on its selection. */
export const TREE_KEY_ACTIONS: readonly Action<TreeContext>[] = keyActions("tree", ENTITY_MENU, FILE_MENU);

/** The actions of a tool window whose keys work while it has the focus. */
export const TOOL_KEY_ACTIONS: readonly Action<ToolContext>[] = keyActions("tool", TOOL_MENU);
