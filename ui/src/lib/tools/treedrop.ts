// Pure hierarchy-drop eligibility and labels. EntitiesTool resolves the hovered row and calls the core's reparent
// command, which validates descendants, declarations and editable axioms.

import type { EntityKindDto } from "../api/bindings";
import { hasBelow } from "../kinds";
import { t } from "../i18n/i18n.svelte";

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
  if (!hasBelow(kind) || dragged.some((d) => d.kind !== kind) || over.kind !== kind) return null;
  if (over.type === "top") {
    if (copy || dragged.every((d) => d.from === null)) return null;
    return { to: null, copy: false, label: t("tree-top-level") };
  }
  if (dragged.some((d) => d.iri === over.iri)) return null;
  if (dragged.every((d) => d.from === over.iri)) return null;
  return { to: over.iri, copy, label: t(copy ? "tree-add-under" : "tree-move-under", { name: over.name }) };
}
