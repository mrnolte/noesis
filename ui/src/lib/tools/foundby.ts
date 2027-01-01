// By what a search found a row whose words do not have the text: the core looks in more than a row shows, entities are
// also found by their short form and their IRI.

import type { Diagnostic, LanguageItem, Location, Message } from "../api/bindings";
import { segments, worded } from "../i18n/i18n.svelte";
import { irisInMessage, nameOf, shortOf, shownText, writtenText } from "../names.svelte";
import { fileName } from "../paths";
import { alsoAt, furtherPlaces, placeOf } from "../problems/place";
import { foundIn } from "./hit";

type Pieces = ReturnType<typeof placeOf>;

/** The first of `hidden` with `query`, unless one of `shown` has it; `null` also without a text. */
function foundBy(query: string, shown: string[], hidden: () => Iterable<string>): string | null {
  if (foundIn(shown, query)) return null;
  for (const text of hidden()) if (foundIn([text], query)) return text;
  return null;
}

/** `pieces` with their entities as `name` says them. */
const said = (pieces: Pieces, name: (iri: string) => string) =>
  pieces.map(({ type, value }) => (type === "Entity" ? name(value) : type === "File" ? fileName(value) : value)).join("");

/** The entity of the place `at`. */
function* entitiesAt(at: Location | null): Generator<string> {
  if (at?.anchor?.type === "Entity") yield at.anchor.iri;
  if (at?.anchor?.type === "Row") {
    if (at.view?.type === "Entity") yield at.view.iri;
    if (at.anchor.iri !== null) yield at.anchor.iri;
  }
}

/** The forms of the entities `iris` that do not show, then `message` with them: a text can go beyond a name. */
function* written(iris: Iterable<string>, message: Message | null): Generator<string> {
  const all = [...new Set(iris)];
  const short = (iri: string) => shortOf(iri) ?? iri;
  yield* all.map(short);
  yield* all;
  if (message === null) return;
  const pieces = segments(message);
  yield said(pieces, short);
  yield said(pieces, (iri) => iri);
}

/** What the search for `query` found the problem `d` by, if neither its rows nor `others` beside them show it. */
export function problemFoundBy(query: string, d: Diagnostic, others: string[]): string | null {
  const [main] = d.locations;
  const places = main?.anchor ? [placeOf(main)] : [];
  for (const at of furtherPlaces(d.locations)) places.push(alsoAt(at, main));
  return foundBy(query, [segments(d.message), ...places].map((pieces) => said(pieces, nameOf)).concat(others), function* () {
    yield* written([...irisInMessage(d.message), ...d.locations.flatMap((at) => [...entitiesAt(at)])], d.message);
    yield d.rule;
    yield* d.locations.map((at) => fileName(at.file));
  });
}

/** As {@link problemFoundBy}, for an item of the Language window: an axiom is found as it is written too. */
export function itemFoundBy(query: string, { message, row, category, location }: LanguageItem): string | null {
  const shown = [message && said(segments(message), nameOf), row && shownText(row.tokens), category && worded(category)];
  return foundBy(query, shown.filter((text) => text !== null), function* () {
    if (row) {
      for (const token of row.tokens) if (token.type === "Entity" || token.type === "Iri") yield token.text;
      yield writtenText(row.tokens);
    }
    yield* written([...(message ? irisInMessage(message) : []), ...entitiesAt(location)], message);
  });
}
