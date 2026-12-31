// The actions of the context menus of a view and the keys of its focused row: what was right-clicked or has the
// focus is a target (`MenuTarget`), and the view does what the action asks (`MenuAction`).

import type { Message } from "../api/bindings";
import { icons } from "../icons";
import type { MenuEntry } from "../shell/menu";
import type { Tab, Workspace } from "../shell/workspace.svelte";
import type { IriLineKind, MenuAction, MenuTarget } from "../view/menus";
import { type Action, type Enabled, defineAction } from "./action";
import type { MoveContext, Moving, TabContext } from "./context";
import * as editActions from "./edit";
import * as files from "./file";
import { type LayoutItem, type MenuLayout, entries } from "./menus";
import * as tab from "./tab";
import type { ShowsContext } from "./tab";
import * as trees from "./tree";
import type { Below, BelowContext, OpenRightContext } from "./tree";
import * as view from "./view";
import { msg, oneOf } from "../i18n/i18n.svelte";

/** A target of a view and the view that shows it. */
export interface ViewMenuContext<T extends MenuTarget = MenuTarget> extends TabContext, ShowsContext, MoveContext, BelowContext, OpenRightContext {
  target: T;
  /** Has the view do `action`. */
  act(action: MenuAction): void;
}

type Kind = MenuTarget["type"];
type Target<K extends Kind> = Extract<MenuTarget, { type: K }>;

/** The target of `c` if it is of one of the kinds `kinds`. */
function targetOf<K extends Kind>(c: ViewMenuContext, kinds: readonly K[]): Target<K> | null {
  return (kinds as readonly Kind[]).includes(c.target.type) ? (c.target as Target<K>) : null;
}

/** An action on targets of the kinds `kinds` only: offered for no other, and each of its parts gets the target. */
function onTargets<K extends Kind>(
  kinds: readonly K[],
  action: {
    id: string;
    name: Message;
    group: Message;
    icon?: string;
    keys?: readonly string[];
    tip?: Message;
    title?: (t: Target<K>) => Message;
    shown?: (t: Target<K>) => boolean;
    enabled?: (t: Target<K>) => Enabled;
    run: (t: Target<K>, c: ViewMenuContext) => void;
  },
): Action<ViewMenuContext> {
  const { title, shown, enabled, run, ...rest } = action;
  const of = (c: ViewMenuContext) => targetOf(c, kinds);
  return defineAction<ViewMenuContext>({
    ...rest,
    scope: "view",
    // A key acts on a row; in a field the field has it.
    inText: rest.keys ? "skip" : undefined,
    // For a target of another kind: its name, and nothing to do.
    title: title && ((c) => (of(c) ? title(of(c) as Target<K>) : rest.name)),
    shown: (c) => {
      const t = of(c);
      return t !== null && (shown?.(t) ?? true);
    },
    enabled: enabled && ((c) => (of(c) ? enabled(of(c) as Target<K>) : msg("why-not-here"))),
    run: (c) => {
      const t = of(c);
      if (t) run(t, c);
    },
  });
}

const READ_ONLY = msg("read-only");
/** Why an IRI line without a value offers nothing. */
const NO_IRI: Record<IriLineKind, Message> = { ontology: msg("no-ontology-iri"), version: msg("no-version-iri"), entity: msg("no-iri") };
const SOME_READ_ONLY = msg("why-some-read-only");

export const edit = onTargets(["row", "import", "prefix", "iri"], {
  id: "row.edit",
  name: msg("action-edit"),
  group: msg("menu-editor"),
  keys: ["Enter"],
  shown: (t) => t.type !== "iri" || t.which !== "entity",
  enabled: (t) => {
    if (t.type === "row") return t.info.canEdit ? true : READ_ONLY;
    if (t.type === "prefix" && t.builtIn) return msg("why-built-in");
    return t.editable ? true : READ_ONLY;
  },
  run: (t, c) => {
    const part = t.type === "prefix" ? "value" : t.type === "iri" ? (t.which === "version" ? "version" : "value") : undefined;
    c.act({ type: "edit", key: t.key, part });
  },
});

/** The other field of an annotation or a prefix; Enter edits the value or the namespace. */
export const editName = onTargets(["row", "prefix"], {
  id: "row.editName",
  name: msg("action-change-name"),
  group: msg("menu-editor"),
  title: (t) => (t.type === "row" ? msg("action-change-property") : msg("action-change-name")),
  shown: (t) => t.type === "prefix" || t.info.value !== null,
  enabled: (t) => {
    if (t.type === "row") return t.info.canEdit ? true : READ_ONLY;
    if (t.builtIn) return msg("why-built-in");
    return t.editable ? true : READ_ONLY;
  },
  run: (t, c) => c.act({ type: "edit", key: t.key, part: "name" }),
});

export const annotate = onTargets(["row"], {
  id: "row.annotate",
  name: msg("action-add-annotation"),
  group: msg("menu-editor"),
  shown: (t) => t.info.canAnnotate,
  run: (t, c) => c.act({ type: "annotate", key: t.key }),
});

export const valueType = onTargets(["row", "selection"], {
  id: "row.valueType",
  name: msg("action-change-value-type"),
  group: msg("menu-editor"),
  shown: (t) => (t.type === "selection" ? t.noun === "annotation" : t.info.value !== null),
  // Of selected annotations all change or none, as Delete.
  enabled: (t) => {
    if (t.type === "selection") {
      if (t.editable < t.count) return SOME_READ_ONLY;
      return t.typed === false ? msg("why-anonymous-value") : true;
    }
    return t.info.canChangeType ? true : READ_ONLY;
  },
  run: (t, c) => c.act({ type: "valueType", key: t.type === "selection" ? (t.at ?? t.keys[0]) : t.key }),
});

/** The text Copy (Ctrl+C) copies from `t`, `null` where there is none, and what the entry is called there. */
function copied(t: Target<"row" | "iri" | "prefixSelection">): { title: Message; text: string | null } {
  switch (t.type) {
    case "row":
      return { title: msg("action-copy"), text: t.info.text };
    case "iri":
      return { title: msg("action-copy"), text: t.value };
    case "prefixSelection":
      return { title: msg("action-copy-selected-prefixes", { count: t.count }), text: t.text };
  }
}

/** Copies the row, the IRI or the selected rows as text. */
export const copy = onTargets(["row", "iri", "selection", "prefixSelection"], {
  id: "row.copy",
  name: msg("action-copy"),
  group: msg("menu-editor"),
  keys: ["Mod+C"],
  title: (t) => (t.type === "selection" ? msg("action-copy-selected", { count: t.count, noun: oneOf(t.noun) }) : copied(t).title),
  enabled: (t) => (t.type === "selection" || copied(t).text !== null ? true : t.type === "iri" ? NO_IRI[t.which] : msg("why-no-text")),
  run: (t, c) => {
    if (t.type === "selection") return c.act({ type: "copySelected" });
    const { text } = copied(t);
    if (text !== null) c.act({ type: "copy", text });
  },
});

export const copyValue = onTargets(["row"], {
  id: "row.copyValue",
  name: msg("action-copy-value"),
  group: msg("menu-editor"),
  shown: (t) => t.info.value !== null,
  run: (t, c) => c.act({ type: "copy", text: t.info.value ?? "" }),
});

export const copyToCurrent = onTargets(["row", "selection"], {
  id: "row.copyToCurrent",
  name: msg("action-copy-to-current"),
  icon: icons.fileArrowDown,
  group: msg("menu-editor"),
  title: (t) => (t.type === "selection" ? msg("action-copy-selected-to-current", { count: t.count, noun: oneOf(t.noun) }) : msg("action-copy-to-current")),
  shown: (t) => (t.type === "row" ? t.info.canCopyTo : t.count > t.editable),
  enabled: (t) => (t.type === "selection" && t.editable > 0 ? msg("why-some-editable") : true),
  run: (t, c) => c.act(t.type === "row" ? { type: "copyTo", key: t.key } : { type: "copyRows" }),
});

function moveRow(step: -1 | 1) {
  return onTargets(["row", "import", "prefix"], {
    id: step < 0 ? "row.moveUp" : "row.moveDown",
    name: step < 0 ? msg("action-move-up") : msg("action-move-down"),
    group: msg("menu-editor"),
    keys: [step < 0 ? "Alt+ArrowUp" : "Alt+ArrowDown"],
    shown: (t) => t.order !== null,
    enabled: (t) => {
      if (t.order && (step < 0 ? t.order.up : t.order.down)) return true;
      // An import stops only at the first or last place of the imports, which its reason does not say.
      return (t.type !== "import" ? t.order?.reason : null) ?? (step < 0 ? msg("why-at-top") : msg("why-at-bottom"));
    },
    run: (t, c) => c.act({ type: "move", key: t.key, step }),
  });
}

export const moveUp = moveRow(-1);
export const moveDown = moveRow(1);

/** Deletes the row, the prefix, the import or the selected rows. */
export const remove = onTargets(["row", "import", "prefix", "selection", "prefixSelection"], {
  id: "row.delete",
  name: msg("action-delete"),
  group: msg("menu-editor"),
  keys: ["Delete"],
  title: (t) => {
    if (t.type === "import") return msg("action-remove-import");
    if (t.type === "selection") return msg("action-delete-selected", { count: t.count, noun: oneOf(t.noun) });
    if (t.type === "prefixSelection") return msg("action-delete-selected-prefixes", { count: t.count });
    return msg("action-delete");
  },
  shown: (t) => {
    if (t.type === "row") return t.info.canDelete;
    if (t.type === "import") return t.editable;
    if (t.type === "prefix") return t.editable && !t.builtIn;
    return true;
  },
  // Selected rows go all or none, by key as from the menu.
  enabled: (t) => {
    if (t.type === "selection" && t.editable < t.count) return SOME_READ_ONLY;
    if (t.type === "prefixSelection" && !t.editable) return msg("why-read-only-or-built-in");
    return true;
  },
  run: (t, c) => c.act(t.type === "selection" || t.type === "prefixSelection" ? { type: "deleteRows" } : { type: "delete", key: t.key }),
});

export const openOntology = onTargets(["import", "indirect", "pill"], {
  id: "ontology.open",
  name: msg("action-open-ontology"),
  group: msg("menu-navigate"),
  enabled: (t) => (t.doc !== null ? true : msg("why-not-loaded")),
  run: (t, c) => {
    if (t.doc !== null) c.act({ type: "open", target: { type: "doc", doc: t.doc } });
  },
});

export const openCatalog = onTargets(["import", "catalog"], {
  id: "catalog.open",
  name: msg("action-open-catalog"),
  group: msg("menu-navigate"),
  title: (t) => (t.type === "import" ? msg("action-open-resolving-catalog") : msg("action-open-catalog")),
  shown: (t) => t.type === "catalog" || t.catalog !== null,
  run: (t, c) => {
    const path = t.type === "import" ? t.catalog : t.path;
    if (path !== null) c.act({ type: "openFile", path });
  },
});

export const openInBrowser = onTargets(["import", "iri"], {
  id: "iri.openInBrowser",
  name: msg("action-open-in-browser"),
  group: msg("menu-navigate"),
  enabled: (t) => (t.type === "import" || t.value !== null ? true : NO_IRI[t.which]),
  run: (t, c) => {
    const href = t.type === "import" ? t.iri : t.value;
    if (href !== null) c.act({ type: "browser", href });
  },
});

export const refresh = onTargets(["import"], {
  id: "import.refresh",
  name: msg("action-refresh"),
  group: msg("menu-editor"),
  shown: (t) => t.web && t.cached,
  run: (t, c) => c.act({ type: "refresh", key: t.key }),
});

export const importPaths = onTargets(["indirect"], {
  id: "import.showPaths",
  name: msg("action-import-paths"),
  group: msg("menu-navigate"),
  run: (t, c) => c.act({ type: "importPaths", key: t.key }),
});

/** Copies the IRI of an import, of an indirect import or of a reference. */
export const copyIri = onTargets(["import", "indirect", "reference"], {
  id: "iri.copy",
  name: msg("action-copy-iri"),
  icon: icons.copy,
  group: msg("menu-editor"),
  title: (t) => (t.type === "import" ? msg("action-copy-import-iri") : msg("action-copy-iri")),
  run: (t, c) => c.act(t.type === "reference" ? { type: "copyIri", target: t.target } : { type: "copy", text: t.iri }),
});

export const copyName = onTargets(["prefix"], {
  id: "prefix.copyName",
  name: msg("action-copy-name"),
  group: msg("menu-editor"),
  run: (t, c) => c.act({ type: "copy", text: `${t.name}:` }),
});

export const copyNamespace = onTargets(["prefix"], {
  id: "prefix.copyNamespace",
  name: msg("action-copy-namespace"),
  group: msg("menu-editor"),
  run: (t, c) => c.act({ type: "copy", text: t.namespace }),
});

export const pinIri = onTargets(["iri"], {
  id: "iri.pin",
  name: msg("action-pin-iri"),
  icon: icons.pin,
  group: msg("menu-view"),
  tip: msg("tip-pin-iri"),
  title: (t) => (t.pinned ? msg("action-unpin") : msg("action-pin")),
  shown: (t) => t.pinned !== null,
  run: (t, c) => c.act({ type: "pin", on: !t.pinned }),
});

export const openReference = onTargets(["reference"], {
  id: "reference.open",
  name: msg("action-open"),
  group: msg("menu-navigate"),
  run: (t, c) => c.act({ type: "open", target: t.target }),
});

export const copyShortName = onTargets(["reference"], {
  id: "reference.copyShortName",
  name: msg("action-copy-short-name"),
  group: msg("menu-editor"),
  run: (t, c) => c.act({ type: "copy", text: t.name }),
});

export const makeCurrent = onTargets(["pill"], {
  id: "ontology.makeCurrent",
  name: msg("action-make-current"),
  group: msg("menu-editor"),
  enabled: (t) => (t.current ? msg("why-current-already") : true),
  run: (t, c) => c.act({ type: "makeCurrent", doc: t.doc }),
});

export const addToSection = onTargets(["title"], {
  id: "section.add",
  name: msg("action-add"),
  group: msg("menu-editor"),
  title: (t) => msg("action-add-something", { what: t.add ?? "" }),
  shown: (t) => t.add !== null,
  run: (t, c) => c.act({ type: "add", id: t.addId ?? t.id }),
});

export const fold = onTargets(["title"], {
  id: "section.fold",
  name: msg("action-fold"),
  group: msg("menu-view"),
  title: (t) => (t.open ? msg("action-collapse") : msg("action-expand")),
  shown: (t) => t.foldable !== false,
  run: (t, c) => c.act({ type: "fold", id: t.id, open: !t.open }),
});

/** The context of the menu (or a key) of `target` in the view of the tab `on`, whose `act` does what it asks. */
export function viewMenuContext(ws: Workspace, on: Tab | undefined, target: MenuTarget, act: (action: MenuAction) => void): ViewMenuContext {
  const shown =
    target.type === "path" || target.type === "catalog"
      ? { path: target.path, doc: target.type === "path" ? target.doc : null, relative: target.relative }
      : null;
  return {
    ws,
    on,
    target,
    act,
    file: shown,
    entity: null,
    moving: movingOf(target, act),
    below: belowOf(target),
    openRight: target.type === "reference" ? () => act({ type: "openRight", target: target.target }) : null,
  };
}

/** The entity of `target` below which New Subclass (or Subproperty) makes one: a reference, the IRI of an entity
 *  view. */
function belowOf(target: MenuTarget): Below | null {
  if (target.type === "iri" && target.entity && target.value !== null) return { iri: target.value, kind: target.entity.kind, name: target.entity.name };
  if (target.type === "reference" && target.kind && target.iri) return { iri: target.iri, kind: target.kind, name: target.name };
  return null;
}

/** The rows of `target` a move to another ontology takes: the selected ones, or the row itself. */
function movingOf(target: MenuTarget, act: (action: MenuAction) => void): Moving {
  if (target.type === "selection") {
    return {
      count: target.count,
      noun: target.noun,
      blocked: target.editable < target.count ? SOME_READ_ONLY : undefined,
      run: () => act({ type: "moveRows", keys: target.keys }),
    };
  }
  if (target.type === "row") {
    return { count: 1, noun: target.noun, shown: target.info.canMove, run: () => act({ type: "moveRows", keys: [target.key] }) };
  }
  return { count: 0, noun: "axiom", shown: false, run: () => {} };
}

/** A context menu of a view: the keys of a row and of the window show beside its entries. */
function menu(...items: LayoutItem<ViewMenuContext>[]): MenuLayout<ViewMenuContext> {
  return { keys: ["view", "app"], items };
}

/** The context menu of each kind of target. */
export const VIEW_MENUS: { [K in Kind]: MenuLayout<ViewMenuContext> } = {
  row: menu(edit, editName, annotate, valueType, "-", copy, copyValue, copyToCurrent, editActions.moveAxioms, "-", moveUp, moveDown, "-", remove),
  import: menu(openOntology, openCatalog, openInBrowser, refresh, "-", edit, copyIri, "-", moveUp, moveDown, "-", remove),
  indirect: menu(openOntology, importPaths, "-", copyIri),
  prefix: menu(edit, editName, "-", copyName, copyNamespace, "-", moveUp, moveDown, "-", remove),
  iri: menu(copy, edit, pinIri, "-", openInBrowser, "-", trees.newBelow),
  path: menu(tab.selectInProject, files.reveal, "-", tab.copyPath, tab.copyRelativePath),
  catalog: menu(openCatalog, tab.selectInProject, files.reveal),
  title: menu(addToSection, "-", fold, view.expandAll, view.collapseAll),
  reference: menu(openReference, trees.openToTheRight, "-", trees.newBelow, "-", copyIri, copyShortName),
  pill: menu(openOntology, makeCurrent),
  selection: menu(valueType, "-", copy, copyToCurrent, editActions.moveAxioms, "-", remove),
  prefixSelection: menu(copy, remove),
  empty: menu(view.expandAll, view.collapseAll, "-", tab.wideTables),
};

/** The actions on a target of a view whose keys work on its focused row. */
export const VIEW_KEY_ACTIONS: readonly Action<ViewMenuContext>[] = [edit, copy, moveUp, moveDown, remove];

/** The entries of the menu of the target of `ctx`. */
export function targetEntries(ctx: ViewMenuContext): MenuEntry[] {
  return entries(VIEW_MENUS[ctx.target.type], ctx);
}
