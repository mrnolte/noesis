//! The GO closure through the core: opening returns once the project is usable, the
//! source texts follow as tasks. Ignored: needs `just fetch-all` and a release build; the nightly run measures the
//! memory peak of this process from outside.
//!
//! Release: `cargo nextest run --workspace --release -E 'binary(open_go_closure)' --run-ignored only --no-capture`.

use std::time::{Duration, Instant};

use api::{CloseOptions, Core, OpenOptions};
use camino::Utf8PathBuf;
use testkit::Group;

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The GO closure is usable within 15 s.
const USABLE: Duration = Duration::from_secs(15);

#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_closure_usable_within_limit() {
    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let go = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("go"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let stages = testkit::stages::record();
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    let info = core
        .open_project(&go, &options)
        .unwrap_or_else(|e| panic!("{go}: {e}"));
    let usable = start.elapsed();
    let until_usable = stages.report();
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let complete = start.elapsed();
    println!(
        "GO closure: {} documents, usable after {usable:?}, source texts after {complete:?}\n\
         spans closed until usable (summed over threads):\n{until_usable}all spans:\n{}",
        info.documents.len(),
        stages.report()
    );
    assert!(
        core.check()
            .map(|d| !d.partial)
            .unwrap_or_else(|e| panic!("{e}")),
        "every source text is there"
    );
    // The last line: the nightly run takes the memory peak only with it, and excuses a failure only by its „over“.
    let within = usable <= USABLE;
    println!(
        "GO closure measured: {} 15 s",
        if within { "within" } else { "over" }
    );
    assert!(within, "usable after {usable:?}, limit 15 s");
}

/// Closing the GO closure while its source texts are mapped does not wait for them (limit 2 s: it frees the closure
/// before it returns, about 0.5 s on a shared runner; the mappings take more than twice the limit), and they end;
/// prints how long they run on, and opening another project right after.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn close_go_closure_while_mapping() {
    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let corpus = Utf8PathBuf::from_path_buf(testkit::corpus_dir())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    core.open_project(&corpus.join("go"), &options)
        .unwrap_or_else(|e| panic!("go: {e}"));
    let usable = start.elapsed();
    let start = Instant::now();
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let closed = start.elapsed();
    let mut ended = None;
    let start = Instant::now();
    let opened = core
        .open_project(&corpus.join("pizza/pizza.ttl"), &options)
        .map(|_| start.elapsed())
        .unwrap_or_else(|e| panic!("pizza: {e}"));
    // Pizza maps in milliseconds; what runs after that is left from GO.
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    while start.elapsed() < Duration::from_secs(120) {
        if core.tasks().tasks.is_empty() {
            ended = Some(start.elapsed());
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    println!(
        "GO closure usable after {usable:?}; closed in {closed:?}; Pizza open after {opened:?}; \
         old tasks ended after {ended:?}"
    );
    assert!(
        closed < Duration::from_secs(2),
        "closing took {closed:?}, limit 2 s"
    );
    assert!(ended.is_some(), "the old tasks still run after 120 s");
}

/// Measures reload after adding one class to go-base on disk: how long the reload takes
/// until the model has it and until its text is mapped again, and how long the writer is blocked meanwhile: the
/// longest round trip of a request polled every 10 ms.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn reload_go_base_after_one_class() {
    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path == "fetched/go/go-base.owl")
        .collect();
    testkit::require_present(&entries);
    let source = testkit::corpus_dir().join("fetched/go/go-base.owl");
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let folder = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let file = folder.join("go-base.owl");
    std::fs::copy(&source, &file).unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(folder.join(".cache")),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&file, &options)
        .unwrap_or_else(|e| panic!("{file}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
    let end = text
        .rfind("</rdf:RDF>")
        .unwrap_or_else(|| panic!("not RDF/XML"));
    let changed = format!(
        "{}    <owl:Class rdf:about=\"http://example.org/noesis#Reloaded\"/>\n{}",
        &text[..end],
        &text[end..]
    );
    std::fs::write(&file, changed).unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    let done = std::sync::atomic::AtomicBool::new(false);
    let (reloaded, blocked) = std::thread::scope(|scope| {
        let poll = scope.spawn(|| {
            let mut longest = Duration::ZERO;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let start = Instant::now();
                core.undo_state().unwrap_or_else(|e| panic!("{e}"));
                longest = longest.max(start.elapsed());
                std::thread::sleep(Duration::from_millis(10));
            }
            longest
        });
        let start = Instant::now();
        core.reload(std::slice::from_ref(&file), &api::ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let reloaded = start.elapsed();
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        (
            reloaded,
            poll.join().unwrap_or_else(|_| panic!("poll panicked")),
        )
    });
    let start = Instant::now();
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let mapped = reloaded + start.elapsed();
    let changes: Vec<_> = events
        .try_iter()
        .filter_map(|e| match e {
            api::Event::ModelChanged(changed) if changed.label.english() == "External Change" => {
                Some(changed)
            }
            _ => None,
        })
        .collect();
    let [change] = &changes[..] else {
        panic!("{} external changes", changes.len())
    };
    println!(
        "go-base + 1 class: model after {reloaded:?}, text mapped after {mapped:?}; writer blocked at most \
         {blocked:?}; {} added, {} removed",
        change.axioms.added.len(),
        change.axioms.removed.len()
    );
    assert_eq!(change.axioms.added.len(), 1, "only the new class");
    assert!(change.axioms.removed.is_empty());
}

/// The Entities tool window stays usable with the GO closure: building the index
/// of a revision ≤ 1 s, also after a command; counting, the top of the class tree, the first page of a large level
/// and a filter ≤ 50 ms each.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn entities_on_go_closure_within_limit() {
    use api::dto::{CommandDto, TransactionDto};
    use api::view::{EntityKindDto, OWL_THING};

    const BUILD: Duration = Duration::from_secs(1);
    const QUERY: Duration = Duration::from_millis(50);

    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let go = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("go"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(&go, &options)
        .unwrap_or_else(|e| panic!("{go}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let timed = |what: &str, limit: Duration, f: &mut dyn FnMut()| {
        let start = Instant::now();
        f();
        let took = start.elapsed();
        println!("{what}: {took:?}");
        assert!(took <= limit, "{what} took {took:?}, limit {limit:?}");
    };
    let mut kinds = None;
    timed("first index", BUILD, &mut || {
        kinds = Some(
            core.entity_kinds_in(&api::view::EntityScope::default())
                .unwrap_or_else(|e| panic!("{e}")),
        );
    });
    println!("{:?}", kinds.map(|k| k.kinds));
    timed("entity_kinds", QUERY, &mut || {
        core.entity_kinds_in(&api::view::EntityScope::default())
            .unwrap_or_else(|e| panic!("{e}"));
    });
    let mut roots = None;
    timed("children of owl:Thing", QUERY, &mut || {
        roots = Some(
            core.entity_children_in(
                &api::view::EntityScope::default(),
                EntityKindDto::Class,
                Some(OWL_THING),
                0,
                200,
            )
            .unwrap_or_else(|e| panic!("{e}")),
        );
    });
    let roots = roots.unwrap_or_else(|| panic!("no roots"));
    let largest = roots
        .nodes
        .iter()
        .max_by_key(|n| n.children)
        .unwrap_or_else(|| panic!("no classes"));
    println!(
        "{} roots; largest {} with {} children",
        roots.total, largest.name, largest.children
    );
    timed("first page of the largest root", QUERY, &mut || {
        core.entity_children_in(
            &api::view::EntityScope::default(),
            EntityKindDto::Class,
            Some(&largest.iri),
            0,
            200,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    });
    timed("filter „GO_00160“", QUERY, &mut || {
        let found = core
            .entity_filter_in(&api::view::EntityScope::default(), "GO_00160", 500, None)
            .unwrap_or_else(|e| panic!("{e}"));
        println!("{} matches", found.total);
    });
    let closure = info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some("closure.ttl"))
        .unwrap_or_else(|| panic!("closure.ttl not loaded"));
    core.execute(TransactionDto {
        label: api::foreign("Set Prefix"),
        commands: vec![CommandDto::SetPrefix {
            doc: closure.id.into(),
            prefix: "noesis".to_owned(),
            namespace: "http://example.org/noesis#".to_owned(),
        }],
        expected: core
            .project_info()
            .unwrap_or_else(|e| panic!("{e}"))
            .revision,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    timed("index after a command", BUILD, &mut || {
        core.entity_kinds_in(&api::view::EntityScope::default())
            .unwrap_or_else(|e| panic!("{e}"));
    });
}

/// Labels in the Entities tool window with the GO closure: building the index with
/// the labels ≤ 0.8 s, and „membrane“ finds `GO:0016020` by its label within 20 ms.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_closure_filter_finds_membrane() {
    const BUILD: Duration = Duration::from_millis(800);
    const FILTER: Duration = Duration::from_millis(20);
    const MEMBRANE: &str = "http://purl.obolibrary.org/obo/GO_0016020";

    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let go = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("go"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        system_languages: vec!["en-US".to_owned()],
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&go, &options)
        .unwrap_or_else(|e| panic!("{go}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let built = start.elapsed();
    println!("index with labels: {built:?}");
    let start = Instant::now();
    let found = core
        .entity_filter_in(&api::view::EntityScope::default(), "membrane", 500, None)
        .unwrap_or_else(|e| panic!("{e}"));
    let filtered = start.elapsed();
    println!("filter „membrane“: {filtered:?}, {} matches", found.total);
    let membrane = found
        .nodes
        .iter()
        .find(|n| n.iri == MEMBRANE)
        .unwrap_or_else(|| panic!("GO:0016020 not among the first matches"));
    assert_eq!(membrane.shown.text.as_str(), "membrane");
    assert!(built <= BUILD, "index took {built:?}, limit {BUILD:?}");
    assert!(
        filtered <= FILTER,
        "filter took {filtered:?}, limit {FILTER:?}"
    );
}

/// Annotating a general class axiom of go-base (a measurement, no limit): how long
/// the command, the patch of the ontology view and the index after it take, and after undo and redo.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_base_annotate_general_class_axiom() {
    use api::edit::{FieldEditDto, FieldTarget, FieldValueDto};
    use api::view::ValueTypeDto;

    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    // The folder itself, so go-base is in the project and editable (nothing is saved).
    let go = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("fetched/go"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        system_languages: vec!["en-US".to_owned()],
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&go, &options)
        .unwrap_or_else(|e| panic!("{go}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    let base = info
        .documents
        .iter()
        .find(|d| d.path.path().as_str().ends_with("go-base.owl"))
        .unwrap_or_else(|| panic!("no go-base.owl"))
        .id;

    let start = Instant::now();
    let view = core.view_ontology(base).unwrap_or_else(|e| panic!("{e}"));
    println!(
        "go-base ontology view: {:?}, {} general class axioms",
        start.elapsed(),
        view.general_class_axiom_ids.len()
    );
    let id = *view
        .general_class_axiom_ids
        .first()
        .unwrap_or_else(|| panic!("go-base has general class axioms"));

    let start = Instant::now();
    let applied = core
        .edit_field(FieldEditDto {
            target: FieldTarget::AddAnnotation {
                id,
                annotation: None,
            },
            value: FieldValueDto::Annotation {
                property: Some("rdfs:comment".to_owned()),
                value: Some("measured".to_owned()),
                value_type: Some(ValueTypeDto::Plain),
            },
            expected: view.revision,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    println!("annotate: edit_field {:?}", start.elapsed());
    let step = |what: &str| {
        let start = Instant::now();
        let patch = core
            .view_ontology_patch(base, &[id])
            .unwrap_or_else(|e| panic!("{e}"));
        let patched = start.elapsed();
        let start = Instant::now();
        let kinds = core
            .entity_kinds_in(&api::view::EntityScope::default())
            .unwrap_or_else(|e| panic!("{e}"));
        println!(
            "{what}: patch {patched:?} ({} rows), index {:?} (revision {:?})",
            patch.rows.len(),
            start.elapsed(),
            kinds.revision
        );
    };
    let _ = applied;
    step("annotate");
    let start = Instant::now();
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    println!("undo: {:?}", start.elapsed());
    step("undo");
    let start = Instant::now();
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    println!("redo: {:?}", start.elapsed());
    step("redo");
}

/// The new columns of the ontology view on go-base (limit 50 ms in the core): the popup of each namespace
/// counts the IRIs in it as the column Usages does for all prefixes in one pass (measured once: 18 ms for 20 prefixes
/// in a release build); Referenced of the imports (the import popup builds the same column); the usages of
/// `GO:0008150` with their owners.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_base_columns_within_limit() {
    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let go = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("fetched/go"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&go, &options)
        .unwrap_or_else(|e| panic!("{go}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    let base = info
        .documents
        .iter()
        .find(|d| d.path.path().as_str().ends_with("go-base.owl"))
        .unwrap_or_else(|| panic!("no go-base.owl"))
        .id;
    let start = Instant::now();
    let view = core.view_ontology(base).unwrap_or_else(|e| panic!("{e}"));
    println!("go-base ontology view: {:?}", start.elapsed());
    let mut prefixes = std::time::Duration::ZERO;
    for prefix in &view.prefixes {
        let start = Instant::now();
        core.view_namespace(base, &prefix.namespace)
            .unwrap_or_else(|e| panic!("{e}"));
        prefixes = prefixes.max(start.elapsed());
    }
    println!(
        "Usages of one of {} prefixes: at most {prefixes:?}",
        view.prefixes.len()
    );
    let mut imports = std::time::Duration::ZERO;
    for import in &view.imports {
        let start = Instant::now();
        core.view_import_paths(base, &import.iri)
            .unwrap_or_else(|e| panic!("{e}"));
        imports += start.elapsed();
    }
    println!("Referenced of {} imports: {imports:?}", view.imports.len());
    let start = Instant::now();
    let entity = core
        .view_entity("http://purl.obolibrary.org/obo/GO_0008150")
        .unwrap_or_else(|e| panic!("{e}"));
    let usages = entity
        .sections
        .iter()
        .filter(|s| s.id == "usages")
        .flat_map(|s| &s.groups)
        .map(|g| g.rows.len())
        .sum::<usize>();
    println!(
        "GO:0008150 view with {usages} usages: {:?}",
        start.elapsed()
    );
    // part_of: thousands of usages, which come a page at a time.
    let start = Instant::now();
    let part_of = core
        .view_entity("http://purl.obolibrary.org/obo/BFO_0000050")
        .unwrap_or_else(|e| panic!("{e}"));
    let elapsed = start.elapsed();
    let usages = part_of
        .sections
        .iter()
        .filter(|s| s.id == "usages")
        .flat_map(|s| &s.groups)
        .map(|g| (g.ids.len(), g.rows.len()))
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    println!(
        "BFO:0000050 view with {} usages, {} of them with content: {elapsed:?}",
        usages.0, usages.1
    );
    let ids: Vec<_> = part_of
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| g.ids.iter().skip(g.rows.len()).take(100))
        .copied()
        .collect();
    let start = Instant::now();
    let rows = core
        .view_rows(
            &api::view::ViewRef::Entity {
                iri: "http://purl.obolibrary.org/obo/BFO_0000050".into(),
            },
            &ids,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    println!(
        "BFO:0000050: {} more rows: {:?}",
        rows.rows.len(),
        start.elapsed()
    );
    assert!(prefixes.as_millis() <= 50, "Usages {prefixes:?}");
    assert!(imports.as_millis() <= 50, "Referenced {imports:?}");
}

/// Deleting in go-base right after opening (a measurement, no limit; 1–2 s were seen in the app): how long `execute`
/// waits for the source text of go-base to be mapped, how long the writer takes, and the patch of the ontology view
/// after it; then the same once every text is mapped.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_base_delete_right_after_opening() {
    use api::dto::{CommandDto, TransactionDto};

    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let go = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("fetched/go"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    let info = core
        .open_project(&go, &options)
        .unwrap_or_else(|e| panic!("{go}: {e}"));
    println!("opened (usable) after {:?}", start.elapsed());
    let base = info
        .documents
        .iter()
        .find(|d| d.path.path().as_str().ends_with("go-base.owl"))
        .unwrap_or_else(|| panic!("no go-base.owl"))
        .id;
    let view = core.view_ontology(base).unwrap_or_else(|e| panic!("{e}"));
    println!(
        "ontology view after {:?} (partial: {})",
        start.elapsed(),
        view.partial
    );
    let delete = |id: api::dto::AxiomIdDto, what: &str| {
        let begin = Instant::now();
        core.execute(TransactionDto {
            label: api::foreign("Delete"),
            commands: vec![CommandDto::RemoveComponent { id }],
            expected: core.snapshots().latest().revision().into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let executed = begin.elapsed();
        let begin = Instant::now();
        core.view_ontology_patch(base, &[])
            .unwrap_or_else(|e| panic!("{e}"));
        println!("{what}: execute {executed:?}, patch {:?}", begin.elapsed());
    };
    let ids = &view.general_class_axiom_ids;
    assert!(ids.len() >= 2, "go-base has general class axioms");
    delete(ids[0], "right after opening");
    let begin = Instant::now();
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    println!(
        "every source text mapped {:?} later ({:?} after opening)",
        begin.elapsed(),
        start.elapsed()
    );
    delete(ids[1], "once mapped");
}

/// The Problems window on go-base: the groups ≤ 50 ms and a page of 200 problems
/// ≤ 20 ms once the findings are built; a search and the other orders within limits far above what they take, against
/// work that grows with the square of the problems; the first build is only reported.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_base_summary_and_page_within_limits() {
    const SUMMARY: Duration = Duration::from_millis(50);
    const PAGE: Duration = Duration::from_millis(20);
    /// The first search makes the text of every problem, the next ones only look in it.
    const FIRST_SEARCH: Duration = Duration::from_secs(10);
    const SEARCH: Duration = Duration::from_secs(1);
    const GROUPS: Duration = Duration::from_secs(3);
    const GROUPS_BYTES: usize = 40_000_000;

    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let base = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("fetched/go/go-base.owl"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    core.open_project(&base, &options)
        .unwrap_or_else(|e| panic!("{base}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let filter = api::ProblemFilter::default();
    let start = Instant::now();
    // The core answers at once with what it has, and builds the findings in the background.
    while core
        .problem_summary(&filter)
        .unwrap_or_else(|e| panic!("{e}"))
        .partial
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("first build: {:?}", start.elapsed());
    let start = Instant::now();
    let summary = core
        .problem_summary(&filter)
        .unwrap_or_else(|e| panic!("{e}"));
    let summarized = start.elapsed();
    let biggest = summary
        .groups
        .iter()
        .max_by_key(|g| g.counts.weak_warning)
        .unwrap_or_else(|| panic!("a group"));
    let start = Instant::now();
    let page = core
        .problem_page(&biggest.key, &filter, 1000, 200)
        .unwrap_or_else(|e| panic!("{e}"));
    let paged = start.elapsed();
    println!(
        "summary: {summarized:?}, {} groups; page: {paged:?}, {} of {}",
        summary.groups.len(),
        page.items.len(),
        page.total
    );
    assert!(summarized <= SUMMARY, "{summarized:?}");
    assert!(paged <= PAGE, "{paged:?}");
    // The first search builds the index that tells names apart, and then finds other names.
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    for (what, text, limit) in [
        ("search", "membrane", FIRST_SEARCH),
        ("search for more", "membrane p", SEARCH),
        ("search for less", "membrane", SEARCH),
    ] {
        let filter = api::ProblemFilter {
            text: Some(text.to_owned()),
            ..filter.clone()
        };
        let start = Instant::now();
        let found = core
            .problem_summary(&filter)
            .unwrap_or_else(|e| panic!("{e}"));
        let took = start.elapsed();
        println!("{what}: {took:?}, {} groups", found.groups.len());
        assert!(took <= limit, "{what}: {took:?}, limit {limit:?}");
    }
    // The other orders name every problem at once.
    let sources = [api::ProblemSource::All];
    for (what, order) in [
        ("by severity", api::ProblemOrder::Severity),
        ("by entity", api::ProblemOrder::Entity),
        ("by entity, asked again", api::ProblemOrder::Entity),
    ] {
        let start = Instant::now();
        let groups = core
            .problem_groups(&filter, &sources, order, None)
            .unwrap_or_else(|e| panic!("{e}"));
        let took = start.elapsed();
        let listed = groups.groups.as_deref().unwrap_or_default();
        let ids: usize = listed.iter().map(|g| g.ids.len()).sum();
        let bytes = serde_json::to_string(&groups).map_or(0, |json| json.len());
        println!(
            "{what}: {took:?}, {} groups, {ids} ids, {bytes} bytes",
            listed.len()
        );
        assert!(took <= GROUPS, "{what}: {took:?}, limit {GROUPS:?}");
        assert!(bytes <= GROUPS_BYTES, "{what}: {bytes} bytes");
        core.entity_kinds_in(&api::view::EntityScope::default())
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

/// The check of the GO folder (17 files) runs while the source texts are mapped and does
/// not wait for them. What the open tabs show comes out before the check ends, more follows while it runs, and the
/// first stage (without the texts) has the problems of the finished check: the texts add only their places.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_check_shows_open_tabs_early() {
    use api::view::ViewRef;
    use api::{Event, ProblemFilter};

    // The folder of the fetched GO files: every file is a document of the project, all are checked.
    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/"))
        .collect();
    testkit::require_present(&entries);
    let go = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("fetched/go"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    let start = Instant::now();
    let info = core
        .open_project(&go, &options)
        .unwrap_or_else(|e| panic!("{go}: {e}"));
    let current = info.current.unwrap_or_else(|| panic!("a current ontology"));
    core.set_open_views(vec![
        ViewRef::Ontology { doc: current },
        ViewRef::Entity {
            iri: "http://purl.obolibrary.org/obo/GO_0008150".into(),
        },
    ]);
    let filter = ProblemFilter::default();
    let total = |s: &api::ProblemSummary| -> usize {
        s.groups
            .iter()
            .map(|g| g.counts.error + g.counts.warning + g.counts.weak_warning + g.counts.info)
            .sum()
    };
    // Counts seen while the check was still running, the whole first stage, the stage with the places.
    let mut early: Vec<usize> = Vec::new();
    let mut first: Option<(Duration, usize)> = None;
    let positioned = loop {
        assert!(
            start.elapsed() < Duration::from_secs(600),
            "the check did not end"
        );
        let changed = matches!(
            events.recv_timeout(Duration::from_secs(1)),
            Ok(Event::DiagnosticsChanged(_))
        );
        if !changed {
            continue;
        }
        let summary = core
            .problem_summary(&filter)
            .unwrap_or_else(|e| panic!("{e}"));
        let n = total(&summary);
        if summary.partial {
            if n > 0 {
                early.push(n);
            }
        } else if first.is_none() {
            first = Some((start.elapsed(), n));
        }
        if !summary.partial && summary.positioned {
            break n;
        }
    };
    let (at, first) = first.unwrap_or_else(|| panic!("no first stage"));
    println!(
        "GO folder check: early {early:?}, first stage after {at:?} with {first}, with places {positioned} after {:?}",
        start.elapsed()
    );
    assert!(
        early.len() >= 2,
        "problems come out while the check runs, more than once: {early:?}"
    );
    assert!(
        first * 100 >= positioned * 99,
        "the first stage has the problems of the check: {first} of {positioned}"
    );
}

/// A measurement, no limit: the first runs of the language tasks on the GO closure, without other load.
/// The expressivity and profiles of the closure (`Language` built once), the Language window's details of the
/// closure („Explain the Language“, each component against four profiles), and „Check Language Targets“ with the
/// target EL on the closure: when the first warning is there (early reporting) and when the run is done. The project
/// is closure.ttl and its catalog copied to a folder of its own, so the target does not land in the corpus.
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_language_first_runs() {
    use api::language::TargetSide;
    use api::language_details::LanguageFilter;
    use api::{DocId, ProblemFilter};
    let entries: Vec<_> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let corpus = Utf8PathBuf::from_path_buf(testkit::corpus_dir())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let project = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = Utf8PathBuf::from_path_buf(project.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    std::fs::copy(corpus.join("go/closure.ttl"), root.join("closure.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    let fetched = api::absolute_path(&corpus.join("fetched/go")).unwrap_or_else(|e| panic!("{e}"));
    let catalog = std::fs::read_to_string(corpus.join("go/catalog-v001.xml"))
        .unwrap_or_else(|e| panic!("{e}"))
        .replace(
            "uri=\"../fetched/go/",
            &format!("uri=\"file:///{}/", fetched.as_str().replace('\\', "/")),
        );
    std::fs::write(root.join("catalog-v001.xml"), catalog).unwrap_or_else(|e| panic!("{e}"));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    let start = Instant::now();
    let info = core
        .open_project(&root, &options)
        .unwrap_or_else(|e| panic!("{root}: {e}"));
    println!(
        "opened: {} documents after {:?}",
        info.documents.len(),
        start.elapsed()
    );
    let doc: DocId = info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some("closure.ttl"))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("no closure.ttl"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    // The full check first, so that what follows measures the language alone.
    let start = Instant::now();
    core.check().unwrap_or_else(|e| panic!("{e}"));
    println!("check without target: {:?}", start.elapsed());

    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !done() {
            assert!(
                start.elapsed() < Duration::from_secs(600),
                "{what} never ended"
            );
            let _ = events.recv_timeout(Duration::from_millis(20));
        }
        let took = start.elapsed();
        println!("{what}: {took:?}");
        took
    };
    wait("expressivity and profiles (ontology and closure)", &|| {
        !core
            .ontology_language(doc)
            .unwrap_or_else(|e| panic!("{e}"))
            .pending
    });
    let language = core
        .ontology_language(doc)
        .unwrap_or_else(|e| panic!("{e}"));
    println!(
        "ontology: {:?}, closure: {:?}",
        language
            .document
            .as_ref()
            .map(|f| (&f.expressivity, &f.profiles)),
        language
            .closure
            .as_ref()
            .map(|f| (&f.expressivity, &f.profiles))
    );
    wait("Explain the Language of the closure", &|| {
        !core
            .language_details(doc, TargetSide::Closure, &LanguageFilter::default())
            .unwrap_or_else(|e| panic!("{e}"))
            .pending
    });

    let beyond = || -> usize {
        core.problem_summary(&ProblemFilter {
            text: Some("beyond the target EL".to_owned()),
            ..ProblemFilter::default()
        })
        .unwrap_or_else(|e| panic!("{e}"))
        .groups
        .iter()
        .map(|g| g.counts.warning)
        .sum()
    };
    while events.try_recv().is_ok() {}
    let start = Instant::now();
    core.set_language_targets(doc, TargetSide::Closure, &[], &["EL".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    println!("target set: {:?}", start.elapsed());
    let mut told = Instant::now();
    let first = loop {
        if start.elapsed() > Duration::from_secs(40) {
            let all = core
                .problem_summary(&ProblemFilter::default())
                .unwrap_or_else(|e| panic!("{e}"));
            println!(
                "summary: failed {:?}, partial {}, mapping {}, groups {:?}",
                all.failed,
                all.partial,
                all.mapping,
                all.groups
                    .iter()
                    .map(|g| (&g.title, g.counts.warning))
                    .collect::<Vec<_>>()
            );
            let check = core.check().unwrap_or_else(|e| panic!("{e}"));
            let mine: Vec<String> = check
                .diagnostics
                .iter()
                .filter(|d| d.rule == "project.profile-exceeded")
                .take(5)
                .map(|d| format!("{} at {:?}", d.message.english(), d.locations[0].file))
                .collect();
            println!(
                "check: {} exceeded, e.g. {mine:#?}",
                check
                    .diagnostics
                    .iter()
                    .filter(|d| d.rule == "project.profile-exceeded")
                    .count()
            );
            panic!("no warning in the summary");
        }
        if beyond() > 0 {
            break start.elapsed();
        }
        if told.elapsed() > Duration::from_secs(5) {
            told = Instant::now();
            let tasks: Vec<String> = core
                .tasks()
                .tasks
                .iter()
                .map(|t| format!("{t:?}"))
                .collect();
            println!("{:?}: {tasks:#?}", start.elapsed());
        }
        let _ = events.recv_timeout(Duration::from_millis(20));
    };
    println!(
        "first warning beyond EL after {first:?} ({} so far)",
        beyond()
    );
    core.check().unwrap_or_else(|e| panic!("{e}"));
    println!(
        "Check Language Targets done after {:?}: {} warnings beyond EL",
        start.elapsed(),
        beyond()
    );
}

/// Measures go-base in Functional Syntax (`just go-formats`) through the core: usable, then its source text mapped;
/// prints the time per loading stage. The memory peak is measured from outside.
#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn go_base_functional_open_stages() {
    open_stages("fetched/go-ofn/go-base.ofn");
}

/// Measures go-base in Turtle (`just go-formats`) through the core: usable, then its source text mapped; prints the
/// time per loading stage. The memory peak is measured from outside.
#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn go_base_turtle_open_stages() {
    open_stages("fetched/go-ofn/go-base.ttl");
}

/// Measures go-base in Manchester Syntax (`just go-formats`) through the core, like
/// [`go_base_functional_open_stages`].
#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn go_base_manchester_open_stages() {
    open_stages("fetched/go-ofn/go-base.omn");
}

/// Measures go-base in RDF/XML through the core, like [`go_base_functional_open_stages`].
#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn go_base_rdf_xml_open_stages() {
    open_stages("fetched/go/go-base.owl");
}

/// Opens `name` (below the corpus) through the core and prints when it was usable and when its source text was
/// mapped, with the time per loading stage.
fn open_stages(name: &str) {
    let file = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join(name))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    assert!(file.exists(), "{file} is missing: run `just go-formats`");
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let stages = testkit::stages::record();
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    core.open_project(&file, &options)
        .unwrap_or_else(|e| panic!("{file}: {e}"));
    let usable = start.elapsed();
    let until_usable = stages.report();
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let complete = start.elapsed();
    println!(
        "{name}: usable after {usable:?}, source text after {complete:?}
         spans closed until usable (summed over threads):
{until_usable}all spans:
{}",
        stages.report()
    );
    assert!(
        core.check()
            .map(|d| !d.partial)
            .unwrap_or_else(|e| panic!("{e}")),
        "the source text is there"
    );
}
