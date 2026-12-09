// How a description logic name is set: its letters in calligraphy (mathematical script, as in
// 𝒮ℛ𝒪ℐ𝒬), `+` and `(D)` raised. The core sends the plain name (`SROIQ(D)`); copying gives the plain name back.

const SCRIPT: Record<string, string> = {
  A: "𝒜",
  C: "𝒞",
  D: "𝒟",
  E: "ℰ",
  F: "ℱ",
  H: "ℋ",
  I: "ℐ",
  L: "ℒ",
  N: "𝒩",
  O: "𝒪",
  Q: "𝒬",
  R: "ℛ",
  S: "𝒮",
  U: "𝒰",
};

/** One piece of a name: letters on the line, or raised (`+`, `(𝒟)`). */
type NamePart = { text: string; raised: boolean };

/** The parts of `name` (e.g. `ALE+(D)`) in calligraphy: `[{ text: "𝒜ℒℰ", raised: false }, { text: "+(𝒟)", raised: true }]`. */
export function dlName(name: string): NamePart[] {
  const parts: NamePart[] = [];
  const push = (text: string, raised: boolean) => {
    const last = parts.at(-1);
    if (last && last.raised === raised) last.text += text;
    else parts.push({ text, raised });
  };
  let rest = name;
  while (rest.length > 0) {
    if (rest.startsWith("(D)")) {
      push(`(${SCRIPT.D})`, true);
      rest = rest.slice(3);
    } else if (rest.startsWith("+")) {
      push("+", true);
      rest = rest.slice(1);
    } else {
      push(SCRIPT[rest[0]] ?? rest[0], false);
      rest = rest.slice(1);
    }
  }
  return parts;
}
