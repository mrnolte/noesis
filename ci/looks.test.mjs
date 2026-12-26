// What a control says by its look alone: that it is disabled, that it has the focus, that the pointer is on it.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { contrast, difference, palettes, rule, seen, styleOf } from "./support/colors.mjs";

const sources = join(fileURLToPath(import.meta.url), "..", "..", "ui", "src");
const read = (path) => readFileSync(join(sources, path), "utf8");
const css = read("lib/theme/tokens.css");

/** How far the color of what is disabled has to look from that of what works (CIEDE2000). */
const APART = 20;

/** The style of each component, by file. */
const styles = () =>
  new Map(
    readdirSync(sources, { recursive: true, encoding: "utf8" })
      .filter((file) => file.endsWith(".svelte"))
      .map((file) => [file.replaceAll("\\", "/"), read(file).match(/<style>([\s\S]*)<\/style>/)?.[1] ?? ""]),
  );

test("what_is_disabled_looks_different_from_what_works", () => {
  const works = { ".ib:disabled": [css, ".ib"], ".cc.rod:not(.on)": [styles().get("lib/row/Characteristics.svelte"), ".cc"], ".mopt:disabled": [styles().get("lib/shell/PickPopup.svelte"), ".mopt"] };
  for (const [disabled, [style, active]] of Object.entries(works)) {
    for (const [theme, tokens] of Object.entries(palettes(css))) {
      const color = (selector) => seen(["var(--bg-island)", rule(style, selector).get("color") ?? "var(--text)"], tokens);
      const apart = difference(color(disabled), color(active));
      assert.ok(apart >= APART, `${theme}: ${disabled} is ${apart.toFixed(1)} from ${active}`);
    }
  }
});

test("what_is_chosen_and_disabled_stays_readable", () => {
  const chosen = styleOf(styles().get("lib/row/Characteristics.svelte"), ["cc", "on", "rod"], ["disabled"]);
  for (const [theme, tokens] of Object.entries(palettes(css))) {
    const has = contrast(seen([chosen.get("color")], tokens), seen(["var(--bg-island)", chosen.get("background")], tokens));
    assert.ok(has >= 4.5, `${theme}: ${has.toFixed(2)}:1`);
  }
});

test("a_bar_that_stands_still_is_as_strong_as_one_that_moves", () => {
  const style = styles().get("lib/shell/ProgressBar.svelte");
  assert.doesNotMatch(style, /opacity/);
});

test("a_problem_is_dark_red_only_where_its_color_stands_alone", () => {
  // The underlines in texts and the marks of the scroll rail; signs and words have the clear red.
  const wrong = [];
  for (const [file, style] of [...styles(), ["tokens.css", css]]) {
    for (const [, property] of style.matchAll(/([\w-]+):[^;{}]*var\(--squiggle-error\)/g)) {
      if (!["text-decoration", "text-decoration-color", "border-bottom", "border-left", "background"].includes(property)) wrong.push(`${file}: ${property}`);
    }
  }
  assert.deepEqual(wrong, []);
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
