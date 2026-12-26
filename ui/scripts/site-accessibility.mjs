// The accessibility of the built website: `node ui/scripts/site-accessibility.mjs <folder> <address>`, the folder with the
// pages and the address they are made for (`https://example.org/base/`). Every page is opened in the browser of the component scenes, light
// and dark, and must keep the rules of WCAG 2.0 to 2.2, A and AA, that axe can judge. Served to this machine only.
import { readdirSync, readFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join } from "node:path";
import { chromium } from "playwright";
import { isEntry } from "./entry.mjs";

/** @type {Record<string, string>} */
const TYPES = { ".html": "text/html; charset=utf-8", ".css": "text/css", ".js": "text/javascript", ".json": "application/json", ".svg": "image/svg+xml", ".wasm": "application/wasm" };

/** The search of Starlight: its button shows the keys beside its name, on every page. Not ours to change. */
const FOREIGN = 'label-content-name-mismatch: button[data-open-modal=""]';

/** The pages of the site in `dir` that break a rule, each with the rule and the elements; `address` is what the site is made for.
 *  @param {string} dir
 *  @param {string} address
 *  @returns {Promise<string[]>} */
export async function inaccessiblePages(dir, address) {
  const base = new URL(address).pathname;
  const files = new Set(readdirSync(dir, { recursive: true }).map((file) => String(file).replaceAll("\\", "/")));
  const pages = [...files].filter((file) => file.endsWith(".html")).sort();
  if (pages.length === 0) throw new Error(`no pages in ${dir}`);
  const server = createServer((request, response) => {
    const path = decodeURIComponent(new URL(request.url ?? "/", "http://localhost").pathname);
    const below = path.startsWith(base) ? path.slice(base.length) : null;
    const file = below === "" || below?.endsWith("/") ? `${below}index.html` : below;
    // Only what the listing has: no address leads out of the folder.
    if (file === null || !files.has(file)) return void response.writeHead(404).end();
    response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" }).end(readFileSync(join(dir, file)));
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", () => done(undefined)));
  const { port } = /** @type {import("node:net").AddressInfo} */ (server.address());
  const browser = await chromium.launch();
  /** @type {string[]} */
  const broken = [];
  try {
    for (const colorScheme of /** @type {const} */ (["light", "dark"])) {
      const page = await browser.newPage({ colorScheme, reducedMotion: "reduce" });
      for (const file of pages) {
        const answer = await page.goto(`http://127.0.0.1:${port}${base}${file}`);
        if (!answer?.ok()) throw new Error(`${file}: ${answer?.status()}`);
        await page.addScriptTag({ path: createRequire(import.meta.url).resolve("axe-core/axe.min.js") });
        const violations = await page.evaluate(async () => {
          const { axe } = /** @type {{ axe: typeof import("axe-core") }} */ (/** @type {unknown} */ (window));
          const found = await axe.run(document, { runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"], rules: { "target-size": { enabled: true } } });
          return found.violations.map(({ id, nodes }) => `${id}: ${nodes.map((node) => node.target.join(" ")).join(", ")}`);
        });
        if (!violations.includes(FOREIGN)) broken.push(`${file} (${colorScheme}): the exception for the search is not needed any more`);
        broken.push(...violations.filter((what) => what !== FOREIGN).map((what) => `${file} (${colorScheme}): ${what}`));
      }
      await page.close();
    }
  } finally {
    await browser.close();
    server.close();
  }
  return broken;
}

if (isEntry(import.meta.url)) {
  const [dir, address] = process.argv.slice(2);
  if (!dir || !address) throw new Error("usage: node ui/scripts/site-accessibility.mjs <folder> <address>");
  const broken = await inaccessiblePages(dir, address);
  for (const what of broken) console.error(what);
  console.log(broken.length === 0 ? "every page keeps the rules of accessibility" : `${broken.length} violations`);
  process.exitCode = broken.length === 0 ? 0 : 1;
}
