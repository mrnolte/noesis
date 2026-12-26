// Sizes, radii, shadows, colors and layers of the UI come from the tokens of `ui/src/lib/theme/tokens.css`: a value
// written beside its token drifts from it, one without a token splits the look, and a layer number outside the one
// order of `--z-…` lands above or below the wrong thing. Numbers the scripts keep for the same lengths (a row height
// for virtual lists, the room of the scroll bar) must equal their token.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { contrast, palettes, rule } from "./support/colors.mjs";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const sources = join(root, "ui", "src");
const TOKENS = "lib/theme/tokens.css";

/** Values that keep their number, each with its reason. `value` absent: every value of that kind in the file. */
const EXCEPTIONS = [
  {
    file: "lib/settings/ThemeCards.svelte",
    kind: "color",
    reason: "the previews of the theme choice show each theme whichever one is active",
  },
  { file: "welcome/Welcome.svelte", kind: "font-size", value: "14px", reason: "the one heading of the welcome page" },
  { file: "lib/shell/recent.ts", kind: "color", reason: "avatar colors of recent projects, the same in both themes" },
  {
    file: "lib/icons.ts",
    kind: "color",
    reason: "an SVG drawn into an image, where the variables of the page do not reach",
  },
  { file: "lib/shell/Avatar.svelte", kind: "font-size", reason: "the letters follow the size of the avatar" },
  { file: "splash/Splash.svelte", kind: "font-size", value: "20px", reason: "the one title of the splash screen" },
  { file: "App.svelte", kind: "font-size", value: "22px", reason: "the one title of the empty window" },
  { file: "lib/bench/DataViewBench.svelte", kind: "font-size", value: "15px", reason: "measuring page, not the app" },
];

function* files(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) yield* files(path);
    else if (/\.(ts|svelte|css)$/.test(entry.name) && !/\.(test|scene)\.ts$/.test(entry.name)) yield path;
  }
}

const DECLARATION =
  /(?<![\w-])(font-size|border(?:-(?:top|bottom)-(?:left|right))?-radius|box-shadow|z-index)\s*:\s*([^;{}"`]*)/g;
const SCRIPT_STYLE = /\b(fontSize|borderRadius|boxShadow|zIndex)\s*:\s*["'`]([^"'`]*)["'`]/g;
/** A color written out; not a link fragment, an SVG reference or the id of a selector (before `{` or in a query). */
const HEX =
  /(?<![\w&{#-]|href=["']|url\(|(?:closest|querySelector(?:All)?)\(["'`][^"'`]*)#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b(?!\s*\{)/g;
const KIND = {
  "font-size": "font-size",
  fontSize: "font-size",
  "box-shadow": "shadow",
  boxShadow: "shadow",
  "z-index": "layer",
  zIndex: "layer",
};

/** The lengths of a CSS value outside functions (`var`, `calc`, colors). */
function lengths(value) {
  let bare = value;
  for (let before = ""; before !== bare; ) {
    before = bare;
    bare = bare.replace(/[\w-]+\([^()]*\)/g, " ");
  }
  return [...bare.matchAll(/(?<![\w.#-])(-?\d*\.?\d+)(px|rem|pt)?(?![\w%.])/g)].map((m) => ({
    number: Number(m[1]),
    unit: m[2] ?? "",
  }));
}

/** Whether `value` of a declaration of `kind` is written as a number where a token belongs. */
function offToken(kind, value) {
  const v = value.trim();
  switch (kind) {
    case "font-size":
      // Relative sizes (`em`, `%`) follow the size around them.
      return lengths(v).some((l) => l.unit !== "" && l.number !== 0);
    case "radius":
      // One and two pixels round the ends of lines and marks; `50%` makes a circle.
      return lengths(v).some((l) => l.unit === "px" && l.number > 2);
    case "shadow":
      // A layer with a blur is a shadow; one without (`inset 0 0 0 1px`, `0 0 0 1px`) is an edge or a ring.
      return splitLayers(v).some((layer) => {
        const ls = lengths(layer);
        return ls.length >= 3 && ls[2].number !== 0;
      });
    case "layer":
      return /^\d+$/.test(v) && Number(v) > 9;
    default:
      return false;
  }
}

function splitLayers(value) {
  const layers = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < value.length; i++) {
    if (value[i] === "(") depth++;
    else if (value[i] === ")") depth--;
    else if (value[i] === "," && depth === 0) {
      layers.push(value.slice(start, i));
      start = i + 1;
    }
  }
  layers.push(value.slice(start));
  return layers;
}

/** The line of `index` in `text`, from 1. */
const lineOf = (text, index) => text.slice(0, index).split("\n").length;

/** The values of `text` written as numbers where a token belongs: `{ line, kind, value }`. */
function offTokens(text) {
  const hits = [];
  for (const pattern of [DECLARATION, SCRIPT_STYLE]) {
    for (const m of text.matchAll(pattern)) {
      const kind = KIND[m[1]] ?? "radius";
      const value = m[2].trim().replace(/\s+/g, " ");
      if (offToken(kind, value)) hits.push({ line: lineOf(text, m.index), kind, value });
    }
  }
  for (const m of text.matchAll(HEX)) hits.push({ line: lineOf(text, m.index), kind: "color", value: m[0] });
  return hits.sort((a, b) => a.line - b.line);
}

/** The custom properties `texts` define: in declarations, `style:--name` directives and names set from scripts. */
function definedProperties(texts) {
  const defined = new Set();
  for (const text of texts) {
    for (const m of text.matchAll(/(--[\w-]+)\s*:/g)) defined.add(m[1]);
    for (const m of text.matchAll(/style:(--[\w-]+)/g)) defined.add(m[1]);
    for (const m of text.matchAll(/["'`](--[\w-]+)["'`]/g)) defined.add(m[1]);
  }
  return defined;
}

/** The custom properties `text` reads without a fallback that `defined` lacks: `{ line, name }`. A missing one
 *  silently falls back to the inherited value, as if the declaration were not there. */
function undefinedProperties(text, defined) {
  return [...text.matchAll(/var\((--[\w-]+)\s*\)/g)]
    .filter((m) => !defined.has(m[1]))
    .map((m) => ({ line: lineOf(text, m.index), name: m[1] }));
}

/** The value in pixels of custom property `token` in `css`, or `undefined`. */
function tokenPixels(css, token) {
  const m = css.match(new RegExp(`${token.replace(/[-]/g, "\\-")}\\s*:\\s*(\\d+(?:\\.\\d+)?)px\\s*;`));
  return m ? Number(m[1]) : undefined;
}

/** The number constant `name` exported by `source`, or `undefined`. */
function constant(source, name) {
  const m = source.match(new RegExp(`export const ${name}\\s*=\\s*(\\d+(?:\\.\\d+)?)\\s*;`));
  return m ? Number(m[1]) : undefined;
}

/** Script constants that repeat a token for arithmetic: file, constant, token. */
const MIRRORS = [
  ["lib/view/tables.svelte.ts", "GUARD", "--scroll-guard"],
  ["lib/view/skeleton.ts", "TREE_ROW", "--tree-row"],
];

const read = (name) => readFileSync(join(sources, ...name.split("/")), "utf8");

test("numbers_beside_their_tokens_are_found", () => {
  const kinds = (text) => offTokens(text).map((h) => `${h.kind} ${h.value}`);
  assert.deepEqual(kinds(".a { font-size: 12px; }"), ["font-size 12px"]);
  assert.deepEqual(kinds(".a { font-size: var(--size-ui); font-size: 0.93em; font-size: 0; }"), []);
  assert.deepEqual(kinds(".a { border-radius: 4px; border-top-left-radius: 6px; }"), ["radius 4px", "radius 6px"]);
  assert.deepEqual(kinds(".a { border-radius: 2px; border-radius: 50%; border-radius: inherit; }"), []);
  assert.deepEqual(kinds(".a {\n  box-shadow:\n    0 0 0 1px var(--border),\n    0 8px 24px rgba(0, 0, 0, 0.5);\n}"), [
    "shadow 0 0 0 1px var(--border), 0 8px 24px rgba(0, 0, 0, 0.5)",
  ]);
  assert.deepEqual(kinds(".a { box-shadow: inset 0 0 0 1px var(--accent); box-shadow: inset 3px 0 0 red; }"), []);
  assert.deepEqual(kinds(".a { z-index: 12; z-index: 5; z-index: var(--z-menu); }"), ["layer 12"]);
  assert.deepEqual(kinds(".a { color: #fff; background: #26282c; }"), ["color #fff", "color #26282c"]);
  assert.deepEqual(kinds("{#each rows as row}{/each} <a href='#top'>&#123;</a>"), []);
  // Fragments of links and references in SVG are no colors, a color in a string is one.
  assert.deepEqual(kinds(`<a href="#add">a</a> <a href='#bad'>b</a> <rect fill="url(#fade)" />`), []);
  assert.deepEqual(kinds('const colors = ["#6a4fc4"];'), ["color #6a4fc4"]);
  // Ids in selectors are no colors either.
  assert.deepEqual(kinds('#face { color: red; }\nel.closest("#bad"); document.querySelector(".a #fade");'), []);
  assert.deepEqual(kinds('const theme = { "&": { fontSize: "12.5px" } };'), ["font-size 12.5px"]);
  assert.equal(offTokens("a\n.b {\n  z-index: 40;\n}")[0].line, 3);
});

test("a_variable_read_but_defined_nowhere_is_found", () => {
  const defined = definedProperties([":root { --font-mono: x; }", '<div style:--lead="{LEAD}px">', 'el.style.setProperty("--row", "4px");']);
  assert.deepEqual([...defined].sort(), ["--font-mono", "--lead", "--row"]);
  const found = undefinedProperties(".a { font-family: var(--mono); }\n.b { padding: var(--lead) var(--row); }", defined);
  assert.deepEqual(found, [{ line: 1, name: "--mono" }]);
  // A fallback says the variable may be missing.
  assert.deepEqual(undefinedProperties(".a { right: var(--float-right, 12px); }", defined), []);
});

test("a_constant_that_mirrors_a_token_is_compared_with_it", () => {
  assert.equal(tokenPixels(":root {\n  --scroll-guard: 14px;\n}", "--scroll-guard"), 14);
  assert.equal(tokenPixels(":root { --scroll-guard-x: 14px; }", "--scroll-guard"), undefined);
  assert.equal(constant("/** Room. */\nexport const GUARD = 12;", "GUARD"), 12);
  // A changed token no longer matches the constant.
  assert.notEqual(tokenPixels("--scroll-guard: 14px;", "--scroll-guard"), constant("export const GUARD = 12;", "GUARD"));
});

test("the_ui_takes_sizes_radii_shadows_colors_and_layers_from_its_tokens", () => {
  const found = [];
  const used = new Set();
  for (const path of files(sources)) {
    const name = relative(sources, path).replaceAll("\\", "/");
    if (name === TOKENS) continue;
    for (const hit of offTokens(readFileSync(path, "utf8"))) {
      const exception = EXCEPTIONS.find(
        (e) => e.file === name && e.kind === hit.kind && (e.value === undefined || e.value === hit.value),
      );
      if (exception) used.add(exception);
      else found.push(`${name}:${hit.line}: ${hit.kind} ${hit.value}`);
    }
  }
  assert.deepEqual(found, []);
  assert.deepEqual(
    EXCEPTIONS.filter((e) => !used.has(e)).map((e) => `${e.file} ${e.kind} ${e.value ?? ""}`),
    [],
    "exceptions without a hit",
  );
});

test("the_icon_of_the_focused_tool_window_stands_out_in_both_themes", () => {
  const css = read(TOKENS);
  const button = rule(css, ".ib.on.focus");
  for (const [theme, tokens] of Object.entries(palettes(css))) {
    const found = contrast(button.get("color"), button.get("background"), tokens);
    assert.ok(found >= 3, `${theme}: the icon has ${found.toFixed(2)}:1`);
  }
});

test("the_ui_reads_only_variables_it_defines", () => {
  const texts = new Map([...files(sources)].map((path) => [relative(sources, path).replaceAll("\\", "/"), readFileSync(path, "utf8")]));
  const defined = definedProperties(texts.values());
  const found = [];
  for (const [name, text] of texts) {
    for (const hit of undefinedProperties(text, defined)) found.push(`${name}:${hit.line}: ${hit.name}`);
  }
  assert.deepEqual(found, []);
});

test("constants_of_the_scripts_equal_the_tokens_they_repeat", () => {
  const css = read(TOKENS);
  for (const [file, name, token] of MIRRORS) {
    const value = constant(read(file), name);
    assert.notEqual(value, undefined, `${file}: ${name}`);
    assert.equal(value, tokenPixels(css, token), `${file}: ${name} against ${token}`);
  }
});

/** The value of custom property `token` in `css`. */
const tokenText = (css, token) => css.match(new RegExp(`${token}\\s*:\\s*([^;]+);`))?.[1].trim();

/** The families written out in `text` instead of taken from a token. */
const ownFamilies = (text) =>
  [...text.matchAll(/(?:font-family|fontFamily)\s*:\s*["'`]?([^;"'`][^;{}]*)/g)].map((m) => m[1].trim()).filter((value) => !/^(?:var\(--font-(?:ui|mono)[,)]|inherit)/.test(value));

test("fonts_and_radii_are_those_of_the_design", () => {
  const css = read(TOKENS);
  assert.match(tokenText(css, "--font-ui"), /^-apple-system, BlinkMacSystemFont, "Segoe UI", system-ui\b/);
  assert.match(tokenText(css, "--font-mono"), /^"JetBrains Mono",/);
  const sizes = { "--size-ui": 13, "--size-mono": 12.5, "--size-list": 12, "--radius-control": 5, "--radius-popup": 8, "--radius-island": 10 };
  for (const [token, value] of Object.entries(sizes)) assert.equal(tokenPixels(css, token), value, token);
  // The page starts from the font and size of the UI.
  assert.match(css, /font-family: var\(--font-ui\);\s*font-size: var\(--size-ui\);/);
  assert.deepEqual(ownFamilies('.a { font-family: Arial; font-family: var(--font-ui); font: inherit; }'), ["Arial"]);
  const own = [...files(sources)].flatMap((path) => {
    const name = relative(sources, path).replaceAll("\\", "/");
    return ownFamilies(readFileSync(path, "utf8")).map((value) => `${name}: ${value.split(",")[0]}`);
  });
  // The names of description logics are set in a mathematical font.
  assert.deepEqual(own, ['lib/row/DlName.svelte: Cambria Math"']);
});
