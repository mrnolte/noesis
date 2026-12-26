// The checks a change needs while working: `just quick`. Which steps run follows from the files changed against the
// branch point with `origin/master` (committed, staged, unstaged and untracked); `just check` runs all of them.
//
// `node ci/quick.mjs [--base <rev>] [--dry-run]`
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { isComplete } from "../ui/scripts/build-inputs.mjs";
import { isEntry } from "../ui/scripts/entry.mjs";

/** Files that make every Rust test relevant: the workspace, the toolchain, the tool settings and the test corpus. */
const WHOLE_WORKSPACE = [
  /^Cargo\.(toml|lock)$/,
  /^rust-toolchain\.toml$/,
  /^\.cargo\//,
  /^\.config\//,
  /^\.?(clippy|rustfmt)\.toml$/,
  /^corpus\//,
];
/** Files outside a package that the tests of a package read: the generated bindings, the license notices, the words, the
 *  generated pages of the website. */
const READ_BY = [
  [/^ui\/src\/lib\/api\/bindings\.ts$/, "app"],
  [/^(NOTICE|LICENSE)$/, "api"],
  [/^locales\//, "api"],
  [/^site\/src\/(problems\.json$|content\/docs\/(problems\/|reference\/settings\.md$))/, "api"],
];
/** Where packages live: a path there that belongs to none (a package moved or removed) concerns the workspace. */
const PACKAGE_DIRS = /^(crates|grammars)\//;
/** Files `cargo deny` reads. */
const DENY = [/(^|\/)Cargo\.toml$/, /^Cargo\.lock$/, /^deny\.toml$/];
/** Files the tests of `ci/` read: the scripts, the UI build (its scripts, pages and configuration), the corpus download,
 *  the workflows, the recipes, the settings of Cargo and nextest, the UI sources whose rules they check (tokens, request
 *  tickets), the website with the notices, the icon and the scenes it goes by, and the Rust tests, whose ignored ones must
 *  run somewhere. */
const CI = [
  /^ci\//,
  /^ui\/scripts\//,
  /^ui\/src\//,
  /^ui\/e2e\/scenes\//,
  /^ui\/[^/]+\.html$/,
  /^ui\/vite\.config\.ts$/,
  /^corpus\/fetch\.sh$/,
  /^site\//,
  /^NOTICE$/,
  /^app\/icons\/Noesis\.svg$/,
  /^\.github\//,
  /^Justfile$/,
  /^\.cargo\/config\.toml$/,
  /^\.config\/nextest\.toml$/,
  /^(app|crates\/[^/]+)\/tests\//,
];

/** What the website is built and checked with. */
const SITE = [/^site\//, /^ci\/site-links\.mjs$/, /^ui\/scripts\/(check-licenses|entry)\.mjs$/, /^NOTICE$/];
/** What the UI is built and checked with: itself, the words, the logo, the notices of its packages, and the pages of the
 *  website, which its tests write or compare its links with. */
const UI = [/^ui\//, /^locales\//, /^app\/icons\/Noesis\.svg$/, /^NOTICE$/, /^site\/src\/content\/docs\/.*\.md$/];

/**
 * The steps for the changed `files` (paths relative to the repository, `/`-separated); `null` for files unknown,
 * which needs every step. The architecture tests read the sources and manifests of every package, also of those no other
 * depends on. `packages` maps the directory of each workspace package (`crates/model`) to its name;
 * `uiBuilt`: whether `ui/dist` holds a whole build. A step is a `just` recipe, or `nextest` with a filter of the changed packages
 * and every package depending on them (none: all).
 */
export function stepsFor(files, packages, uiBuilt) {
  if (files === null) {
    return [
      { recipe: "fmt" },
      { recipe: "ui-build" },
      { recipe: "lint" },
      { nextest: null },
      { recipe: "machete" },
      { recipe: "deny" },
      { recipe: "ui" },
      { recipe: "ci-test" },
      { recipe: "site-check" },
    ];
  }
  const matches = (rules) => files.some((f) => rules.some((r) => r.test(f)));
  const changed = new Set();
  let whole = matches(WHOLE_WORKSPACE);
  for (const file of files) {
    const owner = Object.entries(packages).find(([dir]) => file.startsWith(`${dir}/`));
    if (owner) {
      changed.add(owner[1]);
    } else if (PACKAGE_DIRS.test(file)) {
      whole = true;
    }
    for (const [rule, name] of READ_BY) {
      if (rule.test(file)) {
        changed.add(name);
      }
    }
  }
  const rust = whole || changed.size > 0;
  const ui = matches(UI);
  const steps = [{ recipe: "fmt" }];
  if (rust) {
    // The app embeds `ui/dist`; a built one serves until the UI changes.
    if (ui || !uiBuilt) {
      steps.push({ recipe: "ui-build" });
    }
    steps.push({ recipe: "lint" });
    const filter = whole
      ? null
      : [...changed]
          .sort()
          .map((name) => `rdeps(${name})`)
          .concat("binary(architecture)")
          .join(" | ");
    steps.push({ nextest: filter });
    // A changed source can drop the last use of a dependency, not only a changed manifest.
    steps.push({ recipe: "machete" });
  }
  if (matches(DENY)) {
    steps.push({ recipe: "deny" });
  }
  if (ui) {
    steps.push({ recipe: "ui" });
  }
  if (matches(CI)) {
    steps.push({ recipe: "ci-test" });
  }
  if (matches(SITE)) {
    steps.push({ recipe: "site-check" });
  }
  return steps;
}

/** The directory of each workspace package (`crates/*`, `grammars/*`, `app`) with its name. */
export function workspacePackages(rootDir) {
  const dirs = ["app"];
  for (const group of ["crates", "grammars"]) {
    for (const entry of readdirSync(join(rootDir, group), { withFileTypes: true })) {
      if (entry.isDirectory()) {
        dirs.push(`${group}/${entry.name}`);
      }
    }
  }
  const packages = {};
  for (const dir of dirs) {
    const manifest = join(rootDir, dir, "Cargo.toml");
    if (!existsSync(manifest)) {
      continue;
    }
    const name = packageName(readFileSync(manifest, "utf8"));
    if (name) {
      packages[dir] = name;
    }
  }
  return packages;
}

/** The `name` of the `[package]` table of a manifest (not that of a `[[bench]]` or `[[test]]`). */
export function packageName(manifest) {
  let inPackage = false;
  for (const line of manifest.split(/\r?\n/)) {
    const table = line.match(/^\s*\[+([^\]]+)\]+\s*$/);
    if (table) {
      inPackage = table[1].trim() === "package";
      continue;
    }
    const name = inPackage && line.match(/^\s*name\s*=\s*"([^"]+)"/);
    if (name) {
      return name[1];
    }
  }
  return null;
}

/** The command line of a step; a filtered test run passes when the packages have no tests. */
export function commandOf(step) {
  if ("nextest" in step) {
    const args = ["nextest", "run", "--workspace"];
    return step.nextest
      ? ["cargo", [...args, "--no-tests=pass", "-E", step.nextest]]
      : ["cargo", args];
  }
  return ["just", [step.recipe]];
}

/** The paths of NUL-separated `git -z` output, none quoted. */
export function nulPaths(text) {
  return text.split("\0").filter(Boolean);
}

/** The first of `candidates` that `exists`, or `null`. */
export function firstBase(candidates, exists) {
  return candidates.find(exists) ?? null;
}

function root() {
  return join(fileURLToPath(new URL(".", import.meta.url)), "..");
}

function git(args) {
  return execFileSync("git", args, { cwd: root(), encoding: "utf8" });
}

/** The files changed against `base`: committed since it, staged, unstaged and untracked; both paths of a rename. */
function changedFiles(base) {
  return [
    ...new Set([
      ...nulPaths(git(["diff", "--name-only", "--no-renames", "-z", base])),
      ...nulPaths(git(["ls-files", "--others", "--exclude-standard", "-z"])),
    ]),
  ].sort();
}

/** The branch point with `origin/master` (else `master`, `origin/main`); `null` if there is none. */
function branchPoint() {
  const exists = (rev) => {
    try {
      git(["rev-parse", "--verify", "--quiet", rev]);
      return true;
    } catch {
      return false;
    }
  };
  const upstream = firstBase(["origin/master", "master", "origin/main"], exists);
  return upstream && git(["merge-base", "HEAD", upstream]).trim();
}

if (isEntry(import.meta.url)) {
  const args = process.argv.slice(2);
  const at = args.indexOf("--base");
  const base = at >= 0 ? args[at + 1] : branchPoint();
  let files = null;
  if (base) {
    files = changedFiles(base);
    console.log(`quick: ${files.length} changed files against ${base.slice(0, 12)}`);
  } else {
    console.warn("quick: no branch point with origin/master, master or origin/main; running every step");
  }
  const steps = stepsFor(files, workspacePackages(root()), isComplete(join(root(), "ui")));
  for (const step of steps) {
    const [cmd, cmdArgs] = commandOf(step);
    console.log(`quick: ${cmd} ${cmdArgs.join(" ")}`);
    if (args.includes("--dry-run")) {
      continue;
    }
    const run = spawnSync(cmd, cmdArgs, { cwd: root(), stdio: "inherit" });
    if (run.status !== 0) {
      if (run.error) {
        console.error(`quick: ${cmd} did not run: ${run.error.message}`);
      } else if (run.signal) {
        console.error(`quick: ${cmd} ended by ${run.signal}`);
      }
      process.exit(run.status || 1);
    }
  }
}
