//! Reloaded model/source publication, dirty-document protection, undo invalidation
//! and watcher events for changed files.

mod common;

use common::Folder;
use std::fs;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use api::dto::{CommandDto, RevisionDto, TransactionDto};
use api::source::{InputDto, TextEditDto};
use api::{
    ApiError, CloseOptions, Core, DocId, Event, Layer, ModelChanged, OpenOptions, ProjectInfo,
    ReloadOptions, SettingValueDto, options,
};
use camino::{Utf8Path, Utf8PathBuf};
use model::ReadOnlyReason;

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

const A_TTL: &str = "@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/a> a owl:Ontology ;
    owl:imports <http://example.org/b> .

:A a owl:Class .

:B a owl:Class ;
    rdfs:subClassOf :A .
";

const B_TTL: &str = "@prefix : <http://example.org/b#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/b> a owl:Ontology .

:C a owl:Class .
";

const C_OWL: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns="http://example.org/c#"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <owl:Ontology rdf:about="http://example.org/c"/>
    <owl:Class rdf:about="http://example.org/c#X"/>
</rdf:RDF>
"#;

impl Folder {
    fn write(&self, name: &str, text: &str) -> Utf8PathBuf {
        let path = self.path.join(name);
        fs::write(&path, text).unwrap_or_else(|e| panic!("{name}: {e}"));
        path
    }
}

fn project(files: &[(&str, &str)]) -> Folder {
    let folder = common::folder();
    for (name, text) in files {
        folder.write(name, text);
    }
    folder
}

fn open_options(folder: &Utf8Path, watch: bool) -> OpenOptions {
    OpenOptions {
        offline: true,
        cache: Some(folder.join(".cache")),
        timeout: Some(Duration::from_secs(10)),
        watch,
        ..OpenOptions::default()
    }
}

fn core() -> Core {
    Core::new().unwrap_or_else(|e| panic!("core: {e}"))
}

fn open(core: &Core, folder: &Folder, watch: bool) -> ProjectInfo {
    let info = core
        .open_project(&folder.path, &open_options(&folder.path, watch))
        .unwrap_or_else(|e| panic!("{}: {e}", folder.path));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    info
}

fn doc(info: &ProjectInfo, file: &str) -> DocId {
    info.documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded"))
}

fn model_events(events: &Receiver<Event>) -> Vec<ModelChanged> {
    events
        .try_iter()
        .filter_map(|event| match event {
            Event::ModelChanged(changed) => Some(changed),
            _ => None,
        })
        .collect()
}

/// The events labelled „External Change“ so far.
fn external(events: &Receiver<Event>) -> Vec<ModelChanged> {
    model_events(events)
        .into_iter()
        .filter(|e| e.label.english() == "External Change")
        .collect()
}

fn reload(core: &Core, paths: &[&Utf8Path]) {
    let paths: Vec<Utf8PathBuf> = paths.iter().map(|p| (*p).to_owned()).collect();
    core.reload(&paths, &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("reload: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
}

fn text(core: &Core, doc: DocId) -> String {
    core.view_source(doc).unwrap_or_else(|e| panic!("{e}")).text
}

fn components(core: &Core, doc: DocId) -> usize {
    core.view_document(doc)
        .unwrap_or_else(|e| panic!("{e}"))
        .components
}

fn latest(core: &Core) -> RevisionDto {
    core.snapshots().latest().revision().into()
}

/// Sets a prefix in `doc`: a change that is not saved.
fn change(core: &Core, doc: DocId) {
    let tx = TransactionDto {
        label: api::foreign("Set prefix"),
        commands: vec![CommandDto::SetPrefix {
            doc: doc.into(),
            prefix: "ex".to_owned(),
            namespace: "http://example.org/ex#".to_owned(),
        }],
        expected: latest(core),
    };
    core.execute(tx).unwrap_or_else(|e| panic!("{e}"));
}

fn with_d(text: &str) -> String {
    format!("{text}\n:D a owl:Class .\n")
}

#[test]
fn external_edit_of_turtle_file_updates_model_and_source_text() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let a = doc(&info, "a.ttl");
    let before = components(&core, a);
    let events = core.subscribe();
    let path = folder.write("a.ttl", &with_d(A_TTL));
    reload(&core, &[&path]);
    assert_eq!(components(&core, a), before + 1);
    assert_eq!(text(&core, a), with_d(A_TTL), "the new text is mapped");
    let external = external(&events);
    let [event] = &external[..] else {
        panic!("{external:?}")
    };
    assert_eq!(event.changed_docs, vec![a.into()]);
    assert_eq!(event.axioms.added.len(), 1);
    assert!(event.axioms.removed.is_empty() && event.axioms.replaced.is_empty());
    assert!(event.texts.contains(&a.into()));
    assert!(
        !core
            .view_document(a)
            .unwrap_or_else(|e| panic!("{e}"))
            .doc
            .dirty
    );
}

#[test]
fn external_edit_of_rdf_xml_file() {
    let folder = project(&[("c.owl", C_OWL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let c = doc(&info, "c.owl");
    let changed = C_OWL.replace(
        "</rdf:RDF>",
        "    <owl:Class rdf:about=\"http://example.org/c#Y\"/>\n</rdf:RDF>",
    );
    let path = folder.write("c.owl", &changed);
    reload(&core, &[&path]);
    assert_eq!(text(&core, c), changed);
    assert_eq!(components(&core, c), 3);
}

/// `c.owl` as OWL/XML: the same name, another format.
const C_OWX: &str = r#"<?xml version="1.0"?>
<Ontology xmlns="http://www.w3.org/2002/07/owl#" ontologyIRI="http://example.org/c">
    <Declaration><Class IRI="http://example.org/c#X"/></Declaration>
</Ontology>
"#;

fn format_of(core: &Core, doc: DocId) -> String {
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    info.documents
        .iter()
        .find(|d| d.id == doc)
        .unwrap_or_else(|| panic!("{doc:?} is open"))
        .format
        .clone()
}

#[test]
fn document_info_names_the_read_format() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL), ("c.owl", C_OWX)]);
    let core = core();
    let info = open(&core, &folder, false);
    assert_eq!(format_of(&core, doc(&info, "a.ttl")), "Turtle");
    let c = doc(&info, "c.owl");
    assert_eq!(
        format_of(&core, c),
        "OWL/XML",
        "the content decides, not the extension"
    );
}

#[test]
fn document_info_follows_a_format_change() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL), ("c.owl", C_OWL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let c = doc(&info, "c.owl");
    assert_eq!(format_of(&core, c), "RDF/XML");
    core.execute(TransactionDto {
        label: api::foreign("Set Current Ontology"),
        commands: vec![CommandDto::SetCurrentOntology {
            doc: Some(c.into()),
        }],
        expected: latest(&core),
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let path = folder.write("c.owl", C_OWX);
    reload(&core, &[&path]);
    // Another format makes it another document, which takes the place of the old one.
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    let new = doc(&info, "c.owl");
    assert_ne!(new, c);
    assert_eq!(format_of(&core, new), "OWL/XML");
    assert_eq!(info.current.map(DocId::from), Some(new));
}

#[test]
fn git_like_bundle_is_one_transaction() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    let revision = core.snapshots().latest().revision();
    let events = core.subscribe();
    let pa = folder.write("a.ttl", &with_d(A_TTL));
    let pb = folder.write("b.ttl", &with_d(B_TTL));
    let paths = vec![pa, pb];
    core.reload(&paths, &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let external = external(&events);
    let [event] = &external[..] else {
        panic!("{external:?}")
    };
    assert_eq!(event.changed_docs, vec![a.into(), b.into()]);
    assert_eq!(event.revision().raw(), revision.raw() + 1, "one revision");
}

#[test]
fn new_deleted_and_renamed_files() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL), ("c.owl", C_OWL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let (b, c) = (doc(&info, "b.ttl"), doc(&info, "c.owl"));
    let events = core.subscribe();
    let old = folder.path.join("b.ttl");
    let renamed = folder.path.join("b2.ttl");
    fs::rename(&old, &renamed).unwrap_or_else(|e| panic!("{e}"));
    let gone = folder.path.join("c.owl");
    fs::remove_file(&gone).unwrap_or_else(|e| panic!("{e}"));
    let new = folder.write("n.ttl", B_TTL.replace("/b", "/n").as_str());
    reload(&core, &[&old, &renamed, &gone, &new]);
    let external = external(&events);
    let [event] = &external[..] else {
        panic!("{external:?}")
    };
    assert_eq!(event.documents_moved, vec![b.into()]);
    assert_eq!(event.documents_removed, vec![c.into()]);
    let [added] = event.documents_added[..] else {
        panic!("{:?}", event.documents_added)
    };
    let view = core
        .view_document(added.into())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.doc.path.path(), new);
    assert_eq!(
        core.view_document(b)
            .unwrap_or_else(|e| panic!("{e}"))
            .doc
            .path
            .path(),
        renamed
    );
    assert!(matches!(
        core.view_document(c),
        Err(ApiError::UnknownDocument(_))
    ));
}

#[test]
fn returning_to_the_saved_bytes_clears_the_external_conflict() {
    let folder = project(&[("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    let mine = text(&core, b);
    let events = core.subscribe();
    let path = folder.write("b.ttl", &with_d(B_TTL));
    reload(&core, &[&path]);
    assert_eq!(core.externally_changed(), [b]);
    folder.write("b.ttl", B_TTL);
    reload(&core, &[&path]);
    assert_eq!(text(&core, b), mine);
    assert!(
        core.externally_changed().is_empty(),
        "restored disk bytes must clear the external conflict"
    );
    let told: Vec<(usize, usize)> = events
        .try_iter()
        .filter_map(|e| match e {
            Event::ExternallyChanged(changed) => {
                Some((changed.changed.len(), changed.resolved.len()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(told, vec![(1, 0), (0, 1)]);
    // Changed again: to be decided again.
    let path = folder.write("b.ttl", &with_d(B_TTL));
    reload(&core, &[&path]);
    assert_eq!(core.externally_changed(), [b]);
}

#[test]
fn recreating_the_single_file_restores_it_without_loading_its_siblings() {
    let folder = project(&[("b.ttl", B_TTL), ("a.ttl", A_TTL)]);
    let path = folder.path.join("b.ttl");
    let core = core();
    let info = core
        .open_project(&path, &open_options(&folder.path, false))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(info.documents.len(), 1);
    fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    reload(&core, &[&path]);
    folder.write("b.ttl", &with_d(B_TTL));
    reload(&core, &[&path, &folder.path.join("a.ttl")]);
    let now = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        now.documents.len(),
        1,
        "the single file must return after recreation"
    );
    assert_eq!(text(&core, doc(&now, "b.ttl")), with_d(B_TTL));
}

#[test]
fn dirty_document_is_not_reloaded_but_reported() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let before = components(&core, a);
    let events = core.subscribe();
    let path = folder.write("a.ttl", &with_d(A_TTL));
    let report = core
        .reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.externally_changed, vec![a]);
    assert_eq!(components(&core, a), before, "my changes stay");
    let reported: Vec<_> = events
        .try_iter()
        .filter_map(|e| match e {
            Event::ExternallyChanged(changed) => Some(
                changed
                    .changed
                    .into_iter()
                    .map(|c| c.doc)
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .collect();
    assert_eq!(reported, vec![vec![a.into()]]);
    // Explicitly discard local changes and take the file.
    core.reload_documents(
        &[a],
        &ReloadOptions {
            discard_unsaved: true,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&core, a), with_d(A_TTL));
    let view = core.view_document(a).unwrap_or_else(|e| panic!("{e}"));
    assert!(!view.doc.dirty);
}

#[test]
fn event_lists_only_changed_axioms() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    open(&core, &folder, false);
    let events = core.subscribe();
    // A label comes (an axiom of its own), the superclass changes (removed and added: the diff matches by
    // structure and logical equality only); the other axioms stay and are not listed.
    let changed = A_TTL
        .replace(
            ":A a owl:Class .",
            ":A a owl:Class ;\n    rdfs:label \"A\" .",
        )
        .replace("rdfs:subClassOf :A", "rdfs:subClassOf owl:Thing");
    let path = folder.write("a.ttl", &changed);
    reload(&core, &[&path]);
    let external = external(&events);
    let [event] = &external[..] else {
        panic!("{external:?}")
    };
    // Keys depend on the order of loading; the counts and IRIs do not.
    assert_eq!(event.axioms.added.len(), 2, "{:?}", event.axioms);
    assert_eq!(event.axioms.removed.len(), 1, "{:?}", event.axioms);
    assert!(event.axioms.replaced.is_empty());
    assert!(
        !event.rerender,
        "the UI patches rows instead of loading its views anew"
    );
    let iris = [
        "http://example.org/a#A",
        "http://example.org/a#B",
        "http://www.w3.org/2000/01/rdf-schema#label",
        "http://www.w3.org/2002/07/owl#Thing",
    ];
    assert_eq!(event.changed_iris, iris.map(str::to_owned));
}

/// A file made read-only; writable again when dropped, so that its folder can go.
struct Protected {
    path: Utf8PathBuf,
    before: fs::Permissions,
}

impl Protected {
    fn new(path: &Utf8Path) -> Protected {
        let before = fs::metadata(path)
            .unwrap_or_else(|e| panic!("{e}"))
            .permissions();
        let mut permissions = before.clone();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).unwrap_or_else(|e| panic!("{e}"));
        Protected {
            path: path.to_owned(),
            before,
        }
    }
}

impl Drop for Protected {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, self.before.clone());
    }
}

/// Why `doc` is read-only.
fn reasons(core: &Core, doc: DocId) -> Vec<ReadOnlyReason> {
    core.snapshots()
        .latest()
        .document(doc)
        .unwrap_or_else(|| panic!("{doc:?} is open"))
        .editable()
        .reasons()
        .collect()
}

/// Whether the core takes a change of `doc`.
fn takes_changes(core: &Core, doc: DocId, prefix: &str) -> bool {
    let result = core.execute(TransactionDto {
        label: api::foreign("Set prefix"),
        commands: vec![CommandDto::SetPrefix {
            doc: doc.into(),
            prefix: prefix.to_owned(),
            namespace: format!("http://example.org/{prefix}#"),
        }],
        expected: latest(core),
    });
    match result {
        Ok(_) => true,
        Err(ApiError::Rejected(_)) => false,
        Err(err) => panic!("{err}"),
    }
}

#[test]
fn reload_picks_up_write_protection_without_a_content_change() {
    let folder = project(&[("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    let path = folder.path.join("b.ttl");
    assert_eq!(reasons(&core, b), []);
    let events = core.subscribe();
    let protected = Protected::new(&path);
    reload(&core, &[&path]);
    assert_eq!(
        reasons(&core, b),
        [ReadOnlyReason::WriteProtected],
        "reload missed write protection"
    );
    assert!(!takes_changes(&core, b, "ex"));
    // The same document with the same text; the views and open editors hear of it.
    assert_eq!(text(&core, b), B_TTL);
    let view = core.view_source(b).unwrap_or_else(|e| panic!("{e}"));
    assert!(!view.editable, "{:?}", view.reason);
    let moved: Vec<_> = external(&events)
        .into_iter()
        .flat_map(|event| event.documents_moved)
        .collect();
    assert_eq!(moved, [b.into()]);
    drop(protected);
    reload(&core, &[&path]);
    assert_eq!(reasons(&core, b), []);
    assert_eq!(text(&core, b), B_TTL);
    assert!(takes_changes(&core, b, "ex"));
}

#[test]
fn write_protection_and_the_lock_of_the_settings_change_apart() {
    let folder = project(&[("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    let path = folder.path.join("b.ttl");
    let lock = |files: Option<&str>| {
        let value = files.map(|file| SettingValueDto::List(vec![file.to_owned()]));
        core.set_setting(Layer::Project, options::PROJECT_LOCKED.key(), value)
            .unwrap_or_else(|e| panic!("{e}"));
    };
    lock(Some("b.ttl"));
    assert_eq!(reasons(&core, b), [ReadOnlyReason::LockedBySetting]);
    let protected = Protected::new(&path);
    reload(&core, &[&path]);
    assert_eq!(
        reasons(&core, b),
        [
            ReadOnlyReason::WriteProtected,
            ReadOnlyReason::LockedBySetting
        ]
    );
    // Without the lock the protection still holds, and the other way round.
    lock(None);
    assert_eq!(reasons(&core, b), [ReadOnlyReason::WriteProtected]);
    lock(Some("b.ttl"));
    drop(protected);
    reload(&core, &[&path]);
    assert_eq!(reasons(&core, b), [ReadOnlyReason::LockedBySetting]);
    assert!(!takes_changes(&core, b, "ex"));
    lock(None);
    assert!(takes_changes(&core, b, "ex"));
}

#[test]
fn write_protection_comes_with_changed_content() {
    let folder = project(&[("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    let path = folder.write("b.ttl", &with_d(B_TTL));
    let protected = Protected::new(&path);
    reload(&core, &[&path]);
    assert_eq!(reasons(&core, b), [ReadOnlyReason::WriteProtected]);
    assert_eq!(text(&core, b), with_d(B_TTL));
    drop(protected);
    folder.write("b.ttl", B_TTL);
    reload(&core, &[&path]);
    assert_eq!(reasons(&core, b), []);
    assert_eq!(text(&core, b), B_TTL);
}

#[test]
fn write_protection_leaves_unsaved_changes_and_their_conflict() {
    let folder = project(&[("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    let mine = text(&core, b);
    let path = folder.write("b.ttl", &with_d(B_TTL));
    reload(&core, &[&path]);
    assert_eq!(core.externally_changed(), [b]);
    let decided = core.disk_changes();
    let protected = Protected::new(&path);
    // Something else changed: the protection is seen all the same, and the question stays.
    let other = folder.write("notes.txt", "x");
    reload(&core, &[&other]);
    assert_eq!(reasons(&core, b), [ReadOnlyReason::WriteProtected]);
    assert_eq!(text(&core, b), mine);
    assert_eq!(core.disk_changes(), decided, "the conflict was lost");
    drop(protected);
    reload(&core, &[&path]);
    assert_eq!(reasons(&core, b), []);
    assert_eq!(text(&core, b), mine);
    assert_eq!(core.disk_changes(), decided);
    assert!(takes_changes(&core, b, "other"));
}

#[test]
fn identical_bytes_are_ignored() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    open(&core, &folder, false);
    let revision = latest(&core);
    let events = core.subscribe();
    let path = folder.write("a.ttl", A_TTL);
    reload(&core, &[&path]);
    assert!(model_events(&events).is_empty());
    assert_eq!(latest(&core), revision);
}

#[test]
fn event_names_documents_with_forgotten_undo() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    change(&core, b);
    // Saved by another program: b is dirty, so it stays; a has no unsaved changes but an undo step goes.
    change(&core, a);
    core.reload_documents(
        &[a],
        &ReloadOptions {
            discard_unsaved: true,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let undo = core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(undo.undo_len, 1, "the step on b stays");
    let events = core.subscribe();
    let path = folder.write("b.ttl", &with_d(B_TTL));
    let paths = vec![path];
    core.reload(
        &paths,
        &ReloadOptions {
            discard_unsaved: true,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let external = external(&events);
    let [event] = &external[..] else {
        panic!("{external:?}")
    };
    assert_eq!(event.undo_forgotten, vec![b.into()]);
    let undo = core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(undo.undo_len, 0);
}

#[test]
fn reload_after_close_is_dropped() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    open(&core, &folder, false);
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let path = folder.write("a.ttl", &with_d(A_TTL));
    assert!(matches!(
        core.reload(&[path], &ReloadOptions::default()),
        Err(ApiError::NoProject)
    ));
}

#[test]
fn mapping_from_open_superseded_by_reload() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let hold = core.hold_source_mapping();
    let info = core
        .open_project(&folder.path, &open_options(&folder.path, false))
        .unwrap_or_else(|e| panic!("{e}"));
    let a = doc(&info, "a.ttl");
    let path = folder.write("a.ttl", &with_d(A_TTL));
    let paths = vec![path];
    core.reload(&paths, &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&core, a), with_d(A_TTL), "the text of the new file");
}

/// Waits up to [`GUARD`] for an event labelled „External Change“.
fn wait_external(events: &Receiver<Event>) -> ModelChanged {
    let end = Instant::now() + GUARD;
    loop {
        let left = end
            .checked_duration_since(Instant::now())
            .unwrap_or_else(|| panic!("no external change"));
        match events.recv_timeout(left) {
            Ok(Event::ModelChanged(changed)) if changed.label.english() == "External Change" => {
                return changed;
            }
            Ok(_) => {}
            Err(err) => panic!("no external change: {err}"),
        }
    }
}

#[test]
fn watcher_reloads_changed_file() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let a = doc(&info, "a.ttl");
    let events = core.subscribe();
    folder.write("a.ttl", &with_d(A_TTL));
    let event = wait_external(&events);
    assert_eq!(event.changed_docs, vec![a.into()]);
}

#[test]
fn watcher_ignores_identical_bytes() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    open(&core, &folder, true);
    let events = core.subscribe();
    folder.write("a.ttl", A_TTL);
    // Then a real change, so the watcher has surely seen the first write.
    folder.write("b.ttl", &with_d(B_TTL));
    let event = wait_external(&events);
    assert_eq!(event.changed_docs.len(), 1, "only b changed");
    thread::sleep(Duration::from_millis(500));
    assert!(external(&events).is_empty());
}

/// The figure of the ontology view `name` of `doc`.
fn metric(core: &Core, doc: DocId, name: &str) -> usize {
    core.view_ontology(doc)
        .unwrap_or_else(|e| panic!("{e}"))
        .header
        .metrics
        .iter()
        .find(|m| m.name.english() == name)
        .map(|m| m.value)
        .unwrap_or_else(|| panic!("no figure {name}"))
}

/// After reloading a file and after merging its new content with unsaved changes,
/// the figures, the order of the general class axioms and the usages of the prefixes are those of the new content.
#[test]
fn rebuilt_after_reload_and_diff() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let a = doc(&info, "a.ttl");
    assert_eq!(metric(&core, a, "Classes"), 2);
    let gca = "\n[ a owl:Class ; owl:intersectionOf ( :A :B ) ] rdfs:subClassOf :A .\n";
    let path = folder.write("a.ttl", &format!("{}{gca}", with_d(A_TTL)));
    reload(&core, &[&path]);
    assert_eq!(metric(&core, a, "Classes"), 3, "reloaded");
    let view = core.view_ontology(a).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.general_class_axiom_ids.len(), 1, "reloaded");
    let usages = |view: &api::view::OntologyView| {
        view.prefixes
            .iter()
            .find(|p| p.name.is_empty())
            .map(|p| p.usages)
            .unwrap_or_else(|| panic!("default prefix"))
    };
    assert_eq!(usages(&view), 3, ":A :B :D");

    // Unsaved changes and a new file on disk: merged as a diff.
    change(&core, a);
    let path = folder.write("a.ttl", &format!("{}\n:E a owl:Class .\n", with_d(A_TTL)));
    reload(&core, &[&path]);
    assert_eq!(core.externally_changed(), vec![a]);
    core.merge_external(&[a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let view = core.view_ontology(a).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(metric(&core, a, "Classes"), 4, "merged");
    assert!(view.general_class_axiom_ids.is_empty(), "merged");
    assert_eq!(usages(&view), 4, ":A :B :D :E");
}

#[test]
fn an_external_file_moved_into_the_project_becomes_editable() {
    let outside = common::folder();
    let ext = outside.write("b.ttl", B_TTL);
    let iri = resolver::file_iri(&ext);
    let folder = project(&[(
        "a.ttl",
        &A_TTL.replace("<http://example.org/b>", &format!("<{iri}>")),
    )]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    let read_only = |core: &Core| {
        core.snapshots()
            .latest()
            .document(b)
            .map(|d| d.check_editable().is_err())
    };
    assert_eq!(read_only(&core), Some(true));
    let moved = folder.path.join("b.ttl");
    fs::rename(&ext, &moved).unwrap_or_else(|e| panic!("{e}"));
    reload(&core, &[&ext, &moved]);
    assert_eq!(read_only(&core), Some(false));
    let now = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    let entry = now
        .documents
        .iter()
        .find(|d| d.id == b)
        .unwrap_or_else(|| panic!("b is gone: {:?}", now.documents));
    assert_eq!(entry.path.path(), moved);
    assert_eq!(entry.origin, api::Origin::Project);
}

/// A file outside the project is read-only: nothing to save, but closing loses it.
#[test]
fn a_read_only_ontology_whose_file_is_gone_is_lost_on_closing() {
    let outside = common::folder();
    let ext = outside.write("b.ttl", B_TTL);
    let iri = resolver::file_iri(&ext);
    let folder = project(&[(
        "a.ttl",
        &A_TTL.replace("<http://example.org/b>", &format!("<{iri}>")),
    )]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    assert!(core.lost_documents().is_empty());
    delete(&ext);
    reload(&core, &[&ext]);
    assert!(is_loaded(&core, b));
    assert_eq!(core.lost_documents(), vec![b]);
    assert!(core.unsaved_documents().is_empty());
    assert!(core.gone_documents().is_empty());
}

fn followed(events: &Receiver<Event>) -> Vec<api::EntriesFollowed> {
    events
        .try_iter()
        .filter_map(|event| match event {
            Event::EntriesFollowed(followed) => Some(followed),
            _ => None,
        })
        .collect()
}

#[test]
fn reload_before_open_registers_its_mapping_keeps_the_new_source() {
    let folder = project(&[("b.ttl", B_TTL)]);
    let core = core();
    let mapping = core.hold_source_mapping();
    let published = tasks::pause::hold("load.published");
    let opening = {
        let core = core.clone();
        let root = folder.path.clone();
        thread::spawn(move || core.open_project(&root, &open_options(&root, false)))
    };
    assert!(published.reached(GUARD));
    let path = folder.write("b.ttl", &with_d(B_TTL));
    core.reload(&[path], &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    published.release();
    let info = opening
        .join()
        .unwrap_or_else(|_| panic!("opening panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    drop(mapping);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        text(&core, doc(&info, "b.ttl")),
        with_d(B_TTL),
        "the later reload must own the source text"
    );
}

#[test]
fn editing_during_a_format_change_keeps_one_document_at_the_path() {
    let folder = project(&[("c.owl", C_OWL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let id = doc(&info, "c.owl");
    let path = folder.write("c.owl", C_OWX);
    let hold = tasks::pause::hold("reload.started");
    let loading = {
        let core = core.clone();
        thread::spawn(move || core.reload(&[path], &ReloadOptions::default()))
    };
    assert!(hold.reached(GUARD));
    change(&core, id);
    hold.release();
    let report = loading
        .join()
        .unwrap_or_else(|_| panic!("reload panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.externally_changed, [id]);
    let now = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        now.documents.len(),
        1,
        "a kept document must not gain a duplicate path"
    );
    assert_eq!(doc(&now, "c.owl"), id);
}

#[test]
fn a_move_token_cannot_undo_settings_in_the_next_project() {
    let core = core();
    let move_file = |folder: &Folder| {
        fs::create_dir_all(folder.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        folder.write(
            ".noesis/settings.toml",
            "[[language.target]]\nfile = \"b.ttl\"\nontology = \"EL\"\n",
        );
        open(&core, folder, false);
        let events = core.subscribe();
        let old = folder.path.join("b.ttl");
        let new = folder.path.join("moved.ttl");
        fs::rename(&old, &new).unwrap_or_else(|e| panic!("{e}"));
        reload(&core, &[&old, &new]);
        followed(&events)
            .first()
            .and_then(|event| event.token)
            .unwrap_or_else(|| panic!("missing undo token"))
    };
    let first = project(&[("b.ttl", B_TTL)]);
    let second = project(&[("b.ttl", B_TTL)]);
    let stale = move_file(&first);
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let current = move_file(&second);
    let settings = second.path.join(".noesis/settings.toml");
    let before = fs::read(&settings).unwrap_or_else(|e| panic!("{e}"));
    let rejected = core.undo_followed(stale).is_err();
    let after = fs::read(&settings).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        rejected && before == after,
        "a previous project must not undo the current move: {stale}, {current}, rejected={rejected}, changed={}",
        before != after
    );
    core.undo_followed(current)
        .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn the_last_report_of_followed_entries_waits_for_a_window_that_missed_it() {
    let core = core();
    let folder = project(&[("b.ttl", B_TTL), ("c.ttl", A_TTL)]);
    fs::create_dir_all(folder.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    let settings = folder.write(
        ".noesis/settings.toml",
        "[[language.target]]\nfile = \"b.ttl\"\nontology = \"EL\"\n",
    );
    open(&core, &folder, false);
    assert_eq!(core.followed(), None);
    let moved = |name: &str, to: &str| {
        let (old, new) = (folder.path.join(name), folder.path.join(to));
        fs::rename(&old, &new).unwrap_or_else(|e| panic!("{e}"));
        reload(&core, &[&old, &new]);
        core.followed().unwrap_or_else(|| panic!("a report"))
    };
    let written = moved("b.ttl", "moved.ttl");
    assert_eq!(
        (written.token, written.error.map(|m| m.english()).as_deref()),
        (Some(written.id), None)
    );
    core.undo_followed(written.id)
        .unwrap_or_else(|e| panic!("{e}"));
    // Taken back: nothing is left to report.
    assert_eq!(core.followed(), None);
    assert!(core.undo_followed(written.id).is_err());
    // Settings that cannot be read: the report says why, and nothing takes it back.
    fs::write(
        &settings,
        "[[language.target]]\nfile = \"c.ttl\"\nontology = \n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let failed = moved("c.ttl", "d.ttl");
    assert_ne!(failed.id, written.id);
    assert_eq!(failed.token, None);
    assert!(failed.error.is_some());
}

#[test]
fn entries_follow_a_moved_file() {
    let folder = project(&[("b.ttl", B_TTL)]);
    fs::create_dir_all(folder.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::create_dir_all(folder.path.join("sub")).unwrap_or_else(|e| panic!("{e}"));
    let settings = folder.path.join(".noesis/settings.toml");
    let suppressions = folder.path.join(".noesis/suppressions.toml");
    let read = |path: &Utf8Path| fs::read_to_string(path).unwrap_or_default();
    fs::write(
        &settings,
        "[[language.target]]\nfile = \"b.ttl\"\nontology = \"EL\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &suppressions,
        "[[suppress]]\nrule = \"prefix.unused\"\nfile = \"b.ttl\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let core = core();
    open(&core, &folder, false);
    let events = core.subscribe();

    // Moved from outside: language target and suppression name the new place, with a token to take it back.
    let (old, new) = (folder.path.join("b.ttl"), folder.path.join("sub/b.ttl"));
    fs::rename(&old, &new).unwrap_or_else(|e| panic!("{e}"));
    reload(&core, &[&old, &new]);
    let [event] = &followed(&events)[..] else {
        panic!("one event")
    };
    assert_eq!(event.error, None);
    let texts: Vec<(&str, &str)> = event
        .moves
        .iter()
        .map(|m| (m.from.text(), m.to.text()))
        .collect();
    assert_eq!(texts, [("b.ttl", "sub/b.ttl")]);
    assert_eq!(event.moves[0].to.path(), new);
    assert!(read(&settings).contains("file = \"sub/b.ttl\""));
    assert!(read(&suppressions).contains("file = \"sub/b.ttl\""));
    let token = event.token.unwrap_or_else(|| panic!("a token"));
    core.undo_followed(token).unwrap_or_else(|e| panic!("{e}"));
    assert!(read(&settings).contains("file = \"b.ttl\""));
    assert!(read(&suppressions).contains("file = \"b.ttl\""));
    assert!(core.undo_followed(token).is_err(), "taken back once");

    // Moved again, the entries naming where it is: settings changed in between are not overwritten by taking it
    // back.
    fs::write(
        &settings,
        read(&settings).replace("\"b.ttl\"", "\"sub/b.ttl\""),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let newer = folder.path.join("c.ttl");
    fs::rename(&new, &newer).unwrap_or_else(|e| panic!("{e}"));
    reload(&core, &[&new, &newer]);
    let [event] = &followed(&events)[..] else {
        panic!("one event")
    };
    let followed_text = read(&settings);
    let mine = format!("{followed_text}# mine\n");
    fs::write(&settings, &mine).unwrap_or_else(|e| panic!("{e}"));
    let token = event.token.unwrap_or_else(|| panic!("a token"));
    assert!(matches!(
        core.undo_followed(token),
        Err(ApiError::Conflict(_))
    ));
    assert_eq!(read(&settings), mine);
    // Once the file is as the step left it, taking it back works.
    fs::write(&settings, &followed_text).unwrap_or_else(|e| panic!("{e}"));
    core.undo_followed(token).unwrap_or_else(|e| panic!("{e}"));
    assert!(read(&settings).contains("file = \"sub/b.ttl\""));
    // The checkout below starts from entries that name where the file is.
    fs::write(&settings, &followed_text).unwrap_or_else(|e| panic!("{e}"));

    // A checkout that brings settings naming the new place along: nothing is written.
    let last = folder.path.join("d.ttl");
    fs::rename(&newer, &last).unwrap_or_else(|e| panic!("{e}"));
    let checked_out = read(&settings).replace("c.ttl", "d.ttl");
    fs::write(&settings, &checked_out).unwrap_or_else(|e| panic!("{e}"));
    fs::write(&suppressions, read(&suppressions).replace("c.ttl", "d.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    reload(&core, &[&newer, &last, &settings, &suppressions]);
    assert!(followed(&events).is_empty());
    assert_eq!(read(&settings), checked_out);
}

/// After a reload the imports lead where the new texts say: the import view and the language closure follow.
#[test]
fn import_graph_follows_reload() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL), ("c.owl", C_OWL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let a = doc(&info, "a.ttl");
    let resolved = |core: &Core| -> Vec<(String, Option<DocId>)> {
        core.view_ontology(a)
            .unwrap_or_else(|e| panic!("{e}"))
            .imports
            .iter()
            .map(|i| (i.iri.clone(), i.resolved.map(DocId::from)))
            .collect()
    };
    assert_eq!(
        resolved(&core),
        [("http://example.org/b".to_owned(), Some(doc(&info, "b.ttl")))]
    );
    let path = folder.write(
        "a.ttl",
        &A_TTL.replace("<http://example.org/b>", "<http://example.org/c>"),
    );
    reload(&core, &[&path]);
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        resolved(&core),
        [("http://example.org/c".to_owned(), Some(doc(&info, "c.owl")))]
    );
}

#[test]
fn shown_paths_follow_the_folder_of_the_project_now_open() {
    let folder = common::folder();
    fs::create_dir(folder.path.join("sub")).unwrap_or_else(|e| panic!("{e}"));
    folder.write("sub/a.ttl", A_TTL);
    let core = core();
    let relative = |core: &Core| {
        let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
        let doc = doc(&info, "a.ttl");
        let view = core.view_document(doc).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            info.documents.iter().find(|d| d.id == doc).map(|d| &d.path),
            Some(&view.doc.path)
        );
        view.doc.path.relative().map(str::to_owned)
    };
    open(&core, &folder, false);
    assert_eq!(relative(&core).as_deref(), Some("sub/a.ttl"));
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let sub = folder.path.join("sub");
    core.open_project(&sub, &open_options(&sub, false))
        .unwrap_or_else(|e| panic!("{sub}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(relative(&core).as_deref(), Some("a.ttl"));
}

#[test]
fn a_reload_whose_project_closes_meanwhile_ends_its_task_as_cancelled() {
    let folder = project(&[("b.ttl", B_TTL)]);
    let core = core();
    open(&core, &folder, false);
    let events = core.subscribe();
    let path = folder.write("b.ttl", &with_d(B_TTL));
    let hold = tasks::pause::hold("reload.started");
    let loading = {
        let core = core.clone();
        thread::spawn(move || core.reload(&[path], &ReloadOptions::default()))
    };
    assert!(hold.reached(GUARD));
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    hold.release();
    let result = loading.join().unwrap_or_else(|_| panic!("reload panicked"));
    assert!(matches!(result, Err(ApiError::NoProject)), "{result:?}");
    assert!(core.wait_for_task_events());
    let mut events = events.try_iter();
    let group = events
        .find_map(|event| match event {
            Event::TaskProgress(api::dto::TaskEventDto::Queued { status })
                if status.parent.is_none() && status.title.english().starts_with("Reload ") =>
            {
                Some(status.id)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing reload group"));
    let end = events
        .find_map(|event| match event {
            Event::TaskProgress(api::dto::TaskEventDto::Finished { id, end }) if id == group => {
                Some(end)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing reload group end"));
    assert!(
        matches!(end, api::dto::TaskEndDto::Cancelled),
        "the reload stopped with its project: {end:?}"
    );
}

/// Says which documents tabs show, as the app does.
fn show(core: &Core, docs: &[DocId]) {
    core.show_documents(|| docs.iter().copied().collect())
        .unwrap_or_else(|e| panic!("show: {e}"));
}

fn delete(path: &Utf8Path) {
    fs::remove_file(path).unwrap_or_else(|e| panic!("{path}: {e}"));
}

/// Whether the file of `doc` is gone and whether it counts as unsaved, as its tab shows it.
fn marks(core: &Core, doc: DocId) -> (bool, bool) {
    let view = core.view_document(doc).unwrap_or_else(|e| panic!("{e}"));
    (view.doc.gone, view.doc.dirty)
}

fn is_loaded(core: &Core, doc: DocId) -> bool {
    core.project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents
        .iter()
        .any(|d| d.id == doc)
}

fn save(core: &Core, doc: DocId) -> api::SaveReport {
    core.save(&[doc], &api::SaveRequest::default())
        .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn an_ontology_deleted_elsewhere_stays_while_a_tab_shows_it() {
    let files: Vec<(String, String)> = (0..20)
        .map(|i| {
            let text = B_TTL.replace("example.org/b", &format!("example.org/n{i}"));
            (format!("n{i}.ttl"), text)
        })
        .collect();
    let named: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let folder = project(&named);
    let core = core();
    let info = open(&core, &folder, false);
    let (shown, other) = (doc(&info, "n3.ttl"), doc(&info, "n4.ttl"));
    show(&core, &[shown, other]);
    let events = core.subscribe();
    // A checkout takes all files but one away at once.
    let gone: Vec<Utf8PathBuf> = files[1..]
        .iter()
        .map(|(name, _)| folder.path.join(name))
        .collect();
    for path in &gone {
        delete(path);
    }
    reload(&core, &gone.iter().map(|p| p.as_path()).collect::<Vec<_>>());
    let told = external(&events);
    let [event] = &told[..] else {
        panic!("{told:?}")
    };
    assert_eq!(event.documents_removed.len(), 17);
    assert_eq!(event.documents_moved, vec![shown.into(), other.into()]);
    assert_eq!(marks(&core, shown), (true, true));
    assert_eq!(core.unsaved_documents(), vec![shown, other]);
    assert!(
        core.externally_changed().is_empty(),
        "nothing of the user's is at stake: no question"
    );
    // The project does not close over it.
    assert!(matches!(
        core.close_project(&CloseOptions::default()),
        Err(ApiError::UnsavedChanges { .. })
    ));
    // Its last tab closed; the other one still shows.
    show(&core, &[other]);
    assert!(!is_loaded(&core, shown) && is_loaded(&core, other));
    assert_eq!(core.unsaved_documents(), vec![other]);
}

#[test]
fn a_deleted_ontology_made_again_is_as_on_disk() {
    let folder = project(&[("b.ttl", B_TTL), ("c.owl", C_OWL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let (b, c) = (doc(&info, "b.ttl"), doc(&info, "c.owl"));
    show(&core, &[b, c]);
    let paths = [folder.path.join("b.ttl"), folder.path.join("c.owl")];
    paths.iter().for_each(|path| delete(path));
    reload(&core, &[&paths[0], &paths[1]]);
    assert_eq!(
        (marks(&core, b), marks(&core, c)),
        ((true, true), (true, true))
    );
    // One comes back as it was, the other with another content.
    folder.write("b.ttl", B_TTL);
    let changed = C_OWL.replace("c#X", "c#Y");
    folder.write("c.owl", &changed);
    reload(&core, &[&paths[0], &paths[1]]);
    assert_eq!(
        (marks(&core, b), marks(&core, c)),
        ((false, false), (false, false))
    );
    assert_eq!(text(&core, c), changed);
    assert!(core.externally_changed().is_empty());
    // Changed now, it is asked about like any other file, not taken for one to create.
    change(&core, b);
    delete(&paths[0]);
    reload(&core, &[&paths[0]]);
    assert_eq!(core.externally_changed(), vec![b]);
}

#[test]
fn imports_lead_to_an_open_ontology_whose_file_is_gone() {
    let outside = common::folder();
    let ext = outside.write("x.owl", C_OWL);
    let importer = |iri: &str| {
        A_TTL
            .replace("example.org/a", "example.org/i")
            .replace("http://example.org/b", iri)
    };
    let folder = project(&[
        ("a.ttl", A_TTL),
        ("b.ttl", B_TTL),
        ("i.ttl", &importer("http://example.org/c")),
        (
            "catalog-v001.xml",
            &format!(
                "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://example.org/c\" uri=\"{}\"/></catalog>",
                resolver::file_iri(&ext)
            ),
        ),
    ]);
    let core = core();
    let info = open(&core, &folder, false);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    let (i, x) = (doc(&info, "i.ttl"), doc(&info, "x.owl"));
    let resolved = |of: DocId| {
        core.view_ontology(of)
            .unwrap_or_else(|e| panic!("{e}"))
            .imports
            .iter()
            .map(|import| import.resolved.map(DocId::from))
            .collect::<Vec<_>>()
    };
    show(&core, &[b, x]);
    let path = folder.path.join("b.ttl");
    delete(&path);
    delete(&ext);
    reload(&core, &[&path, &ext]);
    assert_eq!((resolved(a), resolved(i)), (vec![Some(b)], vec![Some(x)]));
    // It cannot be saved, so nothing of it is unsaved.
    assert_eq!(marks(&core, x), (true, false));
    assert_eq!(core.unsaved_documents(), vec![b]);
    // Imports alone do not keep them.
    show(&core, &[]);
    assert!(!is_loaded(&core, b) && !is_loaded(&core, x));
    assert_eq!((resolved(a), resolved(i)), (vec![None], vec![None]));
}

#[test]
fn an_open_ontology_renamed_in_two_steps_is_moved() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    let path = folder.path.join("b.ttl");
    delete(&path);
    reload(&core, &[&path]);
    assert_eq!(marks(&core, b), (true, true));
    // The other half of the renaming comes in a later bundle.
    let renamed = folder.write("b2.ttl", B_TTL);
    reload(&core, &[&renamed]);
    let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.doc.path.path(), renamed);
    assert_eq!(marks(&core, b), (false, false));
}

#[test]
fn only_a_save_asked_for_creates_a_deleted_ontology_again() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    let path = folder.path.join("b.ttl");
    delete(&path);
    reload(&core, &[&path]);
    let saved_by_itself = |rounds: u64| {
        core.focus_lost();
        let end = Instant::now() + GUARD;
        while core.auto_save_rounds() < rounds {
            assert!(Instant::now() < end, "never saved by itself");
            thread::sleep(Duration::from_millis(5));
        }
        path.exists()
    };
    assert!(!saved_by_itself(1), "unchanged");
    // What is typed into it is the user's, and still no question comes for a deletion the tab shows.
    change(&core, b);
    reload(&core, &[&path]);
    assert!(core.externally_changed().is_empty());
    assert!(!saved_by_itself(2), "changed");
    // Taken back, the file is still gone.
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(marks(&core, b), (true, true));
    let report = save(&core, b);
    assert_eq!(report.saved, vec![b.into()], "{:?}", report.failed);
    assert_eq!(fs::read_to_string(&path).ok().as_deref(), Some(B_TTL));
    assert_eq!(marks(&core, b), (false, false));
}

#[test]
fn a_deleted_ontology_with_changes_is_not_created_by_itself_after_keep_mine() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    change(&core, b);
    let path = folder.path.join("b.ttl");
    delete(&path);
    reload(&core, &[&path]);
    assert_eq!(marks(&core, b), (true, true));
    core.keep_mine(&core.disk_changes())
        .unwrap_or_else(|e| panic!("{e}"));
    core.focus_lost();
    let end = Instant::now() + GUARD;
    while core.auto_save_rounds() < 1 {
        assert!(Instant::now() < end, "never saved by itself");
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!path.exists());
    assert_eq!(save(&core, b).saved, vec![b.into()]);
    assert!(path.exists());
}

#[test]
fn discarding_a_deleted_ontology_takes_it_out_of_the_project() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    let path = folder.path.join("b.ttl");
    delete(&path);
    reload(&core, &[&path]);
    change(&core, b);
    // „Don't Save“ while its tab still shows.
    core.reload_documents(
        &[b],
        &ReloadOptions {
            discard_unsaved: true,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(!is_loaded(&core, b));
}

#[test]
fn a_deleted_ontology_outside_the_project_stays_when_its_import_goes() {
    let outside = common::folder();
    let ext = outside.write("x.owl", C_OWL);
    let import = A_TTL.replace("http://example.org/b", resolver::file_iri(&ext).as_str());
    let folder = project(&[("a.ttl", &import)]);
    let core = core();
    let info = open(&core, &folder, false);
    let x = doc(&info, "x.owl");
    show(&core, &[x]);
    let before = components(&core, x);
    delete(&ext);
    reload(&core, &[&ext]);
    assert_eq!(marks(&core, x), (true, false));
    // Nothing imports it any more, and only the tab still holds what it said.
    let a = folder.write("a.ttl", A_TTL);
    reload(&core, &[&a]);
    assert_eq!(marks(&core, x), (true, false));
    assert_eq!(components(&core, x), before);
    show(&core, &[]);
    assert!(!is_loaded(&core, x));
}

#[test]
fn an_ontology_outside_the_project_goes_with_its_import_while_its_file_is_there() {
    let outside = common::folder();
    let ext = outside.write("x.owl", C_OWL);
    let import = A_TTL.replace("http://example.org/b", resolver::file_iri(&ext).as_str());
    let folder = project(&[("a.ttl", &import)]);
    let core = core();
    let info = open(&core, &folder, false);
    let x = doc(&info, "x.owl");
    show(&core, &[x]);
    let a = folder.write("a.ttl", A_TTL);
    reload(&core, &[&a]);
    assert!(!is_loaded(&core, x));
}

#[test]
fn an_ontology_renamed_is_moved_when_its_new_name_is_reported_first() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    let (path, renamed) = (folder.path.join("b.ttl"), folder.path.join("b2.ttl"));
    fs::rename(&path, &renamed).unwrap_or_else(|e| panic!("{e}"));
    for reported in [&renamed, &path] {
        reload(&core, &[reported]);
        let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(view.doc.path.path(), renamed, "after {reported}");
        assert_eq!(marks(&core, b), (false, false));
    }
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(info.documents.len(), 2, "one document of the renamed file");
}

#[test]
fn a_changed_ontology_whose_file_got_another_name_is_asked_about_in_either_order() {
    for new_first in [true, false] {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let core = core();
        let info = open(&core, &folder, false);
        let b = doc(&info, "b.ttl");
        show(&core, &[b]);
        change(&core, b);
        let (path, renamed) = (folder.path.join("b.ttl"), folder.path.join("b2.ttl"));
        fs::rename(&path, &renamed).unwrap_or_else(|e| panic!("{e}"));
        let mut order = [&renamed, &path];
        if !new_first {
            order.reverse();
        }
        for reported in order {
            reload(&core, &[reported]);
        }
        let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(view.doc.path.path(), path, "new first: {new_first}");
        assert_eq!(core.externally_changed(), vec![b], "new first: {new_first}");
    }
}

/// A file renamed in letter case alone, or changed as well: from then on only its new name is reported.
#[test]
fn an_ontology_renamed_in_case_follows_changes_of_its_new_name() {
    for edited in [false, true] {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let (path, renamed) = (folder.path.join("b.ttl"), folder.path.join("B.ttl"));
        let same_file = renamed.exists();
        let core = core();
        let info = open(&core, &folder, false);
        let b = doc(&info, "b.ttl");
        show(&core, &[b]);
        if edited {
            change(&core, b);
        }
        fs::rename(&path, &renamed).unwrap_or_else(|e| panic!("{e}"));
        folder.write("B.ttl", &with_d(B_TTL));
        if same_file {
            reload(&core, &[&renamed]);
        } else {
            reload(&core, &[&path, &renamed]);
        }
        let asked = if edited { vec![b] } else { Vec::new() };
        assert_eq!(core.externally_changed(), asked);
        if edited {
            assert!(has_prefix(&core, b));
            let discard = ReloadOptions {
                discard_unsaved: true,
            };
            core.reload_documents(&[b], &discard)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        folder.write("B.ttl", &with_d(&with_d(B_TTL)).replace(":D a", ":E a"));
        reload(&core, &[&renamed]);
        let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
        let of = |id: DocId| info.documents.iter().find(|d| d.id == id);
        if same_file {
            assert_eq!(info.documents.len(), 2, "one document of the file");
            assert_eq!(of(b).map(|d| d.path.path()), Some(renamed.as_path()));
        }
        let now = doc(&info, "B.ttl");
        assert!(text(&core, now).contains(":E a owl:Class"), "{edited}");
    }
}

/// The names in the project folder that are `name` in any letter case.
fn spelt(folder: &Folder, name: &str) -> Vec<String> {
    fs::read_dir(&folder.path)
        .unwrap_or_else(|e| panic!("{e}"))
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|found| found.eq_ignore_ascii_case(name))
        .collect()
}

/// Saving over a file renamed in letter case alone does not take its new name back, and what the user decided about the
/// file still holds.
#[test]
fn saving_a_changed_ontology_keeps_the_case_its_file_got() {
    for decided_before in [false, true] {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let (path, renamed) = (folder.path.join("b.ttl"), folder.path.join("B.ttl"));
        if !renamed.exists() {
            return;
        }
        let core = core();
        let info = open(&core, &folder, false);
        let b = doc(&info, "b.ttl");
        show(&core, &[b]);
        change(&core, b);
        let keep = || {
            assert_eq!(core.externally_changed(), [b]);
            core.keep_mine(&core.disk_changes())
                .unwrap_or_else(|e| panic!("{e}"));
        };
        folder.write("b.ttl", &with_d(B_TTL));
        if decided_before {
            reload(&core, &[&path]);
            keep();
        }
        fs::rename(&path, &renamed).unwrap_or_else(|e| panic!("{e}"));
        reload(&core, &[&renamed]);
        assert!(has_prefix(&core, b));
        let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(view.doc.path.path(), renamed);
        if decided_before {
            assert!(core.externally_changed().is_empty(), "asked again");
        } else {
            keep();
        }
        let report = save(&core, b);
        assert_eq!(report.saved, vec![b.into()], "{:?}", report.failed);
        assert_eq!(spelt(&folder, "b.ttl"), ["B.ttl"]);
        let text = fs::read_to_string(&renamed).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            text.contains("@prefix ex:") && !text.contains(":D a"),
            "{text}"
        );
    }
}

#[test]
fn an_ontology_renamed_in_case_and_deleted_is_gone() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let (path, renamed) = (folder.path.join("b.ttl"), folder.path.join("B.ttl"));
    if !renamed.exists() {
        return;
    }
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    change(&core, b);
    fs::rename(&path, &renamed).unwrap_or_else(|e| panic!("{e}"));
    folder.write("B.ttl", &with_d(B_TTL));
    reload(&core, &[&renamed]);
    let discard = ReloadOptions {
        discard_unsaved: true,
    };
    core.reload_documents(&[b], &discard)
        .unwrap_or_else(|e| panic!("{e}"));
    delete(&renamed);
    reload(&core, &[&renamed]);
    assert_eq!(marks(&core, b), (true, true));
}

/// A file loaded by two spellings has two documents: discarding the changes of one leaves those of the other.
#[test]
fn discarding_the_changes_of_one_spelling_keeps_those_of_the_other() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let other = folder.path.join("B.ttl");
    if !other.exists() {
        return;
    }
    folder.write(
        resolver::CATALOG_FILE,
        &format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://example.org/b\" uri=\"{}\"/></catalog>",
            resolver::file_iri(&other)
        ),
    );
    let core = core();
    let info = open(&core, &folder, false);
    let (b, upper) = (doc(&info, "b.ttl"), doc(&info, "B.ttl"));
    change(&core, b);
    change(&core, upper);
    let discard = ReloadOptions {
        discard_unsaved: true,
    };
    core.reload_documents(&[upper], &discard)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!has_prefix(&core, upper));
    assert!(has_prefix(&core, b));
}

/// Also if the file has another format by now, which makes a new document of it.
#[test]
fn entries_follow_a_file_renamed_in_case_and_changed() {
    for text in [C_OWX.to_owned(), C_OWL.replace("c#X", "c#Y")] {
        let folder = project(&[("c.owl", C_OWL)]);
        let (path, renamed) = (folder.path.join("c.owl"), folder.path.join("C.owl"));
        if !renamed.exists() {
            return;
        }
        fs::create_dir_all(folder.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        let settings = folder.write(
            ".noesis/settings.toml",
            "[[language.target]]\nfile = \"c.owl\"\nontology = \"EL\"\n",
        );
        let core = core();
        open(&core, &folder, false);
        fs::rename(&path, &renamed).unwrap_or_else(|e| panic!("{e}"));
        folder.write("C.owl", &text);
        reload(&core, &[&renamed]);
        let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
        let paths: Vec<_> = info.documents.iter().map(|d| d.path.path()).collect();
        assert_eq!(paths, [&renamed]);
        let written = fs::read_to_string(&settings).unwrap_or_else(|e| panic!("{e}"));
        assert!(written.contains("file = \"C.owl\""), "{written}");
    }
}

/// Whether `doc` has changes of its own, as a step of the user made them.
fn has_prefix(core: &Core, doc: DocId) -> bool {
    core.snapshots()
        .latest()
        .document(doc)
        .is_some_and(|d| d.prefixes().iter().any(|(prefix, _)| prefix == "ex"))
}

#[test]
fn a_step_on_the_new_file_of_a_renamed_ontology_keeps_the_changes_of_the_old_one() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    change(&core, b);
    let (path, renamed) = (folder.path.join("b.ttl"), folder.path.join("b2.ttl"));
    fs::rename(&path, &renamed).unwrap_or_else(|e| panic!("{e}"));
    reload(&core, &[&path, &renamed]);
    assert_eq!(core.externally_changed(), vec![b]);
    let check = |step: &str, loaded: usize| {
        let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(view.doc.path.path(), path, "{step}");
        assert!(has_prefix(&core, b), "{step}");
        assert_eq!(core.externally_changed(), vec![b], "{step}");
        let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(info.documents.len(), loaded, "{step}");
    };
    let paths = ["b2.ttl".to_owned()];
    let preview = core
        .preview_delete_files(&paths)
        .unwrap_or_else(|e| panic!("{e}"));
    core.delete_files(&paths, &preview.key)
        .unwrap_or_else(|e| panic!("{e}"));
    check("deleted", 2);
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    check("undone", 3);
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    check("redone", 2);
}

#[test]
fn what_is_discarded_or_done_to_files_elsewhere_keeps_a_deleted_ontology_and_unsaved_changes() {
    let outside = common::folder();
    let ext = outside.write("x.owl", C_OWL);
    let import = A_TTL.replace("http://example.org/b", resolver::file_iri(&ext).as_str());
    let folder = project(&[("a.ttl", &import), ("b.ttl", B_TTL), ("notes.md", "n")]);
    let core = core();
    let info = open(&core, &folder, false);
    let [a, b, x] = ["a.ttl", "b.ttl", "x.owl"].map(|file| doc(&info, file));
    show(&core, &[a, b, x]);
    change(&core, b);
    delete(&ext);
    reload(&core, &[&ext]);
    let path = folder.write("a.ttl", A_TTL);
    reload(&core, &[&path]);
    let check = |step: &str| {
        assert!(is_loaded(&core, x), "{step}");
        assert_eq!(marks(&core, x), (true, false), "{step}");
        assert!(has_prefix(&core, b), "{step}");
    };
    check("before");
    let paths = ["notes.md".to_owned()];
    let preview = core
        .preview_delete_files(&paths)
        .unwrap_or_else(|e| panic!("{e}"));
    core.delete_files(&paths, &preview.key)
        .unwrap_or_else(|e| panic!("{e}"));
    check("a step on another file");
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    check("undone");
    change(&core, a);
    let discard = ReloadOptions {
        discard_unsaved: true,
    };
    core.reload_documents(&[a], &discard)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!has_prefix(&core, a), "discarded");
    check("changes of another document discarded");
    // Asked about itself, neither is held.
    core.reload_documents(&[b, x], &discard)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!has_prefix(&core, b) && !is_loaded(&core, x));
}

#[test]
fn a_discard_takes_no_changes_made_to_another_document_meanwhile() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL), ("c.owl", C_OWL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let (a, c) = (doc(&info, "a.ttl"), doc(&info, "c.owl"));
    show(&core, &[a, c]);
    change(&core, a);
    let path = folder.path.join("c.owl");
    delete(&path);
    reload(&core, &[&path]);
    // It is there again in another format, which nothing has reported yet.
    folder.write("c.owl", C_OWX);
    let hold = tasks::pause::hold("reload.started");
    let discarding = {
        let core = core.clone();
        thread::spawn(move || {
            core.reload_documents(
                &[a],
                &ReloadOptions {
                    discard_unsaved: true,
                },
            )
        })
    };
    assert!(hold.reached(GUARD));
    change(&core, c);
    hold.release();
    discarding
        .join()
        .unwrap_or_else(|_| panic!("reload panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(is_loaded(&core, c) && has_prefix(&core, c));
    assert!(core.externally_changed().contains(&c));
}

/// A folder renamed outside: what was in it moves along, but an ontology whose file was gone before stays where it was.
#[test]
fn renaming_a_folder_outside_keeps_an_ontology_whose_file_was_gone() {
    for edited in [true, false] {
        let folder = common::folder();
        let (sub, moved) = (folder.path.join("sub"), folder.path.join("moved"));
        fs::create_dir(&sub).unwrap_or_else(|e| panic!("{e}"));
        folder.write("sub/a.ttl", A_TTL);
        folder.write("sub/b.ttl", B_TTL);
        let core = core();
        let info = open(&core, &folder, false);
        let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
        show(&core, &[a]);
        if edited {
            change(&core, a);
        }
        let before = text(&core, a);
        delete(&sub.join("a.ttl"));
        reload(&core, &[&sub.join("a.ttl")]);
        fs::rename(&sub, &moved).unwrap_or_else(|e| panic!("{e}"));
        reload(&core, &[&sub, &moved]);
        assert_eq!(marks(&core, a), (true, true), "edited {edited}");
        assert_eq!(text(&core, a), before);
        let snapshot = core.snapshots().latest();
        let path = |doc| snapshot.document(doc).map(|d| d.path().to_owned());
        assert_eq!(path(a), Some(sub.join("a.ttl")));
        assert_eq!(path(b), Some(moved.join("b.ttl")));
    }
}

/// „Save“ in the question before the tab of a deleted ontology closes: it creates the file again and asks nothing
/// more, whether the ontology was changed before its file went or after.
#[test]
fn saving_a_changed_deleted_ontology_after_its_question_creates_the_file() {
    for changed_first in [true, false] {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let core = core();
        let info = open(&core, &folder, false);
        let b = doc(&info, "b.ttl");
        show(&core, &[b]);
        let path = folder.path.join("b.ttl");
        if changed_first {
            change(&core, b);
        }
        delete(&path);
        reload(&core, &[&path]);
        if !changed_first {
            change(&core, b);
        }
        // The answer is about a file that is gone.
        core.keep_mine(&[api::DiskChange {
            doc: b.into(),
            disk: api::FileVersionDto { hash: None },
        }])
        .unwrap_or_else(|e| panic!("{e}"));
        let report = save(&core, b);
        assert!(report.failed.is_empty(), "{changed_first}: {report:?}");
        assert!(path.exists());
        assert_eq!(marks(&core, b), (false, false));
    }
}

fn set_files(core: &Core, option: &str, files: &[&str]) {
    let files = files.iter().map(|file| (*file).to_owned()).collect();
    core.set_setting(
        settings::Layer::Project,
        option,
        Some(api::SettingValueDto::List(files)),
    )
    .unwrap_or_else(|e| panic!("{option}: {e}"));
}

#[test]
fn excluding_a_file_with_unsaved_changes_keeps_them() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    set_files(&core, settings::options::PROJECT_EXCLUDE.key(), &["b.ttl"]);
    assert!(is_loaded(&core, b) && has_prefix(&core, b));
    let report = save(&core, b);
    assert_eq!(report.saved, vec![b.into()], "{:?}", report.failed);
    let text = fs::read_to_string(folder.path.join("b.ttl")).unwrap_or_else(|e| panic!("{e}"));
    assert!(text.contains("@prefix ex:"), "{text}");
    // Saved, nothing keeps it any more.
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert!(!is_loaded(&core, b));
}

/// Another program leaves `b.ttl` out in the settings, which makes no step to undo; `events` tells once it counts.
fn exclude_b(folder: &Folder, events: &Receiver<Event>) {
    fs::create_dir_all(folder.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    folder.write(
        ".noesis/settings.toml",
        "[project]\nexclude = [\"b.ttl\"]\n",
    );
    settings_count(events);
}

/// Waits until changed settings count, as `events` tell.
fn settings_count(events: &Receiver<Event>) {
    let changed = |event: Event| matches!(event, Event::SettingsChanged(_));
    while !changed(events.recv_timeout(GUARD).unwrap_or_else(|e| panic!("{e}"))) {}
}

/// Takes back the change of [`change`] by hand.
fn change_back(core: &Core, doc: DocId) {
    core.execute(TransactionDto {
        label: api::foreign("Remove prefix"),
        commands: vec![CommandDto::RemovePrefix {
            doc: doc.into(),
            prefix: "ex".to_owned(),
        }],
        expected: latest(core),
    })
    .unwrap_or_else(|e| panic!("{e}"));
}

fn undo(core: &Core) {
    let applied = core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(applied.effect);
}

fn redo(core: &Core) {
    let applied = core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(applied.effect, "nothing to redo");
}

/// Undo passes the saved state without closing the tab, and redo goes on from there; no other reload takes the
/// ontology away meanwhile.
#[test]
fn an_excluded_file_stays_in_its_tab_while_undo_and_redo_pass_the_saved_state() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    show(&core, &[a, b]);
    change(&core, b);
    exclude_b(&folder, &core.subscribe());
    undo(&core);
    assert!(is_loaded(&core, b), "its tab shows it");
    reload(&core, &[&folder.write("a.ttl", &with_d(A_TTL))]);
    let kept = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
    assert!(kept.doc.editable && !kept.doc.dirty);
    redo(&core);
    assert!(has_prefix(&core, b));
    undo(&core);
    // Its last tab closed, the step to redo still needs it, until another step takes that away.
    show(&core, &[a]);
    assert!(is_loaded(&core, b));
    change(&core, a);
    assert!(!is_loaded(&core, b));
    undo(&core);
    assert!(!has_prefix(&core, a));
}

/// Without a tab too, the step to redo keeps it; what empties the redo stack lets it go.
#[test]
fn an_excluded_file_stays_as_long_as_a_step_to_redo_needs_it() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    exclude_b(&folder, &core.subscribe());
    for _ in 0..2 {
        undo(&core);
        assert!(is_loaded(&core, b));
        redo(&core);
        assert!(has_prefix(&core, b));
    }
    undo(&core);
    // A step on files is one like any other.
    core.set_setting(
        Layer::Project,
        options::PROJECT_NAME.key(),
        Some(SettingValueDto::Text("other".to_owned())),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(!is_loaded(&core, b));
}

/// Typing passes the saved state too: the tab stays and takes what follows. Its last tab closed, it goes.
#[test]
fn an_excluded_file_stays_in_its_tab_while_it_is_typed_in() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let b = doc(&info, "b.ttl");
    show(&core, &[b]);
    let opened = core
        .open_source(b, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let end = opened.view.text.encode_utf16().count();
    let mut base = opened.view.version;
    let mut seq = 0;
    let mut typed = |from: usize, to: usize, text: &str| {
        seq += 1;
        let result = core
            .input_text(
                InputDto {
                    editor: opened.editor,
                    seq,
                    base,
                    edits: vec![TextEditDto {
                        from,
                        to,
                        text: text.to_owned(),
                    }],
                },
                "main",
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(result.applied && result.resync.is_none(), "{result:?}");
        base = result.version;
    };
    typed(end, end, "# x");
    exclude_b(&folder, &core.subscribe());
    typed(end, end + 3, "");
    assert!(is_loaded(&core, b), "its tab shows it");
    typed(end, end, "# y");
    assert_eq!(text(&core, b), format!("{B_TTL}# y"));
    typed(end, end + 3, "");
    show(&core, &[]);
    assert!(!is_loaded(&core, b));
}

/// It goes with its last tab, and what goes with it of the history of others is told.
#[test]
fn an_excluded_file_tells_whose_steps_go_with_it() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    show(&core, &[a, b]);
    let commands = [a, b].map(|doc| CommandDto::SetPrefix {
        doc: doc.into(),
        prefix: "ex".to_owned(),
        namespace: "http://example.org/ex#".to_owned(),
    });
    core.execute(TransactionDto {
        label: api::foreign("Set prefixes"),
        commands: commands.to_vec(),
        expected: latest(&core),
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    exclude_b(&folder, &events);
    let report = save(&core, b);
    assert_eq!(report.saved, vec![b.into()], "{:?}", report.failed);
    assert!(is_loaded(&core, b), "its tab shows it");
    show(&core, &[a]);
    assert!(!is_loaded(&core, b));
    let told: Vec<_> = external(&events)
        .into_iter()
        .filter(|e| e.documents_removed == [b.into()])
        .flat_map(|e| e.undo_forgotten)
        .collect();
    assert_eq!(told, [a.into()]);
    let steps = core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((steps.undo_len, steps.redo_len), (0, 0), "{steps:?}");
}

/// Types `text` for the characters `from` to `to` of the version `base` in the editor `editor` of `owner`.
fn type_in(
    core: &Core,
    (editor, owner): (api::source::EditorId, &str),
    (seq, base): (u64, RevisionDto),
    (from, to): (usize, usize),
    text: &str,
) -> api::source::InputResult {
    let input = InputDto {
        editor,
        seq,
        base,
        edits: vec![TextEditDto {
            from,
            to,
            text: text.to_owned(),
        }],
    };
    core.input_text(input, owner)
        .unwrap_or_else(|e| panic!("{e}"))
}

/// Saving, by itself or asked for, and merging take nothing from who is still at work in a tab: what the core did not
/// take of the input is in its editor alone, and the steps to redo are there. Its last tab closed, it goes.
#[test]
fn an_excluded_file_stays_in_its_tab_when_it_is_saved() {
    for way in ["focus", "idle", "asked", "merge"] {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let user = common::folder();
        let idle = "[save]\non_focus_loss = false\nafter_idle = true\nidle_seconds = 1\n";
        let settings = user.write("settings.toml", if way == "idle" { idle } else { "" });
        let core = Core::with(api::CoreOptions {
            user_settings: api::UserSettings::at(settings),
            ..api::CoreOptions::default()
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let info = open(&core, &folder, true);
        let b = doc(&info, "b.ttl");
        show(&core, &[b]);
        let editor = |owner| {
            let opened = core.open_source(b, owner, None);
            opened.unwrap_or_else(|e| panic!("{e}"))
        };
        let (mine, other) = (editor("main"), editor("other"));
        let version = mine.view.version;
        let at = B_TTL.find(":C a").unwrap_or_else(|| panic!("C"));
        // Two steps, the second undone; then input into what another window replaced, which is not taken.
        let first = type_in(
            &core,
            (other.editor, "other"),
            (1, version),
            (at, at + 2),
            ":X",
        );
        assert!(first.applied, "{first:?}");
        exclude_b(&folder, &core.subscribe());
        change(&core, b);
        undo(&core);
        let refused = type_in(
            &core,
            (mine.editor, "main"),
            (1, version),
            (at + 1, at + 2),
            "Y",
        );
        assert!(!refused.applied, "{refused:?}");
        match way {
            "asked" => {
                save(&core, b);
            }
            "merge" => {
                reload(&core, &[&folder.write("b.ttl", &with_d(B_TTL))]);
                let merged = core
                    .merge_external(&[b], &[])
                    .unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(merged.failed, []);
                save(&core, b);
            }
            _ => {
                // A round that ended before the input was refused says nothing about it.
                let rounds = core.auto_save_rounds();
                if way == "focus" {
                    core.focus_lost();
                } else {
                    // The quiet time starts anew, also if it was over already.
                    change(&core, b);
                    undo(&core);
                }
                let until = Instant::now() + GUARD;
                while core.auto_save_rounds() <= rounds {
                    assert!(Instant::now() < until, "{way}: never saved by itself");
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        assert!(is_loaded(&core, b), "{way}: its tab shows it");
        let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
        assert!(view.doc.editable && !view.doc.dirty, "{way}: {view:?}");
        if way != "merge" {
            redo(&core);
            undo(&core);
        }
        // The same editor goes on, with what it held.
        let now = core.open_source(b, "main", Some(mine.editor));
        let now = now.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(now.editor, mine.editor, "{way}: a new editor has lost it");
        let end = now.view.text.encode_utf16().count();
        let again = type_in(
            &core,
            (mine.editor, "main"),
            (2, now.view.version),
            (end, end),
            "# Y",
        );
        assert!(again.applied, "{way}: {again:?}");
        save(&core, b);
        show(&core, &[]);
        assert!(!is_loaded(&core, b), "{way}: nothing keeps it");
    }
}

/// Left out while a tab shows it or a step to redo needs it, it stays for that, also without unsaved changes.
#[test]
fn a_file_stays_for_its_tab_and_its_steps_to_redo_when_it_is_excluded() {
    let exclude = |core: &Core, files: &[&str]| {
        set_files(core, options::PROJECT_EXCLUDE.key(), files);
    };
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    show(&core, &[a, b]);
    exclude(&core, &["b.ttl"]);
    let editable = |core: &Core, doc| {
        let view = core.view_document(doc);
        view.unwrap_or_else(|e| panic!("{e}")).doc.editable
    };
    assert!(is_loaded(&core, b) && editable(&core, b));
    // Other reloads leave it as it is, and take what changes in its file.
    reload(&core, &[&folder.write("a.ttl", &with_d(A_TTL))]);
    reload(&core, &[&folder.write("b.ttl", &with_d(B_TTL))]);
    assert!(is_loaded(&core, b) && editable(&core, b));
    assert_eq!(text(&core, b), with_d(B_TTL));
    show(&core, &[a]);
    assert!(!is_loaded(&core, b));
    // A step to redo.
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = open(&core, &folder, true);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    undo(&core);
    exclude_b(&folder, &core.subscribe());
    assert!(is_loaded(&core, b) && editable(&core, b));
    redo(&core);
    assert!(has_prefix(&core, b));
}

/// The entry of a renamed file follows it: under its new name it is left out anew, and its tab and its step to redo
/// count as before.
#[test]
fn an_excluded_file_stays_in_its_tab_when_it_is_renamed() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    show(&core, &[a, b]);
    change(&core, b);
    exclude_b(&folder, &core.subscribe());
    undo(&core);
    assert!(is_loaded(&core, b));
    let events = core.subscribe();
    let (old, new) = (folder.path.join("b.ttl"), folder.path.join("c.ttl"));
    fs::rename(&old, &new).unwrap_or_else(|e| panic!("{e}"));
    reload(&core, &[&old, &new]);
    settings_count(&events);
    let settings = fs::read_to_string(folder.path.join(".noesis/settings.toml"));
    assert!(settings.is_ok_and(|text| text.contains("\"c.ttl\"")));
    let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.doc.path.path(), new);
    assert!(view.doc.editable && !view.doc.gone);
    show(&core, &[a]);
    assert!(is_loaded(&core, b), "a step to redo needs it");
    redo(&core);
    save(&core, b);
    assert!(!is_loaded(&core, b));
}

/// A tab that opens while the project takes the exclusion over counts as one that was open before.
#[test]
fn a_tab_that_opens_while_its_file_is_being_excluded_keeps_it() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    let hold = tasks::pause::hold("reload.started");
    let excluding = {
        let core = core.clone();
        thread::spawn(move || {
            set_files(&core, options::PROJECT_EXCLUDE.key(), &["b.ttl"]);
        })
    };
    assert!(hold.reached(GUARD));
    show(&core, &[b]);
    hold.release();
    assert!(excluding.join().is_ok());
    let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
    assert!(view.doc.editable);
    show(&core, &[]);
    assert!(!is_loaded(&core, b));
}

/// Of two windows that tell their tabs at the same time, the one that asked later has the last word.
#[test]
fn the_tabs_asked_for_last_count() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    set_files(&core, options::PROJECT_EXCLUDE.key(), &["b.ttl"]);
    let (asked, waits) = std::sync::mpsc::channel();
    let (told, hears) = std::sync::mpsc::channel::<()>();
    let earlier = {
        let core = core.clone();
        thread::spawn(move || {
            core.show_documents(|| {
                let _ = asked.send(());
                // The later one waits for this answer; if it does not, it is done first.
                let _ = hears.recv_timeout(Duration::from_millis(500));
                std::collections::BTreeSet::new()
            })
        })
    };
    assert!(waits.recv_timeout(GUARD).is_ok());
    show(&core, &[b]);
    let _ = told.send(());
    assert!(earlier.join().is_ok_and(|shown| shown.is_ok()));
    change_back(&core, b);
    assert!(is_loaded(&core, b), "the later answer shows it");
}

/// An import from outside takes no steps any more: those it had go when it becomes one, so that older ones of other
/// ontologies can still be undone.
#[test]
fn an_import_that_leaves_the_project_does_not_block_undo() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let file = folder.path.join("b.ttl").as_str().replace('\\', "/");
    let by_path = format!("<file:///{}>", file.trim_start_matches('/'));
    folder.write("a.ttl", &A_TTL.replace("<http://example.org/b>", &by_path));
    let core = core();
    let info = open(&core, &folder, true);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    show(&core, &[a, b]);
    change(&core, a);
    change(&core, b);
    let events = core.subscribe();
    exclude_b(&folder, &events);
    save(&core, b);
    show(&core, &[a]);
    let view = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
    assert!(!view.doc.editable, "an import from outside");
    undo(&core);
    assert!(!has_prefix(&core, a) && has_prefix(&core, b));
    let steps = core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((steps.undo_len, steps.redo_len), (0, 1), "{steps:?}");
    let told: Vec<_> = external(&events)
        .into_iter()
        .flat_map(|e| e.undo_forgotten)
        .collect();
    assert_eq!(told, [b.into()]);
}

/// Another ontology imports it, by its path or through a catalog: with unsaved changes it can still be changed and
/// saved; then it is an import from outside like any other.
#[test]
fn an_excluded_import_can_be_saved_as_long_as_it_has_unsaved_changes() {
    const CATALOG: &str = "<?xml version=\"1.0\"?>\n\
        <catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
        <uri name=\"http://example.org/b\" uri=\"b.ttl\"/>\n</catalog>\n";
    for by_catalog in [true, false] {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        if by_catalog {
            folder.write("catalog-v001.xml", CATALOG);
        } else {
            let file = folder.path.join("b.ttl").as_str().replace('\\', "/");
            let by_path = format!("<file:///{}>", file.trim_start_matches('/'));
            folder.write("a.ttl", &A_TTL.replace("<http://example.org/b>", &by_path));
        }
        let core = core();
        let info = open(&core, &folder, false);
        let b = doc(&info, "b.ttl");
        change(&core, b);
        set_files(&core, settings::options::PROJECT_EXCLUDE.key(), &["b.ttl"]);
        let view = || core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
        assert!(view().doc.dirty && view().doc.editable, "{by_catalog}");
        let report = save(&core, b);
        assert_eq!(report.saved, vec![b.into()], "{:?}", report.failed);
        let saved = fs::read_to_string(folder.path.join("b.ttl"));
        assert!(saved.is_ok_and(|text| text.contains("@prefix ex:")));
        assert!(!view().doc.dirty && !view().doc.editable, "{by_catalog}");
    }
}

/// Changed while the project was already taking the exclusion over, it is as if it had been changed before.
#[test]
fn an_import_changed_while_it_is_being_excluded_can_be_saved() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let file = folder.path.join("b.ttl").as_str().replace('\\', "/");
    let by_path = format!("<file:///{}>", file.trim_start_matches('/'));
    folder.write("a.ttl", &A_TTL.replace("<http://example.org/b>", &by_path));
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    let hold = tasks::pause::hold("reload.started");
    let excluding = {
        let core = core.clone();
        thread::spawn(move || {
            set_files(&core, settings::options::PROJECT_EXCLUDE.key(), &["b.ttl"]);
        })
    };
    assert!(hold.reached(GUARD));
    change(&core, b);
    hold.release();
    assert!(excluding.join().is_ok());
    let view = || core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
    assert!(view().doc.dirty && view().doc.editable);
    let report = save(&core, b);
    assert_eq!(report.saved, vec![b.into()], "{:?}", report.failed);
    assert!(!view().doc.editable, "an import from outside by now");
}

/// Merged with its file, which changed on disk, it stays for what is still unsaved.
#[test]
fn an_excluded_file_merges_what_changed_on_disk() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    reload(&core, &[&folder.write("b.ttl", &with_d(B_TTL))]);
    set_files(&core, settings::options::PROJECT_EXCLUDE.key(), &["b.ttl"]);
    let before = components(&core, b);
    let report = core
        .merge_external(&[b], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.failed, []);
    assert_eq!(components(&core, b), before + 1);
    assert_eq!(marks(&core, b), (false, true));
    save(&core, b);
    assert!(!is_loaded(&core, b));
}

/// Changed back while a save writes the change: the ontology stays until the save is over, and then as the file does
/// not hold what it holds.
#[test]
fn an_excluded_file_changed_back_while_it_is_saved_stays() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    exclude_b(&folder, &core.subscribe());
    let hold = tasks::pause::hold("save.prepared");
    let saver = {
        let core = core.clone();
        thread::spawn(move || save(&core, b))
    };
    assert!(hold.reached(GUARD));
    change_back(&core, b);
    assert!(is_loaded(&core, b), "it is being saved");
    // Nor does another reload take it.
    reload(&core, &[&folder.write("a.ttl", &with_d(A_TTL))]);
    assert!(is_loaded(&core, b), "it is being saved");
    hold.release();
    let report = saver.join().unwrap_or_else(|_| panic!("save panicked"));
    assert_eq!(report.saved, vec![b.into()], "{:?}", report.failed);
    let read = || fs::read_to_string(folder.path.join("b.ttl")).unwrap_or_else(|e| panic!("{e}"));
    assert!(read().contains("@prefix ex:"));
    assert_eq!(marks(&core, b), (false, true), "the file holds the change");
    // Saved once more, both hold the same, and it goes.
    save(&core, b);
    assert_eq!(read(), B_TTL);
    assert!(!is_loaded(&core, b));
}

/// An excluded file stays loaded for its unsaved changes alone; discarded, they go, also while a tab shows it.
#[test]
fn an_excluded_file_goes_once_its_changes_are_discarded() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    show(&core, &[a, b]);
    // A step of another ontology below its own.
    change(&core, a);
    change(&core, b);
    let events = core.subscribe();
    exclude_b(&folder, &events);
    assert!(is_loaded(&core, b), "it has unsaved changes");
    let discard = ReloadOptions {
        discard_unsaved: true,
    };
    core.reload_documents(&[b], &discard)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!is_loaded(&core, b));
    // Told as removed, which closes its tab; its step is on neither stack, the one of the other ontology still is.
    let removed: Vec<_> = external(&events)
        .into_iter()
        .flat_map(|e| e.documents_removed)
        .collect();
    assert_eq!(removed, [b.into()]);
    let steps = core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((steps.undo_len, steps.redo_len), (1, 0), "{steps:?}");
    let nothing = core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!nothing.effect && !is_loaded(&core, b));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!has_prefix(&core, a));
    let text = fs::read_to_string(folder.path.join("b.ttl")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text, B_TTL);
}

/// One whose file changed too can still be saved; read again, no step to redo is left that needs it.
#[test]
fn an_excluded_file_that_changed_on_disk_goes_once_it_is_read_again() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, true);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    let path = folder.write("b.ttl", &with_d(B_TTL));
    reload(&core, &[&path]);
    let events = core.subscribe();
    exclude_b(&folder, &events);
    let kept = core.view_document(b).unwrap_or_else(|e| panic!("{e}"));
    assert!(kept.doc.dirty, "it has unsaved changes");
    assert!(kept.doc.editable, "which can still be saved");
    undo(&core);
    assert!(is_loaded(&core, b));
    reload(&core, &[&path]);
    assert!(!is_loaded(&core, b));
}

/// A change back by hand leaves nothing to save either.
#[test]
fn an_excluded_file_goes_once_it_is_changed_back() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    set_files(&core, settings::options::PROJECT_EXCLUDE.key(), &["b.ttl"]);
    assert!(is_loaded(&core, b));
    change_back(&core, b);
    let text = fs::read_to_string(folder.path.join("b.ttl")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text, B_TTL);
    assert!(!is_loaded(&core, b));
}

/// The settings leave a file out while it is written: it goes once the save is recorded.
#[test]
fn a_file_excluded_while_it_is_saved_goes() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    change(&core, b);
    let hold = core.hold_saving();
    let saver = {
        let core = core.clone();
        thread::spawn(move || save(&core, b))
    };
    let until = Instant::now() + GUARD;
    let path = folder.path.join("b.ttl");
    while fs::read_to_string(&path).is_ok_and(|text| text == B_TTL) {
        assert!(Instant::now() < until, "never written");
        thread::sleep(Duration::from_millis(5));
    }
    set_files(&core, settings::options::PROJECT_EXCLUDE.key(), &["b.ttl"]);
    assert!(is_loaded(&core, b));
    drop(hold);
    let report = saver.join().unwrap_or_else(|_| panic!("save panicked"));
    assert_eq!(report.saved, vec![b.into()], "{:?}", report.failed);
    assert!(!is_loaded(&core, b));
}

#[test]
fn locking_a_file_in_the_settings_makes_it_read_only() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder, false);
    let b = doc(&info, "b.ttl");
    let set = || {
        core.execute(TransactionDto {
            label: api::foreign("Set prefix"),
            commands: vec![CommandDto::SetPrefix {
                doc: b.into(),
                prefix: "ex".to_owned(),
                namespace: "http://example.org/ex#".to_owned(),
            }],
            expected: latest(&core),
        })
    };
    set_files(&core, settings::options::PROJECT_LOCKED.key(), &["b.ttl"]);
    assert!(set().is_err());
    set_files(&core, settings::options::PROJECT_LOCKED.key(), &[]);
    set().unwrap_or_else(|e| panic!("{e}"));
}
