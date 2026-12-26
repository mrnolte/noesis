// Shows the built website at http://127.0.0.1:4321/noesis/: `node scripts/preview.mjs`. The preview of Astro tries its
// port on every address of the computer first, which a firewall asks about; this one is on the loopback address alone.
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { isEntry } from "../../ui/scripts/entry.mjs";

/** What a development build of the app links to. */
export const ADDRESS = "http://127.0.0.1:4321/noesis/";

const TYPES = {
  ".css": "text/css",
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".json": "application/json",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".wasm": "application/wasm",
  ".xml": "application/xml",
};

/** A server of the website in `dir` at `address`, listening once the promise resolves. */
export function serve(dir, address) {
  const { hostname, port, pathname: base } = new URL(address);
  const read = (path) => readFile(join(dir, path)).catch(() => null);
  const server = createServer(async (request, response) => {
    const answer = (status, headers, body) => response.writeHead(status, headers).end(body);
    let path;
    try {
      // `URL` resolves `..`; what is left of it in the decoded path is refused.
      path = decodeURIComponent(new URL(request.url, address).pathname);
    } catch {
      return answer(400, {}, "");
    }
    if (!path.startsWith(base)) return answer(302, { location: base }, "");
    const file = path.slice(base.length);
    if (/(^|[\\/])\.\.([\\/]|$)|[:\0]/.test(file)) return answer(400, {}, "");
    const found = await read(file === "" || file.endsWith("/") ? `${file}index.html` : file);
    if (found) return answer(200, { "content-type": TYPES[extname(file) || ".html"] ?? "application/octet-stream" }, found);
    if (await read(`${file}/index.html`)) return answer(302, { location: encodeURI(`${path}/`) }, "");
    return answer(404, { "content-type": TYPES[".html"] }, (await read("404.html")) ?? "");
  });
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(Number(port), hostname, () => resolve(server));
  });
}

if (isEntry(import.meta.url)) {
  try {
    await serve(fileURLToPath(new URL("../dist", import.meta.url)), ADDRESS);
    console.log(`${ADDRESS}  (Ctrl+C ends it)`);
  } catch (error) {
    console.error(error.code === "EADDRINUSE" ? "Port 4321 is in use; is the website shown already?" : error.message);
    process.exitCode = 1;
  }
}
