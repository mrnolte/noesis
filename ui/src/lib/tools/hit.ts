// Where a filter text is in a name, for its mark. The comparison ignores case by lower case, which can be longer than
// the name (`İ` has two units in lower case), so its positions are not those of the name.

/** The range of the first match of `query` (trimmed) in `text`, in whole characters; `null` without one. */
export function hitRange(text: string, query: string): { from: number; to: number } | null {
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

/** Whether `query` is in one of `texts`; nothing asked for is in all. */
export const foundIn = (texts: string[], query: string): boolean => query.trim() === "" || texts.some((text) => hitRange(text, query) !== null);
