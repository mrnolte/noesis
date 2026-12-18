import { describe, expect, it } from "vitest";
import fixtures from "../../../../crates/syntax/tests/fixtures/line-breaks.json";
import { applyEditorEdits, editorText } from "./lineBreaks";

describe("line breaks", () => {
  it("line_break_fixtures_hold", () => {
    for (const fixture of fixtures.cases) {
      const applied = applyEditorEdits(fixture.text, fixture.edits);
      expect(applied.text, fixture.name).toBe(fixture.result);
      expect(applied.joined, fixture.name).toEqual("joined" in fixture ? fixture.joined : []);
    }
  });

  it("editor_text_has_one_line_feed_per_line_break", () => {
    expect(editorText("a\r\nb\rc\nd")).toBe("a\nb\nc\nd");
  });
});
