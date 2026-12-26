// License check of the npm packages, the counterpart of `cargo deny`: licenses compatible with GPL-3.0-or-later.
//
// `node ui/scripts/check-licenses.mjs [folder]` (`ui` unless given, or `site`) reads `pnpm licenses list --json` for all
// packages installed there, development tools included, and fails when a package has a license outside the allow list, or
// when a bundled package (`dependencies` in package.json) is missing from NOTICE. Run with `pnpm licenses:check` after
// `pnpm install`.

import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { isEntry } from "./entry.mjs";

const root = join(fileURLToPath(import.meta.url), "..", "..", "..");

// Permissive licenses compatible with GPL-3.0-or-later, allowed for every package.
const ALLOW = new Set(["MIT", "MIT-0", "ISC", "BSD-2-Clause", "BSD-3-Clause", "Apache-2.0"]);

// Other licenses, only for the named package (platform packages such as `lightningcss-win32-x64-msvc` count as
// their main package).
const EXCEPTIONS = {
  // The font is bundled; OFL-1.1 allows bundling it with any software.
  "@fontsource/jetbrains-mono": ["OFL-1.1"],
  // CSS transformer of Vite; build tool only, not bundled.
  lightningcss: ["MPL-2.0"],
  // Checks of the text in the component scenes; test tool only, not bundled.
  "axe-core": ["MPL-2.0"],
  // Cache of build and test tools; not bundled.
  "lru-cache": ["BlueOak-1.0.0"],
  // Path helper and XML reader of Astro, which builds the website; not in its pages.
  "common-ancestor-path": ["BlueOak-1.0.0"],
  sax: ["BlueOak-1.0.0"],
  // CSS data of the test DOM (jsdom) and of Astro; not bundled.
  "mdn-data": ["CC0-1.0"],
  // File search of WebdriverIO, the client of the UI flows; test tool only, not bundled.
  glob: ["BlueOak-1.0.0"],
  minimatch: ["BlueOak-1.0.0"],
  minipass: ["BlueOak-1.0.0"],
  "path-scurry": ["BlueOak-1.0.0"],
  // Compression of WebdriverIO (through jszip), MIT and Zlib together; test tool only, not bundled.
  pako: ["MIT AND Zlib"],
  // CSS value parser of WebdriverIO; its package has no license field, its Readme states MIT. Test tool only.
  "css-value": ["Unknown"],
  // Helpers of WebdriverIO's browser lookup (locate-app); attribution license, test tool only, not bundled.
  "@promptbook/utils": ["CC-BY-4.0"],
};

// Suffix of the platform-specific binary packages of a tool, e.g. `-win32-x64-msvc`, `-linux-x64-gnu`.
const PLATFORM = /-(win32|linux|darwin|android|freebsd|openbsd|netbsd|sunos|aix|wasm32)(-[a-z0-9]+)*$/;

function mainPackage(name) {
  return name.replace(PLATFORM, "");
}

/** The alternatives of an SPDX expression such as `Apache-2.0 OR MIT` or `(MIT OR CC0-1.0)`. */
function alternatives(expression) {
  return expression
    .replace(/[()]/g, "")
    .split(/\s+OR\s+/i)
    .map((alternative) => alternative.trim());
}

function allowed(name, license) {
  const extra = EXCEPTIONS[mainPackage(name)] ?? [];
  return alternatives(license).some((alternative) => ALLOW.has(alternative) || extra.includes(alternative));
}

/** The packages installed in `folder`, with their licenses. */
function installedPackages(folder) {
  // Through the shell, so that `pnpm.cmd` is found on Windows; the command has no variable parts.
  const result = spawnSync("pnpm licenses list --json", { cwd: folder, encoding: "utf8", shell: true });
  if (result.status !== 0) {
    throw new Error(`pnpm licenses list failed:\n${result.stderr}`);
  }
  const byLicense = JSON.parse(result.stdout);
  if (byLicense === null || typeof byLicense !== "object" || Array.isArray(byLicense)) {
    throw new Error("unexpected output of pnpm licenses list --json: expected an object keyed by license");
  }
  return Object.entries(byLicense).flatMap(([license, packages]) => {
    if (!Array.isArray(packages)) {
      throw new Error(`unexpected output of pnpm licenses list --json for ${license}`);
    }
    return packages.map((p) => ({ name: p.name, versions: p.versions ?? [], license }));
  });
}

/** Whether `name` occurs in `text` as a whole word, as in crates/api/tests/licenses.rs. */
function names(text, name) {
  const escaped = name.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&");
  return new RegExp(`(^|[^\\w-])${escaped}($|[^\\w-])`).test(text);
}

/** What is wrong with `packages`, those installed for `manifest` (its package.json), and with `notice` (NOTICE). */
export function licenseProblems(packages, manifest, notice) {
  const problems = packages
    .filter(({ name, license }) => !allowed(name, license))
    .map(({ name, versions, license }) => `${name}@${versions.join(",")}: license ${license} is not allowed`);
  const unnamed = Object.keys(manifest.dependencies ?? {}).filter((name) => !names(notice, name));
  return [...problems, ...unnamed.map((name) => `${name} is bundled (dependencies) but not named in NOTICE`)];
}

if (isEntry(import.meta.url)) {
  const folder = join(root, process.argv[2] ?? "ui");
  const packages = installedPackages(folder);
  const manifest = JSON.parse(readFileSync(join(folder, "package.json"), "utf8"));
  const problems = licenseProblems(packages, manifest, readFileSync(join(root, "NOTICE"), "utf8"));
  if (problems.length > 0) {
    console.error(`License check failed:\n  ${problems.join("\n  ")}`);
    process.exit(1);
  }
  console.log(`licenses ok: ${packages.length} packages`);
}
