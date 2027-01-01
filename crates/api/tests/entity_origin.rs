//! Origin of entities and the scope of the trees: bold and italic come from
//! where an entity is declared, and a scope lists only the entities of some documents.

use std::fs;

use api::dto::DocIdDto;
use api::view::{EntityKindDto, EntityOrigin, EntityScope, OWL_THING, ScopeMode};
use api::{Core, OpenOptions};
use camino::Utf8PathBuf;

const MAIN: &str = r#"@prefix : <http://e/main#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix lib: <http://e/lib#> .

<http://e/main> a owl:Ontology ; owl:imports <http://e/lib> .
:M a owl:Class ; <http://www.w3.org/2000/01/rdf-schema#subClassOf> lib:L .
"#;

const LIB: &str = r#"@prefix : <http://e/lib#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://e/lib> a owl:Ontology .
:L a owl:Class .
"#;

const OTHER: &str = r#"@prefix : <http://e/other#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://e/other> a owl:Ontology .
:O a owl:Class .
"#;

struct Fixture {
    _dir: tempfile::TempDir,
    core: Core,
    main: DocIdDto,
    other: DocIdDto,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let path = api::absolute_path(&path).unwrap_or_else(|e| panic!("{e}"));
    for (name, text) in [("main.ttl", MAIN), ("lib.ttl", LIB), ("other.ttl", OTHER)] {
        fs::write(path.join(name), text).unwrap_or_else(|e| panic!("{e}"));
    }
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(path.join(".cache")),
        ..OpenOptions::default()
    };
    core.open_project(&path, &options)
        .unwrap_or_else(|e| panic!("{path}: {e}"));
    // Mapping a source text publishes a revision of its own: until then an expected revision can go stale.
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("{path}: {e}"));
    let documents = core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents;
    let id = |name: &str| {
        documents
            .iter()
            .find(|d| d.path.path().file_name() == Some(name))
            .map(|d| DocIdDto::from(d.id))
            .unwrap_or_else(|| panic!("no {name}"))
    };
    Fixture {
        main: id("main.ttl"),
        other: id("other.ttl"),
        core,
        _dir: dir,
    }
}

fn classes(f: &Fixture, scope: &EntityScope) -> Vec<(String, EntityOrigin)> {
    let page = f
        .core
        .entity_children_in(scope, EntityKindDto::Class, Some(OWL_THING), 0, 100)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut found: Vec<_> = page
        .nodes
        .iter()
        .map(|n| (n.name.clone(), n.origin))
        .collect();
    // One level down: the children of every root.
    for node in &page.nodes {
        let below = f
            .core
            .entity_children_in(scope, EntityKindDto::Class, Some(&node.iri), 0, 100)
            .unwrap_or_else(|e| panic!("{e}"));
        found.extend(below.nodes.iter().map(|n| (n.name.clone(), n.origin)));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn scope(mode: ScopeMode, f: &Fixture, chosen: &[DocIdDto]) -> EntityScope {
    EntityScope {
        mode,
        current: Some(f.main),
        chosen: chosen.to_vec(),
    }
}

#[test]
fn origin_is_current_closure_or_outside() {
    let f = fixture();
    let all = classes(&f, &scope(ScopeMode::All, &f, &[]));
    let origin = |name: &str| {
        all.iter()
            .find(|(n, _)| n == name)
            .map(|(_, o)| *o)
            .unwrap_or_else(|| panic!("no {name} in {all:?}"))
    };
    assert_eq!(origin("M"), EntityOrigin::Current, "declared in main");
    assert_eq!(origin("lib:L"), EntityOrigin::Closure, "declared in lib");
    assert_eq!(origin("O"), EntityOrigin::Outside, "declared in other");
}

#[test]
fn scope_lists_only_the_documents_asked_for() {
    let f = fixture();
    let names = |mode, chosen: &[DocIdDto]| -> Vec<String> {
        classes(&f, &scope(mode, &f, chosen))
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    };
    assert_eq!(names(ScopeMode::Current, &[]), vec!["M"]);
    assert_eq!(names(ScopeMode::Closure, &[]), vec!["M", "lib:L"]);
    assert_eq!(names(ScopeMode::Chosen, &[f.other]), vec!["O"]);
    assert_eq!(
        names(ScopeMode::All, &[]),
        vec!["M", "O", "lib:L"],
        "no scope lists everything"
    );
}

fn declarations(f: &Fixture, iri: &str) -> usize {
    let view = f.core.view_entity(iri).unwrap_or_else(|e| panic!("{e}"));
    view.sections
        .iter()
        .filter(|s| s.id == "declarations")
        .flat_map(|s| &s.groups)
        .map(|g| g.rows.len())
        .sum()
}

#[test]
fn declare_entity_in_another_ontology_and_undo() {
    let f = fixture();
    let iri = "http://e/lib#L";
    assert_eq!(declarations(&f, iri), 1);
    let revision = f
        .core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .revision;
    f.core
        .declare_entity(iri, f.main.into(), revision)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(declarations(&f, iri), 2, "main declares it too");
    let revision = f
        .core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .revision;
    assert!(
        f.core.declare_entity(iri, f.main.into(), revision).is_err(),
        "a second time is refused"
    );
    f.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(declarations(&f, iri), 1);
}

#[test]
fn lock_quick_fix_copies_web_ontology_into_project_and_undoes() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let root = api::absolute_path(&root).unwrap_or_else(|e| panic!("{e}"));
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        project.join("main.ttl"),
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/main> a owl:Ontology ; owl:imports <http://e/lib> .\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let lib = "@prefix owl: <http://www.w3.org/2002/07/owl#> . <http://e/lib> a owl:Ontology . <http://e/lib#C> a owl:Class .";
    let cache = root.join("cache");
    resolver::Cache::new(cache.clone())
        .store(
            &resolver::Response {
                requested: "http://e/lib",
                iri: "http://e/lib",
                bytes: lib.into(),
                content_type: Some("text/turtle".into()),
                ..resolver::Response::default()
            },
            std::time::SystemTime::now(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    // Undo deletes the copy into a trash: a folder of the test, not the system's.
    let core = Core::with(api::CoreOptions {
        trash: Some(std::sync::Arc::new(api::trash::FolderTrash::new(
            root.join("trash"),
        ))),
        ..api::CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(cache),
        ..OpenOptions::default()
    };
    core.open_project(&project, &options)
        .unwrap_or_else(|e| panic!("{e}"));
    let web = core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents
        .into_iter()
        .find(|d| matches!(d.origin, api::Origin::Web { .. }))
        .unwrap_or_else(|| panic!("no web document"));
    assert!(
        core.make_local_copy(web.id).is_ok(),
        "the web ontology is copied"
    );
    let copies: Vec<_> = fs::read_dir(project.join("imports"))
        .unwrap_or_else(|e| panic!("{e}"))
        .filter_map(Result::ok)
        .collect();
    assert_eq!(copies.len(), 1, "one copy in imports/");
    let catalog =
        fs::read_to_string(project.join("catalog-v001.xml")).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        catalog.contains("http://e/lib"),
        "the IRI is mapped: {catalog}"
    );
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!copies[0].path().exists());
}

#[test]
fn a_local_copy_holds_the_version_the_cache_holds_now() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let root = api::absolute_path(&root).unwrap_or_else(|e| panic!("{e}"));
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        project.join("main.ttl"),
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/main> a owl:Ontology ; owl:imports <http://e/lib> .\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let cache = root.join("cache");
    let store = |body: &str, media: &str| {
        resolver::Cache::new(cache.clone())
            .store(
                &resolver::Response {
                    requested: "http://e/lib",
                    iri: "http://e/lib",
                    bytes: body.into(),
                    content_type: Some(media.into()),
                    ..resolver::Response::default()
                },
                std::time::SystemTime::now(),
            )
            .unwrap_or_else(|e| panic!("{e}"));
    };
    store(
        "<http://e/lib> a <http://www.w3.org/2002/07/owl#Ontology> .",
        "text/turtle",
    );
    let core = Core::with(api::CoreOptions::default()).unwrap_or_else(|e| panic!("core: {e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(cache.clone()),
        ..OpenOptions::default()
    };
    core.open_project(&project, &options)
        .unwrap_or_else(|e| panic!("{e}"));
    let web = core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents
        .into_iter()
        .find(|d| matches!(d.origin, api::Origin::Web { .. }))
        .unwrap_or_else(|| panic!("no web document"));
    // Another program fetches the ontology in another format: the file it was loaded from is gone.
    let next = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/>"#;
    store(next, "application/rdf+xml");
    core.make_local_copy(web.id)
        .unwrap_or_else(|e| panic!("copies: {e}"));
    let copy = project.join("imports/lib.owl");
    assert_eq!(fs::read_to_string(copy).unwrap_or_default(), next);
}
