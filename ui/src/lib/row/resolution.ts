// How an ontology came into the project, in words: one sentence for the ontology
// view below its IRI, the popups of ontologies and imports, and the columns of the import tables. The core says how
// it resolved (`ImportSource`); this only words it.

import type { ImportSource, ShownPath } from "../api/bindings";
import { ago } from "../time";

/** The column „Source“ of the imports, in one word. */
export function sourceName(source: ImportSource): string {
  switch (source.type) {
    case "Catalog":
      return "Catalog";
    case "ProjectFile":
      return "Project";
    case "File":
      return "File";
    case "Web":
      return "Web";
    case "Unresolved":
      return "Unresolved";
    case "NotLoaded":
      return "Not Loaded";
  }
}

/** Where an ontology comes from: the sentence, the catalog it resolved through and the file it was read from (both
 *  open with Ctrl+click), or why it was not loaded. */
export interface Origin {
  text: string;
  catalog: ShownPath | null;
  file: ShownPath | null;
  reason: string | null;
}

/**
 * Where an ontology comes from: `source` is how an import resolved to it (`null` if no import
 * leads to it: a file of the project, read from `path`), `cachedMs` when a web import went into the cache, `reason` why
 * it did not resolve.
 */
export function originOf(source: ImportSource | null, cachedMs: number | null, path: ShownPath | null, reason: string | null = null): Origin {
  const origin = (text: string, file: ShownPath | null, catalog: ShownPath | null = null): Origin => ({ text, catalog, file, reason: null });
  if (source === null) return origin("Project File", path);
  switch (source.type) {
    case "Catalog":
      return origin("Resolved via Catalog", source.file, source.catalog);
    case "ProjectFile":
      return origin("Project File, Found by Its Ontology IRI", source.file);
    case "File":
      return origin("Local File, Given as file: IRI", source.file);
    case "Web":
      return origin(cachedMs === null ? "From the Web" : `From the Web, Cached ${ago(cachedMs)}`, source.file);
    case "Unresolved":
      return { text: "Could Not Be Loaded", catalog: null, file: null, reason };
    case "NotLoaded":
      return { text: "Not Loaded Yet", catalog: null, file: null, reason: "Added after opening; loads with the next reload" };
  }
}
