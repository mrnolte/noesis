//! First build of the diagnostics on the complete GO import closure, with no source mapping cost included: a generous
//! limit, several times what the runner of the nightly run needs (about 9 s), for a slowdown nobody could miss.

use camino::Utf8PathBuf;
use std::time::{Duration, Instant};

/// The limit of the first build.
const FIRST_BUILD: Duration = Duration::from_secs(30);

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[test]
#[ignore = "large GO closure, release measurement"]
fn go_closure_first_build() {
    let root =
        Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("go/closure.ttl")).expect("UTF-8");
    testkit::require_present(&[testkit::entry("fetched/go/go-base.owl")]);
    let tasks = tasks::TaskManager::new().expect("tasks");
    let group = tasks.group("Load GO", tasks::TaskKind::Load, true);
    let cache = tempfile::tempdir().expect("cache");
    let loaded = resolver::open(
        &root,
        &resolver::ProjectOptions {
            web: resolver::WebOptions {
                offline: true,
                ..resolver::WebOptions::default()
            },
            cache: Some(Utf8PathBuf::from_path_buf(cache.path().to_owned()).expect("UTF-8")),
            excluded: Default::default(),
        },
        &group,
    )
    .expect("load closure");
    let mut workspace = model::Workspace::new();
    let mut change = workspace.change();
    let mut project = std::collections::BTreeSet::new();
    for document in loaded.documents {
        // Mark every document as checked to measure the larger project-closure case.
        project.insert(change.add_document(document.path, document.editable, document.parsed));
    }
    change.commit();
    let snapshot = workspace.snapshot();
    let by_iri: std::collections::HashMap<_, _> = snapshot
        .documents()
        .flat_map(|d| {
            d.store()
                .ontology_ids()
                .filter_map(move |(_, id)| id.iri.as_ref().map(|iri| (iri.to_string(), d.id())))
        })
        .collect();
    let mut context = analysis::Context {
        project,
        ..analysis::Context::default()
    };
    for document in snapshot.documents() {
        let imports = document
            .store()
            .by_kind(model::ComponentKind::Import)
            .filter_map(|key| document.store().get(key))
            .filter_map(|c| model::annotation::imported(&c.component))
            .map(|iri| analysis::Import {
                doc: by_iri.get(&iri).copied(),
                iri,
            })
            .collect();
        context.imports.insert(document.id(), imports);
    }
    let start = Instant::now();
    let analysis = analysis::Analysis::new(context, &snapshot);
    let built = start.elapsed();
    let findings = analysis.findings().count();
    eprintln!(
        "GO closure: {} documents, {findings} findings, first build {built:?}",
        snapshot.documents().count(),
    );
    assert!(
        snapshot.documents().count() >= 10,
        "GO closure was not loaded"
    );
    assert!(findings > 0, "the build found nothing");
    assert!(built <= FIRST_BUILD, "first build {built:?}");
}
