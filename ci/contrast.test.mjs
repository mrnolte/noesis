// The colors of the UI against the grounds they stand on.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { contrast, palettes, parse, seen } from "./support/colors.mjs";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const css = readFileSync(join(root, "ui", "src", "lib", "theme", "tokens.css"), "utf8");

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
