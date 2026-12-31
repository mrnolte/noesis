// The actions of the trees of the tool windows (Entities, Project) and of the ⋮ menu of every tool window. A tree
// hands over its selection as a context (`TreeContext`): what opens, what goes, which file or entities it is.

import type { EntityKindDto, Message } from "../api/bindings";
import { hasBelow } from "../kinds";
import type { MenuEntry } from "../shell/menu";
import type { Workspace } from "../shell/workspace.svelte";
import { icons, placeIcons } from "../icons";
import { MODES, SLOTS, type ToolId, type ToolLayout } from "../tools/layout.svelte";
import { type Action, type Scope, defineAction } from "./action";
import * as files from "./file";
import { type MenuLayout, layoutActions } from "./menus";
import * as tab from "./tab";
import type { ShowsContext } from "./tab";
import { msg, oneOf, worded } from "../i18n/i18n.svelte";

/** Selected rows an action takes all at once: how many, what they are, and what it does. */
export interface Batch {
  count: number;
  noun: "entity" | "file";
  /** Why it cannot, where it cannot. */
  blocked?: Message;
  run(): void;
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
  name: msg("action-new-below"),
  title: (c) => (c.below ? msg("kind-new-below-asking", { kind: oneOf(c.below.kind) }) : msg("action-new-below")),
  group: msg("menu-file"),
  scope: "app",
  shown: (c) => c.below !== null && hasBelow(c.below.kind),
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
  name: msg("action-open-right"),
  group: msg("menu-navigate"),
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
  name: msg("action-open"),
  title: (c) => (c.opening ? msg("action-open-count", { count: c.opening.count, noun: oneOf(c.opening.noun) }) : msg("action-open")),
  group: msg("menu-navigate"),
  scope: "tree",
  shown: (c) => c.opening !== null,
  enabled: (c) => c.opening?.blocked ?? true,
  run: (c) => c.opening?.run(),
});

/** Copies the IRIs of the selected entities, one per line. One IRI of a view copies `iri.copy`, which also knows the
 *  ontology of a document. */
export const copyIris = defineAction<TreeContext>({
  id: "tree.copyIris",
  name: msg("action-copy-iri"),
  icon: icons.copy,
  title: (c) => (c.iris && c.iris.length > 1 ? msg("action-copy-iris", { count: c.iris.length }) : msg("action-copy-iri")),
  group: msg("menu-editor"),
  scope: "tree",
  shown: (c) => (c.iris?.length ?? 0) > 0,
  run: (c) => void c.ws.copyText((c.iris ?? []).join("\n")),
});

export const remove = defineAction<TreeContext>({
  id: "tree.delete",
  name: msg("action-delete-asking"),
  title: (c) => (c.deleting ? msg("action-delete-count", { count: c.deleting.count, noun: oneOf(c.deleting.noun) }) : msg("action-delete-asking")),
  group: msg("menu-editor"),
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
  name: msg("action-new-of-kind"),
  title: (c) => msg("kind-new-asking", { kind: oneOf(c.kind) }),
  group: msg("menu-file"),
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
  name: msg("action-view-mode"),
  group: msg("menu-tool-windows"),
  scope: "tool",
  items: (c) =>
    MODES.map(([mode, label]): MenuEntry => ({
      kind: "item",
      label: worded(label),
      checked: c.layout.tools[c.id].mode === mode ? "●" : "",
      run: () => c.layout.setMode(c.id, mode),
    })),
});

export const moveTo = defineAction<ToolContext>({
  id: "tool.moveTo",
  name: msg("action-move-to"),
  group: msg("menu-tool-windows"),
  scope: "tool",
  items: (c) => {
    const placed = c.layout.tools[c.id];
    return SLOTS.map(([slot, label]): MenuEntry => ({
      kind: "item",
      label: worded(label),
      icon: placeIcons[slot],
      checked: placed.slot === slot && placed.mode !== "float" && placed.mode !== "window" ? "●" : "",
      run: () => c.layout.moveTo(c.id, slot),
    }));
  },
});

/** As a double click on its head. */
export const toggleSize = defineAction<ToolContext>({
  id: "tool.toggleSize",
  name: msg("action-tool-maximize"),
  title: (c) => (c.layout.grown(c.id) ? msg("action-tool-restore") : msg("action-tool-maximize")),
  group: msg("menu-tool-windows"),
  scope: "tool",
  shown: (c) => c.layout.sizable(c.id),
  run: (c) => c.layout.toggleSize(c.id),
});

export const hide = defineAction<ToolContext>({
  id: "tool.hide",
  name: msg("action-hide"),
  group: msg("menu-tool-windows"),
  keys: ["Shift+Escape"],
  scope: "tool",
  run: (c) => c.layout.hide(c.id),
});

/** The ⋮ menu of a tool window, after its own entries. */
export const TOOL_MENU: MenuLayout<ToolContext> = {
  keys: ["tool"],
  items: [viewMode, moveTo, toggleSize, "-", hide],
};

/** The actions of `layouts` whose keys work in `scope`. */
function keyActions<C>(scope: Scope, ...layouts: MenuLayout<C>[]): Action<C>[] {
  return [...new Set(layouts.flatMap((layout) => layoutActions(layout)))].filter((a) => a.scope === scope && a.keys !== undefined);
}

/** The actions of a tree whose keys work on its selection. */
export const TREE_KEY_ACTIONS: readonly Action<TreeContext>[] = keyActions("tree", ENTITY_MENU, FILE_MENU);

/** The actions of a tool window whose keys work while it has the focus. */
export const TOOL_KEY_ACTIONS: readonly Action<ToolContext>[] = keyActions("tool", TOOL_MENU);
