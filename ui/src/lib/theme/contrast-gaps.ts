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

const COLORS: readonly Gap[] = [
  { theme: "dark", of: "text", color: "--text-muted", was: 4.19 },
  { theme: "dark", of: "text", color: "--text-faint", was: 2.73 },
  { theme: "dark", of: "text", color: "--link", was: 2.86 },
  { theme: "dark", of: "text", color: "--kind-class", was: 3 },
  { theme: "dark", of: "text", color: "--kind-object", was: 2.62 },
  { theme: "dark", of: "text", color: "--kind-data", was: 2.99 },
  { theme: "dark", of: "text", color: "--kind-individual", was: 2.37 },
  { theme: "dark", of: "text", color: "--kind-annotation", was: 2.95 },
  { theme: "dark", of: "text", color: "--kind-datatype", was: 2.13 },
  { theme: "dark", of: "text", color: "--kind-literal", was: 2.66 },
  { theme: "dark", of: "text", color: "--kind-punct", was: 2.7 },
  { theme: "dark", of: "text", color: "--kind-iri", was: 2.3 },
  { theme: "dark", of: "text", color: "--squiggle-error", was: 3.35 },
  { theme: "dark", of: "text", color: "--squiggle-weak", was: 2.82 },
  { theme: "dark", of: "text", color: "--diff-removed", was: 2.89 },
  { theme: "dark", of: "text", color: "--diff-added", was: 3.58 },
  { theme: "dark", of: "text", color: "--error", was: 3.6 },
  { theme: "dark", of: "text", color: "--success", was: 3.97 },
  { theme: "dark", of: "text", color: "--text-soft", was: 3.95 },
  { theme: "dark", of: "text", color: "--kind-keyword", was: 3.95 },
  { theme: "dark", of: "text", color: "--text-dim", was: 3.68 },
  { theme: "dark", of: "text", color: "--accent", was: 4.06 },
  { theme: "dark", of: "text", color: "--text-on-accent", was: 3.59 },
  { theme: "dark", of: "text", color: "--source-keyword", was: 4.43 },
  { theme: "dark", of: "text", color: "--source-comment", was: 2.82 },
  { theme: "light", of: "text", color: "--text-muted", was: 4.29 },
  { theme: "light", of: "text", color: "--text-faint", was: 2.89 },
  { theme: "light", of: "text", color: "--kind-class", was: 1.92 },
  { theme: "light", of: "text", color: "--kind-object", was: 2.2 },
  { theme: "light", of: "text", color: "--kind-data", was: 1.91 },
  { theme: "light", of: "text", color: "--kind-individual", was: 2.44 },
  { theme: "light", of: "text", color: "--kind-annotation", was: 1.95 },
  { theme: "light", of: "text", color: "--kind-literal", was: 2.06 },
  { theme: "light", of: "text", color: "--kind-punct", was: 2.07 },
  { theme: "light", of: "text", color: "--squiggle-error", was: 4.19 },
  { theme: "light", of: "text", color: "--squiggle-warning", was: 2.78 },
  { theme: "light", of: "text", color: "--squiggle-weak", was: 3.46 },
  { theme: "light", of: "text", color: "--diff-removed", was: 2.77 },
  { theme: "light", of: "text", color: "--diff-added", was: 2.23 },
  { theme: "light", of: "text", color: "--warning", was: 2.25 },
  { theme: "light", of: "text", color: "--warning-text", was: 2.04 },
  { theme: "light", of: "text", color: "--error-text", was: 4.34 },
  { theme: "light", of: "text", color: "--error", was: 4.48 },
  { theme: "light", of: "text", color: "--success", was: 3.13 },
  { theme: "light", of: "text", color: "--text", was: 4.05 },
  { theme: "light", of: "text", color: "--text-soft", was: 3.09 },
  { theme: "light", of: "text", color: "--kind-datatype", was: 2.71 },
  { theme: "light", of: "text", color: "--kind-keyword", was: 3.09 },
  { theme: "light", of: "text", color: "--kind-iri", was: 2.76 },
  { theme: "light", of: "text", color: "--text-dim", was: 2.68 },
  { theme: "light", of: "text", color: "--accent", was: 4.27 },
  { theme: "light", of: "text", color: "--text-on-accent", was: 3.59 },
  { theme: "light", of: "text", color: "--source-comment", was: 3 },
  { theme: "light", of: "text", color: "--source-keyword", was: 4.45 },
  { theme: "dark", of: "mark", color: "--accent", was: 2.28 },
  { theme: "dark", of: "mark", color: "--squiggle-weak", was: 2.71 },
  { theme: "light", of: "mark", color: "--squiggle-warning", was: 2.78 },
  { theme: "light", of: "mark", color: "--folder-fill", was: 2.44 },
  { theme: "dark", of: "surface", color: "--bg-hover on --bg-popup-problem", was: 1.03 },
  { theme: "dark", of: "surface", color: "--bg-hover on --bg-island", was: 1.08 },
  { theme: "light", of: "surface", color: "--bg-tabbar on --bg-env", was: 1.01 },
  { theme: "light", of: "surface", color: "--bg-select on --bg-env", was: 1.14 },
  { theme: "light", of: "surface", color: "--bg-hover on --bg-island", was: 1.08 },
  { theme: "light", of: "surface", color: "--bg-hover on --bg-popup", was: 1.05 },
  { theme: "light", of: "surface", color: "--bg-ref-hover on --bg-env", was: 1.04 },
  { theme: "light", of: "surface", color: "--bg-ref-hover on --bg-popup", was: 1.06 },
];

/** The letters on the badges of the kinds and of projects. */
const BADGES: readonly Gap[] = [
  { theme: "dark", of: "text", color: "--badge-letter", was: 3.2 },
  { theme: "light", of: "text", color: "--badge-letter", was: 1.69 },
];

export const GAPS: readonly Gap[] = [...COLORS, ...BADGES];
