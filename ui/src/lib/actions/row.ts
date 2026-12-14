// The actions of the context menus of a view and the keys of its focused row: what was right-clicked or has the
// focus is a target (`MenuTarget`), and the view does what the action asks (`MenuAction`).

import type { MenuEntry } from "../shell/menu";
import type { Tab, Workspace } from "../shell/workspace.svelte";
import { belowLabel } from "../tools/menus";
import { NOUNS, type MenuAction, type MenuTarget } from "../view/menus";
import { type Action, type Enabled, defineAction } from "./action";
import type { MoveContext, Moving, TabContext } from "./context";
import * as editActions from "./edit";
import * as files from "./file";
import { type LayoutItem, type MenuLayout, entries } from "./menus";
import * as tab from "./tab";
import type { ShowsContext } from "./tab";
import * as view from "./view";

/** A target of a view and the view that shows it. */
export interface ViewMenuContext<T extends MenuTarget = MenuTarget> extends TabContext, ShowsContext, MoveContext {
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
    name: string;
    group: string;
    keys?: readonly string[];
    tip?: string;
    title?: (t: Target<K>) => string;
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
    enabled: enabled && ((c) => (of(c) ? enabled(of(c) as Target<K>) : "Not Here")),
    run: (c) => {
      const t = of(c);
      if (t) run(t, c);
    },
  });
}

const READ_ONLY = "Read-Only";
const SOME_READ_ONLY = "Some Rows Are Read-Only";

export const edit = onTargets(["row", "import", "prefix", "iri"], {
  id: "row.edit",
  name: "Edit",
  group: "Editor",
  keys: ["Enter"],
  shown: (t) => t.type !== "iri" || t.which !== "IRI",
  enabled: (t) => {
    if (t.type === "row") return t.info.canEdit ? true : READ_ONLY;
    if (t.type === "prefix" && t.builtIn) return "Built-In: Predefined by the Format";
    return t.editable ? true : READ_ONLY;
  },
  run: (t, c) => {
    const part = t.type === "prefix" ? "value" : t.type === "iri" ? (t.which === "Version IRI" ? "version" : "value") : undefined;
    c.act({ type: "edit", key: t.key, part });
  },
});

export const annotate = onTargets(["row"], {
  id: "row.annotate",
  name: "Add Annotation",
  group: "Editor",
  shown: (t) => t.info.canAnnotate,
  run: (t, c) => c.act({ type: "annotate", key: t.key }),
});

export const valueType = onTargets(["row"], {
  id: "row.valueType",
  name: "Change Value Type…",
  group: "Editor",
  shown: (t) => t.info.value !== null,
  enabled: (t) => (t.info.canChangeType ? true : READ_ONLY),
  run: (t, c) => c.act({ type: "valueType", key: t.key }),
});

/** The text Copy (Ctrl+C) copies from `t`, `null` where there is none, and what the entry is called there. */
function copied(t: Target<"row" | "iri" | "selection" | "prefixSelection">): { title: string; text: string | null } {
  switch (t.type) {
    case "row":
      return { title: "Copy", text: t.info.text };
    case "iri":
      return { title: "Copy", text: t.value };
    case "selection":
      return { title: `Copy Selected ${t.count} ${t.noun.many}`, text: t.text };
    case "prefixSelection":
      return { title: `Copy Selected ${t.count} Prefixes`, text: t.text };
  }
}

/** Copies the row, the IRI or the selected rows as text. */
export const copy = onTargets(["row", "iri", "selection", "prefixSelection"], {
  id: "row.copy",
  name: "Copy",
  group: "Editor",
  keys: ["Mod+C"],
  title: (t) => copied(t).title,
  enabled: (t) => (copied(t).text !== null ? true : `No ${t.type === "iri" ? t.which : "Text"}`),
  run: (t, c) => {
    const { text } = copied(t);
    if (text !== null) c.act({ type: "copy", text });
  },
});

export const copyValue = onTargets(["row"], {
  id: "row.copyValue",
  name: "Copy Value",
  group: "Editor",
  shown: (t) => t.info.value !== null,
  run: (t, c) => c.act({ type: "copy", text: t.info.value ?? "" }),
});

export const copyToCurrent = onTargets(["row", "selection"], {
  id: "row.copyToCurrent",
  name: "Copy to Current Ontology",
  group: "Editor",
  title: (t) => (t.type === "selection" ? `Copy Selected ${t.count} ${t.noun.many} to Current Ontology` : "Copy to Current Ontology"),
  shown: (t) => (t.type === "row" ? t.info.canCopyTo : t.count > t.editable),
  enabled: (t) => (t.type === "selection" && t.editable > 0 ? "Some Rows Are Editable" : true),
  run: (t, c) => c.act(t.type === "row" ? { type: "copyTo", key: t.key } : { type: "copyRows" }),
});

function moveRow(step: -1 | 1) {
  return onTargets(["row", "import", "prefix"], {
    id: step < 0 ? "row.moveUp" : "row.moveDown",
    name: step < 0 ? "Move Up" : "Move Down",
    group: "Editor",
    keys: [step < 0 ? "Alt+ArrowUp" : "Alt+ArrowDown"],
    shown: (t) => t.order !== null,
    enabled: (t) => {
      if (t.order && (step < 0 ? t.order.up : t.order.down)) return true;
      // An import stops only at the first or last place of the imports, which its reason does not say.
      return (t.type !== "import" ? t.order?.reason : null) ?? (step < 0 ? "Already at the Top" : "Already at the Bottom");
    },
    run: (t, c) => c.act({ type: "move", key: t.key, step }),
  });
}

export const moveUp = moveRow(-1);
export const moveDown = moveRow(1);

/** Deletes the row, the prefix, the import or the selected rows. */
export const remove = onTargets(["row", "import", "prefix", "selection", "prefixSelection"], {
  id: "row.delete",
  name: "Delete",
  group: "Editor",
  keys: ["Delete"],
  title: (t) => {
    if (t.type === "import") return "Remove Import";
    if (t.type === "selection") return `Delete Selected ${t.count} ${t.noun.many}`;
    if (t.type === "prefixSelection") return `Delete Selected ${t.count} Prefixes`;
    return "Delete";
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
    if (t.type === "prefixSelection" && !t.editable) return "Read-Only or Built-In";
    return true;
  },
  run: (t, c) => c.act(t.type === "selection" || t.type === "prefixSelection" ? { type: "deleteRows" } : { type: "delete", key: t.key }),
});

export const openOntology = onTargets(["import", "indirect", "pill"], {
  id: "ontology.open",
  name: "Open Ontology",
  group: "Navigate",
  enabled: (t) => (t.doc !== null ? true : "Not Loaded"),
  run: (t, c) => {
    if (t.doc !== null) c.act({ type: "open", target: { type: "doc", doc: t.doc } });
  },
});

export const openCatalog = onTargets(["import", "catalog"], {
  id: "catalog.open",
  name: "Open Catalog",
  group: "Navigate",
  title: (t) => (t.type === "import" ? "Open Resolving Catalog" : "Open Catalog"),
  shown: (t) => t.type === "catalog" || t.catalog !== null,
  run: (t, c) => {
    const path = t.type === "import" ? t.catalog : t.path;
    if (path !== null) c.act({ type: "openFile", path });
  },
});

export const openInBrowser = onTargets(["import", "iri"], {
  id: "iri.openInBrowser",
  name: "Open in Browser",
  group: "Navigate",
  enabled: (t) => (t.type === "import" || t.value !== null ? true : `No ${t.which}`),
  run: (t, c) => {
    const href = t.type === "import" ? t.iri : t.value;
    if (href !== null) c.act({ type: "browser", href });
  },
});

export const refresh = onTargets(["import"], {
  id: "import.refresh",
  name: "Refresh",
  group: "Editor",
  shown: (t) => t.web && t.cached,
  run: (t, c) => c.act({ type: "refresh", key: t.key }),
});

export const importPaths = onTargets(["indirect"], {
  id: "import.showPaths",
  name: "Show Import Paths",
  group: "Navigate",
  run: (t, c) => c.act({ type: "importPaths", key: t.key }),
});

/** Copies the IRI of an import, of an indirect import or of a reference. */
export const copyIri = onTargets(["import", "indirect", "reference"], {
  id: "iri.copy",
  name: "Copy IRI",
  group: "Editor",
  title: (t) => (t.type === "import" ? "Copy Import IRI" : "Copy IRI"),
  run: (t, c) => c.act(t.type === "reference" ? { type: "copyIri", target: t.target } : { type: "copy", text: t.iri }),
});

export const copyName = onTargets(["prefix"], {
  id: "prefix.copyName",
  name: "Copy Name",
  group: "Editor",
  run: (t, c) => c.act({ type: "copy", text: `${t.name}:` }),
});

export const copyNamespace = onTargets(["prefix"], {
  id: "prefix.copyNamespace",
  name: "Copy Namespace",
  group: "Editor",
  run: (t, c) => c.act({ type: "copy", text: t.namespace }),
});

export const pinIri = onTargets(["iri"], {
  id: "iri.pin",
  name: "Pin / Unpin",
  group: "View",
  tip: "Keep the IRI Line at the Top",
  title: (t) => (t.pinned ? "Unpin" : "Pin"),
  shown: (t) => t.pinned !== null,
  run: (t, c) => c.act({ type: "pin", on: !t.pinned }),
});

/** The entity below which New Subclass (or Subproperty) makes one, and the title of the entry. */
function below(t: Target<"iri" | "reference">) {
  const kind = t.type === "iri" ? t.entity?.kind : t.kind;
  const iri = t.type === "iri" ? t.value : t.iri;
  const title = kind ? belowLabel(kind) : null;
  if (!kind || iri === null || title === null) return null;
  return { iri, kind, name: t.type === "iri" ? (t.entity?.name ?? iri) : t.name, title };
}

export const newBelow = onTargets(["iri", "reference"], {
  id: "entity.newBelow",
  name: "New Subclass or Subproperty…",
  group: "File",
  title: (t) => below(t)?.title ?? "",
  shown: (t) => below(t) !== null,
  run: (t, c) => {
    const b = below(t);
    if (b) c.act({ type: "newBelow", iri: b.iri, kind: b.kind, name: b.name });
  },
});

export const openReference = onTargets(["reference"], {
  id: "reference.open",
  name: "Open",
  group: "Navigate",
  run: (t, c) => c.act({ type: "open", target: t.target }),
});

export const openToTheRight = onTargets(["reference"], {
  id: "reference.openRight",
  name: "Open to the Right",
  group: "Navigate",
  run: (t, c) => c.act({ type: "openRight", target: t.target }),
});

export const copyShortName = onTargets(["reference"], {
  id: "reference.copyShortName",
  name: "Copy Short Name",
  group: "Editor",
  run: (t, c) => c.act({ type: "copy", text: t.name }),
});

export const makeCurrent = onTargets(["pill"], {
  id: "ontology.makeCurrent",
  name: "Make Current Ontology",
  group: "Editor",
  enabled: (t) => (t.current ? "It Is the Current Ontology" : true),
  run: (t, c) => c.act({ type: "makeCurrent", doc: t.doc }),
});

export const addToSection = onTargets(["title"], {
  id: "section.add",
  name: "Add",
  group: "Editor",
  title: (t) => `Add ${t.add ?? ""}`,
  shown: (t) => t.add !== null,
  run: (t, c) => c.act({ type: "add", id: t.addId ?? t.id }),
});

export const fold = onTargets(["title"], {
  id: "section.fold",
  name: "Expand / Collapse",
  group: "View",
  title: (t) => (t.open ? "Collapse" : "Expand"),
  shown: (t) => t.foldable !== false,
  run: (t, c) => c.act({ type: "fold", id: t.id, open: !t.open }),
});

/** The context of the menu (or a key) of `target` in the view of the tab `on`, whose `act` does what it asks. */
export function viewMenuContext(ws: Workspace, on: Tab | undefined, target: MenuTarget, act: (action: MenuAction) => void): ViewMenuContext {
  const shown =
    target.type === "path" || target.type === "catalog"
      ? { path: target.path, doc: target.type === "path" ? target.doc : null, relative: target.relative }
      : null;
  return { ws, on, target, act, file: shown, entity: null, moving: movingOf(target, act) };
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
  return { count: 0, noun: NOUNS.axiom, shown: false, run: () => {} };
}

/** A context menu of a view: the keys of a row and of the window show beside its entries. */
function menu(...items: LayoutItem<ViewMenuContext>[]): MenuLayout<ViewMenuContext> {
  return { keys: ["view", "app"], items };
}

/** The context menu of each kind of target. */
export const VIEW_MENUS: { [K in Kind]: MenuLayout<ViewMenuContext> } = {
  row: menu(edit, annotate, valueType, "-", copy, copyValue, copyToCurrent, editActions.moveAxioms, "-", moveUp, moveDown, "-", remove),
  import: menu(openOntology, openCatalog, openInBrowser, refresh, "-", edit, copyIri, "-", moveUp, moveDown, "-", remove),
  indirect: menu(openOntology, importPaths, "-", copyIri),
  prefix: menu(edit, "-", copyName, copyNamespace, "-", moveUp, moveDown, "-", remove),
  iri: menu(copy, edit, pinIri, "-", openInBrowser, "-", newBelow),
  path: menu(tab.selectInProject, files.reveal, "-", tab.copyPath, tab.copyRelativePath),
  catalog: menu(openCatalog, tab.selectInProject, files.reveal),
  title: menu(addToSection, "-", fold, view.expandAll, view.collapseAll),
  reference: menu(openReference, openToTheRight, "-", newBelow, "-", copyIri, copyShortName),
  pill: menu(openOntology, makeCurrent),
  selection: menu(copy, copyToCurrent, editActions.moveAxioms, "-", remove),
  prefixSelection: menu(copy, remove),
  empty: menu(view.expandAll, view.collapseAll, "-", tab.wideTables),
};

/** The actions on a target of a view whose keys work on its focused row. */
export const VIEW_KEY_ACTIONS: readonly Action<ViewMenuContext>[] = [edit, copy, moveUp, moveDown, remove];

/** The entries of the menu of the target of `ctx`. */
export function targetEntries(ctx: ViewMenuContext): MenuEntry[] {
  return entries(VIEW_MENUS[ctx.target.type], ctx);
}
