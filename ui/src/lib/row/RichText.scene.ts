// A Markdown literal with formulas (inline, on a line of their own, one KaTeX cannot read) and a code block colored as
// the source view colors Manchester Syntax, in both themes.

import { mount, tick, unmount } from "svelte";
import { test } from "vitest";
import { page } from "vitest/browser";
import type { LiteralText } from "../api/bindings";
import RichText from "./RichText.svelte";
import { setTheme, settled, shoot, target, THEMES } from "../scene";

const text = (value: string) => ({ type: "Text" as const, text: value, bold: false, italic: false });

/** As the core gives it: the code block's highlights in UTF-16 units of its text. */
const LITERAL: LiteralText = {
  markdown: true,
  blocks: [
    { type: "Paragraph", gap: 0, runs: [text("A pizza of radius "), { type: "Math", display: false, tex: "r" }, text(" has the area")] },
    { type: "Paragraph", gap: 0, runs: [{ type: "Math", display: true, tex: "A = \\pi r^2" }] },
    { type: "Paragraph", gap: 1, runs: [text("Unreadable stays as written: "), { type: "Math", display: false, tex: "\\frac{1}{" }] },
    {
      type: "Code",
      gap: 1,
      lang: "omn",
      text: "Class: Pizza\n    SubClassOf: hasTopping some Cheese",
      highlights: [
        { from: 0, to: 6, capture: "keyword" },
        { from: 7, to: 12, capture: "variable" },
        { from: 17, to: 28, capture: "keyword" },
        { from: 29, to: 39, capture: "variable" },
        { from: 40, to: 44, capture: "operator" },
        { from: 45, to: 51, capture: "variable" },
      ],
    },
  ],
};

for (const theme of THEMES) {
  test(`scene_literal_with_formulas_and_code_${theme}`, async () => {
    setTheme(theme);
    const app = target();
    const box = document.createElement("div");
    box.setAttribute("role", "figure");
    box.style.cssText = "width: 480px; padding: 12px 16px; font-size: 13px; line-height: 20px; background: var(--bg-editor); color: var(--text);";
    app.append(box);
    const instance = mount(RichText, { target: box, props: { text: LITERAL } });
    try {
      await tick();
      await settled();
      await shoot(page.getByRole("figure"), `literal-formulas-code-${theme}`);
    } finally {
      await unmount(instance);
      document.body.innerHTML = "";
    }
  });
}
