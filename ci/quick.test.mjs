// Tests of `ci/quick.mjs`: `node --test ci/quick.test.mjs`.
import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { commandOf, firstBase, nulPaths, packageName, stepsFor, workspacePackages } from "./quick.mjs";

const packages = {
  "crates/api": "api",
  "crates/model": "model",
  "crates/syntax": "syntax",
  "grammars/turtle": "tree-sitter-turtle",
  app: "app",
};
const steps = (files, uiBuilt = true) =>
  stepsFor(files, packages, uiBuilt).map((s) => ("nextest" in s ? `nextest ${s.nextest ?? "all"}` : s.recipe));

test("documentation_alone_needs_only_the_cheap_checks", () => {
  assert.deepEqual(steps(["README.md"]), ["fmt"]);
});

test("a_changed_crate_tests_itself_and_its_dependants_after_lints", () => {
  assert.deepEqual(steps(["crates/syntax/src/turtle.rs", "crates/model/src/store.rs"]), [
    "fmt",
    "lint",
    "nextest rdeps(model) | rdeps(syntax) | binary(architecture)",
    "machete",
  ]);
});

test("a_grammar_is_a_package_of_its_own", () => {
  assert.deepEqual(steps(["grammars/turtle/src/parser.c"]), [
    "fmt",
    "lint",
    "nextest rdeps(tree-sitter-turtle) | binary(architecture)",
    "machete",
  ]);
});

test("the_workspace_the_lock_file_and_the_corpus_need_every_test_and_the_license_check_where_it_reads", () => {
  assert.deepEqual(steps(["Cargo.lock"]), ["fmt", "lint", "nextest all", "machete", "deny"]);
  assert.deepEqual(steps(["corpus/small/pizza.ttl"]), ["fmt", "lint", "nextest all", "machete"]);
  assert.deepEqual(steps(["crates/model/Cargo.toml"]), ["fmt", "lint", "nextest rdeps(model) | binary(architecture)", "machete", "deny"]);
});

test("the_ui_runs_its_checks_and_is_built_first_when_rust_needs_it", () => {
  assert.deepEqual(steps(["ui/src/App.svelte"]), ["fmt", "ui", "ci-test"]);
  assert.deepEqual(steps(["ui/src/App.svelte", "app/src/main.rs"]), [
    "fmt",
    "ui-build",
    "lint",
    "nextest rdeps(app) | binary(architecture)",
    "machete",
    "ui",
    "ci-test",
  ]);
  assert.deepEqual(steps(["crates/model/src/lib.rs"], false), [
    "fmt",
    "ui-build",
    "lint",
    "nextest rdeps(model) | binary(architecture)",
    "machete",
  ]);
});

test("the_words_belong_to_the_core_and_the_ui", () => {
  const found = steps(["locales/de/core.ftl"]);
  assert.ok(found.includes("ui"));
  assert.ok(found.includes("nextest rdeps(api) | binary(architecture)"));
});

test("scripts_workflows_recipes_and_ui_sources_run_the_script_tests", () => {
  for (const file of ["ci/quick.mjs", "corpus/fetch.sh", ".github/workflows/ci.yml", "Justfile", "ui/src/lib/theme/tokens.css"]) {
    assert.ok(steps([file]).includes("ci-test"), file);
  }
});

test("a_change_of_the_website_builds_it", () => {
  assert.deepEqual(steps(["site/astro.config.mjs"]), ["fmt", "ci-test", "site-check"]);
  assert.deepEqual(steps(["ci/site-links.mjs"]), ["fmt", "ci-test", "site-check"]);
  assert.ok(steps(["ui/scripts/check-licenses.mjs"]).includes("site-check"));
  assert.ok(!steps(["ui/src/App.svelte"]).includes("site-check"));
  // The pages with the settings and the rules are written and compared by a test of the core, the one with the
  // shortcuts by a test of the UI.
  for (const page of ["src/content/docs/problems/import-unused.md", "src/content/docs/reference/settings.md", "src/problems.json"]) {
    assert.ok(steps([`site/${page}`]).includes("nextest rdeps(api) | binary(architecture)"), page);
  }
  assert.deepEqual(steps(["site/src/content/docs/reference/shortcuts.md"]), ["fmt", "ui", "ci-test", "site-check"]);
});

test("the_notices_run_every_license_check", () => {
  assert.deepEqual(steps(["NOTICE"]), [
    "fmt",
    "ui-build",
    "lint",
    "nextest rdeps(api) | binary(architecture)",
    "machete",
    "ui",
    "ci-test",
    "site-check",
  ]);
});

test("the_icon_belongs_to_the_app_the_ui_and_the_website", () => {
  assert.deepEqual(steps(["app/icons/Noesis.svg"]), [
    "fmt",
    "ui-build",
    "lint",
    "nextest rdeps(app) | binary(architecture)",
    "machete",
    "ui",
    "ci-test",
  ]);
});

test("a_scene_runs_the_test_that_the_pages_name_scenes_there_are", () => {
  assert.deepEqual(steps(["ui/e2e/scenes/welcome.test.ts"]), ["fmt", "ui", "ci-test"]);
});

test("the_generated_pages_run_the_tests_of_the_ui_that_look_there", () => {
  for (const page of ["problems/import-unused.md", "reference/settings.md"]) {
    assert.ok(steps([`site/src/content/docs/${page}`]).includes("ui"), page);
  }
});

test("a_step_is_a_recipe_or_nextest_over_the_workspace", () => {
  assert.deepEqual(commandOf({ recipe: "lint" }), ["just", ["lint"]]);
  assert.deepEqual(commandOf({ nextest: "rdeps(model)" }), [
    "cargo",
    ["nextest", "run", "--workspace", "--no-tests=pass", "-E", "rdeps(model)"],
  ]);
  assert.deepEqual(commandOf({ nextest: null }), ["cargo", ["nextest", "run", "--workspace"]]);
});

test("the_package_name_comes_from_the_package_table_not_from_a_bench_or_test", () => {
  const manifest = '[[bench]]\nname = "load"\n\n[package]\nname = "model"\nversion = "0.1.0"\n\n[[test]]\nname = "diff"\n';
  assert.equal(packageName(manifest), "model");
  assert.equal(packageName('[package]\r\nname = "x"\r\n'), "x");
  assert.equal(packageName("[workspace]\nmembers = []\n"), null);
});

test("every_workspace_package_of_the_repository_is_found", () => {
  const root = join(fileURLToPath(new URL(".", import.meta.url)), "..");
  const found = workspacePackages(root);
  assert.equal(found["crates/model"], "model");
  assert.equal(found["grammars/turtle"], "tree-sitter-turtle");
  assert.equal(found.app, "app");
});

test("files_outside_packages_run_the_tests_that_read_them", () => {
  assert.deepEqual(steps(["ui/src/lib/api/bindings.ts"]), [
    "fmt",
    "ui-build",
    "lint",
    "nextest rdeps(app) | binary(architecture)",
    "machete",
    "ui",
    "ci-test",
  ]);
});

test("tool_settings_need_every_test", () => {
  for (const file of ["clippy.toml", ".rustfmt.toml", ".config/nextest.toml"]) {
    assert.ok(steps([file]).includes("nextest all"), file);
  }
});

test("the_ui_build_scripts_run_the_script_tests", () => {
  assert.ok(steps(["ui/scripts/build-inputs.mjs"]).includes("ci-test"));
});

test("a_moved_or_removed_package_needs_every_test", () => {
  assert.ok(steps(["crates/old/src/lib.rs", "crates/new/src/lib.rs"]).includes("nextest all"));
});

test("without_a_branch_point_every_step_runs", () => {
  assert.deepEqual(steps(null), ["fmt", "ui-build", "lint", "nextest all", "machete", "deny", "ui", "ci-test", "site-check"]);
  assert.equal(
    firstBase(["origin/master", "master"], (rev) => rev === "master"),
    "master",
  );
  assert.equal(
    firstBase(["origin/master"], () => false),
    null,
  );
});

test("paths_from_git_stay_as_they_are", () => {
  const out = "crates/model/src/ä.rs\0crates/model/src/\u{10000}.rs\0";
  assert.deepEqual(nulPaths(out), ["crates/model/src/ä.rs", "crates/model/src/\u{10000}.rs"]);
  assert.deepEqual(steps(nulPaths(out)), ["fmt", "lint", "nextest rdeps(model) | binary(architecture)", "machete"]);
});

test("changes_to_checkout_and_timeout_settings_run_the_script_tests", () => {
  for (const file of [".cargo/config.toml", ".config/nextest.toml"]) {
    assert.deepEqual(steps([file]), ["fmt", "lint", "nextest all", "machete", "ci-test"], file);
  }
});

test("the_pages_of_the_ui_and_the_rust_tests_run_the_script_tests", () => {
  for (const file of ["ui/editor.html", "ui/vite.config.ts", "crates/api/tests/open_go_closure.rs", "app/tests/log.rs"]) {
    assert.ok(steps([file]).includes("ci-test"), file);
  }
});
