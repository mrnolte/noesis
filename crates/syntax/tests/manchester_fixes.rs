//! Fixes of the owl-ms grammar (`grammars/owl-ms/UPSTREAM.md`): each construct parses without error nodes, and its
//! tree is pinned as a snapshot.

use syntax::{SyntaxLanguage, parse};

fn assert_parses(name: &str, text: &str) {
    let tree = match parse(SyntaxLanguage::Manchester, text) {
        Ok(tree) => tree,
        Err(err) => panic!("{name}: {err}"),
    };
    assert_eq!(tree.errors(), vec![], "{name}");
    insta::assert_snapshot!(name, tree.to_sexp());
}

#[test]
fn prefix_name_with_non_ascii_letters() {
    assert_parses(
        "prefix_name_non_ascii",
        "Prefix: größe: <http://example.org/größe#>\n\
         Ontology: <http://example.org/o>\n\
         Class: größe:Maß\n",
    );
}

#[test]
fn language_tag_with_digits() {
    assert_parses(
        "language_tag_digits",
        "Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
         Ontology: <http://example.org/o>\n\
         Class: <http://example.org/o#Colour>\n    \
         Annotations: rdfs:label \"Farbe\"@de-CH-1996, rdfs:label \"color\"@es-419\n",
    );
}

#[test]
fn full_iri_with_non_ascii_and_urn() {
    assert_parses(
        "full_iri",
        "Ontology: <http://example.org/o>\n\
         Class: <http://example.org/o#Größe>\n\
         Class: <urn:example:size>\n",
    );
}

#[test]
fn inverse_with_parentheses() {
    assert_parses(
        "inverse_parentheses",
        "Prefix: : <http://example.org/o#>\n\
         Ontology: <http://example.org/o>\n\
         ObjectProperty: :partOf\n\
         Class: :Whole\n    \
         SubClassOf: inverse (:partOf) some :Part, inverse(:partOf) only :Part\n",
    );
}

#[test]
fn astral_name_loads() {
    let text = "Prefix: : <http://example.org/o#>\n\
                Prefix: \u{1D431}: <http://example.org/x#>\n\
                Ontology: <http://example.org/o>\n\
                Class: :\u{1D400}\n\
                Class: \u{1D431}:A\u{1F600}\n";
    assert_parses("astral_name", text);
    let (parsed, _) = match syntax::read_tolerant(SyntaxLanguage::Manchester, text, &[]) {
        Ok(read) => read,
        Err(err) => panic!("{err}"),
    };
    let debug = format!("{:?}", parsed.components);
    assert!(debug.contains("http://example.org/o#\u{1D400}"), "{debug}");
    assert!(debug.contains("http://example.org/x#A\u{1F600}"), "{debug}");
}
