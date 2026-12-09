// Places in the model instead of lines.

import { describe, expect, it } from "vitest";
import type { Anchor, Location, ViewRef } from "../api/bindings";
import { alsoAt, placeOf } from "./place";

const at = (anchor: Anchor | null, view: ViewRef | null = null, file = "/p/go.owl", line: number | null = 12): Location => ({
  file,
  line,
  column: 3,
  range: null,
  doc: 1,
  axiom: null,
  anchor,
  view,
});

describe("place", () => {
  it("problem_place_is_the_entity_of_its_view", () => {
    const row: Anchor = { type: "Row", axiom: { doc: 1, key: 4 }, iri: null, literal: "x" };
    expect(placeOf(at(row, { type: "Entity", iri: "http://e/A" }))).toEqual([{ type: "Entity", value: "http://e/A" }]);
    expect(placeOf(at({ type: "Entity", doc: 1, iri: "http://e/B" }))).toEqual([{ type: "Entity", value: "http://e/B" }]);
  });

  it("problem_place_of_ontology_parts", () => {
    expect(placeOf(at({ type: "Prefix", doc: 1, name: "ex" }))).toEqual([
      { type: "Text", value: "Prefix " },
      { type: "Code", value: "ex:" },
    ]);
    expect(placeOf(at({ type: "Header", doc: 1, field: "VersionIri" }))).toEqual([{ type: "Text", value: "Version IRI" }]);
    expect(placeOf(at({ type: "Document", doc: 1 }))).toEqual([{ type: "Text", value: "Ontology" }]);
    const row: Anchor = { type: "Row", axiom: { doc: 1, key: 4 }, iri: null, literal: null };
    expect(placeOf(at(row, { type: "Ontology", doc: 1 }))).toEqual([{ type: "Text", value: "Ontology" }]);
  });

  it("problem_without_model_place_keeps_its_line", () => {
    expect(placeOf(at(null, null, "C:\\p\\catalog-v001.xml", 7))).toEqual([{ type: "Text", value: "catalog-v001.xml:7" }]);
  });

  it("also_at_names_another_file", () => {
    const main = at({ type: "Document", doc: 1 });
    const other = at({ type: "Prefix", doc: 2, name: "ex" }, null, "/p/b.ttl");
    expect(alsoAt(other, main)).toEqual([
      { type: "Text", value: "also at " },
      { type: "Text", value: "Prefix " },
      { type: "Code", value: "ex:" },
      { type: "Text", value: " in b.ttl" },
    ]);
  });
});
