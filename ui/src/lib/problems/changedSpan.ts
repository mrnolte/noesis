import type { Range } from "../tools/hit";

/** UTF-16 offsets in the displayed row, keeping grapheme clusters intact. */
export function changedSpan(text: string, other: string): Range | null {
  if (!text || text === other) return null;
  const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  const a = Array.from(segmenter.segment(text), (s) => s.segment);
  const b = Array.from(segmenter.segment(other), (s) => s.segment);
  let first = 0;
  let from = 0;
  let to = text.length;
  while (first < a.length && a[first] === b[first]) from += a[first++].length;
  let i = a.length;
  let j = b.length;
  while (i > first && j > first && a[i - 1] === b[j - 1]) {
    to -= a[--i].length;
    j--;
  }
  return from === to ? null : { from, to };
}
