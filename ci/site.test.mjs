// The website in `site/`: the licenses of what it is built from, how it is built, and that it shows what the app has.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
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
  const { scripts } = manifest();
  for (const name of ["build", "preview"]) assert.match(scripts[name], /^node scripts\/astro\.mjs /, name);
  assert.match(read("site/scripts/astro.mjs"), /ASTRO_TELEMETRY_DISABLED: "1"/);
  for (const file of ["Justfile", ".github/workflows/ci.yml"]) assert.doesNotMatch(read(file), /\bastro (build|preview|dev)\b/, file);
});

test("the_website_has_the_icon_of_the_app", () => {
  assert.equal(read("site/public/favicon.svg"), read("app/icons/Noesis.svg"));
});
