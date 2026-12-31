// What differs between a line before a change and the line it became.

import type { Range } from "../tools/hit";

/** How many pairs of words, or of lines, are compared: more would hold up the page. */
const MOST_COMPARED = 250_000;

const words = new Intl.Segmenter(undefined, { granularity: "word" });
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

function segmentsOf(segmenter: Intl.Segmenter, text: string): string[] {
  return Array.from(segmenter.segment(text), (s) => s.segment);
}

/** A run of `a` and the run of `b` in its place; one of them can be empty. */
interface Gap {
  a: [from: number, to: number];
  b: [from: number, to: number];
}

/** Where `a` and `b` differ, around the longest sequence they share; one gap where they are too long to compare. */
function gaps(a: string[], b: string[]): Gap[] {
  let first = 0;
  while (first < a.length && first < b.length && a[first] === b[first]) first++;
  let last = 0;
  while (last < a.length - first && last < b.length - first && a[a.length - 1 - last] === b[b.length - 1 - last]) last++;
  const [n, m] = [a.length - last - first, b.length - last - first];
  if (n * m > MOST_COMPARED) return [{ a: [first, first + n], b: [first, first + m] }];
  // How much the rests from `i` and `j` on share.
  const shared = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      shared[i][j] = a[first + i] === b[first + j] ? shared[i + 1][j + 1] + 1 : Math.max(shared[i + 1][j], shared[i][j + 1]);
    }
  }
  const out: Gap[] = [];
  let [i, j] = [0, 0];
  while (i < n || j < m) {
    const [fromA, fromB] = [i, j];
    while (i < n || j < m) {
      if (i < n && j < m && a[first + i] === b[first + j]) break;
      if (j >= m || (i < n && shared[i + 1][j] >= shared[i][j + 1])) i++;
      else j++;
    }
    if (i > fromA || j > fromB) out.push({ a: [first + fromA, first + i], b: [first + fromB, first + j] });
    while (i < n && j < m && a[first + i] === b[first + j]) {
      i++;
      j++;
    }
  }
  return out;
}

/** The parts of `text` that are not in `other`, as UTF-16 ranges that keep grapheme clusters intact: each word that
 *  changed, without what its two forms share at their ends. */
export function changedSpans(text: string, other: string): Range[] {
  if (text === other) return [];
  const [a, b] = [segmentsOf(words, text), segmentsOf(words, other)];
  const starts = [0];
  for (const word of a) starts.push(starts[starts.length - 1] + word.length);
  const out: Range[] = [];
  for (const gap of gaps(a, b)) {
    const from = starts[gap.a[0]];
    const span = trimmed(text.slice(from, starts[gap.a[1]]), b.slice(...gap.b).join(""));
    if (!span) continue;
    const last = out.at(-1);
    // Neighbours with nothing but space between them read as one.
    if (last && text.slice(last.to, from + span.from).trim() === "") last.to = from + span.to;
    else out.push({ from: from + span.from, to: from + span.to });
  }
  return out;
}

/** `text` without the graphemes it shares with `other` at both ends; `null` if nothing is left. */
function trimmed(text: string, other: string): Range | null {
  const [a, b] = [segmentsOf(graphemes, text), segmentsOf(graphemes, other)];
  let first = 0;
  let from = 0;
  let to = text.length;
  while (first < a.length && a[first] === b[first]) from += a[first++].length;
  for (let i = a.length, j = b.length; i > first && j > first && a[i - 1] === b[j - 1]; j--) to -= a[--i].length;
  return from === to ? null : { from, to };
}

/** A line as far as its pairing goes: its text, and how deep it lies. */
export interface Line {
  text: string;
  depth: number;
}

/** Which line of `added` each of `removed` became, as pairs of their places in rising order: lines of the same depth,
 *  so that all together share as many words as they can. A line that shares none with any has no pair. */
export function pairs(removed: Line[], added: Line[]): [number, number][] {
  if (removed.length * added.length > MOST_COMPARED) return [];
  const [before, after] = [removed.map(wordsOf), added.map(wordsOf)];
  const alike = (i: number, j: number) => (removed[i].depth === added[j].depth ? likeness(before[i], after[j]) : 0);
  const [n, m] = [removed.length, added.length];
  const best = Array.from({ length: n + 1 }, () => new Float64Array(m + 1));
  const own = Array.from({ length: n }, () => new Float64Array(m));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      own[i][j] = alike(i, j);
      best[i][j] = Math.max(best[i + 1][j], best[i][j + 1], own[i][j] > 0 ? own[i][j] + best[i + 1][j + 1] : 0);
    }
  }
  const out: [number, number][] = [];
  for (let i = 0, j = 0; i < n && j < m; ) {
    if (own[i][j] > 0 && best[i][j] === own[i][j] + best[i + 1][j + 1]) out.push([i++, j++]);
    else if (best[i][j] === best[i + 1][j]) i++;
    else j++;
  }
  return out;
}

function wordsOf({ text }: Line): Set<string> {
  return new Set(Array.from(words.segment(text)).flatMap((s) => (s.isWordLike ? [s.segment] : [])));
}

/** The share of their words both have. */
function likeness(a: Set<string>, b: Set<string>): number {
  let both = 0;
  for (const word of a) if (b.has(word)) both++;
  return both === 0 ? 0 : (2 * both) / (a.size + b.size);
}
