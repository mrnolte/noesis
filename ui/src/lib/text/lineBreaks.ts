// The editor (CodeMirror) counts every line break (`\r\n`, `\r`, `\n`) as one position and writes each as `\n`. A file
// keeps its own line breaks: edits of the editor go onto the original text, and new lines take the file's line break
// (its first one, `\n` without one). The core does the same for source texts. An editor with its own undo history keeps
// the line breaks of its text beside it (`lineBreaks`), so that undo brings back the ones deleted.

import { invertedEffects } from "@codemirror/commands";
import { MapMode, StateEffect, StateField, type ChangeDesc, type EditorState, type Extension, type Transaction } from "@codemirror/state";

/** An edit in editor positions of a text, whose line breaks become the text's own. With `exact`, they go in as they
 *  are. */
export type EditorEdit = { from: number; to: number; text: string; exact?: boolean };

const LINE_BREAK = /\r\n|\r|\n/;
const LINE_BREAKS = new RegExp(LINE_BREAK.source, "g");

/** The text as the editor holds it: each line break a line feed. */
export function editorText(text: string): string {
  return text.includes("\r") ? text.replace(LINE_BREAKS, "\n") : text;
}

/** The line break of `text`: its first one, a line feed if it has none. */
export function lineBreakOf(text: string): string {
  const match = LINE_BREAK.exec(text);
  return match ? match[0] : "\n";
}

/** What editor edits make of a text. */
export type Applied = {
  /** The text, with its own line breaks. */
  text: string;
  /** The surplus line break of each `\r\n` the edits make of a carriage return and a line feed the editor counts as
   *  two: its editor position in the editor's text after the edits, ascending. */
  joined: number[];
};

/** `edits` (sorted, apart, in editor positions of `text`) applied to `text`, keeping its line breaks. */
export function applyEditorEdits(text: string, edits: readonly EditorEdit[]): Applied {
  if (!text.includes("\r")) return applyAt(text, edits, (unit) => unit, "\n");
  const lineBreak = lineBreakOf(text);
  // The string index of each editor position: past each `\r\n` one more.
  const pairs: number[] = [];
  for (let i = text.indexOf("\r\n"); i >= 0; i = text.indexOf("\r\n", i + 2)) pairs.push(i - pairs.length);
  const toIndex = (unit: number) => {
    let before = 0;
    let hi = pairs.length;
    while (before < hi) {
      const mid = (before + hi) >> 1;
      if (pairs[mid] < unit) before = mid + 1;
      else hi = mid;
    }
    return unit + before;
  };
  return applyAt(text, edits, toIndex, lineBreak);
}

function applyAt(
  text: string,
  edits: readonly EditorEdit[],
  toIndex: (unit: number) => number,
  lineBreak: string,
): Applied {
  let out = "";
  let at = 0;
  // The edit borders in the new text: a `\r\n` across one is new, one that was there has no border inside.
  const borders: number[] = [];
  for (const edit of edits) {
    const from = toIndex(edit.from);
    out += text.slice(at, from);
    borders.push(out.length);
    out += edit.exact ? edit.text : edit.text.replace(LINE_BREAKS, lineBreak);
    borders.push(out.length);
    at = toIndex(edit.to);
  }
  out += text.slice(at);
  const joins: number[] = [];
  for (const border of borders) {
    if (border > 0 && out[border - 1] === "\r" && out[border] === "\n" && joins.at(-1) !== border - 1) {
      joins.push(border - 1);
    }
  }
  // Each join before one counts one line break more in the editor than in the new text.
  const joined = joins.map((r, k) => editorText(out.slice(0, r)).length + k);
  return { text: out, joined };
}

/** Line breaks at positions of a text: those an undo brings back. Positions whose line break went map away. */
type Restored = { at: number[]; breaks: string[] };

function mapRestored(value: Restored, changes: ChangeDesc): Restored | undefined {
  const out: Restored = { at: [], breaks: [] };
  value.at.forEach((at, i) => {
    const to = changes.mapPos(at, 1, MapMode.TrackAfter);
    if (to === null) return;
    out.at.push(to);
    out.breaks.push(value.breaks[i]);
  });
  return out.at.length > 0 ? out : undefined;
}

const restoreBreaks = StateEffect.define<Restored>({ map: mapRestored });

/** The text comes from elsewhere: its line breaks, one per line but the last. */
const setBreaks = StateEffect.define<string[]>();

/** The effect that goes with a change which makes the editor's text that of `text`. */
export function breaksFrom(text: string) {
  return setBreaks.of(text.match(LINE_BREAKS) ?? []);
}

/** The line break that ends each line of the editor's text in the file. */
const breaksField = StateField.define<readonly string[]>({
  create: () => [],
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setBreaks)) return effect.value;
    if (!tr.docChanged) return value;
    const restored = new Map<number, string>();
    for (const effect of tr.effects) {
      if (effect.is(restoreBreaks)) effect.value.at.forEach((at, i) => restored.set(at, effect.value.breaks[i]));
    }
    const own = value[0] ?? "\n";
    const out: string[] = [];
    let line = 0;
    tr.changes.iterChanges((fromA, toA, fromB, toB) => {
      const first = tr.startState.doc.lineAt(fromA).number - 1;
      for (; line < first; line++) out.push(value[line]);
      line = tr.startState.doc.lineAt(toA).number - 1;
      const last = tr.newDoc.lineAt(toB).number;
      for (let n = tr.newDoc.lineAt(fromB).number; n < last; n++) out.push(restored.get(tr.newDoc.line(n).to) ?? own);
    });
    for (; line < value.length; line++) out.push(value[line]);
    return out;
  },
});

/** The line breaks `tr` deletes, for the undo that brings them back. */
function deletedBreaks(tr: Transaction): StateEffect<Restored>[] {
  const breaks = tr.startState.field(breaksField);
  const { doc } = tr.startState;
  const deleted: Restored = { at: [], breaks: [] };
  tr.changes.iterChanges((from, to) => {
    const last = doc.lineAt(to).number;
    for (let n = doc.lineAt(from).number; n < last; n++) {
      deleted.at.push(doc.line(n).to);
      deleted.breaks.push(breaks[n - 1]);
    }
  });
  return deleted.at.length > 0 ? [restoreBreaks.of(deleted)] : [];
}

/** Keeps the line breaks of `text`, which the editor starts with, through its edits and its undo history. */
export function lineBreaks(text: string): Extension {
  return [breaksField.init(() => text.match(LINE_BREAKS) ?? []), invertedEffects.of(deletedBreaks)];
}

/** The text `state` has in `from..to`, with the line breaks of the file. */
export function fileText(state: EditorState, from: number, to: number): string {
  const breaks = state.field(breaksField);
  let line = state.doc.lineAt(from).number - 1;
  return state.doc.sliceString(from, to).replace(/\n/g, () => breaks[line++]);
}
