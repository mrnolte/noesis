import { describe, expect, it } from "vitest";
import type { Anchor, ViewProblem } from "../api/bindings";
import { anchorKey, nextProblem } from "./navigate";
import { stripeMarks } from "./stripe";

const row = (key: number): Anchor => ({ type: "Row", axiom: { doc: 1, key }, iri: null, literal: null });

function problem(id: string, key: number, over: Partial<ViewProblem> = {}): ViewProblem {
  return { id, rule: "r", severity: "Warning", anchor: row(key), counted: true, ...over };
}

describe("navigate", () => {
  const all = [problem("a", 1), problem("b", 2, { counted: false }), problem("c", 3), problem("d", 4, { severity: "Info", counted: false })];

  it("next_wraps", () => {
    expect(nextProblem(all, null, true)?.id).toBe("a");
    expect(nextProblem(all, 0, true)?.id).toBe("c");
    expect(nextProblem(all, 2, true)?.id).toBe("a");
  });

  it("previous_from_focused_row", () => {
    expect(nextProblem(all, 2, false)?.id).toBe("a");
    expect(nextProblem(all, 0, false)?.id).toBe("c");
    expect(nextProblem(all, null, false)?.id).toBe("c");
  });

  it("skips_uncounted", () => {
    expect(nextProblem([problem("x", 1, { counted: false })], null, true)).toBeNull();
    expect(nextProblem(all, 0, true)?.id).not.toBe("b");
  });
});

describe("stripe", () => {
  it("stripe_marks_join_in_a_bucket_and_skip_info", () => {
    const list = [problem("a", 1), problem("b", 1, { severity: "Error" }), problem("c", 9), problem("i", 5, { severity: "Info", counted: false })];
    const itemOf = (p: ViewProblem) => (p.anchor.type === "Row" ? p.anchor.axiom.key : null);
    const marks = stripeMarks(list, itemOf, (i) => i * 10, 100, 400);
    expect(marks.map((m) => m.severity)).toEqual(["Error", "Warning"]);
    expect(marks[0].key).toBe(anchorKey(row(1)));
    expect(marks[0].at).toBeCloseTo(0.1);
    expect(stripeMarks(list, () => null, (i) => i, 100)).toEqual([]);
  });
});
