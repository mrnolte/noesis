//! Opening a project with its import closure: `resolver::open` with the default task manager, offline,
//! with source texts before their spans are mapped. Inputs: the
//! `acme-mfg` example, the generated large project (20 000 axioms, closure 50 000; at most 2 s) and the GO
//! closure (`corpus/go`, at most 15 s) after `just fetch-all`. Run with `just bench` or
//! `cargo bench -p resolver --bench open`.

use camino::{Utf8Path, Utf8PathBuf};
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use resolver::{ProjectOptions, WebOptions, open};
use tasks::{TaskKind, TaskManager};
use testkit::Group;
use testkit::bench::{LARGE, must, time_each, tune};

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn utf8(path: std::path::PathBuf) -> Utf8PathBuf {
    match Utf8PathBuf::from_path_buf(path) {
        Ok(path) => path,
        Err(path) => panic!("not UTF-8: {}", path.display()),
    }
}

/// Whether the corpus files below `prefix` of `group` are present.
fn present(group: Group, prefix: &str) -> bool {
    let entries: Vec<_> = testkit::manifest()
        .into_iter()
        .filter(|e| e.group == group && e.path.starts_with(prefix))
        .collect();
    testkit::present(&entries)
}

fn opening(c: &mut Criterion) {
    let scratch = must(tempfile::tempdir(), "temporary folder");
    let cache = utf8(scratch.path().join("cache"));
    let options = ProjectOptions {
        excluded: Default::default(),
        web: WebOptions {
            offline: true,
            ..WebOptions::default()
        },
        cache: Some(cache),
    };
    let tasks = must(TaskManager::new(), "task manager");
    let corpus = utf8(testkit::corpus_dir());

    let mut projects: Vec<(&str, Utf8PathBuf, usize)> = Vec::new();
    if present(Group::Small, "acme-mfg/") {
        projects.push(("acme-mfg", corpus.join("acme-mfg"), 0));
    }
    let large_project = must(
        testkit::large_project::write(scratch.path()),
        "the generated large project",
    );
    projects.push(("large-project", utf8(large_project), LARGE));
    if present(Group::Large, "fetched/go/") {
        projects.push(("go-closure", corpus.join("go"), LARGE));
    }

    let mut group = c.benchmark_group("open");
    for (name, folder, bytes) in projects {
        tune(&mut group, bytes);
        let folder: &Utf8Path = &folder;
        group.bench_function(BenchmarkId::from_parameter(name), |b| {
            b.iter_custom(|iters| {
                time_each(iters, || {
                    let group = tasks.group("Open", TaskKind::Load, true);
                    must(open(folder, &options, &group), name)
                })
            });
        });
    }
    group.finish();
}

criterion_group!(benches, opening);
criterion_main!(benches);
