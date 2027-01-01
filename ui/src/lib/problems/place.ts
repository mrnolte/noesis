// Model-place labels; locations without a model anchor retain their file and line.

import type { Diagnostic, Location } from "../api/bindings";
import { around, GAP, msg, segments, type Segment } from "../i18n/i18n.svelte";
import { nameOf } from "../names.svelte";
import { fileName } from "../paths";

/** The place of `at` in the model as a text with references; `file:line` for a place without a model target. */
export function placeOf(at: Location): Segment[] {
  const anchor = at.anchor;
  if (anchor === null) {
    return [{ type: "Text", value: at.line === null ? fileName(at.file) : `${fileName(at.file)}:${at.line}` }];
  }
  switch (anchor.type) {
    case "Prefix":
      return segments(msg("problem-place-prefix", { name: { type: "Code", value: `${anchor.name}:` } }));
    case "Header":
      return segments(anchor.field === "OntologyIri" ? msg("ontology-iri") : msg("version-iri"));
    case "Entity":
      return [{ type: "Entity", value: anchor.iri }];
    case "Document":
      return segments(msg("kind-ontology"));
    case "Row":
      // A row of an entity's view: that entity; a row of the ontology view (annotation, import, general axiom).
      return at.view?.type === "Entity" ? [{ type: "Entity", value: at.view.iri }] : segments(msg("kind-ontology"));
  }
}

/** Related places not already listed as occurrences of the problem. */
export function relatedPlaces(d: Diagnostic): Location[] {
  const key = (at: Location) => JSON.stringify([at.file, at.doc, at.range ? [at.range.start, at.range.end] : [at.line, at.column, at.anchor]]);
  const seen = new Set(d.locations.map(key));
  return d.related.filter((at) => {
    const id = key(at);
    if (seen.has(id)) return false;
    seen.add(id);
    return true;
  });
}

/** A file and line distinguish related statements even when both belong to the document as a whole. */
export function relatedLabel(at: Location): string {
  if (at.line !== null) return fileName(at.file) + ":" + at.line;
  return placeOf(at).map((part) => (part.type === "Entity" ? nameOf(part.value) : part.value)).join("");
}

/** What tells each problem of `list` from another one that reads alike (same rule, message and place), to put after its
 *  place: the line, with the column where they share it and with the file where they lie in several. By the id of the
 *  problem. */
export function linesOfAlike(list: Diagnostic[]): Map<string, string> {
  const alike = new Map<string, { id: string; at: Location }[]>();
  for (const d of list) {
    const at = d.locations[0];
    if (!at?.anchor || at.line === null) continue;
    const key = JSON.stringify([d.rule, d.message, placeOf(at)]);
    const others = alike.get(key);
    if (others) others.push({ id: d.id, at });
    else alike.set(key, [{ id: d.id, at }]);
  }
  const out = new Map<string, string>();
  for (const same of alike.values()) {
    if (same.length < 2) continue;
    const lineOf = (at: Location) => `${at.file}:${at.line}`;
    const onLine = new Map<string, number>();
    for (const { at } of same) onLine.set(lineOf(at), (onLine.get(lineOf(at)) ?? 0) + 1);
    const files = new Set(same.map(({ at }) => at.file)).size;
    for (const { id, at } of same) {
      const column = at.column !== null && (onLine.get(lineOf(at)) ?? 0) > 1 ? `:${at.column}` : "";
      out.set(id, `${files > 1 ? ` · ${fileName(at.file)}` : ""}:${at.line}${column}`);
    }
  }
  return out;
}

/** The places of a problem after the first, each target of a file once: the text marks every place, the list would only
 *  repeat the same words. */
export function furtherPlaces(locations: Location[]): Location[] {
  const key = (at: Location) => JSON.stringify([at.file, placeOf(at)]);
  const seen = new Set(locations.slice(0, 1).map(key));
  return locations.slice(1).filter((at) => {
    const id = key(at);
    if (seen.has(id)) return false;
    seen.add(id);
    return true;
  });
}

/** „also at“ a further place: its place, with the file when it lies in another one than the main place. */
export function alsoAt(at: Location, main: Location | undefined): Segment[] {
  const elsewhere = at.anchor !== null && main !== undefined && main.file !== at.file;
  const words = elsewhere ? around("place-also-in", { place: GAP, file: fileName(at.file) }) : around("place-also", { place: GAP });
  const [before, after] = words.map((value): Segment => ({ type: "Text", value }));
  return [before, ...placeOf(at), after].filter((piece) => piece.value !== "");
}
