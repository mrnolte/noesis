//! Following one local change in GO and ChEBI.

mod support;

use criterion::{Criterion, criterion_group, criterion_main};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn incremental(c: &mut Criterion) {
    let mut group = c.benchmark_group("diagnostics");
    group.sample_size(10);
    for path in ["fetched/go/go-base.owl", "fetched/go/chebi_import.owl"] {
        if !testkit::present(&[testkit::entry(path)]) {
            continue;
        }
        let mut fixture = support::Fixture::load(path);
        eprintln!("{path}: first build {:?}", fixture.build);
        group.bench_function(path, |b| {
            b.iter_custom(|n| (0..n).map(|_| fixture.follow()).sum())
        });
    }
    group.finish();
}

criterion_group!(benches, incremental);
criterion_main!(benches);
