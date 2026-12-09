//! Functional Syntax: blocks read one by one give what Horned-OWL reads from the whole text, and a broken axiom
//! costs only its block.

use std::collections::HashSet;

use model::{Comp, ComponentKind, DocId, Document, Editable, Format, Kinded, LoadOptions};
use syntax::{SyntaxLanguage, read_tolerant};
use testkit::{Expect, Group};

fn whole(text: &str) -> HashSet<Comp> {
    let options = LoadOptions {
        format: Some(Format::Functional),
        ..LoadOptions::default()
    };
    match model::load(text.as_bytes(), &options) {
        Ok(parsed) => parsed
            .components
            .iter()
            .filter(|c| c.kind() != ComponentKind::DocIRI)
            .map(|c| (**c).clone())
            .collect(),
        Err(err) => panic!("{err}\n{text}"),
    }
}

#[test]
fn functional_block_reads_equal_whole_document_read() {
    let entries: Vec<testkit::Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| e.format == "functional" && e.expect == Expect::Ok && e.group == Group::Small)
        .collect();
    testkit::require_present(&entries);
    assert!(!entries.is_empty());
    for entry in entries {
        let text = String::from_utf8(entry.read()).unwrap_or_else(|e| panic!("{entry}: {e}"));
        let (parsed, source) = read_tolerant(SyntaxLanguage::Functional, text.clone(), &[])
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
        assert_eq!(source.tree().text(), text.as_str(), "{entry}: text kept");
        let components = parsed.components.clone();
        let doc = Document::from_parsed(
            DocId::from_raw(0),
            entry.path.as_str().into(),
            Editable::default(),
            parsed,
        );
        let source = source.into_source_text(&components, |c| doc.store().find(c));
        let blocks: HashSet<Comp> = source
            .read_blocks()
            .iter()
            .filter(|c| c.kind() != ComponentKind::DocIRI)
            .map(|c| (**c).clone())
            .collect();
        assert_eq!(blocks, whole(&text), "{entry}");
    }
}

#[test]
fn functional_broken_axiom_keeps_rest_in_model() {
    let text = "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nDeclaration(Class(:A))\n\
                SubClassOf(:A ObjectSomeValuesFrom(:p :B)\nDeclaration(Class(:B))\nSubClassOff(:B :A)\n\
                Declaration(Class(:C))\n)\n";
    let (parsed, source) =
        read_tolerant(SyntaxLanguage::Functional, text, &[]).unwrap_or_else(|e| panic!("{e}"));
    let read: HashSet<Comp> = parsed
        .components
        .iter()
        .filter(|c| c.kind() != ComponentKind::DocIRI)
        .map(|c| (**c).clone())
        .collect();
    let expected = whole(
        "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nDeclaration(Class(:A))\nDeclaration(Class(:B))\n\
         Declaration(Class(:C))\n)\n",
    );
    assert_eq!(read, expected);
    assert_eq!(source.broken().len(), 2, "{:?}", source.broken());
}

#[test]
fn unclosed_parentheses_are_syntax_errors_of_their_block() {
    for text in [
        "Ontology(<http://e/o>\nDeclaration(Class(<http://e/A>))\nDeclaration(Class(<http://e/B>)\n)\n",
        "Ontology(<http://e/o>\nAnnotation(<http://e/a> \"x\"\nDeclaration(Class(<http://e/B>))\n)\n",
        "Ontology(<http://e/o>\nDeclaration(Class(<http://e/B>))",
        "Ontology(Declaration(Class(<http://e/A>)",
    ] {
        let tree =
            syntax::parse(SyntaxLanguage::Functional, text).unwrap_or_else(|e| panic!("{e}"));
        assert!(!tree.errors().is_empty(), "{text}");
    }
}

#[test]
fn an_unclosed_prefix_declaration_costs_only_itself() {
    let text = "Prefix(:=<http://e/>\nPrefix(ex:=<http://x/>)\nOntology(<http://e/o>\nDeclaration(Class(ex:A))\n)\n";
    let (parsed, _) =
        read_tolerant(SyntaxLanguage::Functional, text, &[]).unwrap_or_else(|e| panic!("{e}"));
    let read: HashSet<Comp> = parsed
        .components
        .iter()
        .filter(|c| c.kind() != ComponentKind::DocIRI)
        .map(|c| (**c).clone())
        .collect();
    assert_eq!(
        read,
        whole("Prefix(ex:=<http://x/>)\nOntology(<http://e/o>\nDeclaration(Class(ex:A))\n)\n")
    );
}

/// Loading reads the blocks without a tree and parses it when the text is mapped: the components and spans are those
/// of reading the parsed text, for every Functional file of the corpus, broken ones included.
#[test]
fn reading_without_a_tree_equals_reading_the_parsed_text() {
    let entries: Vec<testkit::Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| e.format == "functional" && e.group == Group::Small)
        .collect();
    testkit::require_present(&entries);
    for entry in entries {
        let text = String::from_utf8(entry.read()).unwrap_or_else(|e| panic!("{entry}: {e}"));
        let (pending, source) = syntax::read_functional_pending(&text);
        let (parsed, loaded) = read_tolerant(SyntaxLanguage::Functional, text.clone(), &[])
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
        let set =
            |c: &[std::sync::Arc<Comp>]| c.iter().map(|c| (**c).clone()).collect::<HashSet<Comp>>();
        assert_eq!(set(&pending.components), set(&parsed.components), "{entry}");
        assert_eq!(pending.prefixes, parsed.prefixes, "{entry}");
        let doc = Document::from_parsed(
            DocId::from_raw(0),
            entry.path.as_str().into(),
            Editable::default(),
            parsed.clone(),
        );
        let key = |c: &Comp| doc.store().find(c);
        let mapped = source
            .into_source_text(&pending.components, key, &|| false)
            .unwrap_or_else(|| panic!("{entry}: not mapped"));
        let fresh = loaded.into_source_text(&parsed.components, key);
        assert_eq!(mapped.blocks(), fresh.blocks(), "{entry}");
        for (k, comp) in doc.store().iter() {
            assert_eq!(mapped.spans(k), fresh.spans(k), "{entry}: {comp:?}");
        }
    }
}

/// A block the grammar rejects and Horned-OWL reads (a backslash before a line break in a string) reads in every way
/// to the same component, and is not broken; its syntax error still shows.
#[test]
fn horned_decides_whether_a_block_reads() {
    let text = "Prefix(:=<http://e/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
                Ontology(<http://e/o>\nDeclaration(Class(:A))\n\
                AnnotationAssertion(rdfs:label :A \"a\\\nb\")\n)\n";
    let tree = syntax::parse(SyntaxLanguage::Functional, text).unwrap_or_else(|e| panic!("{e}"));
    assert!(!tree.errors().is_empty(), "the grammar rejects the string");
    let read = whole(text);
    let (parsed, loaded) =
        read_tolerant(SyntaxLanguage::Functional, text, &[]).unwrap_or_else(|e| panic!("{e}"));
    let (pending, _) = syntax::read_functional_pending(text);
    let set = |c: &[std::sync::Arc<Comp>]| {
        c.iter()
            .filter(|c| c.kind() != ComponentKind::DocIRI)
            .map(|c| (**c).clone())
            .collect::<HashSet<Comp>>()
    };
    assert_eq!(set(&parsed.components), read);
    assert_eq!(set(&pending.components), read);
    assert!(loaded.broken().is_empty(), "{:?}", loaded.broken());
}

/// The prefixes of the prefix blocks alone are those of the parsed text, with a byte order mark, CRLF and a broken
/// declaration.
#[test]
fn pending_prefixes_equal_the_prefixes_of_the_tree() {
    for text in [
        "\u{FEFF}Prefix(:=<http://e/>)\r\nPrefix(ex:=<http://x/>)\r\nOntology(<http://e/o>\r\n)\r\n",
        "Prefix(:=<http://e/>\nPrefix(ex:=<http://x/>)\nOntology(<http://e/o>\n)\n",
    ] {
        let (pending, _) = syntax::read_functional_pending(text);
        let tree =
            syntax::parse(SyntaxLanguage::Functional, text).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(pending.prefixes, Some(tree.prefixes()), "{text:?}");
    }
}
