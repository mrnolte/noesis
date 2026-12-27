//! Architecture rules of the workspace (layering of the crates, owners of Horned-OWL and tree-sitter, `unsafe`),
//! checked against the real dependency graph reported by `cargo metadata`.

use std::collections::{BTreeMap, BTreeSet};

use cargo_metadata::{DependencyKind, Metadata, MetadataCommand};

/// Allowed direct dependencies between workspace crates (normal and build dependencies).
const ALLOWED: &[(&str, &[&str])] = &[
    ("model", &["logging"]),
    // The way of the core into the log; a base crate.
    ("logging", &[]),
    // Atomic file replacement; a base crate.
    ("atomic-file", &["logging"]),
    (
        "syntax",
        &[
            "logging",
            "model",
            "tree-sitter-owl-fn",
            "tree-sitter-owl-ms",
            "tree-sitter-turtle",
        ],
    ),
    ("commands", &["atomic-file", "logging", "model", "syntax"]),
    ("tasks", &["logging"]),
    (
        "resolver",
        &["atomic-file", "logging", "model", "syntax", "tasks"],
    ),
    ("analysis", &["logging", "model", "tasks"]),
    ("reasoner", &["logging", "model", "tasks"]),
    ("search", &["analysis", "logging"]),
    ("vcs", &["logging", "model"]),
    ("settings", &["atomic-file", "logging"]),
    (
        "plugin-host",
        &[
            "atomic-file",
            "logging",
            "model",
            "syntax",
            "commands",
            "tasks",
            "resolver",
            "analysis",
            "reasoner",
            "search",
            "vcs",
            "settings",
        ],
    ),
    (
        "api",
        &[
            "atomic-file",
            "logging",
            "model",
            "syntax",
            "commands",
            "tasks",
            "resolver",
            "analysis",
            "reasoner",
            "search",
            "vcs",
            "settings",
            "plugin-host",
        ],
    ),
    ("cli", &["api"]),
    ("app", &["api", "file-dialog"]),
    // The native open dialog with approved FFI.
    ("file-dialog", &[]),
    ("testkit", &[]),
    // Vendored tree-sitter grammars (`grammars/`).
    ("tree-sitter-owl-fn", &[]),
    ("tree-sitter-owl-ms", &[]),
    ("tree-sitter-turtle", &[]),
];

/// The only crate that may depend on Horned-OWL directly.
const HORNED_OWL_OWNER: &str = "model";

/// The only crate that may depend on tree-sitter and the grammars directly.
const TREE_SITTER_OWNER: &str = "syntax";

/// The vendored grammars; they bind the C parser through `tree-sitter-language` and are exempt.
const GRAMMARS: &[&str] = &[
    "tree-sitter-owl-fn",
    "tree-sitter-owl-ms",
    "tree-sitter-turtle",
];

/// The crates that may leave out the workspace lints, which forbid `unsafe`: approved FFI only.
const UNSAFE_APPROVED: &[&str] = &[
    "tree-sitter-owl-fn",
    "tree-sitter-owl-ms",
    "tree-sitter-turtle",
    "file-dialog",
];

/// The only crates that may depend on `tracing` and its helpers directly. The core logs through `logging`, whose types
/// keep content of the files out of the log; the app and its dialog have their own sentences, the test helpers their
/// subscribers.
const TRACING_OWNERS: &[&str] = &["logging", "app", "file-dialog", "testkit"];

/// Test helpers; any crate may use them, but only as a dev-dependency.
const DEV_ONLY: &str = "testkit";

fn metadata() -> Result<Metadata, cargo_metadata::Error> {
    MetadataCommand::new()
        .manifest_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml"))
        .no_deps()
        .exec()
}

/// Direct normal and build dependencies of each workspace crate, by package name.
fn direct_dependencies(metadata: &Metadata) -> BTreeMap<String, BTreeSet<String>> {
    metadata
        .workspace_packages()
        .into_iter()
        .map(|package| {
            let deps = package
                .dependencies
                .iter()
                .filter(|dep| dep.kind != DependencyKind::Development)
                .map(|dep| dep.name.clone())
                .collect();
            (package.name.to_string(), deps)
        })
        .collect()
}

/// Crates the layering provides for that do not exist yet; each is created with the package that fills it, and its
/// rule applies from then on.
const PLANNED: &[&str] = &["reasoner", "search", "vcs", "plugin-host"];

/// What does not match between the rules and the crates of the workspace: crates without a rule, rules for crates
/// that neither exist nor are planned, planned crates without a rule, and planned crates that exist already.
fn rule_mismatches(rules: &[&str], crates: &BTreeSet<&str>, planned: &[&str]) -> Vec<String> {
    let mut mismatches = Vec::new();
    for name in crates {
        if !rules.contains(name) {
            mismatches.push(format!("crate without dependency rule: {name}"));
        }
        if planned.contains(name) {
            mismatches.push(format!(
                "planned crate exists, drop it from the plan: {name}"
            ));
        }
    }
    for name in rules {
        if !crates.contains(name) && !planned.contains(name) {
            mismatches.push(format!(
                "rule for a crate that neither exists nor is planned: {name}"
            ));
        }
    }
    for name in planned {
        if !rules.contains(name) {
            mismatches.push(format!("planned crate without dependency rule: {name}"));
        }
    }
    mismatches
}

#[test]
fn arch_every_crate_has_a_dependency_rule() {
    let rules: Vec<&str> = ALLOWED.iter().map(|(name, _)| *name).collect();
    let actual = direct_dependencies(&metadata().expect("cargo metadata runs"));
    let crates: BTreeSet<&str> = actual.keys().map(String::as_str).collect();
    let mismatches = rule_mismatches(&rules, &crates, PLANNED);
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}

#[test]
fn arch_planned_crates_have_rules_but_no_crate() {
    let crates = BTreeSet::from(["model", "api"]);
    assert!(rule_mismatches(&["model", "api", "vcs"], &crates, &["vcs"]).is_empty());
    assert_eq!(
        rule_mismatches(&["model", "api", "vcs"], &crates, &[]),
        ["rule for a crate that neither exists nor is planned: vcs"]
    );
    assert_eq!(
        rule_mismatches(&["model", "api"], &crates, &["vcs"]),
        ["planned crate without dependency rule: vcs"]
    );
    assert_eq!(
        rule_mismatches(&["model", "api"], &crates, &["api"]),
        ["planned crate exists, drop it from the plan: api"]
    );
    assert_eq!(
        rule_mismatches(&["model"], &crates, &[]),
        ["crate without dependency rule: api"]
    );
}

#[test]
fn arch_crate_dependencies_follow_layering() {
    let actual = direct_dependencies(&metadata().expect("cargo metadata runs"));
    let workspace: BTreeSet<&str> = actual.keys().map(String::as_str).collect();
    let mut violations = Vec::new();
    for (name, allowed) in ALLOWED {
        let Some(deps) = actual.get(*name) else {
            continue;
        };
        for dep in deps {
            if workspace.contains(dep.as_str()) && !allowed.contains(&dep.as_str()) {
                violations.push(format!("{name} -> {dep}"));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "forbidden dependencies: {violations:?}"
    );
}

#[test]
fn arch_only_model_depends_on_horned_owl() {
    let actual = direct_dependencies(&metadata().expect("cargo metadata runs"));
    let offenders: Vec<&String> = actual
        .iter()
        .filter(|(name, deps)| {
            name.as_str() != HORNED_OWL_OWNER && deps.iter().any(|dep| dep.starts_with("horned-"))
        })
        .map(|(name, _)| name)
        .collect();
    assert!(
        offenders.is_empty(),
        "only `{HORNED_OWL_OWNER}` may depend on horned-owl and its helper crates: {offenders:?}"
    );
}

#[test]
fn arch_the_core_logs_only_through_logging() {
    let actual = direct_dependencies(&metadata().expect("cargo metadata runs"));
    let offenders: Vec<String> = actual
        .iter()
        .filter(|(name, _)| !TRACING_OWNERS.contains(&name.as_str()))
        .flat_map(|(name, deps)| {
            deps.iter()
                .filter(|dep| *dep == "log" || dep.starts_with("tracing"))
                .map(move |dep| format!("{name} -> {dep}"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "the core logs through `logging`, which keeps content out of the log: {offenders:?}"
    );
}

#[test]
fn arch_only_settings_reads_toml() {
    let actual = direct_dependencies(&metadata().expect("cargo metadata runs"));
    let offenders: Vec<String> = actual
        .iter()
        .filter(|(name, _)| name.as_str() != "settings")
        .flat_map(|(name, deps)| {
            deps.iter()
                .filter(|dep| matches!(dep.as_str(), "toml" | "toml_edit"))
                .map(move |dep| format!("{name} -> {dep}"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "only `settings` may read settings files: {offenders:?}"
    );
}

#[test]
fn arch_only_the_programs_find_the_user_settings() {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for folder in ["crates", "app/src"] {
        rust_files(&workspace.join(folder), &mut files);
    }
    let allowed = |path: &std::path::Path| {
        let path = path.to_string_lossy().replace('\\', "/");
        [
            "crates/settings/src/",
            "crates/cli/src/",
            "app/src/",
            "/tests/",
        ]
        .iter()
        .any(|place| path.contains(place))
            || path.ends_with("crates/api/src/lib.rs")
    };
    let offenders: Vec<String> = files
        .iter()
        .filter(|path| !allowed(path))
        .filter(|path| {
            std::fs::read_to_string(path).is_ok_and(|text| text.contains("user_settings_file"))
        })
        .map(|path| path.display().to_string())
        .collect();
    assert!(
        offenders.is_empty(),
        "only the app and the command line find the user settings and hand them on: {offenders:?}"
    );
}

#[test]
fn arch_only_syntax_depends_on_tree_sitter() {
    let actual = direct_dependencies(&metadata().expect("cargo metadata runs"));
    let offenders: Vec<String> = actual
        .iter()
        .filter(|(name, _)| {
            name.as_str() != TREE_SITTER_OWNER && !GRAMMARS.contains(&name.as_str())
        })
        .flat_map(|(name, deps)| {
            deps.iter()
                .filter(|dep| dep.as_str() == "tree-sitter" || dep.starts_with("tree-sitter-"))
                .map(move |dep| format!("{name} -> {dep}"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "only `{TREE_SITTER_OWNER}` may depend on tree-sitter and the grammars: {offenders:?}"
    );
}

#[test]
fn arch_testkit_is_dev_dependency_only() {
    let actual = direct_dependencies(&metadata().expect("cargo metadata runs"));
    let offenders: Vec<&String> = actual
        .iter()
        .filter(|(_, deps)| deps.contains(DEV_ONLY))
        .map(|(name, _)| name)
        .collect();
    assert!(
        offenders.is_empty(),
        "`{DEV_ONLY}` may only be a dev-dependency: {offenders:?}"
    );
}

/// The line of a crate root that rebuilds it when another checkout built into the same `target/`.
const CRATE_MARKER: &str = "const _: &str = env!(\"NOESIS_CHECKOUT\");";

/// The line of a build script that reruns it when another checkout built into the same `target/`.
const SCRIPT_MARKER: &str = "println!(\"cargo:rerun-if-env-changed=NOESIS_CHECKOUT\");";

/// Every crate except the vendored grammars reads the checkout marker in its library, or in each binary if it has
/// no library (binaries and tests rebuild with the library they link), and in its build script, whose output is
/// not rebuilt with the crate. The grammars stay as upstream wrote them; a worktree that changes them is not caught.
#[test]
fn arch_every_crate_reads_the_checkout_marker() {
    let metadata = metadata().expect("cargo metadata runs");
    let mut offenders = Vec::new();
    for package in metadata.workspace_packages() {
        if GRAMMARS.contains(&package.name.as_str()) {
            continue;
        }
        let libs: Vec<_> = package.targets.iter().filter(|t| t.is_lib()).collect();
        let roots = if libs.is_empty() {
            package.targets.iter().filter(|t| t.is_bin()).collect()
        } else {
            libs
        };
        let scripts = package.targets.iter().filter(|t| t.is_custom_build());
        let checks = roots
            .into_iter()
            .map(|t| (t, CRATE_MARKER))
            .chain(scripts.map(|t| (t, SCRIPT_MARKER)));
        for (target, marker) in checks {
            let source = std::fs::read_to_string(&target.src_path).expect("source reads");
            if !source.lines().any(|line| line.trim() == marker) {
                offenders.push(format!("{} lacks `{marker}`", target.src_path));
            }
        }
    }
    assert!(offenders.is_empty(), "{offenders:#?}");
}

/// Whether a manifest inherits the workspace lints: the key `lints.workspace` is `true`, however the TOML writes it.
/// A manifest that does not parse inherits nothing.
fn inherits_workspace_lints(manifest: &str) -> bool {
    manifest
        .parse::<toml_edit::DocumentMut>()
        .ok()
        .and_then(|doc| doc.get("lints")?.get("workspace")?.as_bool())
        .unwrap_or(false)
}

const PACKAGE: &str = "[package]\nname = \"victim\"\nversion = \"0.0.0\"\nedition = \"2024\"\n";

#[test]
fn lint_inheritance_with_a_comment_after_the_table_counts() {
    let manifest = format!("{PACKAGE}[lints] # valid TOML comment\nworkspace = true\n");
    assert!(inherits_workspace_lints(&manifest));
}

#[test]
fn lint_inheritance_written_inside_a_string_does_not_count() {
    let manifest = format!("{PACKAGE}description = \"\"\"\n[lints]\nworkspace = true\n\"\"\"\n");
    assert!(!inherits_workspace_lints(&manifest));
}

#[test]
fn lint_inheritance_set_to_false_does_not_count() {
    let manifest = format!("{PACKAGE}[lints]\nworkspace = false\n");
    assert!(!inherits_workspace_lints(&manifest));
}

#[test]
fn lint_inheritance_as_dotted_key_counts() {
    let manifest = format!("lints.workspace = true\n{PACKAGE}");
    assert!(inherits_workspace_lints(&manifest));
}

#[test]
fn arch_unsafe_only_in_approved_crates() {
    let metadata = metadata().expect("cargo metadata runs");
    let offenders: Vec<String> = metadata
        .workspace_packages()
        .into_iter()
        .filter(|package| !UNSAFE_APPROVED.contains(&package.name.as_str()))
        .filter(|package| {
            let manifest = std::fs::read_to_string(&package.manifest_path).expect("manifest reads");
            !inherits_workspace_lints(&manifest)
        })
        .map(|package| package.name.to_string())
        .collect();
    assert!(
        offenders.is_empty(),
        "crates without the workspace lints (which forbid `unsafe`): {offenders:?}"
    );
}

/// The namespaces of the RDF, RDFS, OWL and XSD vocabularies.
const VOCABULARY_NAMESPACES: [&str; 4] = [
    "http://www.w3.org/2002/07/owl#",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    "http://www.w3.org/2000/01/rdf-schema#",
    "http://www.w3.org/2001/XMLSchema#",
];

/// The one source file that spells the vocabulary namespaces out.
const VOCABULARY: &str = "crates/model/src/vocab.rs";

/// The lines (from 1) of `source` that spell a vocabulary namespace out in code: comments do not count, nor do the
/// test modules of a file (`#[cfg(test)]` before an inline `mod … {`, with any visibility) up to their closing brace;
/// code after them counts again.
fn spelled_namespaces(source: &str) -> Vec<usize> {
    let lines: Vec<&str> = source.lines().collect();
    let inline_module = |line: &str| {
        let line = line.trim();
        let line = match line.strip_prefix("pub") {
            Some(rest) if rest.starts_with('(') => rest
                .split_once(')')
                .map_or(line, |(_, after)| after.trim_start()),
            Some(rest) if rest.starts_with(' ') => rest.trim_start(),
            _ => line,
        };
        line.starts_with("mod ") && line.contains('{')
    };
    let mut in_tests = vec![false; lines.len()];
    let mut i = 0;
    while i + 1 < lines.len() {
        if lines[i].trim() == "#[cfg(test)]" && inline_module(lines[i + 1]) {
            let end = block_end(&lines, i + 1);
            in_tests[i..=end].fill(true);
            i = end + 1;
        } else {
            i += 1;
        }
    }
    lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !in_tests[*i])
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter(|(_, line)| VOCABULARY_NAMESPACES.iter().any(|ns| line.contains(ns)))
        .map(|(i, _)| i + 1)
        .collect()
}

/// The index of the line that closes the block opened on line `start`: braces count outside line comments, strings
/// (also raw ones, each within its line) and character literals. Block comments and strings over several lines are
/// not recognized: a brace in them counts. The last line if the block never closes.
fn block_end(lines: &[&str], start: usize) -> usize {
    let mut depth = 0usize;
    for (i, line) in lines.iter().enumerate().skip(start) {
        let chars: Vec<char> = line.chars().collect();
        let mut at = 0;
        while at < chars.len() {
            match chars[at] {
                '/' if chars.get(at + 1) == Some(&'/') => break,
                'r' if matches!(chars.get(at + 1), Some('"' | '#')) => {
                    let hashes = chars[at + 1..].iter().take_while(|c| **c == '#').count();
                    if chars.get(at + 1 + hashes) == Some(&'"') {
                        let close: Vec<char> = std::iter::once('"')
                            .chain(std::iter::repeat_n('#', hashes))
                            .collect();
                        at += 2 + hashes;
                        while at < chars.len() && !chars[at..].starts_with(&close) {
                            at += 1;
                        }
                        at += close.len();
                        continue;
                    }
                }
                '"' => {
                    at += 1;
                    while at < chars.len() && chars[at] != '"' {
                        at += if chars[at] == '\\' { 2 } else { 1 };
                    }
                }
                // A character literal, not a lifetime: `'x'` or `'\x'`.
                '\'' if chars.get(at + 2) == Some(&'\'') => at += 2,
                '\'' if chars.get(at + 1) == Some(&'\\') && chars.get(at + 3) == Some(&'\'') => {
                    at += 3
                }
                '{' => depth += 1,
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }
    lines.len().saturating_sub(1)
}

/// The `.rs` files below `dir`, recursively.
fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn namespace_spelling_resumes_after_an_inline_test_module() {
    let owl = VOCABULARY_NAMESPACES[0];
    let source = format!(
        "#[cfg(test)]\nmod tests {{\n    const A: &str = \"{owl}\";\n}}\nconst B: &str = \"{owl}\";\n"
    );
    assert_eq!(
        spelled_namespaces(&source),
        [5],
        "production code after tests must be checked"
    );
}

#[test]
fn namespace_spelling_counts_code_outside_the_test_module_only() {
    let owl = VOCABULARY_NAMESPACES[0];
    let source = format!(
        "// see {owl}Thing\nconst A: &str = \"{owl}Thing\";\n/// {owl}\n#[cfg(test)]\nfn f() {{}}\nconst C: &str = \"{owl}\";\n#[cfg(test)]\nmod helpers;\nconst D: &str = \"{owl}\";\n#[cfg(test)]\npub(crate) mod tests {{\n    const B: &str = \"{owl}\";\n}}\n"
    );
    assert_eq!(spelled_namespaces(&source), [2, 6, 9]);
}

#[test]
fn namespace_spelling_skips_only_the_test_module_whatever_braces_it_holds() {
    let owl = VOCABULARY_NAMESPACES[0];
    let source = format!(
        "#[cfg(test)]\nmod tests {{\n    fn f() {{ if true {{ g(\"}}\", '}}', r#\"}}\"#); }} }}\n    // }}\n    const A: &str = \"{owl}\";\n}}\nconst B: &str = \"{owl}\";\n#[cfg(test)]\nmod more {{\n    const C: &str = \"{owl}\";\n}}\nconst D: &str = \"{owl}\";\n"
    );
    assert_eq!(spelled_namespaces(&source), [7, 12]);
}

/// The vocabulary namespaces are spelled out only in `model::vocab`; everything else (other than tests and the test
/// helpers) names the vocabulary through it.
#[test]
fn namespace_iris_are_spelled_only_in_vocab() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&root.join("app/src"), &mut files);
    for entry in std::fs::read_dir(root.join("crates"))
        .expect("crates folder reads")
        .flatten()
    {
        if entry.file_name() != "testkit" {
            rust_files(&entry.path().join("src"), &mut files);
        }
    }
    let mut offenders = Vec::new();
    for file in files {
        let shown = file
            .strip_prefix(&root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        // Test modules in files of their own: `core/tests.rs`, `foo_tests.rs`.
        if shown == VOCABULARY || shown.ends_with("_tests.rs") || shown.ends_with("/tests.rs") {
            continue;
        }
        let source = std::fs::read_to_string(&file).expect("source reads");
        for line in spelled_namespaces(&source) {
            offenders.push(format!("{shown}:{line}"));
        }
    }
    assert!(offenders.is_empty(), "{offenders:#?}");
}
