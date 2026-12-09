//! License rules: every piece of third-party code or data in the
//! repository and every copyleft dependency is named in `NOTICE`. `cargo deny` checks the licenses themselves;
//! `ui/scripts/check-licenses.mjs` does the same for the UI packages.

use std::fs;
use std::path::{Path, PathBuf};

use cargo_metadata::MetadataCommand;

/// The repository root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn notice() -> std::io::Result<String> {
    fs::read_to_string(root().join("NOTICE"))
}

/// Whether `name` occurs in `text` as a whole word (not as part of a longer name or path segment).
fn names(text: &str, name: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    text.match_indices(name).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + name.len()..].chars().next();
        !before.is_some_and(part) && !after.is_some_and(part)
    })
}

#[test]
fn lic_foreign_code_has_license_and_notice_entry() {
    let notice = notice().expect("NOTICE is readable");
    let grammars = fs::read_dir(root().join("grammars")).expect("grammars/ is readable");
    let mut problems = Vec::new();
    let mut count = 0;
    for entry in grammars {
        let path = entry.expect("grammar entry").path();
        if !path.is_dir() {
            continue;
        }
        count += 1;
        let dir = format!(
            "grammars/{}",
            path.file_name().expect("dir name").to_string_lossy()
        );
        for file in ["LICENSE", "UPSTREAM.md"] {
            if !path.join(file).is_file() {
                problems.push(format!("{dir}/{file} missing"));
            }
        }
        if !names(&notice, &dir) {
            problems.push(format!("{dir} not in NOTICE"));
        }
    }
    assert!(count >= 2, "expected the vendored grammars, found {count}");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn lic_committed_corpus_conversions_are_in_notice() {
    let notice = notice().expect("NOTICE is readable");
    let manifest =
        fs::read_to_string(root().join("corpus/manifest.tsv")).expect("manifest is readable");
    let mut header: Option<Vec<&str>> = None;
    let mut missing = Vec::new();
    let mut count = 0;
    for line in manifest.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let Some(columns) = &header else {
            header = Some(fields);
            continue;
        };
        let column = |name: &str| {
            columns
                .iter()
                .position(|c| *c == name)
                .and_then(|i| fields.get(i).copied())
                .unwrap_or_default()
        };
        if column("source") == "local" && column("license") != "GPL-3.0-or-later" {
            count += 1;
            let path = format!("corpus/{}", column("path"));
            if !names(&notice, &path) {
                missing.push(path);
            }
        }
    }
    assert!(
        count >= 3,
        "expected the Pizza and BFO conversions, found {count}"
    );
    assert!(missing.is_empty(), "not in NOTICE: {missing:?}");
}

/// Whether an SPDX expression leaves no choice but a copyleft license (LGPL, MPL, GPL).
fn copyleft_only(expression: &str) -> bool {
    let copyleft = |alternative: &str| {
        ["LGPL", "MPL", "GPL"]
            .iter()
            .any(|family| alternative.contains(family))
    };
    expression
        .split(" OR ")
        .flat_map(|alternative| alternative.split('/'))
        .all(copyleft)
}

#[test]
fn lic_copyleft_dependencies_are_in_notice() {
    let notice = notice().expect("NOTICE is readable");
    let metadata = MetadataCommand::new()
        .manifest_path(root().join("Cargo.toml"))
        .exec()
        .expect("cargo metadata runs");
    let workspace = metadata.workspace_members.clone();
    let mut missing: Vec<String> = metadata
        .packages
        .iter()
        .filter(|package| !workspace.contains(&package.id))
        .filter(|package| package.license.as_deref().is_some_and(copyleft_only))
        .filter(|package| !names(&notice, &package.name))
        .map(|package| format!("{} ({:?})", package.name, package.license))
        .collect();
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "copyleft crates not in NOTICE: {missing:#?}"
    );
}

/// Repository and revision of a Git source as Cargo reports it (`git+<repo>?rev=<x>#<commit>`); `None` for
/// other sources (crates.io, paths).
fn git_source(source: &str) -> Option<(&str, &str)> {
    let rest = source.strip_prefix("git+")?;
    let (location, commit) = rest.split_once('#')?;
    let repository = location.split_once('?').map_or(location, |(repo, _)| repo);
    Some((repository, commit))
}

#[test]
fn git_source_splits_repository_and_commit() {
    assert_eq!(
        git_source("git+https://github.com/a/b?rev=12ab#12abcdef"),
        Some(("https://github.com/a/b", "12abcdef"))
    );
    assert_eq!(
        git_source("git+https://github.com/a/b#12abcdef"),
        Some(("https://github.com/a/b", "12abcdef"))
    );
    assert_eq!(
        git_source("registry+https://github.com/rust-lang/crates.io-index"),
        None
    );
}

/// A copyleft crate built from a Git repository is a modified or unreleased version: `NOTICE` names the
/// repository and the commit actually linked, so its source can be found.
#[test]
fn copyleft_git_dependencies_name_repository_and_commit_in_notice() {
    let notice = notice().expect("NOTICE is readable");
    let metadata = MetadataCommand::new()
        .manifest_path(root().join("Cargo.toml"))
        .exec()
        .expect("cargo metadata runs");
    let workspace = metadata.workspace_members.clone();
    let mut missing: Vec<String> = metadata
        .packages
        .iter()
        .filter(|package| !workspace.contains(&package.id))
        .filter(|package| package.license.as_deref().is_some_and(copyleft_only))
        .filter_map(|package| {
            let source = package.source.as_ref()?;
            let (repository, commit) = git_source(&source.repr)?;
            (!notice.contains(repository) || !notice.contains(commit))
                .then(|| format!("{}: {repository} at {commit}", package.name))
        })
        .collect();
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "copyleft crates from Git without repository and commit in NOTICE: {missing:#?}"
    );
}

#[test]
fn lic_copyleft_only_detects_expressions() {
    assert!(copyleft_only("LGPL-3.0"));
    assert!(copyleft_only("MPL-2.0+"));
    assert!(!copyleft_only("MIT OR Apache-2.0"));
    assert!(!copyleft_only("MPL-2.0 OR MIT"));
    assert!(!copyleft_only("MIT/Apache-2.0"));
}

/// Directories that are generated, downloaded or tool state (`.claude` holds worktrees of other branches), never part
/// of the repository.
const SKIPPED: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "fetched",
    ".idea",
    ".claude",
];

/// Paths (relative to the root) that may hold third-party license texts: vendored code and the corpus, whose
/// licenses `corpus/manifest.tsv` records.
const LICENSED_PLACES: &[&str] = &["grammars/", "corpus/"];

fn license_files(dir: &Path, found: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if !SKIPPED.contains(&name.as_str()) {
                license_files(&path, found);
            }
            continue;
        }
        // `LICENSE`, `LICENSE.txt`, `LICENSE-MIT`, `COPYING`, `…-OFL.txt`; not `licenses.rs`.
        let upper = name.to_uppercase();
        let stem = upper.split('.').next().unwrap_or_default();
        let license_text = ["LICENSE", "LICENCE", "COPYING"].iter().any(|base| {
            stem == *base
                || stem.starts_with(&format!("{base}-"))
                || stem.starts_with(&format!("{base}_"))
        });
        if license_text || stem.contains("OFL") {
            let relative = path
                .strip_prefix(root())
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            found.push(relative);
        }
    }
}

#[test]
fn lic_no_unchecked_third_party_files() {
    let mut found = Vec::new();
    license_files(&root(), &mut found);
    let unchecked: Vec<&String> = found
        .iter()
        .filter(|path| path.as_str() != "LICENSE")
        .filter(|path| !LICENSED_PLACES.iter().any(|place| path.starts_with(place)))
        .collect();
    assert!(
        unchecked.is_empty(),
        "third-party license files outside grammars/ and corpus/; add them to NOTICE and this test: {unchecked:?}"
    );
}
