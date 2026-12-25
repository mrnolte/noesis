// The colors that miss their contrast (`ci/contrast.test.mjs`), each with the lowest it has. The scenes accept a pale
// text only in one of these colors. A gap that is closed must go.

export interface Gap {
  theme: "dark" | "light";
  /** `text` on a ground, a `mark`, or a `surface` against the one beneath it. */
  of: "text" | "mark" | "surface";
  /** The token; of a surface, both: `--bg-hover on --bg-popup`. */
  color: string;
  was: number;
}

const COLORS: readonly Gap[] = [];

/** The letters on the badges of the kinds and of projects. */
const BADGES: readonly Gap[] = [
  { theme: "dark", of: "text", color: "--badge-letter", was: 3.2 },
  { theme: "light", of: "text", color: "--badge-letter", was: 1.69 },
];

export const GAPS: readonly Gap[] = [...COLORS, ...BADGES];
