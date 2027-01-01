// The entries of list and table options in words.

import type { NameLangDto, NameSourceDto, SettingValueDto } from "../api/bindings";
import { t } from "../i18n/i18n.svelte";

/** The languages of `lang`. */
export function langText(lang: NameLangDto): string {
  switch (lang.type) {
    case "Untagged":
      return t("names-untagged");
    case "Project":
      return t("names-project");
    case "Interface":
      return t("names-interface");
    case "System":
      return t("names-system");
    case "Any":
      return t("names-any");
    case "Tag":
      return lang.value;
  }
}

/** The source `source`, with its languages if `whole`. */
export function sourceText(source: NameSourceDto, whole = true): string {
  const annotation = (property: string, lang: NameLangDto) => (whole ? `${property} (${langText(lang)})` : property);
  switch (source.type) {
    case "Label":
      return annotation("rdfs:label", source.value);
    case "PrefLabel":
      return annotation("skos:prefLabel", source.value);
    case "Property":
      return annotation(source.value.iri.trim() || t("names-property"), source.value.lang);
    case "Fragment":
      return t("names-fragment");
    case "Prefixed":
      return t("names-prefixed");
    case "Iri":
      return t("names-iri");
    case "Unread":
      return source.value;
  }
}

/** The value of a list or table with its entries one after the other; `null` for another value. */
export function entriesText(value: SettingValueDto): string | null {
  const joined = (entries: string[]) => (entries.length === 0 ? t("settings-empty") : entries.join(", "));
  switch (value.type) {
    case "List":
      return joined(value.value);
    case "Names":
      return joined(value.value.map((source) => sourceText(source)));
    case "Map":
      return joined(value.value.map(([name, of]) => `${name}: ${of}`));
    default:
      return null;
  }
}
