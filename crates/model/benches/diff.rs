//! The structural diff (`model::diff`): `pizza.ttl` against itself with about 1 % changes
//! (every 100th component removed, every 100th annotated one with a changed annotation, 1 % added), and the two GO
//! releases of the corpus (at most 1 s). GO only after `just fetch-all`. Run with `just bench` or
//! `cargo bench -p model --bench diff`.

use std::sync::Arc;

use camino::Utf8PathBuf;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use horned_owl::model::{AnnotationValue, Build, DeclareClass, Literal};
use model::{Annotation, Comp, ComponentStore, DocId, Document, Editable, LoadOptions, diff, load};
use testkit::Entry;
use testkit::bench::{LARGE, must, time_each, tune};

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The older GO release, the old side of the diff.
const GO_PREVIOUS: &str = "fetched/go/go-base-2026-06-19.owl";
const GO_CURRENT: &str = "fetched/go/go-base.owl";

fn read(entry: &Entry) -> model::ParsedOntology {
    let options = LoadOptions {
        extension: entry.extension(),
        ..LoadOptions::default()
    };
    must(load(&entry.read(), &options), entry)
}

fn document(entry: &Entry) -> Document {
    Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from(entry.path.as_str()),
        Editable::default(),
        read(entry),
    )
}

/// The components of `store` with about 1 % changes: every 100th removed, every 100th annotated one with an
/// added annotation, and as many new declarations as one in a hundred components.
fn one_percent_changed(store: &ComponentStore) -> Vec<Arc<Comp>> {
    let b = Build::new_arc();
    let note = b.annotation_property("http://example.org/noesis/bench#note");
    let mut new = Vec::with_capacity(store.len());
    let mut annotated = 0usize;
    for (i, (_, comp)) in store.iter().enumerate() {
        if i.is_multiple_of(100) {
            continue;
        }
        let mut comp = comp.clone();
        if !comp.ann.is_empty() {
            annotated += 1;
            if annotated.is_multiple_of(100) {
                comp.ann.insert(Annotation {
                    ap: note.clone(),
                    av: AnnotationValue::Literal(Literal::Simple {
                        literal: format!("changed {i}"),
                    }),
                    ann: model::Annotations::new(),
                });
            }
        }
        new.push(Arc::new(comp));
    }
    for n in 0..store.len().div_ceil(100) {
        let class = b.class(format!("http://example.org/noesis/bench#Added{n}"));
        new.push(Arc::new(model::Component::from(DeclareClass(class)).into()));
    }
    new
}

fn diffing(c: &mut Criterion) {
    let mut group = c.benchmark_group("diff");

    let pizza = testkit::entry("pizza/pizza.ttl");
    if testkit::present(std::slice::from_ref(&pizza)) {
        let doc = document(&pizza);
        let new = one_percent_changed(doc.store());
        tune(&mut group, 0);
        group.bench_function(BenchmarkId::new("one-percent", "pizza.ttl"), |b| {
            b.iter_custom(|iters| time_each(iters, || diff(doc.store(), new.iter().cloned())));
        });
    }

    let previous = testkit::entry(GO_PREVIOUS);
    let current = testkit::entry(GO_CURRENT);
    if testkit::present(&[previous.clone(), current.clone()]) {
        let doc = document(&previous);
        let new = read(&current).components;
        tune(&mut group, LARGE);
        group.bench_function(BenchmarkId::new("releases", "go-base"), |b| {
            b.iter_custom(|iters| time_each(iters, || diff(doc.store(), new.iter().cloned())));
        });
    }
    group.finish();
}

criterion_group!(benches, diffing);
criterion_main!(benches);
