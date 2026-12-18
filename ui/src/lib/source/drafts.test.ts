import { Text } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { type Draft, draftLabel, draftRange } from "./drafts";

const draft = (at: number, text: string, deleted: string): Draft => ({ id: 1, at, text, deleted });

describe("drafts", () => {
  it("a_draft_replaces_what_it_deleted_where_that_is_still_there", () => {
    const doc = Text.of(["Class: AB"]);
    expect(draftRange(draft(7, "X", "A"), doc)).toEqual({ from: 7, to: 8 });
    // The deleted text right before; gone: what was typed goes in.
    expect(draftRange(draft(8, "X", "A"), doc)).toEqual({ from: 7, to: 8 });
    expect(draftRange(draft(9, "X", "C"), doc)).toEqual({ from: 9, to: 9 });
    expect(draftRange(draft(9, "", "C"), doc)).toBeNull();
    expect(draftRange(draft(0, "", "Class"), doc)).toEqual({ from: 0, to: 5 });
  });

  it("a_draft_says_what_was_typed_or_deleted", () => {
    expect(draftLabel(draft(0, "ab\n  c", ""))).toBe("Your Input: ab c");
    expect(draftLabel(draft(0, "", "x"))).toBe("Deleted: x");
    expect(draftLabel(draft(0, " \n", ""))).toBe("Your Input: Whitespace");
    expect(draftLabel(draft(0, "😀".repeat(41), ""))).toBe(`Your Input: ${"😀".repeat(40)}…`);
  });
});
