// Where a filter text is in a name, for its mark. The comparison ignores case by lower case, which can be longer than
// the name (`İ` has two units in lower case), so its positions are not those of the name.

/** A part of a text. */
export interface Range {
  from: number;
  to: number;
}

/** The range of the first match of `query` (trimmed) in `text`, in whole characters; `null` without one. */
export function hitRange(text: string, query: string): Range | null {
  const needle = query.trim().toLowerCase();
  if (needle === "") return null;
  const at = text.toLowerCase().indexOf(needle);
  if (at < 0) return null;
  const end = at + needle.length;
  let from: number | null = null;
  let index = 0;
  let lower = 0;
  for (const char of text) {
    lower += char.toLowerCase().length;
    if (from === null && lower > at) from = index;
    index += char.length;
    if (lower >= end) break;
  }
  return from === null ? null : { from, to: index };
}

/** The first match of `query` in `parts`, which read as one text: what of it lies in each, `null` for one it leaves out. */
export function hitRanges(parts: readonly string[], query: string): (Range | null)[] {
  return splitRange(parts, hitRange(parts.join(""), query));
}

/** What of each of `ranges` of the text that `parts` read as lies in each part; `null` for a part they leave out. */
export function splitRanges(parts: readonly string[], ranges: readonly Range[]): (Range[] | null)[] {
  const each = ranges.map((range) => splitRange(parts, range));
  return parts.map((_, i) => {
    const own = each.flatMap((split) => split[i] ?? []);
    return own.length > 0 ? own : null;
  });
}

function splitRange(parts: readonly string[], hit: Range | null): (Range | null)[] {
  let start = 0;
  return parts.map((part) => {
    const at = start;
    start += part.length;
    if (hit === null || hit.from >= start || hit.to <= at) return null;
    return { from: Math.max(0, hit.from - at), to: Math.min(part.length, hit.to - at) };
  });
}

/** Whether `query` is in one of `texts`; nothing asked for is in all. */
export const foundIn = (texts: string[], query: string): boolean => query.trim() === "" || texts.some((text) => hitRange(text, query) !== null);
