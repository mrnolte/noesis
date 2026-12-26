// The words the app under test shows, for the selectors of flows and scenes: in the language it was started in, or the
// one a test switched it to.

import { FluentBundle, FluentResource } from "@fluent/bundle";
import { source } from "../../scripts/messages.mjs";
import type { Messages } from "../../src/lib/i18n/messages";

/** A language of the app's words. */
export type Language = "en" | "de";

function bundleOf(language: Language): FluentBundle {
  const bundle = new FluentBundle(language, { useIsolating: false });
  for (const file of ["core.ftl", "ui.ftl"]) bundle.addResource(new FluentResource(source(language, file)));
  return bundle;
}
const bundles: Record<Language, FluentBundle> = { en: bundleOf("en"), de: bundleOf("de") };

let current: Language = "en";

/** From now on the app speaks `language`. */
export function speaks(language: Language) {
  current = language;
}

/** The words of the message `id` as the app shows them. */
export function say(id: keyof Messages, args: Record<string, string | number> = {}): string {
  const pattern = bundles[current].getMessage(id)?.value;
  if (!pattern) throw new Error(`no words for ${id}`);
  const errors: Error[] = [];
  const text = bundles[current].formatPattern(pattern, args, errors);
  if (errors.length > 0) throw new Error(`${id}: ${errors.join(", ")}`);
  return text;
}
