//! Core integration: loading tasks, writer transactions, lifecycle events, undo and view DTOs.

mod common;

use common::{Folder, folder};
use std::collections::BTreeSet;
use std::fs;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use api::dto::{
    AxiomIdDto, CommandDto, DocIdDto, ErrorCode, ErrorDto, ReadOnlyReasonDto, RejectionDto,
    RevisionDto, TaskEventDto, TransactionDto,
};
use api::view::{EntityView, Row};
use api::{ApiError, CloseOptions, Core, DocId, Event, ModelChanged, OpenOptions, ProjectInfo};
use camino::{Utf8Path, Utf8PathBuf};
use serde_json::Value;

const BFO: &str = "http://purl.obolibrary.org/obo/bfo/2020/bfo-core.owl";
const MAIN: &str = "http://example.org/main#";
const MACHINE: &str = "https://w3id.org/acme/mfg#Machine";
const MARGHERITA: &str = "http://www.co-ode.org/ontologies/pizza/pizza.owl#Margherita";

const MAIN_TTL: &str = "@prefix : <http://example.org/main#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix obo: <http://purl.obolibrary.org/obo/> .

<http://example.org/main> a owl:Ontology ;
    owl:versionIRI <http://example.org/main/1> ;
    owl:imports <http://purl.obolibrary.org/obo/bfo/2020/bfo-core.owl> .

obo:BFO_0000040 a owl:Class .

:A a owl:Class .

:B a owl:Class ;
    rdfs:subClassOf :A ;
    rdfs:label \"B\"@en .

:C a owl:Class ;
    rdfs:subClassOf obo:BFO_0000040 .
";

const CATALOG: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://purl.obolibrary.org/obo/bfo/2020/bfo-core.owl" uri="../lib/bfo-core.owl"/>
</catalog>
"#;

fn corpus(path: &str) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from_path_buf(testkit::corpus_dir())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    resolver::absolute(&dir.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// An open core with its events, offline with an empty cache, so nothing comes from the network.
struct Open {
    core: Core,
    info: ProjectInfo,
    events: Receiver<Event>,
    _cache: Folder,
}

fn open(target: &Utf8Path) -> Open {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    let cache = folder();
    let info = core
        .open_project(
            target,
            &OpenOptions {
                offline: true,
                cache: Some(cache.path.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    // Source mapping continues after opening; these tests also exercise source-dependent commands.
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    Open {
        core,
        info,
        events,
        _cache: cache,
    }
}

/// `project/main.ttl` importing BFO core from `lib/`, outside the project folder: BFO is read-only.
fn with_bfo() -> (Folder, Open) {
    let dir = folder();
    let project = dir.path.join("project");
    let lib = dir.path.join("lib");
    for path in [&project, &lib] {
        fs::create_dir_all(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    let write = |path: Utf8PathBuf, text: &str| {
        fs::write(&path, text).unwrap_or_else(|e| panic!("{path}: {e}"));
    };
    write(project.join("main.ttl"), MAIN_TTL);
    write(project.join("catalog-v001.xml"), CATALOG);
    let bfo = fs::read(corpus("acme-mfg/imports/bfo-core.owl")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(lib.join("bfo-core.owl"), bfo).unwrap_or_else(|e| panic!("{e}"));
    let open = open(&project);
    (dir, open)
}

fn doc(open: &Open, file: &str) -> DocId {
    open.info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| {
            panic!(
                "{file} not loaded: {:?} {:?}",
                open.info.documents,
                open.core.check()
            )
        })
}

/// The id of the row showing `text` in group `group` of `view`.
fn row<'a>(view: &'a EntityView, group: &str, text: &str) -> &'a Row {
    view.sections
        .iter()
        .flat_map(|s| &s.groups)
        .filter(|g| g.id == group)
        .flat_map(|g| &g.rows)
        .find(|r| plain(r) == text)
        .unwrap_or_else(|| panic!("no row `{text}` in {group}: {view:#?}"))
}

fn plain(row: &Row) -> String {
    row.tokens
        .iter()
        .map(|t| match serde_json::to_value(t) {
            Ok(Value::Object(map)) => map
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            _ => String::new(),
        })
        .collect()
}

fn tx(label: &'static str, expected: RevisionDto, commands: Vec<CommandDto>) -> TransactionDto {
    TransactionDto {
        label: api::foreign(label),
        commands,
        expected,
    }
}

/// The model events received so far.
fn model_events(events: &Receiver<Event>) -> Vec<ModelChanged> {
    let mut out = Vec::new();
    while let Ok(event) = events.recv_timeout(Duration::from_millis(200)) {
        if let Event::ModelChanged(changed) = event {
            out.push(changed);
        }
    }
    out
}

fn remove_b_sub_a(open: &Open) -> (AxiomIdDto, api::dto::AppliedDto) {
    let view = open
        .core
        .view_entity(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"));
    let id = row(&view, "class.subClassOf", "A").id;
    let applied = open
        .core
        .execute(tx(
            "Delete B SubClassOf A",
            view.revision,
            vec![CommandDto::RemoveComponent { id }],
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    (id, applied)
}

#[test]
fn open_project_reports_progress() {
    let open = open(&corpus("acme-mfg"));
    let mut titles = BTreeSet::new();
    let mut queued = BTreeSet::new();
    let mut finished = BTreeSet::new();
    let mut loaded = None;
    while let Ok(event) = open.events.recv_timeout(Duration::from_millis(200)) {
        match event {
            Event::TaskProgress(TaskEventDto::Queued { status }) => {
                queued.insert(status.id);
                titles.insert(status.title.english());
            }
            Event::TaskProgress(TaskEventDto::Finished { id, .. }) => {
                finished.insert(id);
            }
            Event::TaskProgress(_)
            | Event::ExternallyChanged(_)
            | Event::AutoSaveFailed(_)
            | Event::FilesChanged(_)
            | Event::ProjectRenamed(_)
            | Event::EntityIndexReady(_)
            | Event::NamesChanged(_)
            | Event::OrderChanged(_)
            | Event::ImportsAsked(_)
            | Event::DiagnosticsChanged(_)
            | Event::LanguageChanged(_)
            | Event::ProvisionalColors(_)
            | Event::EntriesFollowed(_)
            | Event::SettingsChanged(_) => {}
            Event::ModelChanged(changed) if !changed.documents_added.is_empty() => {
                loaded = Some(changed);
            }
            Event::ModelChanged(_) => {}
        }
    }
    assert!(titles.contains("Load mfg.ttl"), "{titles:?}");
    assert!(titles.contains("Load bfo-core.owl"), "{titles:?}");
    assert_eq!(finished, queued, "every file task ends");
    let loaded = loaded.unwrap_or_else(|| panic!("no ModelChanged after loading"));
    assert_eq!(loaded.label.english(), "Open acme-mfg");
    assert_eq!(loaded.revision, open.info.revision);
    let docs: Vec<DocIdDto> = open.info.documents.iter().map(|d| d.id.into()).collect();
    assert_eq!(loaded.documents_added, docs);
    assert!(open.core.tasks().tasks.is_empty(), "nothing left running");
}

#[test]
fn model_changed_names_revision_docs_iris_label() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    model_events(&open.events);
    let (_, applied) = remove_b_sub_a(&open);
    let events = model_events(&open.events);
    let [changed] = events.as_slice() else {
        panic!("one event: {events:?}");
    };
    assert_eq!(changed.revision, applied.revision);
    assert_eq!(changed.label.english(), "Delete B SubClassOf A");
    assert_eq!(changed.changed_docs, vec![DocIdDto::from(main)]);
    assert_eq!(
        changed.texts,
        vec![DocIdDto::from(main)],
        "written into the text"
    );
    assert_eq!(
        changed.changed_iris,
        vec![format!("{MAIN}A"), format!("{MAIN}B")]
    );
    assert!(changed.documents_added.is_empty() && !changed.current_ontology);
}

#[test]
fn changed_iris_include_old_and_new_values() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    model_events(&open.events);
    // The ontology id is a component: replacing it names the old and the new version IRI.
    open.core
        .execute(tx(
            "Set version",
            open.info.revision,
            vec![CommandDto::SetVersionIri {
                doc: main.into(),
                iri: Some("http://example.org/main/2".to_owned()),
            }],
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let events = model_events(&open.events);
    let [changed] = events.as_slice() else {
        panic!("one event: {events:?}");
    };
    assert_eq!(changed.headers, vec![DocIdDto::from(main)]);
    for iri in ["http://example.org/main/1", "http://example.org/main/2"] {
        assert!(
            changed.changed_iris.iter().any(|i| i == iri),
            "{iri}: {changed:?}"
        );
    }
    // A removed component exists only in the old snapshot, a restored one only in the new one.
    remove_b_sub_a(&open);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    let events = model_events(&open.events);
    assert_eq!(events.len(), 2, "{events:?}");
    for changed in &events {
        assert_eq!(
            changed.changed_iris,
            vec![format!("{MAIN}A"), format!("{MAIN}B")]
        );
    }
}

#[test]
fn no_event_without_effect() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    model_events(&open.events);
    // After opening and mapping the source texts.
    let revision: RevisionDto = open.core.snapshots().latest().revision().into();
    let applied = open
        .core
        .execute(tx(
            "Same prefix",
            revision,
            vec![CommandDto::SetPrefix {
                doc: main.into(),
                prefix: "rdfs".to_owned(),
                namespace: "http://www.w3.org/2000/01/rdf-schema#".to_owned(),
            }],
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!applied.effect);
    assert_eq!(applied.revision, revision);
    assert!(model_events(&open.events).is_empty());
    // Nothing to undo: no effect, no event either.
    let undone = open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!undone.effect && undone.revision == revision);
    assert!(model_events(&open.events).is_empty());
}

#[test]
fn rejection_arrives_as_structured_dto() {
    let (_dir, open) = with_bfo();
    let bfo = doc(&open, "bfo-core.owl");
    let view = open
        .core
        .view_ontology(bfo)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!view.doc.editable);
    let id = view.header.annotations[0].id;
    let error = open
        .core
        .execute(tx(
            "Delete annotation",
            view.revision,
            vec![CommandDto::RemoveComponent { id }],
        ))
        .err()
        .unwrap_or_else(|| panic!("removing from BFO is rejected"));
    assert!(matches!(error, ApiError::Rejected(_)), "{error:?}");
    let dto = ErrorDto::from(&error);
    assert_eq!(dto.code, ErrorCode::Rejected);
    let Some(RejectionDto::ReadOnly { documents }) = dto.rejection.as_deref() else {
        panic!("{dto:?}");
    };
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0].doc, DocIdDto::from(bfo));
    assert_eq!(
        documents[0].reasons,
        vec![ReadOnlyReasonDto::OutsideProject]
    );
    let json = serde_json::to_value(&dto).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(json["code"], "Rejected");
    assert_eq!(json["rejection"]["type"], "ReadOnly");
    assert_eq!(
        json["rejection"]["documents"][0]["reasons"][0],
        "OutsideProject"
    );
    // An unknown component: invalid, with the violation typed.
    let error = open
        .core
        .execute(tx(
            "Delete nothing",
            view.revision,
            vec![CommandDto::RemoveComponent {
                id: AxiomIdDto {
                    doc: doc(&open, "main.ttl").into(),
                    key: 99_999,
                },
            }],
        ))
        .err()
        .unwrap_or_else(|| panic!("rejected"));
    let json = serde_json::to_value(ErrorDto::from(&error)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(json["rejection"]["type"], "Invalid");
    assert_eq!(
        json["rejection"]["violations"][0]["kind"]["type"],
        "UnknownComponent"
    );
}

#[test]
fn undo_redo_and_undo_state_through_core() {
    let (_dir, open) = with_bfo();
    let empty = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((empty.undo_len, empty.redo_len), (0, 0));
    let (id, applied) = remove_b_sub_a(&open);
    let state = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        state.undo.map(|m| m.english()).as_deref(),
        Some("Delete B SubClassOf A")
    );
    assert_eq!((state.undo_len, state.redo_len), (1, 0));
    assert_eq!(state.revision, applied.revision);

    let undone = open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(undone.effect && undone.revision > applied.revision);
    let view = open
        .core
        .view_entity(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        row(&view, "class.subClassOf", "A").id,
        id,
        "undo keeps the id"
    );
    let state = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        state.redo.map(|m| m.english()).as_deref(),
        Some("Delete B SubClassOf A")
    );
    assert_eq!((state.undo_len, state.redo_len), (0, 1));

    let redone = open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(redone.effect && redone.revision > undone.revision);
    let view = open
        .core
        .view_entity(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"));
    let group = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .find(|g| g.id == "class.subClassOf")
        .unwrap_or_else(|| panic!("group"));
    assert!(group.rows.is_empty(), "{group:?}");
}

/// The history keeps the message of a step, not its words: the same step is told in the language asked for, after undo
/// as before.
#[test]
fn undo_label_follows_the_language() {
    let (_dir, open) = with_bfo();
    let b = format!("{MAIN}B");
    let preview = open
        .core
        .preview_delete_entities(std::slice::from_ref(&b))
        .unwrap_or_else(|e| panic!("{e}"));
    open.core
        .delete_entities(&[b], preview.revision)
        .unwrap_or_else(|e| panic!("{e}"));
    let told = |message: Option<api::Message>| {
        let message = message.unwrap_or_else(|| panic!("a step"));
        [api::Language::English, api::Language::German]
            .map(|language| message.plain(language, ToString::to_string))
    };
    let words = [
        "Delete Class <http://example.org/main#B>".to_owned(),
        "Klasse <http://example.org/main#B> löschen".to_owned(),
    ];
    let done = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(told(done.undo), words);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    let undone = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(told(undone.redo), words);
}

#[test]
fn every_response_names_its_revision() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    let (_, applied) = remove_b_sub_a(&open);
    assert!(applied.revision > open.info.revision);
    let entity = open
        .core
        .view_entity(&format!("{MAIN}A"))
        .unwrap_or_else(|e| panic!("{e}"));
    let ontology = open
        .core
        .view_ontology(main)
        .unwrap_or_else(|e| panic!("{e}"));
    let undo = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    let check = open.core.check().unwrap_or_else(|e| panic!("{e}"));
    let tasks = open.core.tasks();
    for (what, json) in [
        ("info", serde_json::to_value(&open.info)),
        ("applied", serde_json::to_value(&applied)),
        ("entity", serde_json::to_value(&entity)),
        ("ontology", serde_json::to_value(&ontology)),
        ("undo state", serde_json::to_value(&undo)),
        ("check", serde_json::to_value(&check)),
        ("tasks", serde_json::to_value(&tasks)),
    ] {
        let json = json.unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(json["revision"].is_u64(), "{what}: {json}");
    }
    for revision in [
        entity.revision,
        ontology.revision,
        undo.revision,
        check.revision,
    ] {
        assert_eq!(revision, applied.revision);
    }
}

#[test]
fn entity_rows_carry_origin() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    let bfo = doc(&open, "bfo-core.owl");
    let view = open
        .core
        .view_entity("http://purl.obolibrary.org/obo/BFO_0000040")
        .unwrap_or_else(|e| panic!("{e}"));
    let declarations = &view.sections[0].groups[0].rows;
    let docs: Vec<(DocIdDto, bool)> = declarations
        .iter()
        .map(|r| (r.provenance.doc, r.provenance.editable))
        .collect();
    assert_eq!(docs, vec![(main.into(), true), (bfo.into(), false)]);
    assert!(view.editable, "declared in an editable document too");
    for row in view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.rows)
    {
        assert!(!row.provenance.inferred);
        assert_eq!(row.provenance.doc, row.id.doc);
        assert_eq!(row.provenance.editable, row.id.doc == main.into());
    }
    let usage = row(&view, "usages", "C SubClassOf obo:BFO_0000040");
    assert!(usage.provenance.editable);
    let owners = serde_json::to_value(&usage.owners).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        owners,
        serde_json::json!([{
            "type": "Entity",
            "iri": format!("{MAIN}C"),
            "kind": "Class",
            "text": "C",
        }]),
        "the usage is edited in the view of C"
    );
}

#[test]
fn each_axiom_in_exactly_one_group() {
    let acme = open(&corpus("acme-mfg"));
    let pizza = open(&corpus("pizza/pizza.ttl"));
    for (open, iri) in [
        (&acme, MACHINE),
        (&acme, "https://w3id.org/acme/mfg#hasComponent"),
        (&acme, "https://w3id.org/acme/mfg#operatingTemperature"),
        (&pizza, MARGHERITA),
        (
            &pizza,
            "http://www.co-ode.org/ontologies/pizza/pizza.owl#hasTopping",
        ),
        (
            &pizza,
            "http://www.co-ode.org/ontologies/pizza/pizza.owl#Italy",
        ),
    ] {
        let view = open
            .core
            .view_entity(iri)
            .unwrap_or_else(|e| panic!("{iri}: {e}"));
        let ids: Vec<AxiomIdDto> = view
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .flat_map(|g| &g.rows)
            .map(|r| r.id)
            .collect();
        let unique: BTreeSet<AxiomIdDto> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "{iri}: an axiom in two groups");
        let snapshot = open.core.snapshots().latest();
        let iri_value = model::iri(iri);
        let expected: BTreeSet<AxiomIdDto> = snapshot
            .documents()
            .flat_map(|d| {
                let doc = d.id();
                d.store()
                    .by_iri(&iri_value)
                    .map(move |key| model::AxiomId { doc, key }.into())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            unique, expected,
            "{iri}: every axiom that mentions it, once"
        );
    }
}

/// Every usage of every entity names where it is edited, and the owner's view holds the axiom outside its usages:
/// the entity's description, the general class axioms or the header of the ontology view.
#[test]
fn usage_owners_place_outside_usages() {
    use api::view::{DocumentPart, OwnerDto};
    use std::collections::HashMap;
    let acme = open(&corpus("acme-mfg"));
    let pizza = open(&corpus("pizza/pizza.ttl"));
    for open in [&acme, &pizza] {
        let snapshot = open.core.snapshots().latest();
        let iris: BTreeSet<String> = snapshot
            .documents()
            .flat_map(|d| {
                d.store()
                    .declared_iris()
                    .map(|(_, iri)| iri.to_string())
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut held: HashMap<String, BTreeSet<AxiomIdDto>> = HashMap::new();
        let mut outside_usages = |iri: &str| -> BTreeSet<AxiomIdDto> {
            held.entry(iri.to_owned())
                .or_insert_with(|| {
                    let view = open
                        .core
                        .view_entity(iri)
                        .unwrap_or_else(|e| panic!("{iri}: {e}"));
                    view.sections
                        .iter()
                        .filter(|s| s.id != "usages")
                        .flat_map(|s| &s.groups)
                        .flat_map(|g| &g.rows)
                        .map(|r| r.id)
                        .collect()
                })
                .clone()
        };
        let mut usages = 0;
        for iri in &iris {
            let view = open
                .core
                .view_entity(iri)
                .unwrap_or_else(|e| panic!("{iri}: {e}"));
            let rows: Vec<Row> = view
                .sections
                .iter()
                .filter(|s| s.id != "usages")
                .flat_map(|s| &s.groups)
                .flat_map(|g| &g.rows)
                .cloned()
                .collect();
            assert!(
                rows.iter().all(|r| r.owners.is_empty()),
                "{iri}: owners outside the usages"
            );
            for usage in view
                .sections
                .iter()
                .filter(|s| s.id == "usages")
                .flat_map(|s| &s.groups)
                .flat_map(|g| &g.rows)
            {
                usages += 1;
                for owner in &usage.owners {
                    match owner {
                        OwnerDto::Entity { iri: owner, .. } => {
                            assert_ne!(owner, iri, "a view does not own its own usage");
                            assert!(
                                outside_usages(owner).contains(&usage.id),
                                "{iri}: {} not in the view of {owner}",
                                plain(usage)
                            );
                        }
                        OwnerDto::Document { doc, part, .. } => {
                            let view = open
                                .core
                                .view_ontology((*doc).into())
                                .unwrap_or_else(|e| panic!("{e}"));
                            let ids: Vec<AxiomIdDto> = match part {
                                DocumentPart::GeneralClassAxioms => view.general_class_axiom_ids,
                                DocumentPart::Header => {
                                    view.header.annotations.iter().map(|r| r.id).collect()
                                }
                            };
                            assert!(ids.contains(&usage.id), "{iri}: {}", plain(usage));
                        }
                    }
                }
            }
        }
        assert!(usages > 100, "{usages} usages");
    }
}

/// `value` with the corpus folder written as `<corpus>`, `/` as path separator and axiom keys left out, so snapshots
/// fit every machine and run: keys follow the order in which Horned-OWL returns components, which varies.
fn portable(value: Value, root: &str) -> Value {
    match value {
        Value::String(text) => {
            let escaped = root.replace('\\', "/");
            Value::String(text.replace('\\', "/").replace(&escaped, "<corpus>"))
        }
        Value::Array(items) => Value::Array(items.into_iter().map(|v| portable(v, root)).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| {
                    if k == "key" && v.is_u64() {
                        (k, Value::String("[key]".to_owned()))
                    } else {
                        (k, portable(v, root))
                    }
                })
                .collect(),
        ),
        other => other,
    }
}

/// `value` as pretty JSON for a snapshot, portable.
fn json(value: &impl serde::Serialize) -> String {
    let root = corpus("");
    let mut value = portable(
        serde_json::to_value(value).unwrap_or_else(|e| panic!("{e}")),
        root.as_str().trim_end_matches(['/', '\\']),
    );
    unmarked(&mut value);
    serde_json::to_string_pretty(&value).unwrap_or_else(|e| panic!("{e}"))
}

/// Takes the marks of annotations out of `value`: they are hashes, which another build of the program may make anew.
fn unmarked(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            if let Some(mark) = fields.get_mut("mark") {
                assert!(mark.is_string(), "{mark}");
                *mark = Value::from("…");
            }
            fields.values_mut().for_each(unmarked);
        }
        Value::Array(items) => items.iter_mut().for_each(unmarked),
        _ => {}
    }
}

#[test]
fn entity_view_acme_machine() {
    let open = open(&corpus("acme-mfg"));
    let view = open
        .core
        .view_entity(MACHINE)
        .unwrap_or_else(|e| panic!("{e}"));
    insta::assert_snapshot!(json(&view));
}

#[test]
fn entity_view_pizza_margherita() {
    let open = open(&corpus("pizza/pizza.ttl"));
    let view = open
        .core
        .view_entity(MARGHERITA)
        .unwrap_or_else(|e| panic!("{e}"));
    insta::assert_snapshot!(json(&view));
}

#[test]
fn ontology_view_acme_mfg() {
    let open = open(&corpus("acme-mfg"));
    let mfg = doc(&open, "mfg.ttl");
    let view = open
        .core
        .view_ontology(mfg)
        .unwrap_or_else(|e| panic!("{e}"));
    let imports: Vec<&str> = view.imports.iter().map(|i| i.iri.as_str()).collect();
    assert!(
        imports.contains(&BFO.replace("bfo-core", "bfo").as_str()),
        "{imports:?}"
    );
    insta::assert_snapshot!(json(&view));
}

#[test]
fn open_twice_and_views_without_project_fail_cleanly() {
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        core.view_entity(MACHINE),
        Err(ApiError::NoProject)
    ));
    assert!(matches!(core.check(), Err(ApiError::NoProject)));
    let (_dir, open) = with_bfo();
    let again = open
        .core
        .open_project(&corpus("acme-mfg"), &OpenOptions::default())
        .err()
        .unwrap_or_else(|| panic!("second open"));
    assert!(matches!(again, ApiError::AlreadyOpen));
    assert!(matches!(
        open.core.view_entity("http://example.org/nowhere"),
        Err(ApiError::UnknownEntity(_))
    ));
    assert!(matches!(
        open.core.cancel_task(tasks::TaskId::from_raw(12_345)),
        Err(ApiError::UnknownTask(12_345))
    ));
}

/// `a` imports `b`, `b` imports `c`, `c` imports `a` again and an IRI that does not resolve: the ontology view of
/// `a` lists `c` with its import path, the way back to `a` as a cycle and the unresolved import.
#[test]
fn indirect_imports_show_path_and_cycle() {
    let dir = folder();
    let ontology = |name: &str, imports: &[&str]| {
        let imports: Vec<String> = imports
            .iter()
            .map(|i| format!("    owl:imports <http://example.org/{i}> ;\n"))
            .collect();
        format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n\
             <http://example.org/{name}> a owl:Ontology ;\n{}    owl:versionInfo \"1\" .\n",
            imports.concat()
        )
    };
    for (name, imports) in [("a", &["b"][..]), ("b", &["c"]), ("c", &["a", "missing"])] {
        let path = dir.path.join(format!("{name}.ttl"));
        fs::write(&path, ontology(name, imports)).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    let open = open(&dir.path);
    let a = doc(&open, "a.ttl");
    let view = open.core.view_ontology(a).unwrap_or_else(|e| panic!("{e}"));
    let direct: Vec<(&str, Option<DocIdDto>)> = view
        .imports
        .iter()
        .map(|i| (i.iri.as_str(), i.resolved))
        .collect();
    assert_eq!(
        direct,
        vec![("http://example.org/b", Some(doc(&open, "b.ttl").into()))]
    );
    assert!(matches!(
        view.imports[0].source,
        api::view::ImportSource::ProjectFile { .. }
    ));
    let indirect: Vec<(&str, Vec<&str>, bool, bool)> = view
        .indirect_imports
        .iter()
        .map(|i| {
            (
                i.iri.trim_start_matches("http://example.org/"),
                i.via
                    .iter()
                    .map(|v| v.trim_start_matches("http://example.org/"))
                    .collect(),
                i.resolved.is_some(),
                i.cycle,
            )
        })
        .collect();
    assert_eq!(
        indirect,
        vec![
            ("c", vec!["b", "c"], true, false),
            ("a", vec!["b", "c", "a"], true, true),
            ("missing", vec!["b", "c", "missing"], false, false),
        ]
    );
    let closure = view
        .header
        .metrics
        .iter()
        .find(|m| m.name.english() == "Imports Closure")
        .map(|m| m.value);
    assert_eq!(closure, Some(3));
}

#[test]
fn self_import_is_no_indirect_import() {
    let dir = folder();
    let ontology = |name: &str, import: &str| {
        format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .

             <http://example.org/{name}> a owl:Ontology ;
    owl:imports <http://example.org/{import}> .
"
        )
    };
    // b imports itself; a imports b: the closure of a is a and b, without a cycle.
    for (name, import) in [("a", "b"), ("b", "b")] {
        let path = dir.path.join(format!("{name}.ttl"));
        fs::write(&path, ontology(name, import)).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    let open = open(&dir.path);
    let (a, b) = (doc(&open, "a.ttl"), doc(&open, "b.ttl"));
    let view = open.core.view_ontology(a).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.indirect_imports, vec![]);
    // b shows its own import as it is in its file, resolved to itself.
    let view = open.core.view_ontology(b).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.imports.len(), 1);
    assert_eq!(view.imports[0].resolved, Some(b.into()));
    assert_eq!(view.indirect_imports, vec![]);
}

/// The options of `open`, to open another project in its core: offline with its cache.
fn again(open: &Open, replace: bool, discard_unsaved: bool) -> OpenOptions {
    OpenOptions {
        offline: true,
        cache: Some(open._cache.path.join("cache")),
        replace,
        discard_unsaved,
        ..OpenOptions::default()
    }
}

fn close(open: &Open) -> RevisionDto {
    open.core
        .close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"))
}

fn ids(info: &ProjectInfo) -> BTreeSet<DocId> {
    info.documents.iter().map(|d| d.id).collect()
}

#[test]
fn revisions_keep_rising_across_close_and_open() {
    let pizza = corpus("pizza/pizza.ttl");
    let open = open(&pizza);
    model_events(&open.events);
    let closed = close(&open);
    assert!(closed > open.info.revision);
    let reopened = open
        .core
        .open_project(&pizza, &again(&open, false, false))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(reopened.revision > closed);
    let events = model_events(&open.events);
    let revisions: Vec<RevisionDto> = events.iter().map(|e| e.revision).collect();
    assert!(revisions.windows(2).all(|w| w[0] < w[1]), "{revisions:?}");
    assert_eq!(events.first().map(|e| e.revision), Some(closed));
    // An answer about the old project is older than any about the new one, and the UI drops it.
    let view = open
        .core
        .view_entity(MARGHERITA)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(view.revision >= reopened.revision);
}

#[test]
fn doc_ids_are_not_reused_after_close() {
    let pizza = corpus("pizza/pizza.ttl");
    let open = open(&pizza);
    let old = ids(&open.info);
    close(&open);
    let reopened = open
        .core
        .open_project(&pizza, &again(&open, false, false))
        .unwrap_or_else(|e| panic!("{e}"));
    let new = ids(&reopened);
    assert!(old.is_disjoint(&new), "{old:?} {new:?}");
    for doc in old {
        assert!(
            matches!(
                open.core.view_ontology(doc),
                Err(ApiError::UnknownDocument(d)) if d == doc
            ),
            "{doc}"
        );
    }
}

#[test]
fn stale_transaction_from_closed_project_is_rejected() {
    let (dir, open) = with_bfo();
    let view = open
        .core
        .view_entity(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"));
    let id = row(&view, "class.subClassOf", "A").id;
    close(&open);
    open.core
        .open_project(&dir.path.join("project"), &again(&open, false, false))
        .unwrap_or_else(|e| panic!("{e}"));
    let stale = open.core.execute(tx(
        "Delete B SubClassOf A",
        view.revision,
        vec![CommandDto::RemoveComponent { id }],
    ));
    assert!(matches!(stale, Err(ApiError::Rejected(_))), "{stale:?}");
    // The reopened project is unchanged.
    let view = open
        .core
        .view_entity(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"));
    row(&view, "class.subClassOf", "A");
}

#[test]
fn open_replace_switches_project_in_one_call() {
    let open = open(&corpus("acme-mfg"));
    let old = ids(&open.info);
    open.core
        .view_entity(MACHINE)
        .unwrap_or_else(|e| panic!("{e}"));
    model_events(&open.events);
    let pizza = open
        .core
        .open_project(&corpus("pizza/pizza.ttl"), &again(&open, true, false))
        .unwrap_or_else(|e| panic!("{e}"));
    open.core
        .wait_for_sources()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(old.is_disjoint(&ids(&pizza)));
    // Views, the check and the tasks know only Pizza.
    assert!(matches!(
        open.core.view_entity(MACHINE),
        Err(ApiError::UnknownEntity(_))
    ));
    open.core
        .view_entity(MARGHERITA)
        .unwrap_or_else(|e| panic!("{e}"));
    let check = open.core.check().unwrap_or_else(|e| panic!("{e}"));
    assert!(
        check.diagnostics.iter().all(|d| d
            .locations
            .iter()
            .all(|l| !l.file.as_str().contains("acme-mfg"))),
        "{:?}",
        check.diagnostics
    );
    let snapshot = open.core.snapshots().latest();
    let docs: BTreeSet<DocId> = snapshot.documents().map(|d| d.id()).collect();
    assert_eq!(docs, ids(&pizza));
    assert!(
        open.core
            .tasks()
            .tasks
            .iter()
            .all(|t| !t.title.english().contains("mfg") && !t.title.english().contains("acme")),
        "{:?}",
        open.core.tasks()
    );
    // Closing came first, in its own revision, then the new project.
    let events = model_events(&open.events);
    let removed = events
        .iter()
        .position(|e| !e.documents_removed.is_empty())
        .unwrap_or_else(|| panic!("no close event: {events:?}"));
    let added = events
        .iter()
        .position(|e| !e.documents_added.is_empty())
        .unwrap_or_else(|| panic!("no open event: {events:?}"));
    assert!(removed < added);
    assert_eq!(events[removed].label.english(), "Close acme-mfg");
    assert_eq!(events[added].label.english(), "Open pizza.ttl");
}

#[test]
fn open_replace_refuses_unsaved_changes_without_discard() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    remove_b_sub_a(&open);
    let pizza = corpus("pizza/pizza.ttl");
    let refused = open.core.open_project(&pizza, &again(&open, true, false));
    assert!(
        matches!(&refused, Err(ApiError::UnsavedChanges { docs }) if docs == &vec![main]),
        "{refused:?}"
    );
    let dto = ErrorDto::from(refused.err().unwrap_or_else(|| panic!("refused")));
    assert_eq!(dto.code, ErrorCode::UnsavedChanges);
    assert_eq!(dto.unsaved, Some(Box::from([DocIdDto::from(main)])));
    let closing = open.core.close_project(&CloseOptions::default());
    assert!(
        matches!(closing, Err(ApiError::UnsavedChanges { .. })),
        "{closing:?}"
    );
    // Nothing changed: the project is still open, with its change.
    let view = open
        .core
        .view_entity(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(view.documents.iter().any(|d| d.dirty));
    open.core
        .open_project(&pizza, &again(&open, true, true))
        .unwrap_or_else(|e| panic!("{e}"));
    open.core
        .view_entity(MARGHERITA)
        .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn open_replace_checks_the_target_before_closing() {
    let (dir, open) = with_bfo();
    let missing = dir.path.join("missing");
    let result = open.core.open_project(&missing, &again(&open, true, false));
    assert!(matches!(result, Err(ApiError::Open(_))), "{result:?}");
    open.core
        .view_entity(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("still open: {e}"));
    // Without `replace`, opening another project stays refused.
    let again_open = open
        .core
        .open_project(&corpus("pizza/pizza.ttl"), &again(&open, false, false));
    assert!(matches!(again_open, Err(ApiError::AlreadyOpen)));
}

#[test]
fn a_change_of_the_current_ontology_names_the_new_one() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    model_events(&open.events);
    for current in [None, Some(main)] {
        open.core
            .execute(TransactionDto {
                label: api::foreign("Set Working Ontology"),
                commands: vec![CommandDto::SetCurrentOntology {
                    doc: current.map(DocIdDto::from),
                }],
                expected: open.core.snapshots().latest().revision().into(),
            })
            .unwrap_or_else(|e| panic!("{e}"));
        let events = model_events(&open.events);
        let [changed] = events.as_slice() else {
            panic!("one event: {events:?}");
        };
        assert!(changed.current_ontology);
        assert_eq!(changed.current, current.map(DocIdDto::from));
    }
}

#[test]
fn close_event_names_removed_documents() {
    let (_dir, open) = with_bfo();
    model_events(&open.events);
    let closed = close(&open);
    let events = model_events(&open.events);
    let [changed] = events.as_slice() else {
        panic!("one event: {events:?}");
    };
    let docs: Vec<DocIdDto> = open.info.documents.iter().map(|d| d.id.into()).collect();
    assert_eq!(changed.revision, closed);
    assert_eq!(changed.label.english(), "Close project");
    assert_eq!(changed.documents_removed, docs);
    assert_eq!(changed.changed_docs, docs);
    assert!(changed.current_ontology, "main.ttl was current");
    assert_eq!(changed.current, None);
    assert!(changed.rerender);
    assert!(changed.documents_added.is_empty() && changed.axioms.removed.is_empty());
}

#[test]
fn close_without_project_fails_cleanly() {
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        core.close_project(&CloseOptions::default()),
        Err(ApiError::NoProject)
    ));
    let (_dir, open) = with_bfo();
    close(&open);
    assert!(matches!(
        open.core.close_project(&CloseOptions::default()),
        Err(ApiError::NoProject)
    ));
    assert!(matches!(
        open.core.view_entity(MACHINE),
        Err(ApiError::NoProject)
    ));
    assert!(matches!(open.core.check(), Err(ApiError::NoProject)));
    assert!(matches!(
        open.core.current_ontology(),
        Err(ApiError::NoProject)
    ));
    // Undo has nothing left: the steps of the closed project went with it.
    let state = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state.undo, None);
}

/// Import columns: source, where it resolved from, referenced entities, axioms,
/// title; an unresolved import says why; indirect imports with all their paths.
#[test]
fn import_columns() {
    use api::view::ImportSource;
    let acme = open(&corpus("acme-mfg"));
    let mfg = doc(&acme, "mfg.ttl");
    let view = acme
        .core
        .view_ontology(mfg)
        .unwrap_or_else(|e| panic!("{e}"));
    let bfo = view
        .imports
        .iter()
        .find(|i| i.iri.ends_with("bfo/2020/bfo.owl"))
        .unwrap_or_else(|| panic!("bfo: {:?}", view.imports));
    assert!(
        matches!(bfo.source, ImportSource::Catalog { .. }),
        "{:?}",
        bfo.source
    );
    assert_eq!(bfo.info.path.as_deref(), Some("imports/bfo-2020.owl"));
    assert_eq!(bfo.info.title.as_deref(), Some("BFO 2020"));
    let referenced = bfo.info.referenced.unwrap_or_else(|| panic!("loaded"));
    assert!(referenced > 0, "mfg uses BFO classes");
    let bfo_doc = doc(&acme, "bfo-2020.owl");
    let snapshot = acme.core.snapshots().latest();
    let axioms = snapshot
        .document(bfo_doc)
        .map(|d| d.store().len())
        .unwrap_or_default();
    assert!(referenced <= axioms);
    assert_eq!(bfo.info.reason, None);
    // Offline and not in the cache (time, prov-o); a catalog entry to a missing file (qa).
    let time = view
        .imports
        .iter()
        .find(|i| i.iri == "http://www.w3.org/2006/time")
        .unwrap_or_else(|| panic!("time"));
    assert_eq!(time.source, ImportSource::Unresolved { catalog: None });
    assert_eq!(time.info.referenced, None);
    assert!(
        time.info
            .reason
            .as_ref()
            .is_some_and(|r| r.english().contains("Offline")),
        "{:?}",
        time.info
    );
    let qa = view
        .imports
        .iter()
        .find(|i| i.iri.contains("/qa/"))
        .unwrap_or_else(|| panic!("qa"));
    assert!(
        qa.info
            .reason
            .as_ref()
            .is_some_and(|r| r.english().contains("missing file")),
        "{:?}",
        qa.info
    );

    // mfg-de imports mfg, which imports BFO: one path, through mfg.
    let de = doc(&acme, "mfg-de.ttl");
    let view = acme
        .core
        .view_ontology(de)
        .unwrap_or_else(|e| panic!("{e}"));
    let indirect = view
        .indirect_imports
        .iter()
        .find(|i| i.iri.ends_with("bfo/2020/bfo.owl"))
        .unwrap_or_else(|| panic!("indirect bfo: {:?}", view.indirect_imports));
    assert_eq!(indirect.paths, vec![indirect.via.clone()]);
    assert_eq!(indirect.via[0], "https://w3id.org/acme/mfg");
    assert_eq!(indirect.info.title.as_deref(), Some("BFO 2020"));
    assert!(indirect.info.referenced.is_some());
}

/// Prefix rows count the different IRIs of the document in their namespace; Functional Syntax predefines `owl`,
/// `rdf`, `rdfs` and `xsd`, read-only while the document does not set them.
#[test]
fn prefix_usages_and_built_in() {
    let dir = folder();
    let text = "Prefix(:=<http://example.org/o#>)\n\
                Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
                Ontology(<http://example.org/o>\n\
                Declaration(Class(:A))\n\
                Declaration(Class(:B))\n\
                SubClassOf(:A :B)\n\
                SubClassOf(:A <http://www.w3.org/2002/07/owl#Thing>)\n\
                AnnotationAssertion(rdfs:label :A \"a\")\n\
                )\n";
    let path = dir.path.join("o.ofn");
    fs::write(&path, text).unwrap_or_else(|e| panic!("{e}"));
    let open = open(&dir.path);
    let o = doc(&open, "o.ofn");
    let view = open.core.view_ontology(o).unwrap_or_else(|e| panic!("{e}"));
    let rows: Vec<(&str, usize, bool)> = view
        .prefixes
        .iter()
        .map(|p| (p.name.as_str(), p.usages, p.built_in))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("", 2, false),
            ("owl", 1, true),
            ("rdf", 0, true),
            ("rdfs", 1, false),
            ("xsd", 0, true),
        ]
    );
    // Turtle declares what it uses: nothing is built in.
    let acme = open_acme_mfg_view();
    assert!(acme.prefixes.iter().all(|p| !p.built_in));
}

fn open_acme_mfg_view() -> api::view::OntologyView {
    let acme = open(&corpus("acme-mfg"));
    let mfg = doc(&acme, "mfg.ttl");
    acme.core
        .view_ontology(mfg)
        .unwrap_or_else(|e| panic!("{e}"))
}

/// Import and prefix rows carry their origin: direct imports are rows of the document, editable with it;
/// the documents they resolved to are named; built-in prefixes are read-only.
#[test]
fn import_and_prefix_rows_carry_origin() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    let bfo = doc(&open, "bfo-core.owl");
    let view = open
        .core
        .view_ontology(main)
        .unwrap_or_else(|e| panic!("{e}"));
    let import = &view.imports[0];
    assert_eq!(import.row.provenance.doc, main.into());
    assert!(import.row.provenance.editable);
    assert_eq!(import.resolved, Some(bfo.into()));
    assert!(
        view.documents
            .iter()
            .any(|d| d.id == bfo.into() && !d.editable)
    );
    let view = open
        .core
        .view_ontology(bfo)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!view.doc.editable, "BFO lies outside the project");
    assert!(view.imports.iter().all(|i| !i.row.provenance.editable));
}

/// Entity-view sections and ontology views of `mfg.ttl` and `pizza.ttl`:
/// usages with their owners, imports with their columns, prefixes with their usages.
#[test]
fn sections_acme_and_pizza() {
    const ACME: &str = "https://w3id.org/acme/mfg#";
    const PIZZA: &str = "http://www.co-ode.org/ontologies/pizza/pizza.owl#";
    let acme = open(&corpus("acme-mfg"));
    let pizza = open(&corpus("pizza/pizza.ttl"));
    let mut views = serde_json::Map::new();
    for (open, base, name) in [
        (&acme, ACME, "Machine"),
        (&acme, ACME, "hasComponent"),
        (&acme, ACME, "cnc_mill_03"),
        (&acme, ACME, "TemperatureCelsius"),
        (&acme, ACME, "safetyNote"),
        (&pizza, PIZZA, "Margherita"),
        (&pizza, PIZZA, "hasTopping"),
        (&pizza, PIZZA, "Italy"),
    ] {
        let view = open
            .core
            .view_entity(&format!("{base}{name}"))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        views.insert(
            name.to_owned(),
            serde_json::to_value(&view.sections).unwrap_or_else(|e| panic!("{e}")),
        );
    }
    for (open, file) in [(&acme, "mfg.ttl"), (&pizza, "pizza.ttl")] {
        let mut view = open
            .core
            .view_ontology(doc(open, file))
            .unwrap_or_else(|e| panic!("{e}"));
        // Metrics have separate assertions; keep this snapshot focused on sections.
        view.header.metrics.clear();
        views.insert(
            file.to_owned(),
            serde_json::to_value(&view).unwrap_or_else(|e| panic!("{e}")),
        );
    }
    insta::assert_snapshot!(json(&Value::Object(views)));
}

/// Popups and entity views name the origin of entities declared only in read-only documents.
#[test]
fn popup_names_read_only_origin() {
    let (_dir, open) = with_bfo();
    let bfo = doc(&open, "bfo-core.owl");
    let entity = "http://purl.obolibrary.org/obo/BFO_0000001";
    let popup = open
        .core
        .view_reference(entity, None)
        .unwrap_or_else(|e| panic!("{e}"));
    let from = popup.imported_from.unwrap_or_else(|| panic!("imported"));
    assert_eq!(from.doc.id, bfo.into());
    assert!(!from.title.is_empty());
    let view = open
        .core
        .view_entity(entity)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.imported_from.map(|f| f.doc.id), Some(bfo.into()));
    // Declared in main.ttl too: not imported.
    let both = "http://purl.obolibrary.org/obo/BFO_0000040";
    let popup = open
        .core
        .view_reference(both, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(popup.imported_from, None);
    // The document's popup says how its import resolved.
    let document = open
        .core
        .view_document(bfo)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        document.source,
        Some(api::view::ImportSource::Catalog { .. })
    ));
}

/// An IRI outside the signature has its namespace but no kinds or description.
#[test]
fn iri_popup_outside_signature() {
    let (_dir, open) = with_bfo();
    let popup = open
        .core
        .view_reference(&format!("{MAIN}Nowhere"), None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(popup.kinds.is_empty());
    assert_eq!(popup.namespace, MAIN);
    assert_eq!((popup.usages, popup.axioms.len()), (0, 0));
    assert_eq!(popup.imported_from, None);
}

/// A namespace popup lists its prefixes and the document's IRIs in it.
#[test]
fn namespace_popup() {
    let (_dir, open) = with_bfo();
    let main = doc(&open, "main.ttl");
    let popup = open
        .core
        .view_namespace(main, MAIN)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(popup.prefixes, vec![String::new()]);
    assert_eq!(popup.usages, 3, ":A, :B, :C");
    let obo = open
        .core
        .view_namespace(main, "http://purl.obolibrary.org/obo/")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(obo.prefixes, vec!["obo".to_owned()]);
    assert_eq!(obo.usages, 2, "BFO_0000040 and the import of BFO core");
}

/// Import paths include alternate routes and mark a return to the starting document as a cycle.
#[test]
fn import_paths_with_cycle() {
    let dir = folder();
    let ontology = |name: &str, imports: &[&str]| {
        let imports: String = imports
            .iter()
            .map(|i| format!(" ;\n    owl:imports <http://e/{i}>"))
            .collect();
        format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/{name}> a owl:Ontology{imports} .\n"
        )
    };
    for (name, imports) in [
        ("a", &["b", "d"][..]),
        ("b", &["c"][..]),
        ("d", &["c"][..]),
        ("c", &["a"][..]),
    ] {
        fs::write(
            dir.path.join(format!("{name}.ttl")),
            ontology(name, imports),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
    let open = open(&dir.path);
    let a = doc(&open, "a.ttl");
    let c = open
        .core
        .view_import_paths(a, "http://e/c")
        .unwrap_or_else(|e| panic!("{e}"));
    let names: Vec<Vec<&str>> = c
        .paths
        .iter()
        .map(|p| p.iter().map(|s| s.name.as_str()).collect())
        .collect();
    assert_eq!(names, vec![vec!["b", "c"], vec!["d", "c"]]);
    assert!(!c.cycle);
    assert!(c.doc.is_some());
    let back = open
        .core
        .view_import_paths(a, "http://e/a")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(back.cycle, "c imports a again");
    assert_eq!(back.paths[0].last().map(|s| s.name.as_str()), Some("a"));
    // A direct import: the import itself is its path.
    let b = open
        .core
        .view_import_paths(a, "http://e/b")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(b.paths.len(), 1);
    assert_eq!(b.paths[0].len(), 1);
}

/// The popup of an entity: deprecated, the first axioms of its description with their group, „+n“, the number
/// of usages.
#[test]
fn entity_popup_deprecated_and_imported() {
    let dir = folder();
    fs::write(
        dir.path.join("o.ttl"),
        "@prefix : <http://e/o#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         <http://e/o> a owl:Ontology .\n\
         :A a owl:Class ; owl:deprecated true ; rdfs:subClassOf :B , :C , :D , :E ; owl:disjointWith :F .\n\
         :B a owl:Class . :C a owl:Class . :D a owl:Class . :E a owl:Class . :F a owl:Class .\n\
         :G a owl:Class ; rdfs:subClassOf :A .\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let open = open(&dir.path);
    let popup = open
        .core
        .view_reference("http://e/o#A", None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(popup.deprecated);
    assert_eq!(popup.imported_from, None, "the project's own");
    let axioms: Vec<(String, String)> = popup
        .axioms
        .iter()
        .map(|a| {
            let text: String = a.tokens.iter().map(|t| t.text()).collect();
            (a.group.english(), text)
        })
        .collect();
    assert_eq!(
        axioms,
        vec![
            ("SubClass Of".to_owned(), "B".to_owned()),
            ("SubClass Of".to_owned(), "C".to_owned()),
            ("SubClass Of".to_owned(), "D".to_owned()),
        ]
    );
    assert_eq!(popup.more_axioms, 2, "E and Disjoint With F");
    assert_eq!(popup.usages, 1, "G SubClassOf A");
}

#[test]
fn deprecated_popup_agrees_with_analysis() {
    // What `owl:deprecated` says counts as the analysis reads it: a true value without a language tag.
    for (value, deprecated) in [
        ("\"true\"@en", false),
        ("\"true\"", true),
        ("\"1\"^^xsd:boolean", true),
        ("\"false\"", false),
    ] {
        let dir = folder();
        fs::write(
            dir.path.join("o.ofn"),
            format!(
                "Prefix(:=<http://e/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) AnnotationAssertion(owl:deprecated :A {value}) SubClassOf(:B :A))"
            ),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let open = open(&dir.path);
        let popup = open
            .core
            .view_reference("http://e/A", None)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(popup.deprecated, deprecated, "popup for {value}");
        let used = open
            .core
            .check()
            .unwrap_or_else(|e| panic!("{e}"))
            .diagnostics
            .iter()
            .any(|d| d.rule == "owl.deprecated-usage");
        assert_eq!(used, deprecated, "analysis for {value}");
    }
}

/// Ontology views and document popups report import provenance; an ontology no import leads to has no source.
/// The popup lists annotations of the chosen properties: those the settings order first, then the others in the order
/// of the choice.
#[test]
fn ontology_view_source_and_popup_annotations() {
    let open = open(&corpus("acme-mfg"));
    let bfo = doc(&open, "bfo-2020.owl");
    let main = doc(&open, "mfg-de.ttl");
    let view = open
        .core
        .view_ontology(bfo)
        .unwrap_or_else(|e| panic!("{e}"));
    let Some(api::view::ImportSource::Catalog { catalog, file, .. }) = &view.source else {
        panic!("BFO comes through the catalog: {:?}", view.source);
    };
    assert_eq!(catalog.path().file_name(), Some("catalog-v001.xml"));
    assert_eq!(file.path().file_name(), Some("bfo-2020.owl"));
    assert_eq!(view.cached, None);
    let patch = open
        .core
        .view_ontology_patch(bfo, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(patch.source, view.source);
    let top = open
        .core
        .view_ontology(main)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(top.source, None, "no import leads to mfg-de");

    let mfg = doc(&open, "mfg.ttl");
    let popup = open
        .core
        .view_document(mfg)
        .unwrap_or_else(|e| panic!("{e}"));
    let properties: Vec<&str> = popup
        .annotations
        .iter()
        .map(|a| a.cell.property.text())
        .collect();
    let first = |name: &str| {
        properties
            .iter()
            .position(|p| *p == name)
            .unwrap_or_else(|| panic!("{name} in {properties:?}"))
    };
    assert!(first("rdfs:label") < first("rdfs:comment"));
    assert!(first("rdfs:comment") < first("dcterms:title"));
    assert!(first("dcterms:title") < first("dcterms:description"));
    assert!(first("dcterms:creator") < first("owl:versionInfo"));
    assert!(
        !properties.contains(&"dcterms:created"),
        "only the chosen properties: {properties:?}"
    );
}

#[test]
fn the_import_path_shows_only_when_it_is_indirect() {
    let dir = folder();
    for (name, body) in [
        ("a", "Import(<http://e/b>) Import(<http://e/c>)"),
        ("b", "Import(<http://e/c>)"),
        ("c", "Declaration(Class(<http://e/X>))"),
    ] {
        fs::write(
            dir.path.join(format!("{name}.ofn")),
            format!("Ontology(<http://e/{name}> {body})"),
        )
        .unwrap();
    }
    let project = open(&dir.path);
    let paths = |file| {
        project
            .core
            .view_reference("http://e/X", Some(doc(&project, file).into()))
            .unwrap()
            .paths
    };
    assert!(paths("b.ofn").is_empty());
    assert_eq!(paths("a.ofn").iter().map(Vec::len).collect::<Vec<_>>(), [2]);
}

#[test]
fn reference_view_import_paths() {
    const OBJECT: &str = "http://purl.obolibrary.org/obo/BFO_0000030";
    let acme = open(&corpus("acme-mfg"));
    let snapshot = acme.core.snapshots().latest();
    let mfg = snapshot
        .documents()
        .find(|d| d.path().ends_with("mfg.ttl"))
        .unwrap_or_else(|| panic!("mfg.ttl"))
        .id();
    let without = acme
        .core
        .view_reference(OBJECT, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(without.paths.is_empty());
    let declared = without
        .declared_in
        .as_ref()
        .unwrap_or_else(|| panic!("declared"))
        .id;
    let view = acme
        .core
        .view_reference(OBJECT, Some(mfg.into()))
        .unwrap_or_else(|e| panic!("{e}"));
    // mfg imports BFO directly. The header names it without a redundant path.
    assert_eq!(view.declared_in.as_ref().map(|d| d.id), Some(declared));
    assert!(view.paths.is_empty());
    let own = acme
        .core
        .view_reference(OBJECT, Some(declared))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(own.paths.is_empty());
}

#[test]
fn same_problem_from_two_documents_is_listed_once() {
    let acme = open(&corpus("acme-mfg"));
    let all = acme
        .core
        .check()
        .unwrap_or_else(|e| panic!("{e}"))
        .diagnostics;
    let mut seen = std::collections::HashSet::new();
    for d in &all {
        let mut places: Vec<String> = d
            .locations
            .iter()
            .map(|l| format!("{}:{:?}", l.file, l.range))
            .collect();
        places.sort();
        let key = format!("{}|{}|{places:?}", d.rule, d.message.english());
        assert!(
            seen.insert(key),
            "twice: {} {}",
            d.rule,
            d.message.english()
        );
    }
}
