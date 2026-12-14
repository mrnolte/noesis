// The context menus of the views: what was right-clicked, as a target, and what an entry asks the view to do. The
// entries themselves come from the actions (`actions/row.ts`).

import type { EntityKindDto } from "../api/bindings";
import type { HoverTarget } from "../popup/hover.svelte";

/** What a statement row offers (its buttons and fields). */
export interface RowInfo {
  canEdit: boolean;
  canAnnotate: boolean;
  canDelete: boolean;
  /** A read-only row copies into the current ontology. */
  canCopyTo: boolean;
  /** A row of an axiom of an editable document moves to another ontology. */
  canMove: boolean;
  /** Its text as the row shows it. */
  text: string;
  /** For an annotation: its value as text. */
  value: string | null;
  /** For an annotation: whether its value type can change. */
  canChangeType: boolean;
}

/** Whether a row can move up or down in its group; `reason` says why not. */
export interface Order {
  up: boolean;
  down: boolean;
  reason: string | null;
}

/** What rows of statements are called, for one and for more. */
export interface RowNoun {
  one: string;
  many: string;
}

/** The nouns of rows: axioms, annotations, general class axioms. */
export const NOUNS = {
  axiom: { one: "Axiom", many: "Axioms" },
  annotation: { one: "Annotation", many: "Annotations" },
  gca: { one: "GCA", many: "GCAs" },
} as const satisfies Record<string, RowNoun>;

/** Whether a row is a general class axiom, and whether it is an annotation. */
export interface RowKind {
  gca: boolean;
  annotation: boolean;
}

/** What rows of the kinds `rows` are called together: GCAs where all are general class axioms, annotations where all
 *  are annotations, else axioms. */
export function nounOf(rows: RowKind[]): RowNoun {
  if (rows.length > 0 && rows.every((r) => r.gca)) return NOUNS.gca;
  if (rows.length > 0 && rows.every((r) => r.annotation)) return NOUNS.annotation;
  return NOUNS.axiom;
}

/** What a row of the kind `row` is called. */
export function rowNoun(row: RowKind): RowNoun {
  return nounOf([row]);
}

export type MenuTarget =
  | { type: "row"; key: string; info: RowInfo; order: Order | null; noun: RowNoun }
  | {
      type: "import";
      key: string;
      iri: string;
      doc: number | null;
      catalog: string | null;
      web: boolean;
      cached: boolean;
      editable: boolean;
      order: Order | null;
    }
  | { type: "indirect"; key: string; iri: string; doc: number | null; importDoc: number }
  | { type: "prefix"; key: string; name: string; namespace: string; editable: boolean; builtIn: boolean; order: Order | null }
  /** The IRI line of an ontology (its two IRIs) or of an entity (`IRI`, not editable here). */
  | {
      type: "iri";
      key: string;
      which: "Ontology IRI" | "Version IRI" | "IRI";
      value: string | null;
      editable: boolean;
      pinned: boolean | null;
      /** The entity of an entity view's IRI line: „New Subclass…“ there. */
      entity?: { kind: EntityKindDto; name: string } | null;
    }
  | { type: "path"; path: string; relative: string | null; doc: number | null }
  | { type: "catalog"; path: string; relative: string | null }
  | { type: "title"; id: string; open: boolean; add: string | null; addId?: string; foldable?: boolean }
  | { type: "reference"; target: HoverTarget; iri: string | null; name: string; kind?: EntityKindDto | null }
  | { type: "pill"; doc: number; current: boolean }
  /** Several selected rows: `editable` of them in editable documents. */
  | { type: "selection"; keys: string[]; count: number; editable: number; text: string; noun: RowNoun }
  | { type: "prefixSelection"; count: number; editable: boolean; text: string }
  | { type: "empty" };

export type MenuAction =
  | { type: "edit"; key: string; part?: "name" | "value" | "version" }
  | { type: "annotate"; key: string }
  | { type: "valueType"; key: string }
  | { type: "copyTo"; key: string }
  | { type: "delete"; key: string }
  | { type: "move"; key: string; step: -1 | 1 }
  | { type: "copy"; text: string }
  | { type: "copyIri"; target: HoverTarget }
  | { type: "open"; target: HoverTarget }
  | { type: "openRight"; target: HoverTarget }
  | { type: "openFile"; path: string }
  | { type: "browser"; href: string }
  | { type: "refresh"; key: string }
  | { type: "importPaths"; key: string }
  | { type: "pin"; on: boolean }
  | { type: "add"; id: string }
  | { type: "fold"; id: string; open: boolean }
  | { type: "makeCurrent"; doc: number }
  | { type: "deleteRows" }
  | { type: "copyRows" }
  | { type: "moveRows"; keys: string[] }
  | { type: "newBelow"; iri: string; kind: EntityKindDto; name: string };
