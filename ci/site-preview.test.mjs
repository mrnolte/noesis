// The preview of the website: `node --test ci/site-preview.test.mjs`.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { get } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { ADDRESS, serve } from "../site/scripts/preview.mjs";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const read = (path) => readFileSync(join(root, path), "utf8");

let dir;
let server;
before(async () => {
  dir = mkdtempSync(join(tmpdir(), "noesis-site-preview-"));
  mkdirSync(join(dir, "dist/a"), { recursive: true });
  writeFileSync(join(dir, "secret.txt"), "secret");
  writeFileSync(join(dir, "dist/index.html"), "start");
  writeFileSync(join(dir, "dist/404.html"), "missing");
  writeFileSync(join(dir, "dist/a/index.html"), "page a");
  writeFileSync(join(dir, "dist/a/x.css"), "css");
  server = await serve(join(dir, "dist"), "http://127.0.0.1:0/noesis/");
});
after(() => {
  server?.close();
  rmSync(dir, { recursive: true, force: true });
});

/** The answer to `path` as sent, which `fetch` would clean up first. */
const ask = (path) =>
  new Promise((resolve, reject) => {
    get({ host: "127.0.0.1", port: server.address().port, path, agent: false }, (response) => {
      let body = "";
      response.on("data", (part) => (body += part));
      response.on("end", () => resolve([response.statusCode, response.headers.location ?? response.headers["content-type"], body]));
    }).on("error", reject);
  });

test("the_preview_is_reachable_from_this_computer_only", () => {
  assert.equal(server.address().address, "127.0.0.1");
  assert.equal(new URL(ADDRESS).hostname, "127.0.0.1");
  // Not the preview of Astro, which tries its port on every address.
  assert.equal(JSON.parse(read("site/package.json")).scripts.preview, "node scripts/preview.mjs");
});

test("the_preview_is_where_a_development_build_of_the_app_looks", () => {
  assert.ok(read("ui/src/lib/docs.ts").includes(`PREVIEW = "${ADDRESS}"`));
});

test("the_preview_serves_pages_as_the_web_does", async () => {
  const html = "text/html; charset=utf-8";
  assert.deepEqual(await ask("/noesis/"), [200, html, "start"]);
  assert.deepEqual(await ask("/noesis/a/?q=1"), [200, html, "page a"]);
  assert.deepEqual(await ask("/noesis/a/x.css"), [200, "text/css", "css"]);
  assert.deepEqual(await ask("/noesis/a"), [302, "/noesis/a/", ""]);
  assert.deepEqual(await ask("/"), [302, "/noesis/", ""]);
  assert.deepEqual(await ask("/noesis/b/"), [404, html, "missing"]);
});

test("the_preview_serves_nothing_outside_the_website", async () => {
  for (const path of ["/noesis/../secret.txt", "/noesis/%2e%2e/secret.txt", "/noesis/..%2fsecret.txt", "/noesis/a/..%5c..%5csecret.txt", "/noesis/%", "/noesis/a%00"]) {
    const [status, , body] = await ask(path);
    assert.ok(status !== 200, path);
    assert.doesNotMatch(body, /secret/, path);
  }
});
