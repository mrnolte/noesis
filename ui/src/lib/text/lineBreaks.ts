// The editor (CodeMirror) counts every line break (`\r\n`, `\r`, `\n`) as one position and writes each as `\n`. A file
// keeps its own line breaks: edits of the editor go onto the original text, and new lines take the file's line break
// (its first one, `\n` without one). The core does the same for source texts.

/** An edit in editor positions of a text. */
export type EditorEdit = { from: number; to: number; text: string };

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
    out += edit.text.replace(LINE_BREAKS, lineBreak);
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
