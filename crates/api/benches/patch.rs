//! Measures `patch/go-base` after alternating GCA annotation and undo. Only the patch
//! request is timed; writer-maintained figures, GCA order and prefix usages are prepared beforehand.
//!
//! Input: the GO closure after `just fetch-all`; without it nothing is measured. Run with `just bench patch/` or
//! `cargo bench -p api --bench patch`.

use std::time::{Duration, Instant};

use api::edit::{FieldEditDto, FieldTarget, FieldValueDto};
use api::view::ValueTypeDto;
use api::{Core, OpenOptions};
use camino::Utf8PathBuf;
use criterion::{Criterion, criterion_group, criterion_main};
use testkit::Group;
use testkit::bench::must;

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn patch(c: &mut Criterion) {
    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    if !testkit::present(&entries) {
        eprintln!("patch/go-base: the GO closure is missing (`just fetch-all`)");
        return;
    }
    // The folder itself, so go-base is in the project and editable (nothing is saved).
    let go = must(
        Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("fetched/go"))
            .map_err(|p| format!("not UTF-8: {}", p.display())),
        "corpus",
    );
    let cache = must(tempfile::tempdir(), "cache");
    let options = OpenOptions {
        offline: true,
        cache: Some(must(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .map_err(|p| format!("not UTF-8: {}", p.display())),
            "cache",
        )),
        system_languages: vec!["en-US".to_owned()],
        ..OpenOptions::default()
    };
    let core = must(Core::new(), "core");
    must(core.open_project(&go, &options), &go);
    must(core.wait_for_sources(), "mapping");
    let info = must(core.project_info(), "project");
    let Some(base) = info
        .documents
        .iter()
        .find(|d| d.path.path().as_str().ends_with("go-base.owl"))
        .map(|d| d.id)
    else {
        panic!("no go-base.owl");
    };
    let view = must(core.view_ontology(base), "view");
    let Some(id) = view.general_class_axiom_ids.first().copied() else {
        panic!("go-base has general class axioms");
    };

    let mut group = c.benchmark_group("patch");
    group
        .sample_size(20)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(10));
    let mut annotated = false;
    group.bench_function("go-base", |b| {
        b.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                if annotated {
                    must(core.undo(), "undo");
                } else {
                    let revision = core.snapshots().latest().revision().into();
                    must(
                        core.edit_field(FieldEditDto {
                            target: FieldTarget::AddAnnotation {
                                id,
                                annotation: None,
                            },
                            value: FieldValueDto::Annotation {
                                property: Some("rdfs:comment".to_owned()),
                                value: Some("measured".to_owned()),
                                value_type: Some(ValueTypeDto::Plain),
                            },
                            expected: revision,
                        }),
                        "annotate",
                    );
                }
                annotated = !annotated;
                let start = Instant::now();
                must(core.view_ontology_patch(base, &[id]), "patch");
                total += start.elapsed();
            }
            total
        });
    });
    group.finish();
}

criterion_group!(benches, patch);
criterion_main!(benches);
