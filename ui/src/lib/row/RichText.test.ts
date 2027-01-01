import { afterEach, describe, expect, it } from "vitest";
import type { LiteralText, TextBlock } from "../api/bindings";
import { cleanUp, mountTest } from "../../test/helpers";
import RichText from "./RichText.svelte";
import { codeRuns, formula } from "./literal";

afterEach(() => cleanUp());

const p = (text: string, gap = 0): TextBlock => ({ type: "Paragraph", gap, runs: [{ type: "Text", text, bold: false, italic: false }] });

function render(blocks: TextBlock[]): HTMLElement {
  const text: LiteralText = { markdown: true, blocks };
  mountTest(RichText, { target: document.body, props: { text } });
  const root = document.body.querySelector<HTMLElement>(".rt");
  if (!root) throw new Error("not rendered");
  return root;
}

describe("code and formulas in literals", () => {
  it("a_code_block_shows_its_highlights_with_the_classes_of_the_source_view", () => {
    // Over U+FFFF: positions are UTF-16 units of the text, as the core gives them.
    const text = "Class: \u{1F355}Pizza";
    const root = render([
      {
        type: "Code",
        gap: 0,
        lang: "omn",
        text,
        highlights: [
          { from: 0, to: 6, capture: "keyword" },
          { from: 7, to: 14, capture: "variable" },
          // A later, more specific capture wins where they overlap.
          { from: 9, to: 14, capture: "string" },
        ],
      },
    ]);
    const code = root.querySelector<HTMLElement>(".md-pre");
    expect(code?.textContent).toBe(text);
    expect(code?.querySelector(".cm-kw")?.textContent).toBe("Class:");
    expect(code?.querySelector(".cm-str")?.textContent).toBe("Pizza");
  });

  it("a_table_shows_its_head_its_cells_and_their_alignment", () => {
    const cell = (text: string) => [{ type: "Text" as const, text, bold: false, italic: false }];
    const root = render([{ type: "Table", gap: 0, align: ["None", "Right"], head: [cell("a"), cell("b")], rows: [[cell("1"), []]] }]);
    expect([...root.querySelectorAll('[role="columnheader"]')].map((it) => it.textContent)).toEqual(["a", "b"]);
    const cells = [...root.querySelectorAll<HTMLElement>('[role="table"] [role="cell"]')];
    expect(cells.map((it) => it.textContent)).toEqual(["1", ""]);
    expect(cells.map((it) => it.style.textAlign)).toEqual(["", "right"]);
  });

  it("a_code_block_without_highlights_is_its_text", () => {
    expect(codeRuns("plain", [])).toEqual([{ text: "plain", cls: null }]);
    expect(codeRuns("", [])).toEqual([]);
    expect(codeRuns("ab", [{ from: 0, to: 1, capture: "unknown.capture" }])).toEqual([{ text: "ab", cls: null }]);
  });

  it("formulas_are_typeset_and_an_invalid_one_stays_as_written", () => {
    const math = (tex: string, display: boolean): TextBlock => ({ type: "Paragraph", gap: 0, runs: [{ type: "Math", display, tex }] });
    const root = render([math("\\pi r^2", false), math("\\sum_{i=1}^n i", true), math("\\frac{1}{", false)]);
    const set = root.querySelectorAll<HTMLElement>(".md-m");
    expect(set).toHaveLength(2);
    expect(set[0].querySelector(".katex")).not.toBeNull();
    expect(set[0].title).toBe("\\pi r^2");
    expect(set[1].classList.contains("md-md")).toBe(true);
    // KaTeX could not read it: the TeX as written, not red.
    const raw = root.querySelectorAll<HTMLElement>(".md-c");
    expect(raw[raw.length - 1].textContent).toBe("$\\frac{1}{$");
    expect(root.querySelector(".katex-error")).toBeNull();
  });

  it("a_display_formula_within_text_stays_in_its_line", () => {
    const root = render([{ type: "Paragraph", gap: 0, runs: [{ type: "Text", text: "a ", bold: false, italic: false }, { type: "Math", display: true, tex: "x" }] }]);
    const set = root.querySelector<HTMLElement>(".md-m");
    expect(set?.classList.contains("md-md")).toBe(false);
    expect(set?.querySelector(".katex-display")).toBeNull();
  });

  it("a_formula_with_huge_sizes_stays_small", () => {
    // Sizes beyond the bound are clamped by KaTeX; the box stays small.
    const set = document.createElement("div");
    set.innerHTML = formula("\\rule{99999em}{99999em}", false) ?? "";
    const styled = [...set.querySelectorAll<HTMLElement>("[style]")].map((e) => e.getAttribute("style") ?? "");
    expect(styled.some((s) => /99999/.test(s))).toBe(false);
  });

  it("a_formula_makes_no_active_html", () => {
    // Asking for a link: not set, shown as written.
    expect(formula("\\href{javascript:alert(1)}{x}", false)).toBeNull();
    expect(formula("\\url{https://e.org}", false)).toBeNull();
    const set = document.createElement("div");
    set.innerHTML = formula("\\text{<script>alert(1)</script>} x^2", false) ?? "";
    expect(set.querySelector("script, a, [href], [onload], [onerror]")).toBeNull();
    expect(set.querySelector(".katex")).not.toBeNull();
  });
});

describe("rich text", () => {
  it("rich_text_shows_headings_and_code_blocks", () => {
    const root = render([
      { type: "Heading", gap: 0, level: 1, anchor: null, runs: [{ type: "Text", text: "Title", bold: false, italic: false }] },
      { type: "Code", gap: 1, lang: "ttl", text: ":A a owl:Class .", highlights: [] },
      { type: "Rule", gap: 2 },
      { type: "Quote", blocks: [p("quoted", 1)] },
    ]);
    const heading = root.querySelector<HTMLElement>("[role=heading]");
    expect(heading?.textContent).toBe("Title");
    expect(heading?.getAttribute("aria-level")).toBe("1");
    expect(heading?.classList.contains("md-h1")).toBe(true);
    const code = root.querySelector<HTMLElement>(".md-pre");
    expect(code?.textContent).toBe(":A a owl:Class .");
    expect(code?.dataset.lang).toBe("ttl");
    // Code is text as written: no references, no runs.
    expect(code?.querySelector(".ref")).toBeNull();
    expect(code?.style.marginTop).toBe("1lh");
    expect(root.querySelector<HTMLElement>("[role=separator]")?.style.marginTop).toBe("2lh");
    // The quote carries the gap of its first block, so that its border starts at its text.
    const quote = root.querySelector<HTMLElement>(".md-quote");
    expect(quote?.style.marginTop).toBe("1lh");
    expect(quote?.querySelector<HTMLElement>(".blk")?.style.marginTop).toBe("");
  });

  it("nested_list_items_keep_their_continuation", () => {
    const root = render([
      {
        type: "List",
        start: 3,
        items: [[p("outer"), { type: "List", start: null, items: [[p("inner")]] }, p("outer continued", 1)], [p("next", 1)]],
      },
    ]);
    const items = [...root.querySelectorAll<HTMLElement>(":scope > .blk > .item")];
    expect(items.map((i) => i.querySelector(".bullet")?.textContent)).toEqual(["3.", "4."]);
    // The continuation is a block of the first item, after its nested list; the second item carries its gap.
    expect(items[0]?.textContent).toBe("3.outer•innerouter continued");
    expect(items[1]?.style.marginTop).toBe("1lh");
  });

  it("item_carries_the_gap_of_its_first_block", () => {
    // A code block first in an item, and a list first in a quote: the item and the quote carry the gap, the block
    // inside has none of its own, so that marker and border start at the text.
    const root = render([
      { type: "List", start: null, items: [[{ type: "Code", gap: 2, lang: null, text: "x", highlights: [] }]] },
      { type: "Quote", blocks: [{ type: "List", start: 1, items: [[p("q", 1)]] }] },
    ]);
    const item = root.querySelector<HTMLElement>("[role=listitem]");
    expect(item?.style.marginTop).toBe("2lh");
    expect(item?.querySelector<HTMLElement>(".md-pre")?.style.marginTop).toBe("");
    const quote = root.querySelector<HTMLElement>(".md-quote");
    expect(quote?.style.marginTop).toBe("1lh");
    const inner = quote?.querySelector<HTMLElement>("[role=listitem]");
    expect(inner?.style.marginTop).toBe("");
    expect(inner?.querySelector<HTMLElement>(".blk:not(.bullet)")?.style.marginTop).toBe("");
    // Markers are no text for a screen reader.
    expect(item?.querySelector(".bullet")?.getAttribute("aria-hidden")).toBe("true");
  });
});
