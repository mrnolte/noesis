//! Statements written twice in Turtle and RDF/XML.

#![allow(clippy::unwrap_used, missing_docs)]

use syntax::{SourceText, SyntaxLanguage};

fn source(language: SyntaxLanguage, text: &str) -> SourceText {
    let (parsed, loaded) =
        syntax::read_tolerant(language, text, &[]).unwrap_or_else(|e| panic!("{e}"));
    let (store, _) = model::ComponentStore::from_components(parsed.components.iter().cloned());
    loaded.into_source_text(&parsed.components, |c| store.find(c))
}

/// The duplicates of `text` as (line, line of the first).
fn duplicates(language: SyntaxLanguage, text: &str) -> Vec<(usize, usize)> {
    let source = source(language, text);
    source
        .duplicate_statements()
        .iter()
        .map(|d| {
            assert_eq!(
                source.text().slice(d.range.clone()),
                source.text().slice(d.first.clone())
            );
            (
                source.text().line_number(d.range.start),
                source.text().line_number(d.first.start),
            )
        })
        .collect()
}

const PREFIXES: &str =
    "@prefix : <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n";

#[test]
fn equal_statements_are_found_with_the_first() {
    let text = format!(
        "{PREFIXES}:a :p [ a :A ] .\n:b :p :c .\n:a :p [ a :A ] .\n:a :p [ a :A ] .\n:a :p [ a :B ] .\n"
    );
    assert_eq!(duplicates(SyntaxLanguage::Turtle, &text), [(5, 3), (6, 3)]);
}

#[test]
fn equal_text_under_other_prefixes_is_no_duplicate() {
    let text = "@prefix : <http://a/> .\n:a :p [ ] .\n@prefix : <http://b/> .\n:a :p [ ] .\n";
    assert_eq!(duplicates(SyntaxLanguage::Turtle, text), []);
    let unused = "@prefix : <http://a/> .\n:a :p [ ] .\n@prefix ex: <http://b/> .\n:a :p [ ] .\n";
    assert_eq!(duplicates(SyntaxLanguage::Turtle, unused), [(4, 2)]);
    let base = "@base <http://a/> .\n<a> <p> [ ] .\n@base <http://b/> .\n<a> <p> [ ] .\n";
    assert_eq!(duplicates(SyntaxLanguage::Turtle, base), []);
}

/// Other space inside makes another text, and another anonymous individual; a comment after the statement does not.
#[test]
fn statements_differing_in_space_are_no_duplicates() {
    let text = format!("{PREFIXES}:a :p [ ] .\n:a  :p [ ] .\n:a :p [ ] . # why\n:a :p [ ] .\n");
    assert_eq!(duplicates(SyntaxLanguage::Turtle, &text), [(5, 3), (6, 3)]);
}

#[test]
fn duplicates_are_found_with_crlf_and_characters_beyond_the_basic_plane() {
    let text = "@prefix : <http://example.org/> .\r\n:a :p \"\u{1D504}\" .\r\n\r\n:a :p \"\u{1D504}\" .\r\n";
    let source = source(SyntaxLanguage::Turtle, text);
    let found = source.duplicate_statements();
    assert_eq!(found.len(), 1);
    assert_eq!(&text[found[0].range.clone()], ":a :p \"\u{1D504}\" .");
    assert_eq!(&text[found[0].first.clone()], ":a :p \"\u{1D504}\" .");
    assert!(found[0].first.end < found[0].range.start);
}

#[test]
fn equal_node_elements_are_duplicates_in_rdf_xml() {
    let text = "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
                xmlns:ex=\"http://example.org/\">\n\
                <rdf:Description rdf:about=\"http://example.org/a\">\n  <ex:p><rdf:Description/></ex:p>\n</rdf:Description>\n\
                <rdf:Description rdf:about=\"http://example.org/a\">\n  <ex:p><rdf:Description/></ex:p>\n</rdf:Description>\n\
                </rdf:RDF>\n";
    assert_eq!(duplicates(SyntaxLanguage::RdfXml, text), [(6, 3)]);
}

#[test]
fn other_languages_have_no_duplicate_statements() {
    let text =
        "Prefix(:=<http://example.org/>)\nOntology(\nSubClassOf(:A :B)\nSubClassOf(:A :B)\n)\n";
    assert_eq!(duplicates(SyntaxLanguage::Functional, text), []);
}

#[test]
#[should_panic(expected = "different resolved subjects marked as duplicates")]
fn successive_relative_bases_change_the_subject() {
    let text = format!(
        "{PREFIXES}@base <http://e/> .\n@base <sub/> .\n<a> a owl:Class .\n@base <sub/> .\n<a> a owl:Class .\n"
    );
    let (parsed, _) = syntax::read_tolerant(SyntaxLanguage::Turtle, &text, &[]).expect("parse");
    let iris: std::collections::HashSet<_> = parsed
        .components
        .iter()
        .flat_map(|c| model::component_iris(c))
        .collect();
    for iri in ["http://e/sub/a", "http://e/sub/sub/a"] {
        assert!(iris.contains(&model::iri(iri)), "{iris:?}");
    }
    assert_eq!(
        duplicates(SyntaxLanguage::Turtle, &text),
        [],
        "different resolved subjects marked as duplicates"
    );
}

#[test]
#[should_panic(expected = "absolute statement lost after an unrelated base change")]
fn absolute_statements_ignore_base_changes() {
    let statement = "<http://e/a> <http://e/p> <http://e/b> .";
    let text = format!("@base <http://a/> .\n{statement}\n@base <http://b/> .\n{statement}\n");
    let source = source(SyntaxLanguage::Turtle, &text);
    assert!(source.broken().is_empty());
    assert_eq!(
        duplicates(SyntaxLanguage::Turtle, &text),
        [(4, 2)],
        "absolute statement lost after an unrelated base change"
    );
}

#[test]
#[should_panic(expected = "prefix spelling in a literal changed the binding comparison")]
fn a_prefix_mentioned_only_in_a_literal_is_irrelevant() {
    let text = format!(
        "{PREFIXES}@prefix x: <http://a/> .\n:a :p \"x:label\" .\n@prefix x: <http://b/> .\n:a :p \"x:label\" .\n"
    );
    assert_eq!(
        duplicates(SyntaxLanguage::Turtle, &text),
        [(6, 4)],
        "prefix spelling in a literal changed the binding comparison"
    );
}

#[test]
#[ignore = "timing the first lookup on fresh sources"]
fn duplicate_search_with_rebound_prefixes() {
    use std::fmt::Write as _;
    for n in [64, 128, 256] {
        let mut text = String::from(PREFIXES);
        for i in 0..n {
            writeln!(text, "@prefix x: <http://e/{i}/> .\nx:a a owl:Class .").expect("write");
        }
        let mut samples = Vec::new();
        for _ in 0..5 {
            let input = source(SyntaxLanguage::Turtle, &text);
            assert!(input.broken().is_empty());
            let start = std::time::Instant::now();
            let found = input.duplicate_statements();
            samples.push(start.elapsed());
            assert!(found.is_empty());
        }
        samples.sort_unstable();
        eprintln!(
            "{n} statements, median {:?}, samples {samples:?}",
            samples[2]
        );
    }
}
