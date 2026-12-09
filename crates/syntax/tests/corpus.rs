//! The vendored grammars against the corpus.

use std::ops::Range;

use syntax::{SyntaxError, SyntaxLanguage, SyntaxTree, parse};
use testkit::{Entry, Expect, Group};

/// The corpus files of `format` in group `small`, all present.
fn corpus(format: &str) -> Vec<Entry> {
    let entries: Vec<Entry> = testkit::manifest()
        .into_iter()
        .filter(|entry| entry.format == format && entry.group == Group::Small && !entry.is_copy())
        .collect();
    assert!(
        !entries.is_empty(),
        "no `{format}` files in corpus/manifest.tsv"
    );
    testkit::require_present(&entries);
    entries
}

fn parse_entry(entry: &Entry, language: SyntaxLanguage) -> SyntaxTree {
    let text = match String::from_utf8(entry.read()) {
        Ok(text) => text,
        Err(err) => panic!("`{entry}` is not UTF-8: {err}"),
    };
    match parse(language, text) {
        Ok(tree) => tree,
        Err(err) => panic!("`{entry}`: {err}"),
    }
}

fn describe(errors: &[SyntaxError]) -> String {
    errors
        .iter()
        .map(|e| {
            format!(
                "{}:{} {:?}",
                e.start.line_number(),
                e.start.column + 1,
                e.kind
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parses every file of `format` and checks it against the manifest: `ok` has no error nodes,
/// `parse-error` has at least one.
fn corpus_matches_manifest(format: &str, language: SyntaxLanguage) {
    let mut failures = Vec::new();
    for entry in corpus(format) {
        let errors = parse_entry(&entry, language).errors();
        match entry.expect {
            Expect::Ok if !errors.is_empty() => {
                failures.push(format!("{entry}: unexpected errors {}", describe(&errors)));
            }
            Expect::ParseError if errors.is_empty() => {
                failures.push(format!("{entry}: expected a parse error, found none"));
            }
            _ => {}
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn turtle_corpus_matches_manifest() {
    corpus_matches_manifest("turtle", SyntaxLanguage::Turtle);
}

#[test]
fn functional_corpus_parses_without_errors() {
    corpus_matches_manifest("functional", SyntaxLanguage::Functional);
}

#[test]
fn manchester_corpus_matches_manifest() {
    corpus_matches_manifest("manchester", SyntaxLanguage::Manchester);
}

/// The byte range from the line that starts with `from` up to the line that starts with `to`.
fn region(text: &str, from: &str, to: &str) -> Range<usize> {
    let start = line_start(text, from);
    let end = line_start(text, to);
    assert!(start < end, "`{from}` must come before `{to}`");
    start..end
}

fn line_start(text: &str, prefix: &str) -> usize {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with(prefix) {
            return offset;
        }
        offset += line.len();
    }
    panic!("no line starts with `{prefix}`");
}

/// Every error lies in one of the broken regions, and every broken region has an error.
fn errors_stay_in_blocks(path: &str, language: SyntaxLanguage, broken: &[(&str, &str)]) {
    let tree = parse_entry(&testkit::entry(path), language);
    let regions: Vec<Range<usize>> = broken
        .iter()
        .map(|(from, to)| region(&tree.text().to_string(), from, to))
        .collect();
    let within = |error: &SyntaxError, r: &Range<usize>| {
        r.start <= error.range.start && error.range.end <= r.end
    };
    let errors = tree.errors();
    for error in &errors {
        assert!(
            regions.iter().any(|r| within(error, r)),
            "{path}: error outside the broken blocks at {}",
            describe(std::slice::from_ref(error))
        );
    }
    for ((from, _), r) in broken.iter().zip(&regions) {
        assert!(
            errors.iter().any(|e| within(e, r)),
            "{path}: the broken block `{from}` has no error"
        );
    }
}

#[test]
fn broken_block_error_stays_in_block() {
    errors_stay_in_blocks(
        "edge-cases/omn/broken-frame.omn",
        SyntaxLanguage::Manchester,
        &[
            ("Class: :Unbalanced", "Class: :Intact2"),
            ("Class: :BadSection", "Class: :Intact3"),
        ],
    );
    errors_stay_in_blocks(
        "edge-cases/ttl/broken-blocks.ttl",
        SyntaxLanguage::Turtle,
        &[
            (":MissingDot", ":Intact2"),
            (":StrayToken", ":Intact3"),
            (":UnclosedBracket", ":Intact4"),
        ],
    );
}
