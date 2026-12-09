//! The imports of a text before it loads: the resolver reads them from the syntax tree, so that the RDF
//! reader gets the import closure.

use model::{LoadOptions, load};
use syntax::{SyntaxLanguage, parse};
use testkit::{Expect, Group};

/// For every loadable Turtle and RDF/XML file of the corpus, the header read from the tree equals what Horned-OWL
/// reads.
#[test]
fn header_matches_loaded_header() {
    let entries: Vec<_> = testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|e| e.expect == Expect::Ok && matches!(e.format.as_str(), "turtle" | "rdfxml"))
        .filter(|e| testkit::known_horned_gap(e).is_none() && !e.is_copy())
        .collect();
    testkit::require_present(&entries);
    let mut with_imports = 0;
    for entry in &entries {
        let bytes = entry.read();
        let Ok(text) = String::from_utf8(bytes.clone()) else {
            continue;
        };
        let language = match entry.format.as_str() {
            "turtle" => SyntaxLanguage::Turtle,
            _ => SyntaxLanguage::RdfXml,
        };
        let tree = parse(language, text).unwrap_or_else(|e| panic!("{entry}: {e}"));
        let header = tree.header();
        let mut declared = header.imports.clone();
        declared.sort();
        let options = LoadOptions {
            extension: entry.extension(),
            ..LoadOptions::default()
        };
        let parsed = load(&bytes, &options).unwrap_or_else(|e| panic!("{entry}: {e}"));
        assert_eq!(declared, parsed.imports(), "{entry}");
        assert_eq!(
            (header.ontology, header.version),
            parsed.ontology_id(),
            "{entry}"
        );
        if !declared.is_empty() {
            with_imports += 1;
        }
    }
    assert!(with_imports >= 2, "the corpus has files with imports");
}

#[test]
fn declared_imports_in_text_order() {
    let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
        <http://e/o> a owl:Ontology ;\n    owl:imports <http://e/b> , <http://e/a> ;\n    owl:imports <http://e/b> .\n\
        <http://e/C> a owl:Class .\n";
    let tree = parse(SyntaxLanguage::Turtle, text).expect("parses");
    assert_eq!(tree.header().imports, vec!["http://e/b", "http://e/a"]);
}

#[test]
fn broken_block_has_no_imports() {
    let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
        <http://e/o> a owl:Ontology ;\n    owl:imports <http://e/b> ,, .\n";
    let tree = parse(SyntaxLanguage::Turtle, text).expect("parses");
    assert!(tree.header().imports.is_empty());
}
