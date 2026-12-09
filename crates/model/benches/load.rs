//! Loading: reading a file with Horned-OWL (`load/parse`) and building the document's store with its
//! indices (`load/store`). GO only after `just fetch-all`. Run with `just bench` or
//! `cargo bench -p model --bench load`.

use std::slice;

use camino::Utf8PathBuf;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use model::{DocId, Document, Editable, LoadOptions, load};
use testkit::bench::{file_name, must, time_each, time_with, tune};

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const INPUTS: [&str; 5] = [
    "pizza/pizza.ttl",
    "pizza/pizza.omn",
    "fetched/ro/ro.owl",
    "fetched/bfo/bfo-core.owl",
    "fetched/go/go-base.owl",
];

fn loading(c: &mut Criterion) {
    let mut group = c.benchmark_group("load");
    for path in INPUTS {
        let entry = testkit::entry(path);
        if !testkit::present(slice::from_ref(&entry)) {
            continue;
        }
        let bytes = entry.read();
        let options = LoadOptions {
            extension: entry.extension(),
            ..LoadOptions::default()
        };
        tune(&mut group, bytes.len());
        group.bench_function(BenchmarkId::new("parse", file_name(path)), |b| {
            b.iter_custom(|iters| time_each(iters, || must(load(&bytes, &options), path)));
        });
        let parsed = must(load(&bytes, &options), path);
        group.bench_function(BenchmarkId::new("store", file_name(path)), |b| {
            b.iter_custom(|iters| {
                time_with(
                    iters,
                    || parsed.clone(),
                    |parsed| {
                        Document::from_parsed(
                            DocId::from_raw(0),
                            Utf8PathBuf::from(path),
                            Editable::default(),
                            parsed,
                        )
                    },
                )
            });
        });
    }
    group.finish();
}

criterion_group!(benches, loading);
criterion_main!(benches);
