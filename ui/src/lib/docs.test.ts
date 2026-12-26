import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { cleanUp } from "../test/helpers";
import { app } from "./actions/platform.svelte";
import { docsHome, documentation, optionPage, rulePage, website } from "./docs";

const SITE = "http://127.0.0.1:4321/noesis/";

beforeEach(() => {
  app.info = { ...app.info, developer: true };
});
afterEach(() => cleanUp());

/** The generated pages of the website, by their address below its start page. */
const FOLDER = resolve("../site/src/content/docs");
const PAGES = new Map(
  readdirSync(FOLDER, { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".md"))
    .map((file) => [file.replaceAll("\\", "/").replace(/(^|\/)index\.md$|\.md$/, "/"), readFileSync(join(FOLDER, file), "utf8")]),
);

test("every_rule_page_is_where_the_app_looks", () => {
  const rules = [...PAGES].flatMap(([path, text]) => [...text.matchAll(/^- ID: `(.+)`$/gm)].map(([, id]) => [id, SITE + path]));
  expect(rules.length).toBeGreaterThan(50);
  for (const [id, address] of rules) expect(rulePage(id)).toBe(address);
});

test("every_option_is_where_the_app_looks", () => {
  const settings = PAGES.get("reference/settings/") ?? "";
  const options = [...settings.matchAll(/<h\d id="(.+?)">[\s\S]*?^- Key: `(.+)`$/gm)];
  expect(options.length).toBeGreaterThan(40);
  for (const [, anchor, key] of options) expect(optionPage(key)).toBe(`${SITE}reference/settings/#${anchor}`);
});

test("a_build_without_a_website_has_no_pages", () => {
  app.info = { ...app.info, developer: false };
  expect([docsHome(), rulePage("import.unused"), optionPage("write.read_back")]).toEqual([null, null, null]);
  expect(documentation()).toBe("https://github.com/mrnolte/noesis");
});

test("a_release_links_to_the_published_website", () => {
  app.info = { ...app.info, developer: false };
  website.address = "https://example.org/docs/";
  expect([docsHome(), documentation(), rulePage("import.unused"), optionPage("write.read_back")]).toEqual([
    "https://example.org/docs/",
    "https://example.org/docs/",
    "https://example.org/docs/problems/import-unused/",
    "https://example.org/docs/reference/settings/#write-read-back",
  ]);
});
