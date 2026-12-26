// The links of the built website: `node ci/site-links.mjs <folder> <address>`, the folder with the pages and the address
// it is made for (`https://example.org/base/`). Every link within that site must lead to a file below the address and,
// with a `#`, to a place on it. Links to other sites are left alone: whether they answer depends on the network.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { isEntry } from "../ui/scripts/entry.mjs";

const ENTITIES = { "&amp;": "&", "&quot;": '"', "&#39;": "'", "&lt;": "<", "&gt;": ">" };
const unescaped = (text) => text.replace(/&(?:amp|quot|#39|lt|gt);/g, (entity) => ENTITIES[entity]);

/** The values of the attributes `names` in the tags of `html`; comments, scripts and styles have none. */
function attributes(html, names) {
  const tags = html.replace(/<!--[\s\S]*?-->|(<(script|style)\b[^>]*>)[\s\S]*?<\/\2>/g, "$1").match(/<[a-z](?:"[^"]*"|'[^']*'|[^"'>])*>/gi) ?? [];
  const attribute = new RegExp(`\\s([\\w:-]+)\\s*=\\s*(?:"([^"]*)"|'([^']*)'|([^\\s"'>]+))`, "g");
  return tags.flatMap((tag) =>
    [...tag.matchAll(attribute)].filter(([, name]) => names.includes(name)).map(([, , ...values]) => unescaped(values.find((value) => value !== undefined))),
  );
}

/** The links in the pages of `dir`, a site made for `address`, that lead nowhere, each with its page and the reason. */
export function brokenLinks(dir, address) {
  // By the names in the listing: a file system that ignores case would find what the web does not.
  const files = new Set(readdirSync(dir, { recursive: true }).map((file) => file.replaceAll("\\", "/")));
  const pages = new Map(
    [...files]
      .filter((file) => file.endsWith(".html"))
      .sort()
      .map((file) => [file, readFileSync(join(dir, file), "utf8")]),
  );
  if (pages.size === 0) throw new Error(`no pages in ${dir}`);
  const places = new Map([...pages].map(([file, html]) => [file, new Set(attributes(html, ["id"]))]));
  const base = new URL(address);

  const wrong = (page, link) => {
    const url = new URL(link, new URL(page.replace(/(^|\/)index\.html$/, "$1"), base));
    if (url.origin !== base.origin) return null;
    if (!url.pathname.startsWith(base.pathname)) return `leads out of ${address}`;
    const path = decodeURIComponent(url.pathname.slice(base.pathname.length));
    // The page for whatever is missing names itself by an address that is missing too; no other page may.
    const file = page === "404.html" && path === "404/" ? "404.html" : path === "" || path.endsWith("/") ? `${path}index.html` : path;
    if (!files.has(file)) return "leads to no file";
    const place = decodeURIComponent(url.hash.slice(1));
    return place === "" || places.get(file)?.has(place) ? null : "has no such place";
  };
  return [...pages].flatMap(([page, html]) =>
    [...new Set(attributes(html, ["href", "src"]))].flatMap((link) => {
      const why = wrong(page, link);
      return why === null ? [] : [`${page}: ${link} ${why}`];
    }),
  );
}

if (isEntry(import.meta.url)) {
  const [dir, address] = process.argv.slice(2);
  if (!dir || !address) {
    console.error("usage: node ci/site-links.mjs <folder> <address>");
    process.exit(2);
  }
  const broken = brokenLinks(dir, address);
  for (const line of broken) console.error(line);
  console.log(broken.length === 0 ? "links ok" : `${broken.length} broken links`);
  process.exitCode = broken.length === 0 ? 0 : 1;
}
