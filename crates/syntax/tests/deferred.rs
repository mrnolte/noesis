//! The source text mapped after loading, on a snapshot, against the one
//! loading built before.

use std::collections::HashSet;
use std::sync::Arc;

use model::{Comp, ComponentStore};
use syntax::{SourceText, SyntaxLanguage, parse, read_tree, read_tree_pending};
use testkit::{Entry, Group};

fn language(entry: &Entry) -> Option<SyntaxLanguage> {
    match entry.format.as_str() {
        "turtle" => Some(SyntaxLanguage::Turtle),
        "manchester" => Some(SyntaxLanguage::Manchester),
        "rdfxml" => Some(SyntaxLanguage::RdfXml),
        _ => None,
    }
}

fn assert_same(entry: &dyn std::fmt::Display, a: &SourceText, b: &SourceText) {
    assert_eq!(a.fingerprint(), b.fingerprint(), "{entry}: fingerprint");
    assert_eq!(a.blocks(), b.blocks(), "{entry}: blocks");
    assert_eq!(a.broken(), b.broken(), "{entry}: broken regions");
    assert_eq!(a.rejected(), b.rejected(), "{entry}: rejected");
    assert_eq!(a.mapped(), b.mapped(), "{entry}: mapped");
    let keys = a.keys_in_order();
    assert_eq!(keys, b.keys_in_order(), "{entry}: keys");
    for key in keys {
        assert_eq!(a.spans(key), b.spans(key), "{entry}: spans of {key:?}");
        assert_eq!(
            a.location(key),
            b.location(key),
            "{entry}: location of {key:?}"
        );
    }
    for source in [a, b] {
        if let Err(message) = source.check_facts() {
            panic!("{entry}: {message}");
        }
    }
}

#[test]
fn deferred_source_equals_loaded_source() {
    let entries: Vec<Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| e.group == Group::Small && language(e).is_some() && !e.is_copy())
        .collect();
    testkit::require_present(&entries);
    let mut compared = 0;
    for entry in &entries {
        let Some(language) = language(entry) else {
            continue;
        };
        let Ok(text) = String::from_utf8(entry.read()) else {
            continue;
        };
        let Ok(tree) = parse(language, text) else {
            continue;
        };
        // Files that do not load at all have no source text either way.
        let Ok((parsed, loaded)) = read_tree(tree.clone(), &[]) else {
            continue;
        };
        let (pending_parsed, pending) = match read_tree_pending(tree, &[]) {
            Ok(read) => read,
            Err(err) => panic!("{entry}: {err}"),
        };
        // Horned-OWL's RDF/XML reader gives the components in no fixed order.
        let set = |comps: &[Arc<Comp>]| comps.iter().cloned().collect::<HashSet<_>>();
        assert_eq!(
            set(&parsed.components),
            set(&pending_parsed.components),
            "{entry}"
        );
        let comps: Vec<Arc<Comp>> = parsed.components;
        let (store, _) = ComponentStore::from_components(comps.iter().cloned());
        let a = loaded.into_source_text(&comps, |c| store.find(c));
        let pending_comps = pending_parsed.components;
        let Some(b) = pending.into_source_text(&pending_comps, |c| store.find(c), &|| false) else {
            panic!("{entry}: not cancelled, yet no source text");
        };
        assert_same(entry, &a, &b);
        // Both reuse what loading found (the reads of Manchester blocks, the evaluation of Turtle and RDF/XML); a
        // mapping that finds it anew agrees.
        let fresh = syntax::LoadedSource::new(b.tree().clone(), &comps)
            .into_source_text(&comps, |c| store.find(c));
        assert_same(entry, &a, &fresh);
        compared += 1;
    }
    assert!(compared >= 10, "only {compared} files compared");
}

#[test]
fn cancelled_mapping_has_no_source_text() {
    let entry = testkit::entry("pizza/pizza.ttl");
    let text = String::from_utf8(entry.read()).unwrap_or_default();
    let tree = parse(SyntaxLanguage::Turtle, text).unwrap_or_else(|err| panic!("{err}"));
    let (parsed, pending) = read_tree_pending(tree, &[]).unwrap_or_else(|err| panic!("{err}"));
    let (store, _) = ComponentStore::from_components(parsed.components.iter().cloned());
    assert!(
        pending
            .into_source_text(&parsed.components, |c| store.find(c), &|| true)
            .is_none()
    );
}

/// Texts whose segments do not all end cleanly or that end without a line feed, with syntax errors next to segment
/// boundaries.
const UNCLEAN: &[(&str, &str)] = &[
    (
        "no line feed at the end",
        "@prefix : <http://e/> .\n:a a :C .\n:b :p [ :q :r ] .",
    ),
    (
        "errors next to cuts",
        "@prefix : <http://e/> .\n:a :b :c .\n:d :e [ :f \"x .\n:g :h :i .\n@prefix ex: <http://x/> .\nex:j :k :l .\n:m :n\n",
    ),
    (
        "a list over a candidate line",
        "@prefix : <http://e/> .\n:a :p ( :x\n:y :z ) .\n:b :q _:n .\n_:n :r [ :s :t ] .\n",
    ),
    (
        "byte order mark and CRLF",
        "\u{feff}@prefix : <http://e/> .\r\n:a a :C .\r\n:b :p ( :c :d ) .\r\n",
    ),
];

/// Loads `text` as parsed for loading and as parsed alone, and compares components and source texts.
fn compare_loading(name: &dyn std::fmt::Display, text: &str) -> bool {
    let Ok(tree) = parse(SyntaxLanguage::Turtle, text) else {
        return false;
    };
    let Ok((parsed, pending)) = read_tree_pending(tree, &[]) else {
        return false;
    };
    let loading = syntax::parse_for_loading(SyntaxLanguage::Turtle, text)
        .unwrap_or_else(|err| panic!("{name}: {err}"));
    let (read, read_pending) =
        syntax::read_loading_pending(loading, &[]).unwrap_or_else(|err| panic!("{name}: {err}"));
    // Horned-OWL gives the components in no fixed order.
    let set = |comps: &[Arc<Comp>]| comps.iter().cloned().collect::<HashSet<_>>();
    assert_eq!(set(&read.components), set(&parsed.components), "{name}");
    assert_eq!(read.components.len(), parsed.components.len(), "{name}");
    assert_eq!(read.prefixes, parsed.prefixes, "{name}");
    let (store, _) = ComponentStore::from_components(parsed.components.iter().cloned());
    let a = pending
        .into_source_text(&parsed.components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("{name}: no source text"));
    let b = read_pending
        .into_source_text(&read.components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("{name}: no source text"));
    assert_same(name, &a, &b);
    true
}

#[test]
fn reading_while_parsing_equals_reading_the_tree() {
    // Turtle evaluated segment by segment while it is parsed reads as the tree read afterwards: the same components
    // and the same source text, also with small segments and no trees kept.
    let entries: Vec<Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| e.group == Group::Small && e.format == "turtle")
        .collect();
    testkit::require_present(&entries);
    let mut compared = 0;
    for (min, every, budget) in [
        (32 * 1024, 4, usize::MAX),
        (0, 1, 0),
        (200, 2, 0),
        (64, 1, usize::MAX),
    ] {
        syntax::set_segmenting(min, every);
        let before = syntax::set_tree_budget(budget);
        for entry in &entries {
            let Ok(text) = String::from_utf8(entry.read()) else {
                continue;
            };
            compared += usize::from(compare_loading(entry, &text));
        }
        for (name, text) in UNCLEAN {
            let name = format!("{name} ({min}, {every}, {budget})");
            assert!(compare_loading(&name, text), "{name} does not load");
        }
        syntax::set_tree_budget(before);
    }
    assert!(compared >= 20, "only {compared} files compared");
}

/// A statement Horned-OWL rejects: `:x` is a data property, equivalent to an object property.
const REJECTED: &str = "@prefix : <http://example.org/> .\n\
                        @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                        @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n\
                        <http://example.org/o> rdf:type owl:Ontology .\n\
                        :A rdf:type owl:Class .\n\
                        :p rdf:type owl:ObjectProperty .\n\
                        :x rdf:type owl:DatatypeProperty ;\n    \
                        owl:equivalentProperty :p .\n";

#[test]
fn reading_while_parsing_a_text_horned_rejects_equals_reading_the_tree() {
    // Loading drops what it evaluated for the mapping, which then evaluates the text without the statement.
    for (min, every) in [(32 * 1024, 4), (0, 1)] {
        syntax::set_segmenting(min, every);
        let name = format!("rejected ({min}, {every})");
        assert!(compare_loading(&name, REJECTED), "{name} does not load");
    }
    let tree = parse(SyntaxLanguage::Turtle, REJECTED).unwrap_or_else(|e| panic!("{e}"));
    let (parsed, pending) = read_tree_pending(tree, &[]).unwrap_or_else(|e| panic!("{e}"));
    let (store, _) = ComponentStore::from_components(parsed.components.iter().cloned());
    let source = pending
        .into_source_text(&parsed.components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("no source text"));
    assert_eq!(source.rejected().len(), 1);
}
