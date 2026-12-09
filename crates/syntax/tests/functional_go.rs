//! Where loading go-base in Functional Syntax (`just go-ofn`) spends time and memory: Horned-OWL alone, the syntax
//! tree alone, and reading blocks one by one. Each measurement runs in a process of its own, so that its memory peak
//! is measured from outside.
//!
//! Release: `cargo nextest run --workspace --release -E 'binary(functional_go)' --run-ignored only --no-capture`.

use std::time::Instant;

use model::{Format, LoadOptions};
use syntax::{LoadedSource, SyntaxLanguage, parse};

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn go_ofn() -> String {
    let path = testkit::corpus_dir().join("fetched/go-ofn/go-base.ofn");
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; run `just go-ofn`", path.display()));
    String::from_utf8(bytes).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
#[ignore = "needs `just go-ofn` and a release build"]
fn functional_go_horned_only() {
    let text = go_ofn();
    let start = Instant::now();
    let parsed = model::load(
        text.as_bytes(),
        &LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    println!(
        "Horned-OWL: {} components in {:?}",
        parsed.components.len(),
        start.elapsed()
    );
}

#[test]
#[ignore = "needs `just go-ofn` and a release build"]
fn functional_go_tree_only() {
    let text = go_ofn();
    let len = text.len();
    let start = Instant::now();
    let tree = parse(SyntaxLanguage::Functional, text).unwrap_or_else(|e| panic!("{e}"));
    let parsed = start.elapsed();
    let start = Instant::now();
    let blocks = tree.blocks();
    let scanned = start.elapsed();
    let start = Instant::now();
    let errors = tree.errors().len();
    println!(
        "tree-sitter: {len} bytes parsed in {parsed:?}; {} blocks scanned in {scanned:?}; {errors} errors in {:?}",
        blocks.len(),
        start.elapsed()
    );
}

/// The first `n` axioms of go-base with the prefixes and the header.
fn sample(text: &str, n: usize) -> String {
    let head_end = text.find("\nDeclaration(").unwrap_or(0) + 1;
    let body: String = text[head_end..]
        .lines()
        .take(n)
        .map(|line| format!("{line}\n"))
        .collect();
    format!("{}{body})\n", &text[..head_end])
}

#[test]
#[ignore = "needs `just go-ofn` and a release build"]
fn functional_go_block_reads() {
    let text = sample(&go_ofn(), 20_000);
    let parsed = model::load(
        text.as_bytes(),
        &LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let tree = parse(SyntaxLanguage::Functional, text).unwrap_or_else(|e| panic!("{e}"));
    let blocks = tree.blocks().len();
    let start = Instant::now();
    let source = LoadedSource::new(tree, &parsed.components);
    let elapsed = start.elapsed();
    println!(
        "{blocks} blocks read one by one in {elapsed:?} ({:?} per block); {} broken",
        elapsed / u32::try_from(blocks.max(1)).unwrap_or(u32::MAX),
        source.broken().len()
    );
}
