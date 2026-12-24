import { EditorState, Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { brokenTooltip, build, decorationField, requestRange, setPart, type Part } from "./decorations";
import { foreign } from "../i18n/i18n.svelte";

/** The marks of `state` as `from-to:class`. */
function marks(state: EditorState): string[] {
  const out: string[] = [];
  const cursor = state.field(decorationField).set.iter();
  for (; cursor.value; cursor.next()) out.push(`${cursor.from}-${cursor.to}:${String(cursor.value.spec.class)}`);
  return out;
}

function part(from: number, to: number, highlights: [number, number, string][]): Part {
  return { version: 1, from, to, highlights: highlights.map(([f, t, capture]) => ({ from: f, to: t, capture })), folds: [], broken: [] };
}

describe("source decorations", () => {
  it("highlight_keeps_colors_while_scrolling", () => {
    // One screen more above and below what shows, within the text.
    expect(requestRange({ from: 1000, to: 1500 }, 10000)).toEqual({ from: 500, to: 2000 });
    expect(requestRange({ from: 100, to: 600 }, 800)).toEqual({ from: 0, to: 800 });

    let state = EditorState.create({ doc: "x".repeat(300), extensions: [decorationField] });
    state = state.update({ effects: setPart.of(part(0, 100, [[0, 5, "keyword"], [50, 60, "string"]])) }).state;
    // Scrolled on: the next part replaces only its own range, the colors before stay.
    state = state.update({ effects: setPart.of(part(50, 200, [[55, 58, "comment"], [150, 160, "number"]])) }).state;
    expect(marks(state)).toEqual(["0-5:cm-kw", "55-58:cm-com", "150-160:cm-num"]);
    // A part of the whole text (an entity's source) replaces all.
    state = state.update({ effects: setPart.of({ version: 2, highlights: [{ from: 1, to: 2, capture: "string" }], folds: [], broken: [] }) }).state;
    expect(marks(state)).toEqual(["1-2:cm-str"]);
  });
});

describe("problem marks", () => {
  it("source_problem_marks", () => {
    const doc = Text.of(["x".repeat(100)]);
    const marked = build(doc, {
      version: 1,
      highlights: [],
      folds: [],
      broken: [],
      problems: [
        { from: 10, to: 15, severity: "Warning", ids: ["a", "b"] },
        { from: 20, to: 25, severity: "WeakWarning", ids: ["c"] },
        { from: 30, to: 35, severity: "Info", ids: ["d"] },
        { from: 90, to: 400, severity: "Error", ids: ["gone"] },
      ],
    });
    const found: { from: number; to: number; cls: string; ids: string }[] = [];
    marked.between(0, 100, (from, to, value) => {
      found.push({ from, to, cls: value.spec.class, ids: value.spec.attributes["data-problems"] });
    });
    expect(found).toEqual([
      { from: 10, to: 15, cls: "sq-warning", ids: "a b" },
      { from: 20, to: 25, cls: "sq-weak", ids: "c" },
    ]);
  });
});

describe("provisional decorations", () => {
  it("mapped_document_replaces_provisional_decorations", () => {
    let state = EditorState.create({ doc: "x".repeat(300), extensions: [decorationField] });
    const provisional = (from: number, to: number, highlights: [number, number, string][]): Part => ({
      ...part(from, to, highlights),
      provisional: true,
    });
    state = state.update({ effects: setPart.of(provisional(0, 100, [[0, 5, "keyword"]])) }).state;
    state = state.update({ effects: setPart.of(provisional(100, 200, [[150, 160, "number"]])) }).state;
    // Provisional parts merge like final ones while scrolling.
    expect(marks(state)).toEqual(["0-5:cm-kw", "150-160:cm-num"]);
    // Mapped: the first final part replaces them all, also outside its range.
    state = state.update({ effects: setPart.of(part(0, 100, [[0, 5, "keyword"]])) }).state;
    expect(marks(state)).toEqual(["0-5:cm-kw"]);
    expect(state.field(decorationField).part?.provisional).toBeFalsy();
    // Further final parts merge again.
    state = state.update({ effects: setPart.of(part(100, 200, [[150, 160, "number"]])) }).state;
    expect(marks(state)).toEqual(["0-5:cm-kw", "150-160:cm-num"]);
    // A provisional answer that comes late changes nothing.
    state = state.update({ effects: setPart.of(provisional(0, 200, [[10, 20, "string"]])) }).state;
    expect(marks(state)).toEqual(["0-5:cm-kw", "150-160:cm-num"]);
  });
});

describe("decorations through edits", () => {
  it("the_message_of_a_broken_region_names_its_line_in_the_text_as_it_is", () => {
    const view = new EditorView({ state: EditorState.create({ doc: "abc\ndef\nghi", extensions: [decorationField] }) });
    const said = (at: number) => brokenTooltip(view, at)?.create(view).dom.textContent;
    view.dispatch({ effects: setPart.of({ version: 1, highlights: [], folds: [], broken: [{ range: { from: 8, to: 9 }, region: { from: 8, to: 11 }, message: foreign("x") }] }) });
    expect(said(8)).toBe("x (line 3)");
    view.dispatch({ changes: { from: 0, insert: "new\n" } });
    expect(said(12)).toBe("x (line 4)");
    view.dispatch({ changes: { from: 0, to: 8 } });
    expect(said(4)).toBe("x (line 2)");
    expect(brokenTooltip(view, 0)).toBeNull();
    // The number names a line: no separators in it.
    view.dispatch({ changes: { from: 0, insert: "\n".repeat(1232) } });
    expect(said(1236)).toBe("x (line 1234)");
    view.destroy();
  });

  it("folds_and_broken_regions_move_with_the_text_as_its_marks_do", () => {
    let state = EditorState.create({ doc: "abc\ndef\nghi", extensions: [decorationField] });
    state = state.update({
      effects: setPart.of({
        version: 1,
        highlights: [{ from: 4, to: 7, capture: "string" }],
        folds: [{ from: 4, to: 11 }],
        broken: [{ range: { from: 8, to: 9 }, region: { from: 8, to: 11 }, message: foreign("x") }],
      }),
    }).state;
    // Two characters before everything, one emoji (two UTF-16 units) inside the fold.
    state = state.update({ changes: [{ from: 0, insert: "xx" }, { from: 5, insert: "\u{1F600}" }] }).state;
    const field = state.field(decorationField);
    expect(field.set.iter().from).toBe(6);
    expect(field.part?.highlights).toEqual([{ from: 6, to: 11, capture: "string" }]);
    expect(field.part?.folds).toEqual([{ from: 6, to: 15 }]);
    expect(field.part?.broken).toEqual([{ range: { from: 12, to: 13 }, region: { from: 12, to: 15 }, message: foreign("x") }]);
  });

  it("a_part_merged_after_an_edit_keeps_the_moved_ranges_outside_it", () => {
    let state = EditorState.create({ doc: "abc\ndef\nghi", extensions: [decorationField] });
    state = state.update({ effects: setPart.of({ version: 1, highlights: [], folds: [{ from: 8, to: 11 }], broken: [] }) }).state;
    // A CRLF typed is one line break in the editor's text.
    state = state.update({ changes: { from: 0, insert: "\r\n" } }).state;
    state = state.update({ effects: setPart.of({ version: 2, from: 0, to: 3, highlights: [], folds: [{ from: 0, to: 2 }], broken: [] }) }).state;
    expect(state.field(decorationField).part?.folds).toEqual([
      { from: 9, to: 12 },
      { from: 0, to: 2 },
    ]);
  });

  it("a_deleted_region_folds_nothing", () => {
    let state = EditorState.create({ doc: "abc\ndef\nghi", extensions: [decorationField] });
    state = state.update({ effects: setPart.of({ version: 1, highlights: [], folds: [{ from: 4, to: 11 }], broken: [] }) }).state;
    state = state.update({ changes: { from: 3, to: 11 } }).state;
    expect(state.field(decorationField).part?.folds).toEqual([]);
  });
});
