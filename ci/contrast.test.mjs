// The colors of the UI against the grounds they stand on. Three lists say which color stands where: text, marks (focus,
// severities, icons) and surfaces that must differ from the one beneath. A new text color joins its list, or a test
// fails. What the lists do not know, a text on a ground of its own, the scenes of the components find.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { GAPS } from "../ui/src/lib/theme/contrast-gaps.ts";
import { asSeen, contrast, difference, labDifference, palettes, parse, rule, seen, SIGHTS } from "./support/colors.mjs";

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
/** The rows of a fix preview, in a dialog. */
const CHANGED = ["--bg-island + --bg-removed", "--bg-island + --bg-added"];

const EVERYWHERE = [...hovered(...AREAS, ...ROWS), ...BOXES, ...AREAS.map((area) => `${area} + --bg-pill`), "--bg-tabbar"];
const CONTENT = [...hovered("--bg-island", "--bg-editor", "--bg-popup", "--bg-popup-problem", ...ROWS), ...BOXES, ...CHANGED];
/** Where problems are listed and explained. */
const PROBLEMS = [...hovered("--bg-island", "--bg-popup", "--bg-popup-problem"), "--bg-select", "--bg-hover"];

const KINDS = ["class", "object", "data", "individual", "annotation", "datatype", "literal", "keyword", "punct", "iri"].map((kind) => `--kind-${kind}`);

/** The text colors and the grounds they stand on. */
const TEXT = [
  { colors: ["--text", "--text-strong", "--text-soft", "--text-muted"], grounds: [...EVERYWHERE, "--bg-tabbar + --hover-tint", "--bg-error"] },
  { colors: ["--text-strong"], grounds: ["--bg-tabbar + --toggle-on"] },
  { colors: ["--text-faint", "--link", "--link-hover"], grounds: [...EVERYWHERE, "--bg-error"] },
  { colors: KINDS, grounds: CONTENT },
  { colors: ["--squiggle-error", "--squiggle-warning", "--squiggle-weak"], grounds: PROBLEMS },
  { colors: ["--diff-removed"], grounds: ["--bg-popup", "--bg-island + --bg-removed"] },
  { colors: ["--diff-added"], grounds: ["--bg-popup", "--bg-island + --bg-added"] },
  { colors: ["--warning"], grounds: [...hovered("--bg-island", "--bg-editor", "--bg-popup", ...ROWS), "--bg-hover", "--bg-select"] },
  { colors: ["--warning-text", "--error-text"], grounds: [...hovered("--bg-env", "--bg-island", "--bg-editor", "--bg-popup"), "--bg-hover", "--bg-select", "--bg-error"] },
  { colors: ["--error"], grounds: [...hovered("--bg-env", "--bg-island", "--bg-popup"), "--bg-select"] },
  { colors: ["--success"], grounds: [...hovered("--bg-island", "--bg-editor", "--bg-focus"), "--bg-hover", "--bg-select"] },
  { colors: ["--info-text"], grounds: ["--bg-island", "--bg-popup", "--bg-info"] },
  { colors: ["--text-on-accent"], grounds: ["--accent", "--accent-hover", "--close-hover"] },
  {
    colors: ["--badge-letter"],
    grounds: ["--badge-object", "--badge-individual", "--badge-datatype", "--badge-ontology", "--badge-iri"],
  },
  { colors: ["--badge-letter-dark"], grounds: ["--badge-class", "--badge-data", "--badge-annotation"] },
];

/** Colors of `color` that need no contrast of text, with the reason. */
const EXEMPT = {
  "--text-dim": "of what is disabled",
  "--folder-fill": "of an icon, a mark",
  "--file-catalog": "of an icon, a mark",
  "--file-other": "of an icon, a mark",
};
/** Backgrounds nothing has to stand out from, with the reason. */
const NO_GROUND = {
  "--bg-dim": "over what a dialog blocks",
  "--bg-drop": "no stronger than the tint of the pointer",
};

/** The colors of highlighted source, where it stands: a plain and the active line, a line that cannot be changed,
 *  text that is not taken, the selection, code blocks. */
const HIGHLIGHTED = {
  colors: [...new Set([...read("lib/source/highlight.css").matchAll(/(?<![\w-])color: ([^;]+);/g)].map((m) => m[1].match(/^var\((--[\w-]+)\)$/)[1]))],
  grounds: ["--bg-editor", "--bg-hover", "--bg-child", "--bg-error", "--bg-select", "--bg-control"],
};

/** What is no text but must be seen, and where. */
const MARKS = [
  { colors: ["--focus"], grounds: [...AREAS, "--bg-tabbar", ...ROWS, "--bg-select", "--bg-hover", "--bg-edit"] },
  // Progress, and where a drag would land.
  { colors: ["--accent"], grounds: AREAS },
  { colors: ["--squiggle-error", "--squiggle-warning", "--squiggle-weak"], grounds: [...CONTENT, "--bg-error"] },
  { colors: ["--folder-fill", "--file-catalog", "--file-other"], grounds: [...hovered("--bg-island", "--bg-popup"), "--bg-env", "--bg-select"] },
  // The edges of the fields.
  { colors: ["--border-input"], grounds: [...AREAS, "--bg-hover"] },
];

/** Surfaces and what lies beneath them: the tab bar in the frame, what is chosen, what is under the pointer. */
const SURFACES = [
  { above: "--bg-tabbar", beneath: ["--bg-env"], limit: SURFACE_LIMIT },
  { above: "--bg-select", beneath: ["--bg-env", "--bg-island", "--bg-editor", "--bg-popup", "--bg-popup-problem"], limit: SURFACE_LIMIT },
  { above: "--hover-tint", beneath: [...AREAS, "--bg-tabbar"], limit: HOVER_LIMIT },
  { above: "--bg-control-hover", beneath: ["--bg-env"], limit: HOVER_LIMIT },
];

/** How far colors with a meaning of their own have to look apart (CIEDE2000) for everyone who sees them. */
const APART = 20;
/** Colors that say which of several things something is. */
const TOLD_APART = [
  ["class", "object", "data", "individual", "annotation", "datatype"].map((kind) => `--kind-${kind}`),
  ["--squiggle-error", "--squiggle-warning", "--squiggle-weak"],
  ["--error", "--warning", "--success"],
  ["--error-text", "--warning-text"],
  ["--diff-removed", "--diff-added"],
];
/** The pairs that cannot be that far apart in their hues while both stay readable: how far they are, for each of
 *  `SIGHTS`. They need something else that tells them apart: the letter of the badge or the place in the statement, the
 *  icon and the name of the severity, the sign of the changed line. */
const CLOSE = {
  dark: {
    "--kind-class --kind-data": [20, 8.3, 5.5],
    "--kind-class --kind-annotation": [5.8, 2.1, 2.2],
    "--kind-class --kind-datatype": [20, 16.8, 20],
    "--kind-object --kind-individual": [20, 16.1, 9.6],
    "--kind-data --kind-annotation": [20, 10.3, 7.8],
    "--kind-data --kind-datatype": [20, 9.9, 20],
    "--kind-individual --kind-datatype": [19.6, 20, 20],
    "--kind-annotation --kind-datatype": [20, 18.6, 20],
    "--squiggle-error --squiggle-warning": [20, 15.2, 20],
    "--error --warning": [20, 12.9, 20],
    "--error-text --warning-text": [20, 12.9, 19.2],
    "--warning --success": [20, 12.8, 7.7],
    "--error --success": [20, 5.4, 16.4],
    "--diff-removed --diff-added": [20, 10.1, 17.1],
  },
  light: {
    "--kind-class --kind-data": [20, 11, 7.5],
    "--kind-class --kind-annotation": [6.1, 3.1, 2],
    "--kind-class --kind-datatype": [20, 16.8, 20],
    "--kind-object --kind-individual": [20, 10.9, 11.7],
    "--kind-data --kind-annotation": [20, 13.9, 9.4],
    "--kind-data --kind-datatype": [20, 11.9, 20],
    "--kind-annotation --kind-datatype": [20, 18.8, 20],
    "--squiggle-error --squiggle-warning": [20, 11.3, 18.7],
    "--error --warning": [20, 14.5, 20],
    "--error-text --warning-text": [20, 15.3, 20],
    "--warning --success": [20, 15.2, 11.5],
    "--error --success": [20, 15.4, 20],
    "--diff-removed --diff-added": [20, 14.8, 17.3],
  },
};

/** What of `list` stays below `limit`, by theme and color, each with its lowest contrast and the ground of it. */
function short(list, limit) {
  const found = [];
  for (const [theme, tokens] of Object.entries(themes)) {
    const lowest = new Map();
    for (const { colors, grounds } of list) {
      for (const color of colors) {
        const ink = parse(`var(${color})`, tokens);
        for (const ground of grounds) {
          const has = contrast(ink, on(tokens, ground));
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

test("how_far_colors_look_apart_agrees_with_the_published_formula", () => {
  // Values of the test data of Sharma, Wu and Dalal (2005), which reach every branch of CIEDE2000.
  for (const [one, other, apart] of [
    [[50, 2.6772, -79.7751], [50, 0, -82.7485], 2.0425],
    [[50, 0, 0], [50, -1, 2], 2.3669],
    [[50, 2.49, -0.001], [50, -2.49, 0.0009], 7.1792],
    [[50, 2.5, 0], [50, 0, -2.5], 4.3065],
    [[60.2574, -34.0099, 36.2677], [60.4626, -34.1751, 39.4387], 1.2644],
    [[22.7233, 20.0904, -46.694], [23.0331, 14.973, -42.5619], 2.0373],
    [[2.0776, 0.0795, -1.135], [0.9033, -0.0636, -0.5514], 0.9082],
  ]) {
    assert.equal(labDifference(one, other).toFixed(4), apart.toFixed(4));
    assert.equal(labDifference(other, one).toFixed(4), apart.toFixed(4));
  }
  assert.equal(difference([255, 255, 255], [0, 0, 0]).toFixed(1), "100.0");
  const [red, green] = [parse("#b04a00"), parse("#6b7300")];
  for (const sight of ["without green", "without red"]) {
    // Greys stay what they are; red and green come close.
    asSeen([120, 120, 120], sight).forEach((c) => assert.ok(Math.abs(c - 120) < 1));
    assert.ok(difference(asSeen(red, sight), asSeen(green, sight)) < difference(red, green) / 2, sight);
  }
  asSeen(red, "full").forEach((c, i) => assert.ok(Math.abs(c - red[i]) < 1e-6));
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
  assert.deepEqual(unknown("text", short([HIGHLIGHTED], TEXT_LIMIT)), []);
});

test("marks_and_focus_stand_out", () => {
  assert.deepEqual(unknown("mark", short(MARKS, MARK_LIMIT)), []);
});

test("chosen_and_hovered_rows_differ_from_their_ground", () => {
  assert.deepEqual(unknown("surface", flat()), []);
});

test("colors_with_a_meaning_of_their_own_look_different_to_everyone", () => {
  const sights = Object.keys(SIGHTS);
  const wrong = [];
  for (const [theme, tokens] of Object.entries(themes)) {
    const close = { ...CLOSE[theme] };
    for (const [one, other] of TOLD_APART.flatMap((group) => group.flatMap((a, i) => group.slice(i + 1).map((b) => [a, b])))) {
      const name = `${one} ${other}`;
      const has = sights.map((sight) => difference(asSeen(on(tokens, one), sight), asSeen(on(tokens, other), sight)));
      const least = close[name] ?? sights.map(() => APART);
      if (has.some((apart, i) => apart < least[i])) wrong.push(`${theme}: ${name} are ${has.map((d) => d.toFixed(1)).join(", ")} apart, not ${least.join(", ")}`);
      else if (close[name] && has.every((apart) => apart >= APART)) wrong.push(`${theme}: ${name} are far enough apart`);
      delete close[name];
    }
    wrong.push(...Object.keys(close).map((name) => `${theme}: ${name} is no pair`));
  }
  assert.deepEqual(wrong, []);
});

test("a_known_gap_that_is_closed_must_go", () => {
  const found = { text: short([...TEXT, HIGHLIGHTED], TEXT_LIMIT), mark: short(MARKS, MARK_LIMIT), surface: flat() };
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
  const known = new Set([...text, ...Object.keys(EXEMPT)]);
  assert.deepEqual([...used].filter(([name]) => !known.has(name)).map(([name, file]) => `${name} (${file})`), []);
  assert.deepEqual([...text, ...Object.keys(EXEMPT)].filter((name) => !used.has(name)), [], "listed, but no text has it");
});

test("every_ground_is_checked", () => {
  const { dark } = palettes(css);
  const listed = [...TEXT, HIGHLIGHTED, ...MARKS].flatMap(({ grounds }) => grounds).concat(SURFACES.flatMap(({ above, beneath }) => [above, ...beneath]));
  const known = new Set([...listed.flatMap(layers), ...Object.keys(NO_GROUND)]);
  const grounds = [...dark.keys()].filter((name) => /^--(bg-|hover-tint$|toggle-on$)/.test(name));
  assert.deepEqual(grounds.filter((name) => !known.has(name)), []);
});

/** The style of each component, by file. */
const styles = () =>
  new Map(
    readdirSync(sources, { recursive: true, encoding: "utf8" })
      .filter((file) => file.endsWith(".svelte"))
      .map((file) => [file.replaceAll("\\", "/"), read(file).match(/<style>([\s\S]*)<\/style>/)?.[1] ?? ""]),
  );

test("what_is_disabled_looks_different_from_what_works", () => {
  const works = { ".ib:disabled": [css, ".ib"], ".cc.rod": [styles().get("lib/row/Characteristics.svelte"), ".cc"], ".mopt:disabled": [styles().get("lib/shell/PickPopup.svelte"), ".mopt"] };
  for (const [disabled, [style, active]] of Object.entries(works)) {
    for (const [theme, tokens] of Object.entries(themes)) {
      const color = (selector) => seen(["var(--bg-island)", rule(style, selector).get("color") ?? "var(--text)"], tokens);
      const apart = difference(color(disabled), color(active));
      assert.ok(apart >= APART, `${theme}: ${disabled} is ${apart.toFixed(1)} from ${active}`);
    }
  }
});

test("the_focus_shows_on_what_is_chosen", () => {
  // The edge of a chosen control has the color of the focus and hides an outline drawn on it.
  const hidden = [];
  for (const [file, style] of styles()) {
    for (const [, selector] of style.matchAll(/([.\w-]+\.on) \{[^}]*border-color: var\(--focus\)/g)) {
      const offset = rule(style, `${selector}:focus-visible`).get("outline-offset");
      if (offset === undefined || offset === "-1px") hidden.push(`${file}: ${selector}`);
    }
  }
  assert.deepEqual(hidden, []);
});

test("the_tint_of_the_pointer_is_the_same_everywhere", () => {
  // A variable reaches everything inside: a row that gave up the tint so would take it from its buttons as well.
  assert.deepEqual([...styles()].filter(([, style]) => /--hover-tint\s*:/.test(style)).map(([file]) => file), []);
});
