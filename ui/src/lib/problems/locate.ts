// Locate an anchor and the section/group folds that hide it in an arranged view.

import type { Anchor } from "../api/bindings";
import { entryKey, nestedKey } from "../view/flatten";
import { rowsOf, type Arranged, type Entry } from "../view/model";

/** The item that shows an anchor, and what folds it away. */
interface Place {
  key: string;
  /** Rows that must be expanded to reach a nested annotation. */
  parents?: string[];
  /** The section to open, if the item lies in one. */
  section: string | null;
  /** The group to open. */
  group: string | null;
}

function holds(entry: Entry, anchor: Anchor): boolean {
  switch (anchor.type) {
    case "Row":
      return rowsOf(entry).some((r) => r.id.doc === anchor.axiom.doc && r.id.key === anchor.axiom.key);
    case "Prefix":
      return entry.type === "prefix" && entry.prefix.name === anchor.name;
    case "Header":
      return entry.type === "ids";
    case "Document":
      return entry.type === "ids";
    case "Entity":
      return false;
  }
}

/** The place of `anchor` in `view`: an entity's IRI line and the document as a whole are at the top; `null` if the
 *  view does not show it (a row filtered out, another view). */
export function locateInView(view: Arranged, anchor: Anchor, path?: number[] | null): Place | null {
  if (anchor.type === "Entity" || (anchor.type === "Document" && view.head.kind !== "Ontology")) {
    return { key: "head", section: null, group: null };
  }
  for (const section of view.sections) {
    for (const group of section.groups) {
      for (const entry of group.entries) {
        if (!holds(entry, anchor)) continue;
        const place: Place = { key: entryKey(entry), section: section.id, group: group.id };
        if (entry.type === "row" && path?.length) {
          let list = entry.row.annotations;
          place.parents = [];
          for (const index of path) {
            // By its place in the axiom: the list shows it where the settings put it.
            const annotation = list.find((one) => one.path.at(-1) === index);
            if (!annotation) break;
            place.parents.push(place.key);
            place.key = nestedKey(entry.row, annotation);
            list = annotation.annotations;
          }
        }
        return place;
      }
    }
  }
  return null;
}
