// Places in the model instead of lines.

import { describe, expect, it } from "vitest";
import type { Anchor, Diagnostic, Location, ViewRef } from "../api/bindings";
import { foreign } from "../i18n/i18n.svelte";
import { alsoAt, furtherPlaces, linesOfAlike, placeOf } from "./place";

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

  it("further_places_name_each_target_of_a_file_once", () => {
    const entity = (iri: string, file?: string, line = 12) => at({ type: "Entity", doc: 1, iri }, null, file, line);
    const a = entity("http://e/A");
    const b = entity("http://e/B");
    const elsewhere = entity("http://e/A", "/p/b.ttl");
    // The place of the problem itself again, a second one twice, the same one in another file.
    expect(furtherPlaces([a, entity("http://e/A", undefined, 13), b, entity("http://e/B", undefined, 14), elsewhere])).toEqual([b, elsewhere]);
    // Lines of a text without a target in the model stay apart.
    const lines = [at(null, null, "/p/c.xml", 1), at(null, null, "/p/c.xml", 2)];
    expect(furtherPlaces(lines)).toEqual([lines[1]]);
    expect(furtherPlaces([])).toEqual([]);
  });

  it("problems_that_read_alike_name_their_lines", () => {
    const of = (id: string, text: string, place: Location): Diagnostic => ({
      id, rule: "r", severity: "Warning", locations: [place], message: foreign(text), detail: null, related: [], fixes: [], suppressible: true,
    });
    const entity = (line: number | null, column = 3): Location => ({ ...at({ type: "Entity", doc: 1, iri: "http://e/A" }, null, "/p/a.owl", line), column });
    expect([...linesOfAlike([of("a", "same", entity(176)), of("b", "same", entity(182)), of("c", "other", entity(190))])]).toEqual([["a", ":176"], ["b", ":182"]]);
    // On one line the column tells them apart.
    expect([...linesOfAlike([of("a", "same", entity(1, 5)), of("b", "same", entity(1, 9)), of("c", "same", entity(2))])]).toEqual([["a", ":1:5"], ["b", ":1:9"], ["c", ":2"]]);
    // In several files a line alone would not say which.
    const other = { ...entity(12), file: "/p/b.owl" };
    expect([...linesOfAlike([of("a", "same", entity(12)), of("b", "same", other)])]).toEqual([["a", " · a.owl:12"], ["b", " · b.owl:12"]]);
    // Without a line there is nothing to add; a place without a target shows its line anyway.
    expect(linesOfAlike([of("a", "same", entity(null)), of("b", "same", entity(null))]).size).toBe(0);
    expect(linesOfAlike([of("a", "same", at(null)), of("b", "same", at(null))]).size).toBe(0);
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
