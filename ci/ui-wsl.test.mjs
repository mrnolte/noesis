// `just ui-wsl` compares with the references CI accepted and no others, and gives back the pictures of its own run:
// `linux-references.sh` with a `gh` of the test, then `ui-wsl.sh` with test programs in place of the build and Vitest.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, beforeEach, test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash } from "./support/shell.mjs";
import { notCompared } from "./missing-scenes.mjs";

const ci = dirname(fileURLToPath(import.meta.url));
let dir = "";
/** The working tree of the test, and the home folder of the run. */
let tree = "";
let home = "";

const program = (folder, name, text) => writeFileSync(join(folder, name), `#!/usr/bin/env bash\n${text}\n`, { mode: 0o755 });

/** Writes the PNG files `names` below `folder`, each holding `text`. */
function images(folder, names, text) {
  for (const name of names) {
    mkdirSync(dirname(join(folder, name)), { recursive: true });
    writeFileSync(join(folder, name), text);
  }
}

/** The files below `folder` with their text; empty without the folder. */
function files(folder) {
  if (!existsSync(folder)) return {};
  const found = readdirSync(folder, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile());
  return Object.fromEntries(
    found
      .map((entry) => join(entry.parentPath, entry.name))
      .map((path) => [path.slice(folder.length + 1).replaceAll("\\", "/"), readFileSync(path, "utf8")])
      .sort(([a], [b]) => (a < b ? -1 : 1)),
  );
}

beforeEach(() => {
  if (dir) rmSync(dir, { recursive: true, force: true });
  dir = mkdtempSync(join(tmpdir(), "noesis-ui-wsl-"));
  tree = join(dir, "tree");
  home = join(dir, "home");
  for (const folder of ["ci", "corpus", "ui"]) mkdirSync(join(tree, folder), { recursive: true });
  for (const name of ["linux-references.sh", "ui-wsl.sh", "missing-scenes.mjs"]) copyFileSync(join(ci, name), join(tree, "ci", name));
  // What `missing-scenes.mjs` imports.
  mkdirSync(join(tree, "ui", "scripts"));
  copyFileSync(join(ci, "../ui/scripts/entry.mjs"), join(tree, "ui", "scripts", "entry.mjs"));
  writeFileSync(join(tree, "corpus", "fetch.sh"), "");
  writeFileSync(
    join(tree, "ui", "package.json"),
    JSON.stringify({ packageManager: "pnpm@1.2.3", devEngines: { runtime: { name: "node", version: "9.8.7" } } }, null, 2),
  );
  const bin = join(home, ".local", "node", "bin");
  mkdirSync(bin, { recursive: true });
  program(bin, "node", `if [ "$1" = --version ]; then echo v9.8.7; else exec '${process.execPath}' "$@"; fi`);
  for (const name of ["WebKitWebDriver", "dpkg", "rustup", "corepack"]) program(bin, name, "exit 0");
  program(bin, "cargo", "[ ! -e \"$HOME/no-build\" ] || exit 101");
  program(bin, "tauri-driver", "echo tauri-driver 2.1.0");
  // Waits while the test holds it.
  program(bin, "xvfb-run", 'touch "$HOME/testing"\nwhile [ -e "$HOME/hold" ]; do sleep 0.05; done\nshift 3\nexec "$@"');
  // Vitest: every scene of `scenes` whose name holds the filter leaves its picture, and fails without its reference
  // where one is required, as `compare.ts` has it.
  program(
    bin,
    "pnpm",
    `if [ "$1" = --version ]; then echo 1.2.3; exit; fi
case "$*" in *"exec vitest run"*) echo "$*" >> "$HOME/projects" ;; esac
case "$*" in *"exec vitest run --project scenes"*) ;; *) exit 0 ;; esac
filter="\${8:-}"
status=0
for scene in $(cat "$HOME/scenes"); do
  case "$scene" in *"$filter"*) ;; *) continue ;; esac
  mkdir -p target/ui-scenes/linux/app/100
  echo "$scene now" > "target/ui-scenes/linux/app/100/$scene.png"
  if [ ! -e "ui/e2e/references/linux/app/100/$scene.png" ]; then
    echo "no reference $scene"
    [ "\${UI_REFERENCES:-}" != required ] || status=1
  fi
done
exit "$status"`,
  );
  writeFileSync(join(home, "scenes"), "menu\nwelcome\n");
});
after(() => {
  if (dir) rmSync(dir, { recursive: true, force: true });
});

/** Loads the references as the recipe does, with a CI whose last accepted artifact holds `accepted` (`null`: expired). */
function load(accepted, kind = "all") {
  const bin = join(dir, "gh");
  rmSync(bin, { recursive: true, force: true });
  mkdirSync(join(bin, "artifact"), { recursive: true });
  if (accepted) images(join(bin, "artifact"), accepted.map((scene) => `app/100/${scene}.png`), "accepted");
  program(
    bin,
    "gh",
    `echo "$1" >> gh/calls
if [ "$1" = api ]; then ${accepted ? "echo 77" : ":"}; exit; fi
while [ "$1" != --dir ]; do shift; done
mkdir -p "$2"
cp -R gh/artifact/. "$2/"`,
  );
  const run = spawnSync(bash(), ["-c", 'export PATH="$PWD/gh:$PATH"; exec bash tree/ci/linux-references.sh "$0"', kind], {
    cwd: dir,
    encoding: "utf8",
  });
  assert.ifError(run.error);
  assert.equal(run.status, 0, run.stderr);
  return run;
}

const loaded = () => files(join(tree, "target", "ui-references-linux"));

test("the_folder_of_the_references_holds_only_what_ci_accepted_last", () => {
  assert.match(load(["menu", "welcome"]).stdout, /run 77: +2 images/);
  assert.deepEqual(loaded(), { "app/100/menu.png": "accepted", "app/100/welcome.png": "accepted" });
  load(["menu"]);
  assert.deepEqual(loaded(), { "app/100/menu.png": "accepted" });
  // Expired: with the folder filled before, and without it.
  for (let i = 0; i < 2; i++) {
    assert.match(load(null).stderr, /none accepted in CI \(or expired\)/);
    assert.deepEqual(loaded(), {});
  }
});

test("flows_ask_ci_for_no_references", () => {
  for (const kind of ["flows", "nightly"]) {
    load(["menu"], kind);
    assert.deepEqual(loaded(), {});
    assert.equal(existsSync(join(dir, "gh", "calls")), false);
  }
});

test("accepted_scenes_without_a_picture_are_named", () => {
  images(join(dir, "a"), ["100/menu.png", "100/welcome.png", "200/menu.png"], "");
  images(join(dir, "b"), ["100/menu.png", "100/menu.diff.png", "100/new.png"], "");
  assert.deepEqual(notCompared(join(dir, "a"), join(dir, "b")), ["100/welcome.png", "200/menu.png"]);
  assert.deepEqual(notCompared(join(dir, "a"), join(dir, "none")), ["100/menu.png", "100/welcome.png", "200/menu.png"]);
  assert.deepEqual(notCompared(join(dir, "none"), join(dir, "b")), []);
  const run = spawnSync(process.execPath, [join(ci, "missing-scenes.mjs"), join(dir, "a"), join(dir, "b")], { encoding: "utf8" });
  assert.equal(run.status, 1);
  assert.match(run.stdout, /not compared: 100\/welcome\nnot compared: 200\/menu\n/);
  assert.match(run.stdout, /2 of 3 accepted scenes were not compared/);
});

test("a_run_without_accepted_scenes_has_compared_nothing", () => {
  images(join(dir, "b"), ["100/menu.png"], "");
  for (const references of ["none", "empty"]) {
    mkdirSync(join(dir, "empty"), { recursive: true });
    const run = spawnSync(process.execPath, [join(ci, "missing-scenes.mjs"), join(dir, references), join(dir, "b")], { encoding: "utf8" });
    assert.equal(run.status, 1, run.stdout);
    assert.match(run.stdout, /nothing was compared/);
  }
});

/** The rest runs `ui-wsl.sh`, which only ever runs on Linux. */
const elsewhere = process.platform === "linux" ? null : "ui-wsl.sh runs on Linux";

/** Runs the UI tests as the recipe does after `load`. */
function ui(...args) {
  const run = spawnSync("bash", [join(tree, "ci", "ui-wsl.sh"), tree, ...args], {
    encoding: "utf8",
    env: { ...process.env, HOME: home, UI_REFERENCES: "", CI: "" },
  });
  assert.ifError(run.error);
  return { status: run.status, out: run.stdout + run.stderr };
}

const returned = () => files(join(tree, "target", "ui-scenes", "linux"));

test("a_run_with_every_reference_passes_and_returns_its_pictures", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  load(["menu", "welcome"]);
  const run = ui("all");
  assert.equal(run.status, 0, run.out);
  assert.deepEqual(returned(), { "app/100/menu.png": "menu now\n", "app/100/welcome.png": "welcome now\n" });
});

test("a_run_without_accepted_references_fails_also_where_older_ones_lie", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  // References of an earlier load, in the tree and in the copy.
  images(join(tree, "ui", "e2e", "references", "linux"), ["app/100/menu.png", "app/100/welcome.png"], "older");
  for (let i = 0; i < 2; i++) {
    load(null);
    const run = ui("scenes");
    assert.equal(run.status, 1, run.out);
    assert.match(run.out, /no references of CI were loaded/);
    assert.match(run.out, /no reference menu\nno reference welcome/);
    images(join(home, "noesis-ui", "ui", "e2e", "references", "linux"), ["app/100/menu.png", "app/100/welcome.png"], "older");
  }
  assert.equal(files(join(tree, "ui", "e2e", "references", "linux"))["app/100/menu.png"], "older", "the folder of the user stays");
});

test("one_missing_reference_fails_the_run_of_its_scene", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  load(["menu"]);
  const run = ui("scenes");
  assert.equal(run.status, 1, run.out);
  assert.match(run.out, /no reference welcome/);
  assert.doesNotMatch(run.out, /no reference menu/);
  assert.equal(ui("scenes", "menu").status, 0);
});

test("a_whole_run_that_leaves_out_an_accepted_scene_fails_and_names_it", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  load(["menu", "problems", "welcome"]);
  const run = ui("scenes");
  assert.equal(run.status, 1, run.out);
  assert.match(run.out, /not compared: 100\/problems/);
  assert.equal(ui("scenes", "menu").status, 0, "a selection leaves out the others on purpose");
});

test("flows_need_no_references", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  for (const [kind, project] of [["flows", "flows"], ["nightly", "nightly-flows"]]) {
    load(null, kind);
    const run = ui(kind);
    assert.equal(run.status, 0, run.out);
    assert.doesNotMatch(run.out, /references/);
    assert.match(readFileSync(join(home, "projects"), "utf8"), new RegExp(`--project ${project}\\n$`));
  }
});

test("a_selection_returns_only_its_own_pictures", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  load(["menu", "welcome"]);
  assert.equal(ui("scenes", "menu").status, 0);
  assert.deepEqual(Object.keys(returned()), ["app/100/menu.png"]);
  assert.equal(ui("scenes", "welcome").status, 0);
  assert.deepEqual(Object.keys(returned()), ["app/100/welcome.png"]);
});

test("a_run_from_another_tree_does_not_touch_the_one_under_way", async (t) => {
  if (elsewhere) return t.skip(elsewhere);
  load(["menu", "welcome"]);
  const other = join(dir, "other");
  cpSync(tree, other, { recursive: true });
  writeFileSync(join(tree, "mine"), "");
  writeFileSync(join(home, "hold"), "");
  const env = { ...process.env, HOME: home, UI_REFERENCES: "", CI: "" };
  const first = spawn("bash", [join(tree, "ci", "ui-wsl.sh"), tree, "scenes"], { env, stdio: "ignore" });
  const ended = once(first, "exit");
  try {
    while (!existsSync(join(home, "testing"))) {
      assert.equal(first.exitCode, null, "the first run stopped early");
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    const second = spawnSync("bash", [join(other, "ci", "ui-wsl.sh"), other, "scenes"], { encoding: "utf8", env, timeout: 20_000 });
    assert.ok(existsSync(join(home, "noesis-ui", "mine")), "the sources of the first run stay");
    assert.equal(second.status, 1, second.stdout + second.stderr);
    assert.match(second.stderr, /another run is under way/);
  } finally {
    rmSync(join(home, "hold"));
  }
  assert.deepEqual(await ended, [0, null]);
  assert.deepEqual(Object.keys(returned()), ["app/100/menu.png", "app/100/welcome.png"]);
  // The first one over, the other can run.
  assert.equal(spawnSync("bash", [join(other, "ci", "ui-wsl.sh"), other, "scenes"], { env }).status, 0);
});

test("a_run_that_stops_before_its_tests_returns_no_older_pictures", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  load(["menu", "welcome"]);
  assert.equal(ui("scenes").status, 0);
  writeFileSync(join(home, "no-build"), "");
  assert.equal(ui("scenes").status, 101);
  assert.deepEqual(returned(), {});
});
