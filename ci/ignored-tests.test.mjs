// An ignored test runs only where it is named: in a filter of the nightly run, or in a script or test that starts it.
// Every other one is a tool for measuring by hand and stands below with its reason, so that a limit nobody checks does
// not go unnoticed.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const read = (...parts) => readFileSync(join(root, ...parts), "utf8");

const MEASURES = "a measurement without a limit, run by hand";
const OTHER_TEST = "started by another test, in a process of its own";
/** The ignored tests no run names, by package and name. */
const BY_HAND = {
  ...Object.fromEntries(
    ["rdf_xml", "turtle", "functional", "manchester"].flatMap((format) => [
      [`api::balance_${format}_parts`, MEASURES],
      [`api::balance_${format}_core`, MEASURES],
      [`api::go_base_${format}_open_stages`, MEASURES],
    ]),
  ),
  "api::balance_go_closure_core": MEASURES,
  "api::go_base_annotate_general_class_axiom": MEASURES,
  "api::go_base_delete_right_after_opening": MEASURES,
  "api::go_language_first_runs": MEASURES,
  "api::nested_case": OTHER_TEST,
  "api::system_trash_round_trip": "uses the trash of whoever runs it",
  "api::undo_with_a_trash_of_its_own": OTHER_TEST,
  "resolver::fetch_owl_time_from_the_web": "needs the network",
  "resolver::process_that_stores": OTHER_TEST,
  "syntax::duplicate_search_with_rebound_prefixes": MEASURES,
  "syntax::functional_go_block_reads": MEASURES,
  "syntax::functional_go_horned_only": MEASURES,
  "syntax::functional_go_tree_only": MEASURES,
  "syntax::turtle_parse_and_pass_times": MEASURES,
};

/** The names of the functions `text` (Rust) marks with `#[ignore]`. */
export function ignoredTests(text) {
  return [...text.matchAll(/^[ \t]*#\[ignore\b[\s\S]*?\n[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)/gm)].map((m) => m[1]);
}

/** The tests a nextest filter names whole (`test(/(^|::)name$/)`). */
export function namedTests(text) {
  return [...text.matchAll(/test\(\/\(\^\|::\)(\w+)\$\/\)/g)].map((m) => m[1]);
}

test("ignored_tests_are_found_with_and_without_a_reason", () => {
  const text = `#[test]
#[ignore = "slow (see \`fn other\`)"]
fn a() {}
    #[ignore]
    #[cfg(unix)]
    #[test]
    pub(crate) fn b() {}
#[test]
fn c() {}
// #[ignore] in a comment
fn d() {}`;
  assert.deepEqual(ignoredTests(text), ["a", "b"]);
  assert.deepEqual(namedTests("test(/(^|::)a$/) | test(/(^|::)b_c$/)"), ["a", "b_c"]);
});

/** Every ignored test of the workspace as `package::name`; the folder of a crate has the name of its package. */
function ignored() {
  const paths = execFileSync("git", ["grep", "-l", "--untracked", "-F", "#[ignore", "--", "crates/*.rs", "app/*.rs"], { cwd: root, encoding: "utf8" });
  return paths
    .split("\n")
    .filter(Boolean)
    .flatMap((path) => ignoredTests(read(path)).map((name) => `${/^(?:crates\/)?([^/]+)\//.exec(path)[1]}::${name}`))
    .sort();
}

/** The filters of the nightly run (`nightly_… := "…"` in the Justfile) with their names, and the tests in each. */
function nightlyFilters() {
  const filters = [...read("Justfile").matchAll(/^(nightly_\w+) := "(.*)"$/gm)].filter(([, , value]) => value.includes("test("));
  assert.ok(filters.length > 0);
  return filters.map(([, name, value]) => ({ name, tests: namedTests(value) }));
}

test("every_ignored_test_runs_nightly_or_says_why_not", () => {
  const all = ignored();
  assert.ok(all.length > 0);
  const packages = [...(/^nightly_packages := "(.*)"$/m.exec(read("Justfile"))?.[1] ?? "").matchAll(/-p (\S+)/g)].map((m) => m[1]);
  const named = [...nightlyFilters().flatMap((filter) => filter.tests), ...namedTests(read("ci", "typing-ab.mjs"))];
  // A filter over the nightly packages does not reach a test of another package.
  const run = all.filter((test) => named.includes(test.split("::")[1]) && packages.includes(test.split("::")[0]));
  const rest = all.filter((test) => !run.includes(test));
  assert.deepEqual(rest, Object.keys(BY_HAND).sort());
  // A filter that names no test selects nothing and stays quiet about it.
  assert.deepEqual(named.filter((name) => !run.some((test) => test.endsWith(`::${name}`))), []);
});

test("the_nightly_run_uses_every_filter", () => {
  const justfile = read("Justfile");
  const workflow = read(".github", "workflows", "nightly.yml").replace(/^\s*#.*$/gm, "");
  for (const { name } of nightlyFilters()) {
    const recipe = new RegExp(`^([\\w-]+):\\s*\\r?\\n(?:[ \\t]+.*\\r?\\n)*?[ \\t]+cargo nextest run .*\\{\\{${name}\\}\\}`, "m").exec(justfile)?.[1];
    assert.ok(recipe, `no recipe runs ${name}`);
    assert.match(workflow, new RegExp(`\\bjust ${recipe}\\b`), name);
  }
});
