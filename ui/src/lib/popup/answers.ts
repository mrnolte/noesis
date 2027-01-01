// Shared context-popup answers of the newest revision, by target; planned entities override fetched answers.

import { createSubscriber } from "svelte/reactivity";
import {
  commands,
  type DocumentView,
  type EntityKindDto,
  type ImportPathsView,
  type NamespaceView,
  type ReferenceView,
  type TokenDto,
} from "../api/bindings";
import { call } from "../api/core";
import { irisInReference, withNames } from "../names.svelte";
import type { HoverTarget } from "./hover.svelte";
import { RevisionCache } from "./revisioned";

export type Answer =
  | { type: "entity"; view: ReferenceView }
  | { type: "doc"; view: DocumentView }
  | { type: "namespace"; view: NamespaceView }
  | { type: "import"; view: ImportPathsView }
  | { type: "planned"; entity: PlannedEntity }
  /** Only the problem area: an element with problems that is no reference. */
  | { type: "none" };

/** An entity „New Entity“ would make: its popup comes from the preview. */
interface PlannedEntity {
  iri: string;
  kind: EntityKindDto;
  name: string;
  /** The ontology it would go to, with its color class. */
  doc: { id: number; name: string } | null;
  axioms: TokenDto[][];
}

/** The entities being planned, by IRI; they answer before the core is asked. */
const planned = new Map<string, PlannedEntity>();

/** Shows `entity` for its IRI in popups while it is planned; `null` with the IRI forgets it. */
export function setPlanned(iri: string, entity: PlannedEntity | null) {
  if (entity === null) planned.delete(iri);
  else planned.set(iri, entity);
}

let cache = new RevisionCache<Answer>();

/** Forgets fetched answers, also those still coming, after cache metadata changes. */
export function invalidateAnswers() {
  cache.invalidate();
}

/** Tells the popups that show to ask anew. */
let askAnew = () => {};
const followOrder = createSubscriber((update) => {
  askAnew = update;
  return () => (askAnew = () => {});
});

/** The settings order rows in another way: every answer comes again, also in the popups that show. */
export function answersReordered() {
  invalidateAnswers();
  askAnew();
}

/** The document the popups are asked from: the current ontology; the entity popup then shows the import paths
 *  that lead to its declaration. Set by the window. */
let fromDoc: () => number | null = () => null;

export function setPopupFrom(from: () => number | null) {
  fromDoc = from;
}

function cacheKey(target: HoverTarget): string {
  switch (target.type) {
    case "entity":
      return `${fromDoc()}:${target.iri}`;
    case "doc":
      return `doc:${target.doc}`;
    case "import":
      return `import:${target.doc}:${target.iri}`;
    case "namespace":
      return `ns:${target.doc}:${target.namespace}`;
    case "problem":
      return "problem";
  }
}

function ask(target: HoverTarget): Promise<Answer> {
  switch (target.type) {
    case "entity":
      return withNames(call(commands.viewReference(target.iri, fromDoc())), irisInReference).then((view) => ({ type: "entity" as const, view }));
    case "doc":
      return withNames(call(commands.viewDocument(target.doc)), irisInReference).then((view) => ({ type: "doc" as const, view }));
    case "import":
      return call(commands.viewImportPaths(target.doc, target.iri)).then((view) => ({ type: "import" as const, view }));
    case "namespace":
      return call(commands.viewNamespace(target.doc, target.namespace)).then((view) => ({ type: "namespace" as const, view }));
    case "problem":
      return Promise.resolve({ type: "none" as const });
  }
}

/** The answer for `target` at `revision`, if it is known. An effect that asks runs again when the order changes. */
export function cachedAnswer(target: HoverTarget, revision: number): Answer | null {
  followOrder();
  if (target.type === "problem") return { type: "none" };
  const plan = target.type === "entity" ? planned.get(target.iri) : undefined;
  if (plan) return { type: "planned", entity: plan };
  return cache.get(cacheKey(target), revision) ?? null;
}

/** The answer for `target` at `revision`: kept, already coming, or asked now; asked once however many popups wait. */
export async function answerFor(target: HoverTarget, revision: number): Promise<Answer> {
  const plan = target.type === "entity" ? planned.get(target.iri) : undefined;
  if (plan) return { type: "planned", entity: plan };
  return cache.fetch(cacheKey(target), revision, () => ask(target));
}

/** Forgets every answer, also those still coming, and every planned entity: the project they belong to left the
 *  window (a new one may count its revisions alike). */
export function clearAnswers() {
  cache.invalidate();
  cache = new RevisionCache<Answer>();
  planned.clear();
}
