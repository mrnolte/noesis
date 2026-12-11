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
