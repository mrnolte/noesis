// The UI build lists what it read, and the incremental build hashes that list: changing only one HTML page or only
// an asset outside the UI folder changes the hash.

import assert from "node:assert/strict";
import { existsSync, mkdtempSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { buildInputs, freshness, inputOf, inputsHash, isComplete, listedInputs, listedOutputs, settle } from "../ui/scripts/build-inputs.mjs";

const ui = fileURLToPath(new URL("../ui/", import.meta.url));
const vite = await import(pathToFileURL(createRequire(join(ui, "package.json")).resolve("vite")).href);

let dir = "";
let root = "";

/** A small project like the UI: pages of their own, a script importing an SVG from outside its folder as text. The
 *  tests share it and run in order (`node:test` runs a file's tests one after the other): later ones see what earlier
 *  ones changed, which none of them depends on except where it says so. */
before(async () => {
  dir = mkdtempSync(join(tmpdir(), "noesis-build-inputs-"));
  root = join(dir, "ui");
  mkdirSync(join(root, "src"), { recursive: true });
  mkdirSync(join(dir, "icons"));
  const page = (script) => `<!doctype html><html><body><script type="module" src="${script}"></script></body></html>\n`;
  writeFileSync(join(root, "index.html"), page("/src/main.js"));
  writeFileSync(join(root, "tool.html"), page("/src/main.js"));
  writeFileSync(join(root, "editor.html"), page("/src/other.js"));
  writeFileSync(join(root, "src", "main.js"), 'import logo from "../../icons/Noesis.svg?raw";\ndocument.body.innerHTML = logo;\n');
  writeFileSync(join(root, "src", "other.js"), 'document.title = "other";\n');
  writeFileSync(join(dir, "icons", "Noesis.svg"), '<svg xmlns="http://www.w3.org/2000/svg"/>\n');
  await vite.build({
    root,
    configFile: false,
    logLevel: "silent",
    plugins: [buildInputs()],
    build: { rollupOptions: { input: { main: "index.html", tool: "tool.html", editor: "editor.html" } } },
  });
});

after(() => {
  if (dir) rmSync(dir, { recursive: true, force: true });
});

test("the_build_lists_its_pages_sources_and_assets_outside_its_folder", () => {
  assert.deepEqual(listedInputs(root), ["../icons/Noesis.svg", "editor.html", "index.html", "src/main.js", "src/other.js", "tool.html"]);
});

test("changing_only_one_page_or_only_the_outside_asset_changes_the_hash", () => {
  const files = listedInputs(root) ?? [];
  const base = inputsHash(root, files);
  assert.equal(inputsHash(root, files), base);
  for (const [file, text] of [
    ["tool.html", "<!doctype html><p>tool</p>\n"],
    ["editor.html", "<!doctype html><p>editor</p>\n"],
    ["../icons/Noesis.svg", '<svg xmlns="http://www.w3.org/2000/svg"><g/></svg>\n'],
  ]) {
    const path = join(root, file);
    writeFileSync(path, text);
    assert.notEqual(inputsHash(root, files), base, file);
  }
});

test("a_listed_input_that_appears_or_goes_changes_the_hash", () => {
  const files = [...(listedInputs(root) ?? []), "src/later.js"];
  const missing = inputsHash(root, files);
  writeFileSync(join(root, "src", "later.js"), "");
  const present = inputsHash(root, files);
  assert.notEqual(present, missing);
  rmSync(join(root, "src", "later.js"));
  assert.equal(inputsHash(root, files), missing);
  rmSync(join(root, "src", "other.js"));
  assert.notEqual(inputsHash(root, files), missing);
  writeFileSync(join(root, "src", "other.js"), 'document.title = "other";\n');
});

test("virtual_modules_packages_and_queries_are_not_inputs_of_their_own", () => {
  mkdirSync(join(root, "node_modules", "x"), { recursive: true });
  writeFileSync(join(root, "node_modules", "x", "index.js"), "");
  assert.equal(inputOf(root, "\0vite/preload-helper"), null);
  assert.equal(inputOf(root, join(root, "node_modules", "x", "index.js")), null);
  assert.equal(inputOf(root, `${join(root, "src", "main.js")}?raw`), "src/main.js");
  assert.equal(inputOf(root, join(root, "src", "missing.js")), null);
});

test("without_a_list_of_the_last_build_there_is_nothing_to_compare", () => {
  assert.equal(listedInputs(join(dir, "nothing")), null);
});

/** The files of `path` (a folder), recursively, without packages. */
function sources(path) {
  return readdirSync(path, { withFileTypes: true }).flatMap((entry) => {
    const full = join(path, entry.name);
    if (entry.isDirectory()) return entry.name === "node_modules" ? [] : sources(full);
    return [full];
  });
}

/** Whether CSS `text` reaches a file of its own (`@import`, `url()`), which resolves relative to it unless it names a
 *  package (scoped, or a folder of `packages`), a `data:` or web address or a fragment. */
function cssReachesFiles(text, packages) {
  const targets = [...text.matchAll(/@import\s+(?:url\(\s*)?["']([^"']+)["']|url\(\s*["']?([^"')\s]+)/g)].map((m) => m[1] ?? m[2]);
  return targets.some((target) => {
    if (/^(data:|https?:|#)/i.test(target)) return false;
    const first = target.split("/")[0];
    return !(first.startsWith("@") || (first !== "" && first !== "." && first !== ".." && existsSync(join(packages, first))));
  });
}

test("css_that_reaches_files_of_its_own_is_found", () => {
  const packages = join(dir, "packages");
  mkdirSync(join(packages, "katex"), { recursive: true });
  for (const own of ['@import "./tokens.css";', '@import "tokens.css";', "background: url(../img/a.png);", "background: url(img/a.png);", "src: url('/fonts/a.woff2');"]) {
    assert.equal(cssReachesFiles(own, packages), true, own);
  }
  for (const other of ['src: url("@fontsource/inter/a.woff2");', '@import "katex/dist/katex.min.css";', "background: url(data:image/svg+xml,abc);", "src: url(https://e.org/a.woff2);", "fill: url(#g);"]) {
    assert.equal(cssReachesFiles(other, packages), false, other);
  }
});

test("the_ui_reaches_no_files_through_css_alone", () => {
  const found = sources(join(ui, "src"))
    .filter((file) => /\.(css|svelte)$/.test(file))
    .filter((file) => cssReachesFiles(readFileSync(file, "utf8"), join(ui, "node_modules")));
  assert.deepEqual(found, [], "an input the build does not list: import it from a script instead");
});

test("a_build_is_fresh_until_an_input_changes_and_not_after_a_change_while_it_built", () => {
  // No stamp yet: build.
  assert.equal(freshness(root).fresh, false);
  settle(root, freshness(root));
  assert.equal(freshness(root).fresh, true);
  writeFileSync(join(root, "tool.html"), "<!doctype html><p>changed again</p>\n");
  const was = freshness(root);
  assert.equal(was.fresh, false);
  settle(root, was);
  assert.equal(freshness(root).fresh, true);
  // Changed while it built: the build may not have it, so the next run builds.
  const during = freshness(root);
  writeFileSync(join(root, "editor.html"), "<!doctype html><p>while building</p>\n");
  settle(root, during);
  assert.equal(freshness(root).fresh, false);
});

test("a_missing_page_or_script_requires_a_rebuild", () => {
  settle(root, freshness(root));
  assert.equal(freshness(root).fresh, true);
  const outputs = listedOutputs(root) ?? [];
  assert.ok(outputs.some((file) => file.endsWith(".js")), "the build lists its scripts");
  for (const page of ["index.html", "tool.html", "editor.html"]) assert.ok(outputs.includes(page), page);
  for (const file of outputs) {
    const path = join(root, "dist", file);
    const content = readFileSync(path);
    rmSync(path);
    assert.equal(freshness(root).fresh, false, file);
    assert.equal(isComplete(root), false, file);
    writeFileSync(path, content);
    assert.equal(freshness(root).fresh, true, file);
  }
});

test("a_build_without_a_list_of_its_files_is_not_complete", () => {
  const list = join(root, "dist", ".outputs.json");
  const content = readFileSync(list);
  try {
    writeFileSync(list, "[]");
    assert.equal(isComplete(root), false);
    rmSync(list);
    assert.equal(isComplete(root), false);
    assert.equal(freshness(root).fresh, false);
  } finally {
    writeFileSync(list, content);
  }
});

test("the_build_of_the_ui_makes_every_page_of_its_folder", async () => {
  const loaded = await vite.loadConfigFromFile({ command: "build", mode: "production" }, join(ui, "vite.config.ts"), ui, "silent");
  const pages = Object.values(loaded?.config.build?.rollupOptions?.input ?? {}).sort();
  assert.deepEqual(pages, readdirSync(ui).filter((name) => name.endsWith(".html")).sort());
});
