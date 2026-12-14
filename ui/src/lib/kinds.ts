// The names and badge letters of the entity kinds: every menu, title and badge reads them here.

import type { EntityKindDto } from "./api/bindings";

/** How the UI names one entity kind. */
export interface KindNames {
  /** „Object Property“. */
  name: string;
  /** „Object Properties“: groups and tool windows. */
  plural: string;
  /** The letter of its badge. */
  letter: string;
  /** What is made below one: „Subclass“, „Subproperty“; `null` for kinds without a hierarchy of their own. */
  sub: "Subclass" | "Subproperty" | null;
}

export const KINDS: Record<EntityKindDto, KindNames> = {
  Class: { name: "Class", plural: "Classes", letter: "C", sub: "Subclass" },
  ObjectProperty: { name: "Object Property", plural: "Object Properties", letter: "O", sub: "Subproperty" },
  DataProperty: { name: "Data Property", plural: "Data Properties", letter: "D", sub: "Subproperty" },
  AnnotationProperty: { name: "Annotation Property", plural: "Annotation Properties", letter: "A", sub: "Subproperty" },
  NamedIndividual: { name: "Individual", plural: "Individuals", letter: "I", sub: null },
  Datatype: { name: "Datatype", plural: "Datatypes", letter: "T", sub: null },
};

/** The kinds in the order menus, dialogs and tool windows list them. */
export const KIND_ORDER: EntityKindDto[] = ["Class", "ObjectProperty", "DataProperty", "AnnotationProperty", "NamedIndividual", "Datatype"];

/** The name of a kind, or of an ontology. */
export function kindLabel(kind: EntityKindDto | "Ontology"): string {
  return kind === "Ontology" ? "Ontology" : KINDS[kind].name;
}

/** What is made below an entity of `kind`: „Subclass“, „Subproperty“; the kind's own name for one without a hierarchy. */
export function subName(kind: EntityKindDto): string {
  return KINDS[kind].sub ?? KINDS[kind].name;
}

/** "New Subclass…" for a class, "New Subproperty…" for a property; nothing for individuals and datatypes. */
export function belowLabel(kind: EntityKindDto): string | null {
  const sub = KINDS[kind].sub;
  return sub === null ? null : `New ${sub}…`;
}

/** The letter of a kind badge; an ontology and a file draw an icon instead (`.kb-Ontology`, the file icon). */
export function badgeLetter(kind: EntityKindDto | "Ontology" | "Iri" | "File"): string {
  if (kind === "Ontology" || kind === "File") return "";
  if (kind === "Iri") return "#";
  return KINDS[kind].letter;
}
