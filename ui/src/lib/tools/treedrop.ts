// Pure hierarchy-drop eligibility and labels. EntitiesTool resolves the hovered row and calls the core's reparent
// command, which validates descendants, declarations and editable axioms.

import type { EntityKindDto } from "../api/bindings";
import { belowLabel } from "../kinds";

/** An entity being dragged, with the parent it is shown under (`null`: the top level). */
export interface DraggedEntity {
  iri: string;
  kind: EntityKindDto;
  from: string | null;
}

/** What the pointer is over in the tree: an entity, the row of a kind, or the empty space of a tree of one kind. */
export type TreeOver = { type: "entity"; iri: string; kind: EntityKindDto; name: string } | { type: "top"; kind: EntityKindDto };

/** Where the entities would go: below `to`, or to the top level (`null`). */
export interface TreeDrop {
  to: string | null;
  copy: boolean;
  label: string;
}

/** Where `dragged` would go over `over`; `null` where they cannot go (another kind, a kind without hierarchy, one of
 *  themselves, nowhere new). With `copy` the parent is added, the old one stays. */
export function treeDrop(dragged: DraggedEntity[], over: TreeOver | null, copy: boolean): TreeDrop | null {
  if (over === null || dragged.length === 0) return null;
  const kind = dragged[0].kind;
  if (belowLabel(kind) === null || dragged.some((d) => d.kind !== kind) || over.kind !== kind) return null;
  if (over.type === "top") {
    if (copy || dragged.every((d) => d.from === null)) return null;
    return { to: null, copy: false, label: "Move to Top Level" };
  }
  if (dragged.some((d) => d.iri === over.iri)) return null;
  if (!copy && dragged.every((d) => d.from === over.iri)) return null;
  return { to: over.iri, copy, label: `${copy ? "Add" : "Move"} under ${over.name}` };
}
