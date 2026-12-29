import { describe, expect, it } from "vitest";
import type { Row, ViewProblem } from "../api/bindings";
import { allIds, classes, marksForRow } from "./anchors";

const id = { doc: 1, key: 7 };

function row(over: Partial<Row> = {}): Row {
  return {
    id,
    provenance: { doc: 1, editable: true, inferred: false, outside: false },
    tokens: [
      { type: "Entity", kind: "Class", iri: "http://e/A", text: ":A" },
      { type: "Keyword", text: "and" },
      { type: "Entity", kind: "Class", iri: "http://e/A", text: ":A" },
      { type: "Entity", kind: "Class", iri: "http://e/B", text: ":B" },
    ],
    stale: null,
    fields: [],
    annotation: null,
    annotations: [],
    owners: [],
    ...over,
  } as unknown as Row;
}

function problem(over: Partial<ViewProblem> & { anchor: ViewProblem["anchor"] }): ViewProblem {
  return { id: "p1", rule: "owl.undeclared-entity", severity: "Warning", value_type_path: null, counted: true, ...over };
}

describe("anchors", () => {
  it("marks_every_token_of_the_iri", () => {
    const marks = marksForRow(row(), [problem({ anchor: { type: "Row", axiom: id, iri: "http://e/A", literal: null } })]);
    expect([...marks.tokens.keys()]).toEqual([0, 2]);
    expect(marks.whole).toBeNull();
    expect(classes(marks.tokens.get(0))).toBe("sq-warning");
  });

  it("marks_literal_in_nested_annotation", () => {
    const nested = {
      path: [0],
      cell: { property: { type: "Entity", kind: "AnnotationProperty", iri: "http://e/p", text: ":p" }, value: { text: "No language", display: [] } },
      fields: [],
      annotations: [],
    };
    const r = row({ tokens: [], annotations: [nested] as unknown as Row["annotations"] });
    const marks = marksForRow(r, [problem({ anchor: { type: "Row", axiom: id, iri: null, literal: "No language" } })]);
    expect(marks.literals.get("No language")?.cls).toBe("sq-warning");
    expect(marks.whole).toBeNull();
  });

  it("whole_row_without_token", () => {
    const marks = marksForRow(row(), [
      problem({ anchor: { type: "Row", axiom: id, iri: null, literal: null } }),
      problem({ id: "p2", anchor: { type: "Row", axiom: id, iri: "http://e/Elsewhere", literal: null } }),
    ]);
    expect(marks.tokens.size).toBe(0);
    expect(marks.whole?.ids).toEqual(["p1", "p2"]);
  });

  it("highest_severity_wins", () => {
    const anchor = { type: "Row" as const, axiom: id, iri: "http://e/B", literal: null };
    const marks = marksForRow(row(), [
      problem({ id: "weak", severity: "WeakWarning", anchor }),
      problem({ id: "err", severity: "Error", anchor }),
      problem({ id: "warn", severity: "Warning", anchor }),
    ]);
    expect(marks.tokens.get(3)?.cls).toBe("sq-error");
    expect(allIds(marks).sort()).toEqual(["err", "warn", "weak"]);
  });

  it("info_has_no_class", () => {
    const marks = marksForRow(row(), [problem({ severity: "Info", anchor: { type: "Row", axiom: id, iri: "http://e/B", literal: null } })]);
    const mark = marks.tokens.get(3);
    expect(mark?.cls).toBeNull();
    expect(mark?.ids).toEqual(["p1"]);
    expect(classes(mark)).toBe("");
  });

  it("deprecated_is_struck_through", () => {
    const marks = marksForRow(row(), [problem({ rule: "owl.deprecated-usage", anchor: { type: "Row", axiom: id, iri: "http://e/B", literal: null } })]);
    expect(classes(marks.tokens.get(3))).toBe("sq-warning sq-depr");
  });

  it("ignores other axioms", () => {
    const marks = marksForRow(row(), [problem({ anchor: { type: "Row", axiom: { doc: 1, key: 8 }, iri: null, literal: null } })]);
    expect(marks.whole).toBeNull();
  });
});
