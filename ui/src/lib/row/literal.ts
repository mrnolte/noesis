// Code blocks and formulas of literals: code as runs with the classes of the source view, formulas set by KaTeX.

import katex from "katex";
import "katex/dist/katex.min.css";
import type { HighlightDto } from "../api/bindings";
import { captureClass } from "../source/decorations";
import "../source/highlight.css";

/** A piece of a code block with one look; `cls` null for text not highlighted. */
type CodeRun = { text: string; cls: string | null };

/** `text` cut at its highlights (UTF-16 units of `text`); where they overlap, the later one wins, as in the source
 *  view, whose queries go from general to specific. */
export function codeRuns(text: string, highlights: HighlightDto[]): CodeRun[] {
  if (highlights.length === 0) return text === "" ? [] : [{ text, cls: null }];
  const classes: (string | null)[] = new Array(text.length).fill(null);
  for (const h of highlights) {
    const cls = captureClass(h.capture);
    if (cls === null) continue;
    for (let i = Math.max(0, h.from); i < Math.min(text.length, h.to); i++) classes[i] = cls;
  }
  const runs: CodeRun[] = [];
  for (let i = 0; i < text.length; i++) {
    const last = runs[runs.length - 1];
    if (last && last.cls === classes[i]) last.text += text[i];
    else runs.push({ text: text[i], cls: classes[i] });
  }
  return runs;
}

/** The formula `tex` set as HTML (`display`: as a formula of its own line, when the caller says so); `null` if KaTeX
 *  cannot read it or it asks for something not trusted (links, classes, ids), then the view shows it as written. KaTeX
 *  escapes the text; nothing trusted means no links or other active HTML. */
export function formula(tex: string, display: boolean): string | null {
  let untrusted = false;
  try {
    const html = katex.renderToString(tex, {
      displayMode: display,
      throwOnError: true,
      output: "htmlAndMathml",
      // Bounded, so that no literal can make a huge box or expand macros without end.
      maxSize: 20,
      maxExpand: 200,
      trust: () => {
        untrusted = true;
        return false;
      },
    });
    return untrusted ? null : html;
  } catch {
    return null;
  }
}
