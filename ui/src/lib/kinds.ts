// The names and badge letters of the entity kinds: every menu, title and badge reads them here.

import type { EntityKindDto, Message } from "./api/bindings";
import { msg, oneOf, t } from "./i18n/i18n.svelte";

/** What the UI knows of one entity kind besides its names. */
interface KindInfo {
  /** The letter of its badge. */
  letter: string;
  /** Whether one can be made below another: a subclass, a subproperty. */
  below: boolean;
}

const KINDS: Record<EntityKindDto, KindInfo> = {
  Class: { letter: "C", below: true },
  ObjectProperty: { letter: "O", below: true },
  DataProperty: { letter: "D", below: true },
  AnnotationProperty: { letter: "A", below: true },
  NamedIndividual: { letter: "I", below: false },
  Datatype: { letter: "T", below: false },
};

/** The kinds in the order menus, dialogs and tool windows list them. */
export const KIND_ORDER: EntityKindDto[] = ["Class", "ObjectProperty", "DataProperty", "AnnotationProperty", "NamedIndividual", "Datatype"];

/** The name of a kind, or of an ontology: „Object Property“. */
export function kindLabel(kind: EntityKindDto | "Ontology"): string {
  return kind === "Ontology" ? t("kind-ontology") : t("kind-title", { kind: oneOf(kind) });
}

/** The name of several of `kind`, for groups and tool windows: „Object Properties“. */
export const pluralOf = (kind: EntityKindDto): Message => msg("kind-plural-title", { kind: oneOf(kind) });

/** Whether an entity of `kind` can be made below another one: a class or a property. */
export function hasBelow(kind: EntityKindDto): boolean {
  return KINDS[kind].below;
}

/** The letter of a kind badge; an ontology and a file draw an icon instead (`.kb-Ontology`, the file icon). */
export function badgeLetter(kind: EntityKindDto | "Ontology" | "Iri" | "File"): string {
  if (kind === "Ontology" || kind === "File") return "";
  if (kind === "Iri") return "#";
  return KINDS[kind].letter;
}
