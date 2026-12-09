//! Does Horned-OWL carry loading, diff and id mapping for GO plus imports, within the limits of the editor?
//!
//! Needs `just fetch-all` and a release build; nightly run:
//! `cargo nextest run --workspace --release -E 'binary(go_closure)' --run-ignored only --no-capture`.
//! Memory is measured outside the test, by the nightly run.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use camino::Utf8PathBuf;
use horned_owl::model::{Annotation, AnnotationValue, Build, Literal};
use model::{Comp, DocId, Document, Editable, LoadOptions, MatchStage, ParsedOntology, diff, load};
use testkit::{Entry, Group};

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The previous GO release, the old side of the diff; not part of the closure.
const PREVIOUS: &str = "fetched/go/go-base-2026-06-19.owl";
const CURRENT: &str = "fetched/go/go-base.owl";

fn large(path: &str) -> Entry {
    let entries = testkit::ontologies(Group::Large);
    let entry = entries
        .into_iter()
        .find(|e| e.path == path)
        .unwrap_or_else(|| panic!("{path} not in the manifest"));
    testkit::require_present(std::slice::from_ref(&entry));
    entry
}

fn load_entry(entry: &Entry) -> ParsedOntology {
    load(
        &entry.read(),
        &LoadOptions {
            extension: entry.extension(),
            ..LoadOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{entry}: {e}"))
}

fn document(entry: &Entry, parsed: ParsedOntology) -> Document {
    Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from(entry.path.as_str()),
        Editable::default(),
        parsed,
    )
}

/// The closure is usable within 15 s. Documents load in parallel, as the resolver will do.
#[test]
#[ignore = "needs `just fetch-all` (GO, about 400 MB) and --release; nightly run"]
fn go_closure_loads_within_limits() {
    let entries: Vec<Entry> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && e.path != PREVIOUS)
        .collect();
    testkit::require_present(&entries);
    let start = Instant::now();
    let docs: Vec<(String, usize, Duration, Duration)> = std::thread::scope(|scope| {
        let handles: Vec<_> = entries
            .iter()
            .map(|entry| {
                scope.spawn(move || {
                    let t = Instant::now();
                    let parsed = load_entry(entry);
                    let parse = t.elapsed();
                    let doc = document(entry, parsed);
                    (
                        entry.path.clone(),
                        doc.store().len(),
                        parse,
                        t.elapsed() - parse,
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| panic!("a load panicked")))
            .collect()
    });
    let total = start.elapsed();
    let components: usize = docs.iter().map(|d| d.1).sum();
    for (path, len, parse, build) in &docs {
        println!("{path}: {len} components, parse {parse:?}, store {build:?}");
    }
    println!("closure: {components} components in {total:?}");
    assert!(
        total <= Duration::from_secs(15),
        "closure usable after {total:?}, limit 15 s"
    );
}

/// The structural diff of two GO releases takes at most 1 s; the mapping keeps the id of every component
/// present in both.
#[test]
#[ignore = "needs `just fetch-all` (GO, about 400 MB) and --release; nightly run"]
fn diff_two_go_versions_within_1s() {
    let previous = large(PREVIOUS);
    let current = large(CURRENT);
    let mut doc = document(&previous, load_entry(&previous));
    let new: Vec<Arc<Comp>> = load_entry(&current).components;

    let start = Instant::now();
    let d = diff(doc.store(), new.iter().cloned());
    let took = start.elapsed();
    let logical = d
        .changed
        .iter()
        .filter(|c| c.stage == MatchStage::Logical)
        .count();
    println!(
        "{} → {}: unchanged {}, changed {} (logical {logical}), removed {}, added {}; diff {took:?}",
        previous.path,
        current.path,
        d.unchanged,
        d.changed.len(),
        d.removed.len(),
        d.added.len()
    );
    assert!(
        took <= Duration::from_secs(1),
        "diff took {took:?}, limit 1 s"
    );

    let kept: Vec<_> = new
        .iter()
        .filter_map(|c| doc.store().find(c).map(|key| (Arc::clone(c), key)))
        .collect();
    let start = Instant::now();
    d.apply(doc.store_mut()).unwrap_or_else(|e| panic!("{e}"));
    println!("apply {:?}", start.elapsed());
    for (comp, key) in &kept {
        assert_eq!(
            doc.store().find(comp),
            Some(*key),
            "id of an unchanged component"
        );
    }
    assert_eq!(
        doc.store().len(),
        d.unchanged + d.changed.len() + d.added.len()
    );
}

/// The diff on GO with known changes: every 100th component removed, every 100th annotated component
/// with a changed annotation, 1 000 components added.
#[test]
#[ignore = "needs `just fetch-all` (GO, about 400 MB) and --release; nightly run"]
fn mapping_keeps_ids_of_unchanged_axioms() {
    let current = large(CURRENT);
    let doc = document(&current, load_entry(&current));
    let store = doc.store();
    let b = Build::new_arc();
    let note = b.annotation_property("http://example.org/pt3#note");

    let mut new = Vec::with_capacity(store.len());
    let mut removed = BTreeSet::new();
    let mut retagged = BTreeSet::new();
    let mut unchanged = BTreeSet::new();
    let mut annotated = 0usize;
    for (i, (key, comp)) in store.iter().enumerate() {
        if i.is_multiple_of(100) {
            removed.insert(key);
            continue;
        }
        if !comp.ann.is_empty() {
            annotated += 1;
            if annotated.is_multiple_of(100) {
                let mut changed = comp.clone();
                changed.ann.insert(Annotation {
                    ap: note.clone(),
                    av: AnnotationValue::Literal(Literal::Simple {
                        literal: format!("changed {i}"),
                    }),
                    ann: model::Annotations::new(),
                });
                retagged.insert(key);
                new.push(Arc::new(changed));
                continue;
            }
        }
        unchanged.insert(key);
        new.push(Arc::new(comp.clone()));
    }
    for n in 0..1000 {
        new.push(Arc::new(
            model::Component::from(horned_owl::model::DeclareClass(
                b.class(format!("http://example.org/pt3#Added{n}")),
            ))
            .into(),
        ));
    }

    let start = Instant::now();
    let d = diff(store, new);
    println!(
        "synthetic: unchanged {}, changed {}, removed {}, added {}; diff {:?}",
        d.unchanged,
        d.changed.len(),
        d.removed.len(),
        d.added.len(),
        start.elapsed()
    );
    assert_eq!(d.unchanged, unchanged.len());
    let changed: BTreeSet<_> = d.changed.iter().map(|c| c.key).collect();
    assert_eq!(changed, retagged, "annotation changes keep their ids");
    assert!(d.changed.iter().all(|c| c.stage == MatchStage::Logical));
    let gone: BTreeSet<_> = d.removed.iter().map(|(k, _)| *k).collect();
    assert_eq!(gone, removed);
    assert_eq!(d.added.len(), 1000);
}
