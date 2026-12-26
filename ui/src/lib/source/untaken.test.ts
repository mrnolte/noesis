import { foreign } from "../i18n/i18n.svelte";
import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { setUntaken, untaken, untakenRanges, untakenReason } from "./untaken";

describe("marks of input not taken", () => {
  it("marks_move_with_further_typing_and_end_when_the_core_takes_the_input", () => {
    // Over U+FFFF and a CRLF: CodeMirror's own positions, no conversion.
    const text = "\u{1F600}\r\nClass: X";
    let state = EditorState.create({ doc: text, extensions: untaken() });
    const at = state.doc.toString().indexOf("X");
    state = state.update({ effects: setUntaken.of({ ranges: [{ from: at, to: at + 1 }], reason: foreign("Unknown class") }) }).state;
    expect(untakenRanges(state)).toEqual([{ from: at, to: at + 1 }]);
    expect(untakenReason(state)).toBe("Unknown class");
    state = state.update({ changes: { from: 0, insert: "\u{1F431}" } }).state;
    expect(untakenRanges(state)).toEqual([{ from: at + 2, to: at + 3 }]);
    expect(state.sliceDoc(at + 2, at + 3)).toBe("X");
    state = state.update({ effects: setUntaken.of(null) }).state;
    expect(untakenRanges(state)).toEqual([]);
  });

  it("a_new_refusal_replaces_the_marks_and_a_deletion_is_marked_where_it_was", () => {
    let state = EditorState.create({ doc: "abcdef", extensions: untaken() });
    state = state.update({ effects: setUntaken.of({ ranges: [{ from: 0, to: 2 }], reason: foreign("One") }) }).state;
    state = state.update({ effects: setUntaken.of({ ranges: [{ from: 3, to: 3 }, { from: 4, to: 6 }], reason: foreign("Two") }) }).state;
    expect(untakenRanges(state)).toEqual([
      { from: 3, to: 3 },
      { from: 4, to: 6 },
    ]);
    expect(untakenReason(state)).toBe("Two");
  });

  it("ranges_past_the_end_of_the_text_stay_inside_it", () => {
    let state = EditorState.create({ doc: "ab", extensions: untaken() });
    state = state.update({ effects: setUntaken.of({ ranges: [{ from: 1, to: 9 }], reason: foreign("x") }) }).state;
    expect(untakenRanges(state)).toEqual([{ from: 1, to: 2 }]);
  });
});
