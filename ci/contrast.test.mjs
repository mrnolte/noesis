// The colors of the UI against the grounds they stand on. Three lists say which color stands where: text, marks (focus,
// severities, icons) and surfaces that must differ from the one beneath. A new text color joins its list, or a test
// fails. What the lists do not know, a text on a ground of its own, the scenes of the components find.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { GAPS } from "../ui/src/lib/theme/contrast-gaps.ts";
import { contrast, palettes, parse, rule, seen } from "./support/colors.mjs";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const sources = join(root, "ui", "src");
const read = (path) => readFileSync(join(sources, path), "utf8");
const css = read("lib/theme/tokens.css");
const { "light by the system": _, ...themes } = palettes(css);

/** Text at any size. */
const TEXT_LIMIT = 4.5;
/** What is no text but must be seen (WCAG 1.4.11). */
const MARK_LIMIT = 3;
/** A surface against the one beneath: a little less than the least the design itself sets (islands in the frame). */
const SURFACE_LIMIT = 1.15;
/** Under the pointer, which shows the place as well. */
const HOVER_LIMIT = 1.1;

/** A ground is its layers, the lowest first, joined by ` + `. */
const layers = (ground) => ground.split(" + ");
const on = (tokens, ground) => seen(layers(ground).map((layer) => (layer.startsWith("--") ? `var(${layer})` : layer)), tokens);
/** Each of `grounds` as it is and under the pointer. */
const hovered = (...grounds) => grounds.flatMap((ground) => [ground, `${ground} + --hover-tint`]);

const AREAS = ["--bg-env", "--bg-island", "--bg-editor", "--bg-popup", "--bg-popup-problem"];
/** Rows with a color of their own: nested, out of date, added, with the focus, of a cycle. */
const ROWS = ["--bg-child", "--bg-stale", "--bg-add", "--bg-focus", "--bg-warning"];
/** Boxes, fields and marked text; a chosen row takes no tint of the pointer. */
const BOXES = ["--bg-select", "--bg-hover", "--bg-control", "--bg-sunken", "--bg-edit", "--bg-hit"];
const CODE = ["--bg-editor + --code-bg", "--bg-island + --code-bg", "--bg-popup + --code-bg"];
/** The rows of a fix preview, in a dialog. */
const CHANGED = ["--bg-island + color-mix(in srgb, var(--diff-removed) 26%, transparent)", "--bg-island + color-mix(in srgb, var(--diff-added) 28%, transparent)"];

const EVERYWHERE = [...hovered(...AREAS, ...ROWS), ...BOXES, ...AREAS.map((area) => `${area} + --bg-pill`), "--bg-tabbar"];
const CONTENT = [...hovered("--bg-island", "--bg-editor", "--bg-popup", "--bg-popup-problem", ...ROWS), ...BOXES, ...CODE, ...CHANGED];
/** Where problems are listed and explained. */
const PROBLEMS = [...hovered("--bg-island", "--bg-popup", "--bg-popup-problem"), "--bg-select", "--bg-hover"];

const KINDS = ["class", "object", "data", "individual", "annotation", "datatype", "literal", "keyword", "punct", "iri"].map((kind) => `--kind-${kind}`);

/** The text colors and the grounds they stand on. */
const TEXT = [
  { colors: ["--text", "--text-strong", "--text-soft", "--text-muted"], grounds: [...EVERYWHERE, "--bg-tabbar + --hover-tint"] },
  { colors: ["--text-faint", "--link", "--link-hover"], grounds: EVERYWHERE },
  { colors: KINDS, grounds: CONTENT },
  { colors: ["--squiggle-error", "--squiggle-warning", "--squiggle-weak"], grounds: PROBLEMS },
  { colors: ["--diff-removed", "--diff-added"], grounds: ["--bg-popup", ...CHANGED] },
  { colors: ["--warning"], grounds: [...hovered("--bg-island", "--bg-editor", "--bg-popup", ...ROWS), "--bg-hover", "--bg-select"] },
  { colors: ["--warning-text", "--error-text"], grounds: [...hovered("--bg-env", "--bg-island", "--bg-editor", "--bg-popup"), "--bg-hover", "--bg-select", "--bg-error"] },
  { colors: ["--error"], grounds: [...hovered("--bg-env", "--bg-island", "--bg-popup"), "--bg-select"] },
  { colors: ["--success"], grounds: [...hovered("--bg-island", "--bg-editor", "--bg-focus"), "--bg-hover", "--bg-select"] },
  // The text of a row out of date fades.
  { colors: ["--text", "--text-soft", ...KINDS], grounds: hovered("--bg-stale"), opacity: 0.6 },
  // The numbers of the lines of a source text.
  { colors: ["--text-dim"], grounds: ["--bg-editor"] },
  { colors: ["--info-text"], grounds: ["--bg-island", "--bg-popup", "--bg-info"] },
  { colors: ["--accent"], grounds: ["--bg-island"] },
  { colors: ["--text-on-accent"], grounds: ["--accent", "--accent-hover", "--close-hover"] },
  {
    colors: ["--badge-letter"],
    grounds: ["--badge-class", "--badge-object", "--badge-data", "--badge-individual", "--badge-annotation", "--badge-datatype", "--badge-ontology", "--border-field-hover"],
  },
];

/** The colors of highlighted source, where it stands: a plain and the active line, a line that cannot be changed, the
 *  selection, code blocks. */
const HIGHLIGHTED = {
  colors: [...new Set([...read("lib/source/highlight.css").matchAll(/(?<![\w-])color: ([^;]+);/g)].map((m) => m[1].match(/^var\((--[\w-]+)\)$/)[1]))],
  grounds: ["--bg-editor", "--bg-hover", "--bg-child", "--bg-select", ...CODE],
};

/** The same on a line that cannot be changed, which fades. */
const LOCKED = { ...HIGHLIGHTED, grounds: ["--bg-child"], opacity: 0.85 };

/** What is no text but must be seen, and where. */
const MARKS = [
  { colors: ["--accent"], grounds: [...AREAS, "--bg-tabbar", ...ROWS, "--bg-select", "--bg-hover", "--bg-edit"] },
  { colors: ["--squiggle-error", "--squiggle-warning", "--squiggle-weak"], grounds: CONTENT },
  { colors: ["--folder-fill", "--file-catalog", "--file-other"], grounds: [...hovered("--bg-island", "--bg-popup"), "--bg-env", "--bg-select"] },
];

/** Surfaces and what lies beneath them: the tab bar in the frame, what is chosen, what is under the pointer. */
const SURFACES = [
  { above: "--bg-tabbar", beneath: ["--bg-env"], limit: SURFACE_LIMIT },
  { above: "--bg-hover", beneath: ["--bg-popup-problem"], limit: SURFACE_LIMIT },
  { above: "--bg-select", beneath: ["--bg-env", "--bg-island", "--bg-editor", "--bg-popup"], limit: SURFACE_LIMIT },
  { above: "--hover-tint", beneath: ["--bg-env", "--bg-island", "--bg-editor", "--bg-tabbar"], limit: HOVER_LIMIT },
  { above: "--bg-hover", beneath: ["--bg-island", "--bg-popup"], limit: HOVER_LIMIT },
  { above: "--bg-ref-hover", beneath: ["--bg-env", "--bg-popup"], limit: HOVER_LIMIT },
  { above: "--bg-control-hover", beneath: ["--bg-env"], limit: HOVER_LIMIT },
];

/** What of `list` stays below `limit`, by theme and color, each with its lowest contrast and the ground of it. */
function short(list, limit) {
  const found = [];
  for (const [theme, tokens] of Object.entries(themes)) {
    const lowest = new Map();
    for (const { colors, grounds, opacity = 1 } of list) {
      for (const color of colors) {
        const [r, g, b, a] = parse(`var(${color})`, tokens);
        for (const ground of grounds) {
          const has = contrast([r, g, b, a * opacity], on(tokens, ground));
          if (has < limit && has < (lowest.get(color)?.has ?? limit)) lowest.set(color, { theme, color, ground, has });
        }
      }
    }
    found.push(...lowest.values());
  }
  return found;
}

/** The surfaces that do not differ enough from what is beneath. */
const flat = () =>
  Object.entries(themes).flatMap(([theme, tokens]) =>
    SURFACES.flatMap(({ above, beneath, limit }) =>
      beneath.map((ground) => ({ theme, color: `${above} on ${ground}`, ground, has: contrast(on(tokens, `${ground} + ${above}`), on(tokens, ground)), limit })),
    ).filter(({ has, limit }) => has < limit),
  );

const line = ({ theme, color, ground, has }) => `${theme}: ${color} has ${has.toFixed(2)}:1 on ${ground}`;
/** The misses of `found` that are no known gap. */
const unknown = (of, found) => found.filter(({ theme, color }) => !GAPS.some((gap) => gap.of === of && gap.theme === theme && gap.color === color)).map(line);

test("a_translucent_color_counts_as_it_looks_on_its_ground", () => {
  assert.equal(Math.round(contrast("#ffffff", "#000000")), 21);
  assert.equal(contrast("#3574f0", "#3574f0"), 1);
  assert.deepEqual(parse("#fff"), [255, 255, 255, 1]);
  assert.deepEqual(seen(["#000000", "rgba(255, 255, 255, 0.2)"]), [51, 51, 51, 1]);
  assert.equal(contrast("rgba(255, 255, 255, 0.2)", "#000000"), contrast("#333333", "#000000"));
  assert.equal(contrast("rgba(0, 0, 0, 0)", "#6a6e76"), 1);
  const tokens = new Map([["--ink", "#102030"], ["--name", "var(--ink)"]]);
  assert.deepEqual(parse("color-mix(in srgb, var(--name) 25%, transparent)", tokens), [16, 32, 48, 0.25]);
  // Without a ground a translucent color has no look, and an unknown variable is no color.
  assert.throws(() => seen(["rgba(0, 0, 0, 0.5)"]), /nothing is known below/);
  assert.throws(() => parse("var(--missing)", tokens), /not a color/);
});

test("both_light_palettes_are_the_same", () => {
  const { light, "light by the system": system } = palettes(css);
  assert.deepEqual(Object.fromEntries(system), Object.fromEntries(light));
});

test("text_is_readable_on_every_ground_it_stands_on", () => {
  assert.deepEqual(unknown("text", short(TEXT, TEXT_LIMIT)), []);
});

test("highlighted_source_is_readable_on_plain_and_active_lines", () => {
  assert.ok(HIGHLIGHTED.colors.length > 4);
  assert.deepEqual(unknown("text", short([HIGHLIGHTED, LOCKED], TEXT_LIMIT)), []);
});

test("marks_and_focus_stand_out", () => {
  assert.deepEqual(unknown("mark", short(MARKS, MARK_LIMIT)), []);
});

test("chosen_and_hovered_rows_differ_from_their_ground", () => {
  assert.deepEqual(unknown("surface", flat()), []);
});

test("a_known_gap_that_is_closed_must_go", () => {
  const found = { text: short([...TEXT, HIGHLIGHTED, LOCKED], TEXT_LIMIT), mark: short(MARKS, MARK_LIMIT), surface: flat() };
  const now = Object.entries(found).flatMap(([of, misses]) => misses.map(({ theme, color, has }) => ({ theme, of, color, was: Math.floor(has * 100) / 100 })));
  const sorted = (gaps) => gaps.map(({ theme, of, color, was }) => `${theme} ${of} ${color} ${was}`).sort();
  assert.deepEqual(sorted(GAPS), sorted(now));
});

/** The variables the UI draws text in: `color` in styles and style objects. */
function textColors() {
  const used = new Map();
  for (const file of readdirSync(sources, { recursive: true, encoding: "utf8" })) {
    if (!/\.(ts|svelte|css)$/.test(file) || /\.(test|scene)\.ts$/.test(file)) continue;
    for (const [, value] of read(file).matchAll(/(?<![\w-])color\s*:\s*["']?([^;"'{}]+)/g)) {
      for (const [, name] of value.matchAll(/var\((--[\w-]+)/g)) used.set(name, file.replaceAll("\\", "/"));
    }
  }
  return used;
}

test("every_text_color_is_checked", () => {
  const used = textColors();
  const text = [...TEXT, HIGHLIGHTED].flatMap(({ colors }) => colors);
  const known = new Set([...text, ...MARKS.flatMap(({ colors }) => colors)]);
  assert.deepEqual([...used].filter(([name]) => !known.has(name)).map(([name, file]) => `${name} (${file})`), []);
  assert.deepEqual(text.filter((name) => !used.has(name)), [], "listed, but no text has it");
});
