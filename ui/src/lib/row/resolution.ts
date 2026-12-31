// How an ontology came into the project, in words: one sentence for the ontology
// view below its IRI, the popups of ontologies and imports, and the columns of the import tables. The core says how
// it resolved (`ImportSource`); this only words it.

import type { CachedCopy, ImportSource, ShownPath } from "../api/bindings";
import { ago } from "../time";
import { t } from "../i18n/i18n.svelte";

/** The column „Source“ of the imports, in one word. */
export function sourceName(source: ImportSource): string {
  switch (source.type) {
    case "Catalog":
      return t("import-from-catalog");
    case "ProjectFile":
      return t("import-from-project");
    case "File":
      return t("import-from-file");
    case "Web":
      return t("import-from-web");
    case "Unresolved":
      return t("import-unresolved");
    case "NotLoaded":
      return t("why-not-loaded");
  }
}

/** How old the copy of a web import is, and whether it may be out of date because its server did not say. */
export function age(copy: CachedCopy): string {
  const when = ago(copy.checked_ms);
  return copy.stale ? t("cached-stale", { when }) : when;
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
 * leads to it: a file of the project, read from `path`), `cached` the copy of a web import, `reason` why
 * it did not resolve.
 */
export function originOf(source: ImportSource | null, cached: CachedCopy | null, path: ShownPath | null, reason: string | null = null): Origin {
  const origin = (text: string, file: ShownPath | null, catalog: ShownPath | null = null): Origin => ({ text, catalog, file, reason: null });
  if (source === null) return origin(t("resolved-project"), path);
  switch (source.type) {
    case "Catalog":
      return origin(t("resolved-catalog"), source.file, source.catalog);
    case "ProjectFile":
      return origin(t("resolved-project-iri"), source.file);
    case "File":
      return origin(t("resolved-local"), source.file);
    case "Web":
      return origin(cached === null ? t("resolved-web") : t("resolved-web-cached", { when: age(cached) }), source.file);
    case "Unresolved":
      return { text: t("resolved-failed"), catalog: null, file: null, reason };
    case "NotLoaded":
      return { text: t("resolved-not-yet"), catalog: null, file: null, reason: t("resolved-later") };
  }
}
