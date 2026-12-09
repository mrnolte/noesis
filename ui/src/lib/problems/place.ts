// Model-place labels; locations without a model anchor retain their file and line.

import type { Location, RichText } from "../api/bindings";

function base(path: string): string {
  return path.replace(/\\/g, "/").split("/").pop() ?? path;
}

/** The place of `at` in the model as a text with references; `file:line` for a place without a model target. */
export function placeOf(at: Location): RichText {
  const anchor = at.anchor;
  if (anchor === null) {
    return [{ type: "Text", value: at.line === null ? base(at.file) : `${base(at.file)}:${at.line}` }];
  }
  switch (anchor.type) {
    case "Prefix":
      return [{ type: "Text", value: "Prefix " }, { type: "Code", value: `${anchor.name}:` }];
    case "Header":
      return [{ type: "Text", value: anchor.field === "OntologyIri" ? "Ontology IRI" : "Version IRI" }];
    case "Entity":
      return [{ type: "Entity", value: anchor.iri }];
    case "Document":
      return [{ type: "Text", value: "Ontology" }];
    case "Row":
      // A row of an entity's view: that entity; a row of the ontology view (annotation, import, general axiom).
      return at.view?.type === "Entity" ? [{ type: "Entity", value: at.view.iri }] : [{ type: "Text", value: "Ontology" }];
  }
}

/** „also at“ a further place: its place, with the file when it lies in another one than the main place. */
export function alsoAt(at: Location, main: Location | undefined): RichText {
  const place = placeOf(at);
  if (at.anchor === null || main === undefined || main.file === at.file) return [{ type: "Text", value: "also at " }, ...place];
  return [{ type: "Text", value: "also at " }, ...place, { type: "Text", value: ` in ${base(at.file)}` }];
}
