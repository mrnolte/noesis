// The inputs of the UI build, as the build itself read them: a Vite plugin writes the files of the module graph
// (HTML pages, sources, styles, `?raw` and other imported assets, also outside `ui/`) to `dist/.inputs.json`;
// `build-if-changed.mjs` hashes exactly that list and the configuration. A new input reaches the list by being
// imported, with no list kept by hand. Packages count through the lockfile, not file by file. Not in the module graph,
// so not covered: files of the UI that only CSS reaches (`@import`, `url()` with a relative path; a test keeps the UI
// free of them), a `public/` folder, worker builds and `.env` files, none of which the UI has.

import { createHash } from "node:crypto";
import { existsSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join, relative, resolve } from "node:path";

/** The file in the output folder that lists the inputs of the build. */
const LIST = ".inputs.json";

/** The file in the output folder that lists what the build wrote there: the pages, scripts, styles and assets. */
const OUTPUTS = ".outputs.json";

/** The file in the output folder with the hash of the inputs of the last build. */
const STAMP = ".inputs-hash";

/** What decides the build besides the module graph: configuration, packages, this plugin. */
const CONFIG = [
  "package.json",
  "pnpm-lock.yaml",
  "pnpm-workspace.yaml",
  "svelte.config.js",
  "tsconfig.json",
  "vite.config.ts",
  "scripts/build-inputs.mjs",
];

/**
 * `id` of the module graph as a file relative to `root` with `/`; `null` for virtual modules and packages.
 * @param {string} root
 * @param {string} id
 * @returns {string | null}
 */
export function inputOf(root, id) {
  if (id.startsWith("\0")) return null;
  const file = id.replace(/[?#].*$/, "");
  if (!isAbsolute(file) || !existsSync(file)) return null;
  // Ids are real paths, so the root they are taken relative to is one too: a link or short name in it would show.
  const path = relative(realRoot(root), realpathSync(file)).replaceAll("\\", "/");
  return path.split("/").includes("node_modules") ? null : path;
}

/** @type {Map<string, string>} */
const realRoots = new Map();

/**
 * The real path of `root`, resolved once per root.
 * @param {string} root
 * @returns {string}
 */
function realRoot(root) {
  let real = realRoots.get(root);
  if (real === undefined) {
    real = realpathSync(root);
    realRoots.set(root, real);
  }
  return real;
}

/**
 * The Vite plugin: after the build, the files it read go to `<outDir>/.inputs.json`, those it wrote to
 * `<outDir>/.outputs.json`, both sorted.
 * @returns {import("vite").Plugin}
 */
export function buildInputs() {
  let root = "";
  let out = "";
  return {
    name: "noesis-build-inputs",
    apply: "build",
    configResolved(config) {
      root = config.root;
      out = resolve(config.root, config.build.outDir);
    },
    writeBundle(_options, bundle) {
      /** @type {Set<string>} */
      const files = new Set();
      for (const id of this.getModuleIds()) {
        const file = inputOf(root, id);
        if (file !== null) files.add(file);
      }
      writeFileSync(join(out, LIST), `${JSON.stringify([...files].sort(), null, 2)}\n`);
      writeFileSync(join(out, OUTPUTS), `${JSON.stringify(Object.keys(bundle).sort(), null, 2)}\n`);
    },
  };
}

/**
 * The inputs the last build in `root/dist` listed; `null` without a list.
 * @param {string} root
 * @returns {string[] | null}
 */
export function listedInputs(root) {
  return listIn(root, LIST);
}

/**
 * The files the last build in `root/dist` wrote there, relative to `dist`; `null` without a list.
 * @param {string} root
 * @returns {string[] | null}
 */
export function listedOutputs(root) {
  return listIn(root, OUTPUTS);
}

/**
 * Whether everything the last build wrote is still in `root/dist`: every page (a window whose page is missing shows
 * nothing) and what the pages load.
 * @param {string} root
 * @returns {boolean}
 */
export function isComplete(root) {
  const outputs = listedOutputs(root);
  return outputs !== null && outputs.length > 0 && outputs.every((file) => existsSync(join(root, "dist", file)));
}

/**
 * The list of paths in the file `name` of `root/dist`; `null` without one.
 * @param {string} root
 * @param {string} name
 * @returns {string[] | null}
 */
function listIn(root, name) {
  const list = join(root, "dist", name);
  if (!existsSync(list)) return null;
  try {
    const files = JSON.parse(readFileSync(list, "utf8"));
    return Array.isArray(files) && files.every((/** @type {unknown} */ f) => typeof f === "string") ? files : null;
  } catch {
    return null;
  }
}

/**
 * The hash of `files` (relative to `root`) and the configuration; a missing file counts as missing, not as empty.
 * @param {string} root
 * @param {string[]} files
 * @returns {string}
 */
export function inputsHash(root, files) {
  const hash = createHash("sha256");
  for (const file of [...new Set([...CONFIG, ...files])].sort()) {
    hash.update(file);
    hash.update("\0");
    const path = join(root, file);
    hash.update(existsSync(path) ? readFileSync(path) : "\u0001missing");
    hash.update("\0");
  }
  return hash.digest("hex");
}

/**
 * Whether the build in `root/dist` is of the inputs as they are now; with what `settle` needs after a build.
 * @param {string} root
 * @returns {{ fresh: boolean, before: string, listed: string[] }}
 */
export function freshness(root) {
  const listed = listedInputs(root);
  const stamp = join(root, "dist", STAMP);
  const built = existsSync(stamp) ? readFileSync(stamp, "utf8").trim() : "";
  const before = inputsHash(root, listed ?? []);
  const fresh = listed !== null && built === before && isComplete(root);
  return { fresh, before, listed: listed ?? [] };
}

/**
 * After a build: the hash of its inputs becomes the stamp, unless an input known before changed while it built (the
 * build may have read it before or after the change); then there is no stamp, and the next run builds again.
 * @param {string} root
 * @param {{ before: string, listed: string[] }} was what `freshness` said before the build
 */
export function settle(root, was) {
  const stamp = join(root, "dist", STAMP);
  if (inputsHash(root, was.listed) !== was.before) {
    rmSync(stamp, { force: true });
    return;
  }
  writeFileSync(stamp, `${inputsHash(root, listedInputs(root) ?? [])}\n`);
}
