// @vitest-environment node
// The check of the website finds what breaks a rule, on every page and in both schemes.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
import { inaccessiblePages } from "../../scripts/site-accessibility.mjs";

test("a_page_of_the_website_that_breaks_a_rule_is_found", async () => {
  const dir = mkdtempSync(join(tmpdir(), "noesis-site-"));
  try {
    const page = (body: string) => `<!doctype html><html lang="en"><head><title>Page</title><link rel="stylesheet" href="/base/a.css"></head><body><main>${body}</main></body></html>`;
    // As the search of the website: its button shows more than its name says.
    const search = '<button data-open-modal aria-label="Search">Find <kbd>K</kbd></button><button>Other</button>';
    writeFileSync(join(dir, "a.css"), "@media (prefers-color-scheme: dark) { p { color: #777; background: #666; } }");
    writeFileSync(join(dir, "index.html"), page(`${search}<p>Text</p>`));
    mkdirSync(join(dir, "sub"));
    writeFileSync(join(dir, "sub/index.html"), page(`${search}<img src="x.png">`));
    writeFileSync(join(dir, "plain.html"), page("Text"));
    const unneeded = "the exception for the search is not needed any more";
    expect(await inaccessiblePages(dir, "https://example.org/base/")).toEqual([
      `plain.html (light): ${unneeded}`,
      "sub/index.html (light): image-alt: img",
      "index.html (dark): color-contrast: p",
      `plain.html (dark): ${unneeded}`,
      "sub/index.html (dark): image-alt: img",
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}, 60_000);
