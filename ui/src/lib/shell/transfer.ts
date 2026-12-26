// Tabs transferred between windows of the same project keep session row keys, view state and unsaved text.

import type { ScreenPoint, TabTransfer, TabView, ToolTarget, UnsavedText } from "../api/bindings";
import { withIdentity } from "../view/flatten";
import type { FieldEdits } from "../view/fieldedits.svelte";
import type { Tab, TabKind, TabTarget } from "./workspace.svelte";

/** What `tab` shows, for another window; a text tab takes its `unsaved` text along. `edits`: the own changes of this
 *  window, by which only it knows the rows of annotations. */
export function transferOf(tab: Tab, edits: FieldEdits, unsaved: UnsavedText | null = null): TabTransfer {
  const known = (key: string) => withIdentity(key, (axiom, identity) => edits.markOf(axiom, identity));
  const view: TabView = {
    collapsed: [...tab.folding.collapsed],
    expanded: [...tab.folding.expanded].map(known),
    scroll_top: tab.scrollTop,
    focus: tab.focus === null ? null : known(tab.focus),
  };
  return { target: toolTargetOf(tab.target, tab.title, tab.kind), mode: tab.mode, unsaved, view };
}

/** A tab's target as the app passes it between windows. */
export function toolTargetOf(target: TabTarget, title = target.type === "entity" ? target.iri : "", kind: TabKind = "Class"): ToolTarget {
  if (target.type === "ontology") return { type: "Ontology", doc: target.doc };
  if (target.type === "file") return { type: "File", path: target.path };
  return { type: "Entity", iri: target.iri, name: title, kind: kind === "Ontology" || kind === "File" ? "Class" : kind };
}

/** The tab target of a target from another window, with title and kind for `openTab`. */
export function targetOf(t: ToolTarget): { target: TabTarget; title?: string; kind?: TabKind } {
  if (t.type === "Ontology") return { target: { type: "ontology", doc: t.doc } };
  if (t.type === "File") return { target: { type: "file", path: t.path } };
  return { target: { type: "entity", iri: t.iri }, title: t.name, kind: t.kind };
}

/** The tab a transfer opens: target, title and kind for `openTab`, its mode and the unsaved text of a text tab. */
export function tabOf(transfer: TabTransfer): {
  target: TabTarget;
  title?: string;
  kind?: TabKind;
  mode: "editor" | "source";
  unsaved: UnsavedText | null;
  view: TabView | null;
} {
  const mode = transfer.mode === "source" ? "source" : "editor";
  return { ...targetOf(transfer.target), mode, unsaved: transfer.unsaved, view: transfer.view ?? null };
}

/** A point on the screen in this window's coordinates (our windows have no frame of the system). */
export function fromScreen(at: ScreenPoint): { x: number; y: number } {
  return { x: at.x - window.screenX, y: at.y - window.screenY };
}
