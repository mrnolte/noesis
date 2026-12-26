// Tests of `ci/site-links.mjs`: `node --test ci/site-links.test.mjs`.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { brokenLinks } from "./site-links.mjs";

const ADDRESS = "https://example.org/noesis/";

/** The broken links of a website with `files` (path to content). */
function broken(files) {
  const dir = mkdtempSync(join(tmpdir(), "noesis-site-links-"));
  try {
    for (const [path, content] of Object.entries(files)) {
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      writeFileSync(join(dir, path), content);
    }
    return brokenLinks(dir, ADDRESS);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a_link_to_a_missing_page_is_found", () => {
  const files = {
    "index.html": '<a href="a/">A</a> <a href="/noesis/a/">A</a> <a href="b/">B</a> <img src="/noesis/x.png">',
    "a/index.html": `<a href="../">up</a> <a href="../A/">other case</a> <a href='../../noesis'>no slash</a>`,
  };
  assert.deepEqual(broken(files), [
    "a/index.html: ../A/ leads to no file",
    "a/index.html: ../../noesis leads out of https://example.org/noesis/",
    "index.html: b/ leads to no file",
    "index.html: /noesis/x.png leads to no file",
  ]);
});

test("a_missing_anchor_is_found", () => {
  const files = {
    "index.html": '<a href="#here">1</a><a href="#">2</a><a href="#gone">3</a><a href="a/#b-c">4</a><a href="a/?q=1#d">5</a><h2 id="here">x</h2>',
    "a/index.html": '<h2 class="x" id="b-c">B &amp; C</h2><!-- <a id="d"> --><script>const s = \'<a id="d" href="nowhere/">\';</script>',
  };
  assert.deepEqual(broken(files), ["index.html: #gone has no such place", "index.html: a/?q=1#d has no such place"]);
});

test("a_link_outside_the_base_is_found", () => {
  assert.deepEqual(broken({ "index.html": '<a href="/a/">1</a><link rel="canonical" href="https://example.org/"/>' }), [
    "index.html: /a/ leads out of https://example.org/noesis/",
    "index.html: https://example.org/ leads out of https://example.org/noesis/",
  ]);
});

test("links_to_other_sites_are_left_alone", () => {
  const page = '<a href="https://other.org/x#y">1</a><a href="mailto:a@example.org">2</a><a href="https://example.org/noesis/">own</a>';
  assert.deepEqual(broken({ "index.html": page, "404.html": '<link rel="canonical" href="https://example.org/noesis/404/">' }), []);
});

test("only_the_page_for_what_is_missing_may_name_itself", () => {
  const link = '<a href="/noesis/404/">x</a>';
  assert.deepEqual(broken({ "index.html": link, "a/index.html": '<a href="../404/">x</a>', "404.html": link }), [
    "a/index.html: ../404/ leads to no file",
    "index.html: /noesis/404/ leads to no file",
  ]);
});

test("a_website_without_pages_is_no_website", () => {
  assert.throws(() => broken({ "a.txt": "" }), /no pages/);
});
