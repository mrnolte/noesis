//! Incremental reparsing gives the same tree as a full parse: exactly if the text is free of errors,
//! otherwise both report an error.

use proptest::prelude::*;
use syntax::{SyntaxLanguage, parse};

/// Committed corpus files of both languages; small enough for many cases.
const FILES: &[(&str, SyntaxLanguage)] = &[
    ("pizza/pizza.omn", SyntaxLanguage::Manchester),
    ("edge-cases/omn/annotations.omn", SyntaxLanguage::Manchester),
    (
        "edge-cases/omn/broken-frame.omn",
        SyntaxLanguage::Manchester,
    ),
    ("edge-cases/omn/crlf.omn", SyntaxLanguage::Manchester),
    ("edge-cases/omn/expressions.omn", SyntaxLanguage::Manchester),
    ("edge-cases/omn/unicode.omn", SyntaxLanguage::Manchester),
    ("acme-mfg/ontologies/mfg.ttl", SyntaxLanguage::Turtle),
    (
        "edge-cases/ttl/blank-node-lists.ttl",
        SyntaxLanguage::Turtle,
    ),
    ("edge-cases/ttl/broken-blocks.ttl", SyntaxLanguage::Turtle),
    ("edge-cases/ttl/crlf.ttl", SyntaxLanguage::Turtle),
    ("edge-cases/ttl/literals.ttl", SyntaxLanguage::Turtle),
    ("edge-cases/ttl/unicode.ttl", SyntaxLanguage::Turtle),
];

/// Insertions that change the structure: separators, brackets, quotes, keywords, names, non-ASCII.
const INSERTS: &[&str] = &[
    "",
    " ",
    "\n",
    "\r\n",
    ".",
    ";",
    ",",
    "(",
    ")",
    "[",
    "]",
    "\"",
    "<",
    ">",
    "#",
    ":",
    "a",
    "ä",
    "Class: :X\n",
    "SubClassOf: ",
    " some ",
    " and ",
    ":x rdf:type owl:Class .\n",
    "@prefix ex: <http://e/> .\n",
    "\"text\"@en",
    "inverse (:p)",
];

#[derive(Clone, Debug)]
struct Edit {
    at: usize,
    delete: usize,
    insert: &'static str,
}

fn edit_strategy() -> impl Strategy<Value = Edit> {
    (any::<usize>(), 0usize..12, prop::sample::select(INSERTS))
        .prop_map(|(at, delete, insert)| Edit { at, delete, insert })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn incremental_reparse_equals_full_parse(
        file in prop::sample::select(FILES),
        edits in prop::collection::vec(edit_strategy(), 1..6),
    ) {
        let (path, language) = file;
        let text = String::from_utf8(testkit::entry(path).read()).unwrap();
        let mut tree = parse(language, text).unwrap();
        for edit in edits {
            let len = tree.text().len();
            let start = tree.text().floor_char_boundary(edit.at % (len + 1));
            let end = tree.text().floor_char_boundary(start + edit.delete);
            tree.edit(start..end, edit.insert).unwrap();

            let full = parse(language, tree.text().to_string()).unwrap();
            if full.errors().is_empty() {
                prop_assert_eq!(tree.to_sexp(), full.to_sexp());
                prop_assert_eq!(tree.errors(), vec![]);
            } else {
                // tree-sitter's error recovery depends on which old subtrees it reuses, so the error trees may
                // differ (about 0.05 % of the edits in a probe run); both must still report an error.
                prop_assert!(!tree.errors().is_empty());
            }
        }
    }
}

/// The Turtle files of [`FILES`].
fn turtle_files() -> Vec<&'static str> {
    FILES
        .iter()
        .filter(|(_, language)| *language == SyntaxLanguage::Turtle)
        .map(|(path, _)| *path)
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn segmented_reparse_equals_full_parse(
        path in prop::sample::select(turtle_files()),
        edits in prop::collection::vec(edit_strategy(), 1..6),
        min in 0usize..600,
        every in 1u64..4,
    ) {
        // Small segments, so that the edits fall on and across segment boundaries.
        syntax::set_segmenting(min, every);
        let text = String::from_utf8(testkit::entry(path).read()).unwrap();
        let mut tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        for edit in edits {
            let len = tree.text().len();
            let start = tree.text().floor_char_boundary(edit.at % (len + 1));
            let end = tree.text().floor_char_boundary(start + edit.delete);
            tree.edit(start..end, edit.insert).unwrap();

            let full = parse(SyntaxLanguage::Turtle, tree.text().to_string()).unwrap();
            if full.errors().is_empty() {
                prop_assert_eq!(tree.to_sexp(), full.to_sexp());
                prop_assert_eq!(tree.blocks(), full.blocks());
                prop_assert_eq!(tree.errors(), vec![]);
            } else {
                // As for one tree: the error trees may differ, both must report an error.
                prop_assert!(!tree.errors().is_empty());
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // Without trees kept, the visible part highlights and folds as with all trees kept, also after edits and
    // when going back to a part whose trees were dropped.
    #[test]
    fn dropped_trees_highlight_and_fold_alike(
        path in prop::sample::select(turtle_files()),
        edits in prop::collection::vec(edit_strategy(), 0..4),
        views in prop::collection::vec((any::<usize>(), 1usize..400), 1..5),
    ) {
        let text = String::from_utf8(testkit::entry(path).read()).unwrap();
        syntax::set_segmenting(64, 1);
        let before = syntax::set_tree_budget(usize::MAX);
        let mut kept = parse(SyntaxLanguage::Turtle, text.clone()).unwrap();
        syntax::set_tree_budget(0);
        let mut dropping = parse(SyntaxLanguage::Turtle, text).unwrap();
        // The trees keep the budget they were parsed with.
        syntax::set_tree_budget(before);
        for edit in edits {
            let len = kept.text().len();
            let start = kept.text().floor_char_boundary(edit.at % (len + 1));
            let end = kept.text().floor_char_boundary(start + edit.delete);
            kept.edit(start..end, edit.insert).unwrap();
            dropping.edit(start..end, edit.insert).unwrap();
        }
        // The first view again at the end: its trees were dropped meanwhile.
        let mut views = views;
        views.push(views[0]);
        for (at, len) in views {
            let start = at % (kept.text().len() + 1);
            let range = start..(start + len).min(kept.text().len());
            prop_assert_eq!(dropping.highlights_in(range.clone()).unwrap(), kept.highlights_in(range.clone()).unwrap());
            prop_assert_eq!(dropping.folds_in(range.clone()).unwrap(), kept.folds_in(range).unwrap());
        }
        prop_assert_eq!(dropping.blocks(), kept.blocks());
        prop_assert_eq!(dropping.errors(), kept.errors());
        prop_assert_eq!(dropping.to_sexp(), kept.to_sexp());
    }
}

#[test]
fn a_broken_segment_reads_alike_wherever_it_stands() {
    // Error recovery weighs what it skips, and the text before a segment must not count: a segment that only moved
    // keeps its tree, one read anew at its new place has to get the same.
    let cases = [
        (
            SyntaxLanguage::Turtle,
            "(document ",
            "@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n",
            "ample.org/o> rdf:type owl:Ontology .\n\n:A rdf:type owl:Class ;\n    rdfs:label \"a\"@en ;\n    rdfs:comment \"\"\"A literal\nof two lines.\"\"\"@en ;\n    rdfs:subClassOf :B .\n",
        ),
        (
            SyntaxLanguage::Functional,
            "(ontologyDocument ",
            "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nDeclaration(Class(:A))\n",
            "SubClassOf(:A ObjectSomeValuesFrom(:p \"two\nlines\"@en :B)\n    ) ) :C)\nSubClassOf(:B :C)\n)\n",
        ),
        (
            SyntaxLanguage::Manchester,
            "(source_file ",
            "Prefix: : <http://e/>\nOntology: <http://e/o>\n",
            "Class: :A\n    Annotations: rdfs:label \"two\nlines\"@en, ,\n    SubClassOf: :p some some :B,\n        and :C\n",
        ),
    ];
    syntax::set_segmenting(1, 1);
    for (language, root, head, broken) in cases {
        let read = |text: String| parse(language, text).unwrap();
        let last = |tree: &syntax::SyntaxTree| {
            let sexp = tree.to_sexp();
            sexp.rsplit_once(root).unwrap().1.to_string()
        };
        let first = read(format!("{head}{broken}"));
        assert!(!first.errors().is_empty(), "{language:?} is broken");
        assert!(
            first.to_sexp().matches(root).count() > 1,
            "{language:?} is cut: {}",
            first.to_sexp()
        );
        let alone = last(&first);
        for lines in 0..40 {
            let before = "#\n".repeat(lines);
            let mut moved = read(format!("{head}{broken}"));
            moved.edit(0..0, &before).unwrap();
            let anew = read(format!("{before}{head}{broken}"));
            let at = format!("{language:?} after {lines} more lines");
            assert_eq!(last(&anew), alone, "{at}");
            assert_eq!(moved.to_sexp(), anew.to_sexp(), "{at}");
            assert_eq!(moved.errors(), anew.errors(), "{at}");
            assert_eq!(moved.blocks(), anew.blocks(), "{at}");
        }
    }
}

#[test]
fn a_byte_order_mark_within_the_text_is_an_error_wherever_the_text_is_cut() {
    // Two files put together: only at the start of the text is the mark none of its content.
    let file = "\u{FEFF}@prefix : <http://e/> .\n:A a :B .\n";
    let text = format!("{file}{file}");
    let ranges = |tree: &syntax::SyntaxTree| -> Vec<std::ops::Range<usize>> {
        tree.errors().into_iter().map(|e| e.range).collect()
    };
    syntax::set_segmenting(usize::MAX, 1);
    let whole = parse(SyntaxLanguage::Turtle, text.clone()).unwrap();
    assert!(!whole.errors().is_empty());
    syntax::set_segmenting(1, 1);
    let cut = parse(SyntaxLanguage::Turtle, text.clone()).unwrap();
    assert_eq!(ranges(&cut), ranges(&whole));
    // Also where the mark comes to stand at the start of a segment by an edit.
    let mut edited = parse(SyntaxLanguage::Turtle, text.replace('\u{FEFF}', "")).unwrap();
    edited
        .edit(file.len() - 3..file.len() - 3, "\u{FEFF}")
        .unwrap();
    edited.edit(0..0, "\u{FEFF}").unwrap();
    assert_eq!(edited.text().to_string(), text);
    assert_eq!(ranges(&edited), ranges(&whole));
}

#[test]
fn segments_of_valid_text_equal_one_piece() {
    // For valid text, segments give the blocks a parse in one piece gives.
    for path in turtle_files()
        .into_iter()
        .chain(["pizza/pizza.ttl", "acme-mfg/ontologies/mfg-de.ttl"])
    {
        let text = String::from_utf8(testkit::entry(path).read()).unwrap();
        syntax::set_segmenting(usize::MAX, 1);
        let whole = parse(SyntaxLanguage::Turtle, text.clone()).unwrap();
        if !whole.errors().is_empty() {
            continue;
        }
        for (min, every) in [(0, 1), (100, 1), (300, 2), (1000, 3)] {
            syntax::set_segmenting(min, every);
            let cut = parse(SyntaxLanguage::Turtle, text.clone()).unwrap();
            assert!(cut.errors().is_empty(), "{path} ({min}, {every})");
            assert_eq!(cut.blocks(), whole.blocks(), "{path} ({min}, {every})");
        }
    }
}

/// RDF/XML files: the XML index is read again only in the region of the touched blocks.
const XML_FILES: &[&str] = &[
    "edge-cases/rdf/axiom-annotations.rdf",
    "edge-cases/rdf/blank-node-lists.rdf",
    "edge-cases/rdf/bom-crlf.rdf",
    "edge-cases/rdf/comments.rdf",
    "edge-cases/rdf/unicode.rdf",
];

/// Insertions that change the XML structure.
const XML_INSERTS: &[&str] = &[
    "",
    " ",
    "\n",
    "<",
    ">",
    "/>",
    "\"",
    "&",
    "<!-- c -->",
    "</owl:Class>",
    "<owl:Class rdf:about=\"#X\"/>\n",
    "<owl:Class rdf:about=\"#Y\">\n<rdfs:label>y</rdfs:label>\n</owl:Class>\n",
    "<rdfs:comment>c</rdfs:comment>",
    "ä",
];

fn xml_edit_strategy() -> impl Strategy<Value = Edit> {
    (
        any::<usize>(),
        0usize..40,
        prop::sample::select(XML_INSERTS),
    )
        .prop_map(|(at, delete, insert)| Edit { at, delete, insert })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn incremental_xml_index_equals_full_index(
        path in prop::sample::select(XML_FILES),
        edits in prop::collection::vec(xml_edit_strategy(), 1..6),
    ) {
        let text = String::from_utf8(testkit::entry(path).read()).unwrap();
        let mut tree = parse(SyntaxLanguage::RdfXml, text).unwrap();
        for edit in edits {
            let len = tree.text().len();
            let start = tree.text().floor_char_boundary(edit.at % (len + 1));
            let end = tree.text().floor_char_boundary(start + edit.delete);
            tree.edit(start..end, edit.insert).unwrap();

            let full = parse(SyntaxLanguage::RdfXml, tree.text().to_string()).unwrap();
            prop_assert_eq!(tree.errors().is_empty(), full.errors().is_empty());
            if full.errors().is_empty() {
                prop_assert_eq!(tree.blocks(), full.blocks());
                prop_assert_eq!(tree.to_sexp(), full.to_sexp());
            }
        }
    }
}
