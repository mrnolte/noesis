// The website in `site/`: the licenses of what it is built from, how it is built, and that it shows what the app has.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { namedScenes, scenesIn, screensOf } from "../site/scripts/screens.mjs";
import { contrast } from "./support/colors.mjs";
import { licenseProblems } from "../ui/scripts/check-licenses.mjs";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const read = (path) => readFileSync(join(root, path), "utf8").replaceAll("\r\n", "\n");

const manifest = () => JSON.parse(read("site/package.json"));

test("the_license_check_covers_the_website", () => {
  const check = (packages, notice = read("NOTICE")) => licenseProblems(packages, manifest(), notice);
  assert.deepEqual(check([{ name: "astro", versions: ["1.0.0"], license: "MIT" }]), []);
  assert.deepEqual(check([{ name: "@img/sharp-win32-x64", versions: ["1.0.0"], license: "Apache-2.0 AND LGPL-3.0-or-later" }]), [
    "@img/sharp-win32-x64@1.0.0: license Apache-2.0 AND LGPL-3.0-or-later is not allowed",
  ]);
  // What goes into the pages has its notice.
  assert.deepEqual(
    check([], "nothing"),
    Object.keys(manifest().dependencies).map((name) => `${name} is bundled (dependencies) but not named in NOTICE`),
  );
  assert.match(manifest().scripts["licenses:check"], /check-licenses\.mjs site$/);
  assert.match(/^site-check:.*\n((?: {4}.*\n)+)/m.exec(read("Justfile"))[1], /pnpm -C site licenses:check/);
});

test("the_website_is_built_without_telemetry", () => {
  const { build, ...others } = manifest().scripts;
  assert.match(build, /^node scripts\/astro\.mjs /);
  for (const [name, script] of Object.entries(others)) assert.doesNotMatch(script, /\bastro\b/, name);
  assert.match(read("site/scripts/astro.mjs"), /ASTRO_TELEMETRY_DISABLED: "1"/);
  for (const file of ["Justfile", ".github/workflows/ci.yml"]) assert.doesNotMatch(read(file), /\bastro (build|preview|dev)\b/, file);
});

test("ci_builds_the_website_once_and_takes_the_browser_from_the_cache", () => {
  const recipe = (name) => new RegExp(`^${name}:(.*)\\n((?: {4}.*\\n)*)`, "m").exec(read("Justfile"));
  const builds = (name) => {
    const [, needs, body] = recipe(name) ?? assert.fail(name);
    return body.split("pnpm -C site build").length - 1 + needs.trim().split(/\s+/).filter(Boolean).reduce((sum, need) => sum + builds(need), 0);
  };
  assert.equal(builds("site-accessibility"), 1);
  const job = read(".github/workflows/ci.yml").split(/^  site:\n/m)[1];
  const steps = [...job.matchAll(/\bjust ([\w-]+)/g)].map(([, name]) => name);
  assert.ok(steps.includes("site-check"));
  assert.equal(steps.reduce((sum, name) => sum + builds(name), 0), 1);
  assert.match(job, /site-accessib/);
  assert.match(job, /actions\/cache\/restore@v\d+\n(?:.*\n){1,4}? +key: playwright-\$\{\{ runner\.os \}\}-\$\{\{ hashFiles\('ui\/pnpm-lock\.yaml'\) \}\}[^]*playwright install/);
});

test("the_website_has_the_icon_of_the_app", () => {
  assert.equal(read("site/public/favicon.svg"), read("app/icons/Noesis.svg"));
});

/** The colors of `css` by variable for `theme`, each with the comment after it. */
function colors(css, selector) {
  const block = css.split(`${selector} {`)[1]?.split("\n}")[0];
  assert.ok(block, selector);
  return Object.fromEntries([...block.matchAll(/^\s*(--[\w-]+): (#[0-9a-f]{6});(?: \/\* (--[\w-]+) \*\/)?/gm)].map(([, name, color, token]) => [name, { color, token }]));
}

const THEMES = { dark: [":root", ':root[data-theme="dark"]'], light: [':root[data-theme="light"]', ':root[data-theme="light"]'] };

test("the_website_uses_the_colors_of_the_app", () => {
  for (const [theme, [ours, theirs]] of Object.entries(THEMES)) {
    const tokens = colors(read("ui/src/lib/theme/tokens.css"), theirs);
    const site = colors(read("site/src/styles/theme.css"), ours);
    assert.ok(Object.keys(site).length > 10, theme);
    for (const [name, { color, token }] of Object.entries(site)) assert.equal(color, tokens[token]?.color, `${theme}: ${name} is ${token}`);
  }
});

test("text_on_the_website_has_enough_contrast", () => {
  // Page and dialog, and the frame around them: in the light theme it has a gray of its own.
  const on = { dark: ["black", "gray-6"], light: ["black", "gray-7"] };
  for (const [theme, [ours]] of Object.entries(THEMES)) {
    const site = colors(read("site/src/styles/theme.css"), ours);
    const [page, frame] = on[theme];
    const pairs = [
      ...["white", "gray-1", "gray-2", "gray-3", "text-accent"].map((text) => [text, page]),
      ...["white", "gray-1", "gray-2", "gray-3"].map((text) => [text, frame]),
      ["gray-2", "bg-inline-code"],
      ["text-invert", "text-accent"],
      ["white", "accent-low"],
    ];
    for (const [text, background] of pairs) {
      const found = contrast(...[text, background].map((name) => site[`--sl-color-${name}`].color));
      assert.ok(found >= 4.5, `${theme}: ${text} on ${background} has ${found.toFixed(2)}`);
    }
  }
});

test("every_screenshot_names_a_scene", () => {
  const scenes = readdirSync(join(root, "ui/e2e/scenes")).map((file) => read(`ui/e2e/scenes/${file}`)).join("\n");
  assert.deepEqual(scenesIn('<Screenshot scene="a" alt="b" />\n<Screenshot\n  alt="x"\n  scene="c"\n/>'), ["a", "c"]);
  assert.ok(namedScenes().length > 0);
  for (const scene of namedScenes()) assert.ok(scenes.includes(`\`${scene}-\${look.name}\``), `no scene ${scene}`);
});

test("a_missing_screenshot_fails_when_required", () => {
  const images = { "a-dark.png": 1, "a-light.png": 2, "b-dark.png": 3 };
  assert.deepEqual(screensOf("a", images, true), { dark: 1, light: 2 });
  assert.equal(screensOf("b", images, false), null);
  assert.throws(() => screensOf("b", images, true), /scene b: run `just site-screens`/);
  assert.match(read("site/src/components/Screenshot.astro"), /process\.env\.SITE_SCREENS === "required"/);
});

test("a_screenshot_shows_in_one_theme_only", () => {
  const component = read("site/src/components/Screenshot.astro");
  const classes = [...component.matchAll(/class="(screenshot [^"]*)" src=\{screens\.(\w+)\.src\}/g)].map(([, names, theme]) => [theme, names]);
  assert.deepEqual(classes, [
    ["dark", "screenshot light:sl-hidden"],
    ["light", "screenshot dark:sl-hidden"],
  ]);
  // Rules without a layer win over those of Starlight, also over the one that hides.
  assert.doesNotMatch(/^\.screenshot \{([^}]*)\}/m.exec(read("site/src/styles/theme.css"))[1], /\bdisplay:/);
});
