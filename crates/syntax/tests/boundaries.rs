//! Block boundaries before the whole parse: they are those of the whole parse, and the colors of a part parsed alone
//! are those of the whole tree.

use proptest::prelude::*;
use syntax::{Boundaries, SyntaxLanguage, Text, parse};
use testkit::{Expect, Group};

fn language(format: &str) -> Option<SyntaxLanguage> {
    match format {
        "turtle" => Some(SyntaxLanguage::Turtle),
        "manchester" => Some(SyntaxLanguage::Manchester),
        "functional" => Some(SyntaxLanguage::Functional),
        "rdfxml" => Some(SyntaxLanguage::RdfXml),
        _ => None,
    }
}

/// The `ok` files of the small group with a source language, as text.
fn files() -> Vec<(String, SyntaxLanguage, String)> {
    let entries: Vec<testkit::Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| {
            e.expect == Expect::Ok && e.group == Group::Small && language(&e.format).is_some()
        })
        .filter(|e| !e.path.starts_with("fetched/web/") && !e.is_copy())
        .collect();
    testkit::require_present(&entries);
    entries
        .into_iter()
        .filter_map(|e| {
            let text = String::from_utf8(e.read()).ok()?;
            Some((e.path.clone(), language(&e.format)?, text))
        })
        .collect()
}

/// Every block start of `text` once scanned in windows of `window` bytes equals the block starts of the whole parse,
/// if that has no syntax error.
fn assert_starts_are_block_starts(name: &str, language: SyntaxLanguage, text: &str, window: usize) {
    let tree = parse(language, text).unwrap_or_else(|e| panic!("{name}: {e}"));
    if !tree.errors().is_empty() {
        return;
    }
    let rope = Text::new(text);
    let mut boundaries = Boundaries::with_window(language, window);
    boundaries.scan_to(&rope, text.len() + 1, &|| false);
    let scanned: Vec<usize> = boundaries.starts().iter().map(|(at, _)| *at).collect();
    let blocks: Vec<usize> = tree.blocks().iter().map(|b| b.range.start).collect();
    assert_eq!(scanned, blocks, "{name} (window {window})\n{text}");
}

#[test]
fn scanned_boundaries_are_block_boundaries() {
    for (path, language, text) in files() {
        for window in [usize::MAX / 4, 4096, 97] {
            assert_starts_are_block_starts(&path, language, &text, window);
        }
    }
}

#[test]
fn provisional_colours_equal_final_colours() {
    for (path, language, text) in files() {
        let tree = parse(language, text.clone()).unwrap_or_else(|e| panic!("{path}: {e}"));
        let rope = tree.text().clone();
        let mut boundaries = Boundaries::with_window(language, 4096);
        let len = text.len();
        for (from, to) in [
            (0, 300),
            (len / 3, len / 3 + 700),
            (len / 2, len / 2 + 1),
            (len.saturating_sub(400), len),
        ] {
            let from = text.floor_char_boundary(from.min(len));
            let to = text.floor_char_boundary(to.min(len));
            let provisional = boundaries.decorations(&rope, from..to, &|| false);
            let highlights = tree.highlights_in(from..to).unwrap_or_default();
            assert_eq!(provisional.highlights, highlights, "{path}: {from}..{to}");
            // The folds of the part are those of the final trees, but for folds over several blocks, which only those
            // know.
            let folds = tree.folds_in(from..to).unwrap_or_default();
            let starts: Vec<usize> = tree.blocks().iter().map(|b| b.range.start).collect();
            for fold in &provisional.folds {
                assert!(
                    folds.contains(fold),
                    "{path}: extra fold {fold:?} in {from}..{to}"
                );
            }
            for fold in folds.iter().filter(|f| !provisional.folds.contains(f)) {
                let blocks = starts.iter().filter(|s| fold.contains(s)).count();
                assert!(
                    blocks > 1 || language == SyntaxLanguage::RdfXml,
                    "{path}: fold {fold:?} missing in {from}..{to}"
                );
            }
        }
    }
}

/// Blocks of each language, some with what a naive scan takes for a boundary: a keyword in a string or comment, a
/// dot in an IRI or a number, parentheses in strings.
fn pieces(language: SyntaxLanguage) -> &'static [&'static str] {
    match language {
        SyntaxLanguage::Turtle => &[
            ":a :b :c .",
            ":a :b \"x . y\" .",
            ":a :b \"\"\"multi .\n:z :y :x .\n\"\"\" .",
            ":a :b 1.5, 2 .",
            ":a :b <http://e/#.> .",
            "[ :p :q ] :r :s .",
            ":a :b ( :c :d ) .",
            "# comment . with dot",
            ":a :b :c\\.d .",
            ":a :b 'it\\'s . ' .",
            ":a :b \"\u{1F600} . é\" .",
            "PREFIX ex: <http://x/>",
            "BASE <http://e/>",
        ],
        SyntaxLanguage::Manchester => &[
            "Class: :A",
            "Class:<http://e/D>",
            "Class: :E\n    Annotations: rdfs:label \"\u{1F600} Class: é\"",
            "Datatype: :P\n    EquivalentTo: xsd:decimal[>= 0.0, <= 100.0]",
            "Class: :B\n    Annotations: rdfs:comment \"x\nClass: :Z\"",
            "Class: :C\n    SubClassOf: :p some :A",
            "ObjectProperty: :p",
            "DisjointClasses: :A, :B",
            "# Class: :Q",
        ],
        SyntaxLanguage::Functional => &[
            "Declaration(Class(:A))",
            "SubClassOf(:A :B)",
            "AnnotationAssertion(rdfs:comment :A \"x)\nSubClassOf(\")",
            "SubClassOf(:A\n    ObjectSomeValuesFrom(:p :B))",
            "# SubClassOf(",
            "AnnotationAssertion(rdfs:label :A \"\u{1F600} (é\")",
        ],
        SyntaxLanguage::RdfXml => &[
            "<owl:Class rdf:about=\"http://e/A\"/>",
            "<owl:Class rdf:about=\"http://e/B\"><rdfs:label>a &lt; b</rdfs:label></owl:Class>",
            "<!-- <owl:Class/> -->",
            "<rdf:Description rdf:about=\"http://e/C\"><rdfs:comment><![CDATA[<x>]]></rdfs:comment></rdf:Description>",
            "<owl:Class rdf:about=\"http://e/\u{1F600}\"><rdfs:label>é</rdfs:label></owl:Class>",
        ],
    }
}

/// A document of `language` around `body`.
fn document(language: SyntaxLanguage, body: &str) -> String {
    match language {
        SyntaxLanguage::Turtle => format!(
            "@prefix : <http://e/> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n{body}"
        ),
        SyntaxLanguage::Manchester => format!(
            "Prefix: : <http://e/>\nPrefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nOntology: <http://o>\n{body}"
        ),
        SyntaxLanguage::Functional => format!(
            "Prefix(:=<http://e/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://o>\n{body}\n)\n"
        ),
        SyntaxLanguage::RdfXml => format!(
            "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
             xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
             {body}\n</rdf:RDF>\n"
        ),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn scanned_boundaries_are_block_boundaries_of_generated_texts(
        language in prop_oneof![
            Just(SyntaxLanguage::Turtle),
            Just(SyntaxLanguage::Manchester),
            Just(SyntaxLanguage::Functional),
            Just(SyntaxLanguage::RdfXml),
        ],
        picks in proptest::collection::vec((0usize..16, 0usize..3), 1..12),
        window in 1usize..200,
        bom in proptest::bool::ANY,
    ) {
        let all = pieces(language);
        let gaps = ["\n", "\n\n", "\r\n"];
        let body: String = picks
            .iter()
            .map(|(p, g)| format!("{}{}", all[p % all.len()], gaps[*g]))
            .collect();
        let mut text = document(language, &body);
        if bom {
            text.insert(0, '\u{FEFF}');
        }
        assert_starts_are_block_starts("generated", language, &text, window);
    }
}

#[test]
fn a_root_named_rdf_in_another_namespace_is_one_block() {
    let text = "<x:RDF xmlns:x=\"http://other/\">\n<a/>\n<b/>\n</x:RDF>\n";
    assert_starts_are_block_starts("other root", SyntaxLanguage::RdfXml, text, 7);
    let text = "<!DOCTYPE r [<!ENTITY rdf \"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">]>\n\
                <r:RDF xmlns:r=\"&rdf;\">\n<a/>\n<b/>\n</r:RDF>\n";
    assert_starts_are_block_starts("rdf root by entity", SyntaxLanguage::RdfXml, text, 7);
}

#[test]
fn a_comment_after_the_root_is_coloured() {
    let text = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n<a/>\n</rdf:RDF>\n\
                <!-- end -->\n";
    let tree = parse(SyntaxLanguage::RdfXml, text).unwrap_or_else(|e| panic!("{e}"));
    let at = text.find("<!--").unwrap_or(0);
    let runs = tree.highlights_in(at..text.len()).unwrap_or_default();
    assert!(runs.iter().any(|h| h.capture == "comment"), "{runs:?}");
}

/// Every piece parses without error in its document, so that the generated texts are compared, not skipped.
#[test]
fn generated_pieces_parse_without_errors() {
    for language in [
        SyntaxLanguage::Turtle,
        SyntaxLanguage::Manchester,
        SyntaxLanguage::Functional,
        SyntaxLanguage::RdfXml,
    ] {
        for piece in pieces(language) {
            let text = document(language, piece);
            let tree = parse(language, text.clone()).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(tree.errors(), vec![], "{language}: {piece}");
        }
    }
}
