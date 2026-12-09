//! The span mapping against the corpus and its use for matching components by source location.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::Arc;

use model::{Comp, ComponentKind, ComponentStore, Kinded, LoadOptions, MatchStage, load};
use syntax::{
    BlockKind, LoadedSource, SpanMap, SpanQuality, SyntaxLanguage, SyntaxTree, map_spans, parse,
};
use testkit::{Entry, Expect, Group};

/// At least this share of the components must have a span.
const MIN_COVERAGE: f64 = 0.99;

fn language(entry: &Entry) -> Option<SyntaxLanguage> {
    match entry.format.as_str() {
        "turtle" => Some(SyntaxLanguage::Turtle),
        "manchester" => Some(SyntaxLanguage::Manchester),
        "rdfxml" => Some(SyntaxLanguage::RdfXml),
        _ => None,
    }
}

fn read(entry: &Entry) -> (SyntaxTree, Result<Vec<Arc<Comp>>, model::LoadError>) {
    let bytes = entry.read();
    let options = LoadOptions {
        extension: entry.extension(),
        ..LoadOptions::default()
    };
    let parsed = load(&bytes, &options).map(|p| p.components);
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(err) => panic!("`{entry}` is not UTF-8: {err}"),
    };
    let Some(language) = language(entry) else {
        panic!("`{entry}` has no grammar");
    };
    // Whether Horned-OWL reads the file decides loading; the components are those the editor reads with the text,
    // whose anonymous individuals are named from their statements.
    let parsed = parsed.map(
        |_| match syntax::read_tolerant(language, text.clone(), &[]) {
            Ok((read, _)) => read.components,
            Err(err) => panic!("`{entry}`: {err}"),
        },
    );
    match parse(language, text) {
        Ok(tree) => (tree, parsed),
        Err(err) => panic!("`{entry}`: {err}"),
    }
}

fn load_text(language: SyntaxLanguage, text: &str) -> (SyntaxTree, Vec<Arc<Comp>>) {
    let format = language.format();
    let options = LoadOptions {
        format: Some(format),
        ..LoadOptions::default()
    };
    let comps = match load(text.as_bytes(), &options) {
        Ok(parsed) => parsed.components,
        Err(err) => panic!("{err}\n{text}"),
    };
    match parse(language, text) {
        Ok(tree) => (tree, comps),
        Err(err) => panic!("{err}"),
    }
}

/// Whether the component can have a span: everything but the document IRI, which is not in the text.
fn in_text(comp: &Comp) -> bool {
    comp.kind() != ComponentKind::DocIRI
}

#[derive(Default)]
struct Count {
    exact: usize,
    approximate: usize,
    missing: usize,
}

impl Count {
    fn add(&mut self, map: &SpanMap, comps: &[Arc<Comp>]) {
        for (i, comp) in comps.iter().enumerate() {
            if !in_text(comp) {
                continue;
            }
            let spans = map.spans(i);
            if spans.is_empty() {
                self.missing += 1;
            } else if spans.iter().all(|s| s.quality == SpanQuality::Exact) {
                self.exact += 1;
            } else {
                self.approximate += 1;
            }
        }
    }

    fn total(&self) -> usize {
        self.exact + self.approximate + self.missing
    }
}

#[test]
fn span_mapping_covers_corpus() {
    let entries: Vec<Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| e.expect == Expect::Ok && e.group == Group::Small && language(e).is_some())
        .collect();
    testkit::require_present(&entries);
    let mut report = String::new();
    let mut total = Count::default();
    let mut gaps_fixed = Vec::new();
    for entry in &entries {
        let (tree, parsed) = read(entry);
        let comps = match (parsed, testkit::known_horned_gap(entry)) {
            (Ok(comps), None) => comps,
            (Err(_), Some(repro)) => {
                writeln!(
                    report,
                    "{entry}: skipped, Horned-OWL cannot read it ({repro})"
                )
                .unwrap();
                continue;
            }
            (Ok(comps), Some(repro)) => {
                // Count it, and require removal from the known-gap list below.
                gaps_fixed.push(format!("{entry} ({repro})"));
                comps
            }
            (Err(err), None) => panic!("{entry}: {err}"),
        };
        let map = map_spans(&tree, &comps);
        let mut count = Count::default();
        count.add(&map, &comps);
        let orphans = orphan_blocks(&tree, &map, &comps);
        let orphans = if orphans.is_empty() {
            String::new()
        } else {
            let lines: Vec<String> = orphans.iter().map(usize::to_string).collect();
            format!("; blocks without component at lines {}", lines.join(", "))
        };
        writeln!(
            report,
            "{entry}: {} components, {} exact, {} approximate, {} missing{orphans}",
            count.total(),
            count.exact,
            count.approximate,
            count.missing
        )
        .unwrap();
        total.exact += count.exact;
        total.approximate += count.approximate;
        total.missing += count.missing;
    }
    let coverage = (total.exact + total.approximate) as f64 / total.total() as f64;
    writeln!(
        report,
        "total: {} components, {} exact, {} approximate, {} missing",
        total.total(),
        total.exact,
        total.approximate,
        total.missing
    )
    .unwrap();
    println!("{report}coverage: {:.3} %", coverage * 100.0);
    assert!(
        gaps_fixed.is_empty(),
        "Horned-OWL reads these now; remove them from testkit::KNOWN_HORNED_GAPS: {gaps_fixed:?}"
    );
    assert!(
        coverage >= MIN_COVERAGE,
        "coverage {coverage} below {MIN_COVERAGE}\n{report}"
    );
    insta::assert_snapshot!(report);
}

/// The first lines (1-based) of statement, header, frame and misc blocks without any component's span. Prefix
/// declarations and directives have no components.
fn orphan_blocks(tree: &SyntaxTree, map: &SpanMap, comps: &[Arc<Comp>]) -> Vec<usize> {
    let used: HashSet<usize> = (0..comps.len())
        .flat_map(|i| map.spans(i).iter().map(|s| s.block))
        .collect();
    map.blocks()
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            !used.contains(i)
                && !matches!(
                    b.kind,
                    BlockKind::Prefix | BlockKind::Directive | BlockKind::Namespaces
                )
        })
        .map(|(_, b)| tree.text().line_number(b.range.start))
        .collect()
}

/// Each component with its spans as `kind @ line:col-line:col` per range (1-based), in text order.
fn describe(tree: &SyntaxTree, comps: &[Arc<Comp>]) -> String {
    let map = map_spans(tree, comps);
    let text = tree.text().to_string();
    let position = |offset: usize| {
        let before = &text[..offset];
        let line = before.matches('\n').count() + 1;
        let column = offset - before.rfind('\n').map_or(0, |n| n + 1) + 1;
        format!("{line}:{column}")
    };
    let mut rows: Vec<(Option<syntax::Location>, String)> = comps
        .iter()
        .enumerate()
        .filter(|(_, c)| in_text(c))
        .map(|(i, comp)| {
            let spans: Vec<String> = map
                .spans(i)
                .iter()
                .map(|span| {
                    let ranges: Vec<String> = span
                        .ranges
                        .iter()
                        .map(|r| format!("{}-{}", position(r.start), position(r.end)))
                        .collect();
                    let quality = match span.quality {
                        SpanQuality::Exact => "",
                        SpanQuality::Approximate => " (approximate)",
                    };
                    format!("block {} [{}]{quality}", span.block, ranges.join(", "))
                })
                .collect();
            let spans = if spans.is_empty() {
                "MISSING".to_owned()
            } else {
                spans.join("; ")
            };
            (map.location(i), format!("{:?}: {spans}", comp.kind()))
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, row)| row + "\n").collect()
}

#[test]
fn block_snapshots() {
    for path in [
        "edge-cases/ttl/axiom-annotations.ttl",
        "edge-cases/ttl/blank-node-lists.ttl",
        "edge-cases/omn/annotations.omn",
        "edge-cases/rdf/axiom-annotations.rdf",
        "edge-cases/rdf/blank-node-lists.rdf",
        "edge-cases/rdf/comments.rdf",
    ] {
        let entry = testkit::entry(path);
        let (tree, comps) = read(&entry);
        let comps = comps.unwrap();
        insta::assert_snapshot!(path.replace('/', "__"), describe(&tree, &comps));
    }
}

#[test]
fn reified_axiom_spans_two_blocks() {
    let text = "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                :A a owl:Class ; rdfs:subClassOf :B .\n:B a owl:Class .\n\
                [ a owl:Axiom ; owl:annotatedSource :A ; owl:annotatedProperty rdfs:subClassOf ;\n  \
                owl:annotatedTarget :B ; rdfs:comment \"why\" ] .\n";
    let (tree, comps) = load_text(SyntaxLanguage::Turtle, text);
    let map = map_spans(&tree, &comps);
    let i = comps
        .iter()
        .position(|c| c.kind() == ComponentKind::SubClassOf)
        .unwrap();
    assert!(!comps[i].ann.is_empty());
    let spans = map.spans(i);
    let blocks: Vec<usize> = spans.iter().map(|s| s.block).collect();
    assert_eq!(blocks, vec![3, 5], "{spans:?}");
    assert!(spans.iter().all(|s| s.quality == SpanQuality::Exact));
    let first: Vec<&str> = spans[0].ranges.iter().map(|r| &text[r.clone()]).collect();
    assert_eq!(first, vec!["rdfs:subClassOf", ":B"]);
}

#[test]
fn blank_node_lists_map_to_block() {
    let text = "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                :C a owl:Class ; owl:equivalentClass [ a owl:Class ; owl:oneOf ( :x :y ) ] .\n\
                :x a owl:NamedIndividual .\n:y a owl:NamedIndividual .\n\
                _:d a owl:AllDifferent .\n_:d owl:distinctMembers ( :x :y ) .\n";
    let (tree, comps) = load_text(SyntaxLanguage::Turtle, text);
    let map = map_spans(&tree, &comps);
    let find = |kind| comps.iter().position(|c| c.kind() == kind).unwrap();
    let eq = map.spans(find(ComponentKind::EquivalentClasses));
    assert_eq!(eq.len(), 1);
    let ranges: Vec<&str> = eq[0].ranges.iter().map(|r| &text[r.clone()]).collect();
    assert_eq!(
        ranges,
        vec![
            "owl:equivalentClass",
            "[ a owl:Class ; owl:oneOf ( :x :y ) ]"
        ]
    );
    // A labelled blank node spread over two statements: one span in each.
    let different = map.spans(find(ComponentKind::DifferentIndividuals));
    let blocks: Vec<usize> = different.iter().map(|s| s.block).collect();
    assert_eq!(blocks, vec![5, 6], "{different:?}");
    assert!(different.iter().all(|s| s.quality == SpanQuality::Exact));
}

#[test]
fn manchester_frames_hold_their_components() {
    let text = "Prefix: : <http://e/>\nPrefix: xsd: <http://www.w3.org/2001/XMLSchema#>\n\
                Ontology: <http://e/o>\n\nDataProperty: :age\n\n\
                Class: :A\n  SubClassOf: :age some xsd:integer\n\nClass: :B\n  DisjointWith: :A\n";
    let (tree, comps) = load_text(SyntaxLanguage::Manchester, text);
    let map = map_spans(&tree, &comps);
    for (i, comp) in comps.iter().enumerate() {
        let spans = map.spans(i);
        let expected = match comp.kind() {
            ComponentKind::OntologyID => 2,
            ComponentKind::DeclareDataProperty => 3,
            ComponentKind::SubClassOf => 4,
            ComponentKind::DisjointClasses => 5,
            ComponentKind::DeclareClass => continue,
            _ => panic!("unexpected {comp:?}"),
        };
        let blocks: Vec<usize> = spans.iter().map(|s| s.block).collect();
        assert_eq!(blocks, vec![expected], "{comp:?}");
    }
}

#[test]
fn keys_in_source_order() {
    let entry = testkit::entry("pizza/pizza.ttl");
    let (tree, comps) = read(&entry);
    let comps = comps.unwrap();
    let (store, _) = ComponentStore::from_components(comps.iter().cloned());
    let source = LoadedSource::new(tree, &comps).into_source_text(&comps, |c| store.find(c));
    let order = source.keys_in_order();
    assert_eq!(order.len(), source.mapped());
    assert!(order.len() as f64 >= comps.len() as f64 * MIN_COVERAGE);
    let starts: Vec<(usize, usize)> = order
        .iter()
        .map(|&key| {
            let first = &source.spans(key)[0];
            (first.block, first.ranges[0].start)
        })
        .collect();
    assert!(starts.windows(2).all(|w| w[0] <= w[1]));
    // The store's keys follow the loader, not the file.
    let mut by_key = order.clone();
    by_key.sort();
    assert_ne!(by_key, order);
}

/// Matching by source location: an axiom edited in place keeps its key, matched by its location in the source.
fn edited_in_place(language: SyntaxLanguage, before: &str, after: &str, kind: ComponentKind) {
    let (old_tree, old_comps) = load_text(language, before);
    let (store, _) = ComponentStore::from_components(old_comps.iter().cloned());
    let old =
        LoadedSource::new(old_tree, &old_comps).into_source_text(&old_comps, |c| store.find(c));
    let (new_tree, new_comps) = load_text(language, after);
    let new_map = map_spans(&new_tree, &new_comps);
    let new = new_comps
        .iter()
        .enumerate()
        .map(|(i, c)| (Arc::clone(c), new_map.location(i)));
    let diff = model::diff_located(&store, new, |key| old.location(key));
    assert_eq!(diff.changed.len(), 1, "{diff:?}");
    assert_eq!(diff.changed[0].stage, MatchStage::Location);
    assert_eq!(diff.changed[0].old.kind(), kind);
    assert!(diff.removed.is_empty() && diff.added.is_empty(), "{diff:?}");
}

#[test]
fn location_matches_edited_axiom() {
    let prefixes = "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                    :B a owl:Class .\n:C a owl:Class .\n:D a owl:Class .\n";
    edited_in_place(
        SyntaxLanguage::Turtle,
        &format!("{prefixes}:A a owl:Class ; rdfs:subClassOf :B ; rdfs:subClassOf :D .\n"),
        &format!("{prefixes}:A a owl:Class ; rdfs:subClassOf :C ; rdfs:subClassOf :D .\n"),
        ComponentKind::SubClassOf,
    );
    let header = "Prefix: : <http://e/>\nOntology: <http://e/o>\nClass: :B\nClass: :C\n";
    edited_in_place(
        SyntaxLanguage::Manchester,
        &format!("{header}Class: :A\n  SubClassOf: :B\n"),
        &format!("{header}Class: :A\n  SubClassOf: :C\n"),
        ComponentKind::SubClassOf,
    );
}
