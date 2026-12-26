// The names of languages.

import { language } from "./i18n.svelte";

/** The name of the language `tag` in the language of the page (the English name of `de` is German), `""` if the tag names none. */
export function languageName(tag: string): string {
  try {
    const name = new Intl.DisplayNames([language()], { type: "language" }).of(tag) ?? "";
    return name.toLowerCase() === tag.toLowerCase() ? "" : name;
  } catch {
    return "";
  }
}
