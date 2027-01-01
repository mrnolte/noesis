//! Core integration tests: the current ontology, inline editing, patches of views, the context
//! popup, literals and the source view.

mod common;

use common::{Folder, folder};
use std::fs;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use api::dto::{
    AppliedDto, AxiomIdDto, CommandDto, DocIdDto, ErrorCode, ErrorDto, RevisionDto, TransactionDto,
};
use api::edit::{FieldEditDto, FieldPart, FieldTarget, FieldValueDto};
use api::literal::{TextBlock, TextRun};
use api::source::{InputDto, TextEditDto};
use api::view::{EntityView, FieldKind, LinkTarget, NestedAnnotation, Row, ValueTypeDto, ViewRef};
use api::{ApiError, Core, CurrentOntology, DocId, Event, ModelChanged, OpenOptions, ProjectInfo};
use camino::{Utf8Path, Utf8PathBuf};

const MAIN: &str = "http://example.org/main#";

const MAIN_TTL: &str = r#"@prefix : <http://example.org/main#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix obo: <http://purl.obolibrary.org/obo/> .

<http://example.org/main> a owl:Ontology ;
    owl:imports <http://example.org/extra> , <http://purl.obolibrary.org/obo/bfo/2020/bfo-core.owl> .

obo:BFO_0000040 a owl:Class .

:A a owl:Class .

:B a owl:Class ;
    rdfs:subClassOf :A ;
    rdfs:label "B"@en ;
    rdfs:comment "Like **A**, see <http://example.org/main#C> and :A; also http://example.org/main#hasPart." .

[] a owl:Axiom ;
    owl:annotatedSource :B ;
    owl:annotatedProperty rdfs:subClassOf ;
    owl:annotatedTarget :A ;
    rdfs:comment "Because." .

:C a owl:Class ;
    rdfs:subClassOf obo:BFO_0000040 .

:hasPart a owl:ObjectProperty .
"#;

const EXTRA_TTL: &str = r#"@prefix : <http://example.org/main#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/extra> a owl:Ontology .

:B rdfs:label "B extra"@de .
"#;

const CATALOG: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://purl.obolibrary.org/obo/bfo/2020/bfo-core.owl" uri="../lib/bfo-core.owl"/>
    <uri name="http://example.org/extra" uri="extra.ttl"/>
</catalog>
"#;

fn corpus(path: &str) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from_path_buf(testkit::corpus_dir())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    resolver::absolute(&dir.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

struct Open {
    core: Core,
    info: ProjectInfo,
    events: Receiver<Event>,
    _cache: Folder,
    _dir: Option<Folder>,
}

fn open_with(target: &Utf8Path, current: Option<CurrentOntology>) -> Open {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    let cache = folder();
    let info = core
        .open_project(
            target,
            &OpenOptions {
                offline: true,
                cache: Some(cache.path.join("cache")),
                current,
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    // Source-dependent assertions need the asynchronous mapping to finish.
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    Open {
        core,
        info,
        events,
        _cache: cache,
        _dir: None,
    }
}

fn open(target: &Utf8Path) -> Open {
    open_with(target, None)
}

/// `project/main.ttl` importing `project/extra.ttl` and BFO core from `lib/` (read-only).
fn project() -> Open {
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
    write(project.join("extra.ttl"), EXTRA_TTL);
    write(project.join("catalog-v001.xml"), CATALOG);
    let bfo = fs::read(corpus("acme-mfg/imports/bfo-core.owl")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(lib.join("bfo-core.owl"), bfo).unwrap_or_else(|e| panic!("{e}"));
    let mut open = open(&project);
    open._dir = Some(dir);
    open
}

fn doc(open: &Open, file: &str) -> DocId {
    open.info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded: {:?}", open.info.documents))
}

fn entity(open: &Open, name: &str) -> EntityView {
    open.core
        .view_entity(&format!("{MAIN}{name}"))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn rows<'a>(view: &'a EntityView, group: &str) -> Vec<&'a Row> {
    view.sections
        .iter()
        .flat_map(|s| &s.groups)
        .filter(|g| g.id == group)
        .flat_map(|g| &g.rows)
        .collect()
}

fn plain(row: &Row) -> String {
    row.tokens.iter().map(|t| t.text()).collect()
}

fn row<'a>(view: &'a EntityView, group: &str, text: &str) -> &'a Row {
    rows(view, group)
        .into_iter()
        .find(|r| plain(r) == text)
        .unwrap_or_else(|| panic!("no row `{text}` in {group}: {:#?}", rows(view, group)))
}

fn edit(target: FieldTarget, value: FieldValueDto, expected: RevisionDto) -> FieldEditDto {
    FieldEditDto {
        target,
        value,
        expected,
    }
}

fn text(text: &str) -> FieldValueDto {
    FieldValueDto::Text {
        text: text.to_owned(),
    }
}

fn row_target(id: AxiomIdDto, subject: &str) -> FieldTarget {
    FieldTarget::Row {
        id,
        annotation: None,
        subject: Some(format!("{MAIN}{subject}")),
    }
}

fn model_events(events: &Receiver<Event>) -> Vec<ModelChanged> {
    let mut out = Vec::new();
    while let Ok(event) = events.recv_timeout(Duration::from_millis(200)) {
        if let Event::ModelChanged(changed) = event {
            out.push(changed);
        }
    }
    out
}

fn current(open: &Open) -> Option<DocId> {
    open.core.snapshots().latest().current_ontology()
}

#[test]
fn a_keyword_typed_twice_is_no_class() {
    let open = project();
    let view = entity(&open, "C");
    let add = |typed: &str| {
        open.core.edit_field(edit(
            FieldTarget::AddToEntity {
                doc: current(&open).map(Into::into),
                iri: format!("{MAIN}C"),
                group: "class.subClassOf".to_owned(),
            },
            text(typed),
            view.revision,
        ))
    };
    for typed in ["A and and", "A and (or or B)", "not not", "some"] {
        assert!(add(typed).is_err(), "a keyword became a class: {typed}");
    }
    // Written with the colon of the default prefix it is a name.
    assert!(add("A and :and").is_ok());
}

#[test]
fn links_open_entities_documents_or_the_browser() {
    let open = project();
    let follow = |href: &str| {
        open.core
            .follow_link(href)
            .unwrap_or_else(|e| panic!("{href}: {e}"))
    };
    let main: DocIdDto = doc(&open, "main.ttl").into();
    let extra: DocIdDto = doc(&open, "extra.ttl").into();
    let bfo: DocIdDto = doc(&open, "bfo-core.owl").into();
    assert_eq!(
        follow("http://example.org/main#A"),
        LinkTarget::Entity {
            iri: "http://example.org/main#A".to_owned()
        }
    );
    // By ontology IRI, in angle brackets too, and as the catalog resolves an import.
    assert_eq!(
        follow("<http://example.org/extra>"),
        LinkTarget::Document { doc: extra }
    );
    assert_eq!(
        follow("http://purl.obolibrary.org/obo/bfo/2020/bfo-core.owl"),
        LinkTarget::Document { doc: bfo }
    );
    // A namespace of an ontology of the project.
    assert_eq!(
        follow("http://example.org/main#"),
        LinkTarget::Document { doc: main }
    );
    assert_eq!(
        follow("https://example.com/page"),
        LinkTarget::Web {
            href: "https://example.com/page".to_owned()
        }
    );
    assert_eq!(
        follow("file:///C:/Windows/notepad.exe"),
        LinkTarget::Nothing
    );
}

#[test]
fn entity_outside_the_current_closure_opens() {
    // `extra` is current; its closure is itself. `:A` is only in `main`, which the entities tree lists too.
    let dir = folder();
    let project = dir.path.join("project");
    fs::create_dir_all(&project).unwrap_or_else(|e| panic!("{e}"));
    fs::write(project.join("main.ttl"), MAIN_TTL).unwrap_or_else(|e| panic!("{e}"));
    fs::write(project.join("extra.ttl"), EXTRA_TTL).unwrap_or_else(|e| panic!("{e}"));
    let open = open_with(
        &project,
        Some(CurrentOntology {
            ontology_iri: Some("http://example.org/extra".to_owned()),
            path: None,
        }),
    );
    assert_eq!(current(&open), Some(doc(&open, "extra.ttl")));
    let a = entity(&open, "A");
    assert!(
        a.documents.iter().any(|d| d.name == "main"),
        "{:?}",
        a.documents
    );
    let popup = open
        .core
        .view_reference("http://example.org/main#A", None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!popup.kinds.is_empty(), "the popup knows it too");
    // An entity the closure mentions shows the rows of the other documents too, marked as outside the closure:
    // a problem there has its place in the view.
    let b = entity(&open, "B");
    let main = doc(&open, "main.ttl");
    let rows: Vec<_> = b
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.rows)
        .collect();
    assert!(rows.iter().any(|r| r.provenance.outside), "{rows:?}");
    assert!(
        rows.iter()
            .all(|r| r.provenance.outside == (r.provenance.doc == main.into())),
        "{rows:?}"
    );
}

#[test]
fn open_sets_current_ontology() {
    // A folder: the root of its imports, here acme's mfg-de, which imports mfg.
    let acme = open(&corpus("acme-mfg"));
    assert_eq!(current(&acme), Some(doc(&acme, "mfg-de.ttl")));
    assert_eq!(acme.info.current, Some(doc(&acme, "mfg-de.ttl").into()));
    let (root, hint) = acme
        .core
        .current_ontology()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(root, corpus("acme-mfg"));
    let hint = hint.unwrap_or_else(|| panic!("a current ontology"));
    assert_eq!(
        hint.ontology_iri.as_deref(),
        Some("https://w3id.org/acme/mfg-de")
    );
    // The one that was current last time, found by its ontology IRI.
    let last = CurrentOntology {
        ontology_iri: Some("https://w3id.org/acme/mfg".to_owned()),
        path: Some("nowhere.ttl".into()),
    };
    let again = open_with(&corpus("acme-mfg"), Some(last));
    assert_eq!(current(&again), Some(doc(&again, "mfg.ttl")));
    // A file: the file itself.
    let file = open(&corpus("acme-mfg/ontologies/mfg.ttl"));
    assert_eq!(current(&file), Some(doc(&file, "mfg.ttl")));
    // One event for loading, naming the current ontology; then one per source text mapped.
    let events = model_events(&file.events);
    let (loaded, texts): (Vec<_>, Vec<_>) =
        events.iter().partition(|e| !e.documents_added.is_empty());
    let [loaded] = loaded.as_slice() else {
        panic!("one event for loading: {events:?}");
    };
    assert!(loaded.current_ontology && loaded.rerender);
    assert!(
        texts
            .iter()
            .all(|e| !e.texts.is_empty() && !e.current_ontology),
        "{events:?}"
    );
}

/// The ontology that was current last time, found by its path written in another spelling of the same file.
#[test]
fn remembered_current_ontology_is_found_by_any_spelling_of_its_path() {
    for spelt in ["ontologies/./mfg.ttl", "imports/../ontologies/mfg.ttl"] {
        let last = CurrentOntology {
            ontology_iri: None,
            path: Some(spelt.into()),
        };
        let again = open_with(&corpus("acme-mfg"), Some(last));
        assert_eq!(current(&again), Some(doc(&again, "mfg.ttl")), "{spelt}");
    }
}

#[test]
fn added_row_goes_to_current_ontology() {
    let open = project();
    let main = doc(&open, "main.ttl");
    assert_eq!(current(&open), Some(main));
    let view = entity(&open, "C");
    let group = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .find(|g| g.id == "class.subClassOf")
        .unwrap_or_else(|| panic!("group"));
    assert_eq!(group.add, Some(FieldKind::Expression));
    let applied = open
        .core
        .edit_field(edit(
            FieldTarget::AddToEntity {
                doc: current(&open).map(Into::into),
                iri: format!("{MAIN}C"),
                group: "class.subClassOf".to_owned(),
            },
            text("hasPart some A"),
            view.revision,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(applied.created.len(), 1);
    assert_eq!(applied.created[0].doc, DocIdDto::from(main));
    let view = entity(&open, "C");
    let added = row(&view, "class.subClassOf", "hasPart some A");
    assert_eq!(added.id, applied.created[0]);
    // An annotation into the current ontology too.
    let applied = open
        .core
        .edit_field(edit(
            FieldTarget::AddToEntity {
                doc: current(&open).map(Into::into),
                iri: format!("{MAIN}C"),
                group: "annotations".to_owned(),
            },
            FieldValueDto::Annotation {
                property: Some("rdfs:label".to_owned()),
                value: Some("Ce".to_owned()),
                value_type: Some(ValueTypeDto::Language {
                    tag: "fr".to_owned(),
                }),
            },
            view.revision,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let view = entity(&open, "C");
    let label = row(&view, "annotations", "rdfs:label \"Ce\"@fr");
    assert_eq!(label.id, applied.created[0]);
}

#[test]
fn field_edit_keeps_axiom_id_and_annotations() {
    let open = project();
    let view = entity(&open, "B");
    let before = row(&view, "class.subClassOf", "A").clone();
    assert_eq!(before.annotations.len(), 1, "the axiom annotation");
    assert_eq!(before.fields[0].kind, FieldKind::Expression);
    assert_eq!(before.fields[0].text, "A");
    open.core
        .edit_field(edit(
            row_target(before.id, "B"),
            text("A and (hasPart some C)"),
            view.revision,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let view = entity(&open, "B");
    let after = row(&view, "class.subClassOf", "A and (hasPart some C)");
    assert_eq!(after.id, before.id, "the id stays");
    assert_eq!(after.annotations, before.annotations, "annotations stay");
    // Confirmed unchanged: no effect, no event.
    model_events(&open.events);
    let applied = open
        .core
        .edit_field(edit(
            row_target(after.id, "B"),
            text("A and (hasPart some C)"),
            view.revision,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!applied.effect);
    assert!(model_events(&open.events).is_empty());
}

#[test]
fn a_field_is_edited_beside_a_prefix_only_xml_allows() {
    let dir = folder();
    let path = dir.path.join("a.owl");
    let xml = format!(
        "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:owl=\"http://www.w3.org/2002/07/owl#\" xmlns:_3=\"{MAIN}\"\n     \
         xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\">\n    \
         <owl:Ontology rdf:about=\"http://example.org/o\"/>\n    <owl:Class rdf:about=\"{MAIN}A\"/>\n    \
         <owl:Class rdf:about=\"{MAIN}C\"/>\n    <owl:Class rdf:about=\"{MAIN}B\">\n        \
         <rdfs:subClassOf rdf:resource=\"{MAIN}A\"/>\n    </owl:Class>\n</rdf:RDF>\n"
    );
    fs::write(&path, xml).unwrap_or_else(|e| panic!("{e}"));
    let open = open(&dir.path);
    let view = entity(&open, "B");
    let id = rows(&view, "class.subClassOf")[0].id;
    let typed = format!("<{MAIN}A> or <{MAIN}C>");
    open.core
        .edit_field(edit(row_target(id, "B"), text(&typed), view.revision))
        .unwrap_or_else(|e| panic!("{e}"));
    let view = entity(&open, "B");
    assert_eq!(rows(&view, "class.subClassOf").len(), 1);
    assert_eq!(rows(&view, "class.subClassOf")[0].id, id);
    assert!(plain(rows(&view, "class.subClassOf")[0]).contains(" or "));
}

#[test]
fn field_edit_on_read_only_row_is_rejected() {
    let open = project();
    let view = open
        .core
        .view_entity("http://purl.obolibrary.org/obo/BFO_0000040")
        .unwrap_or_else(|e| panic!("{e}"));
    let read_only = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.rows)
        .find(|r| !r.provenance.editable && r.annotation.is_some())
        .unwrap_or_else(|| panic!("a read-only annotation of BFO: {view:#?}"));
    assert!(read_only.fields.is_empty(), "no field on a read-only row");
    let error = open
        .core
        .edit_field(edit(
            FieldTarget::Row {
                id: read_only.id,
                annotation: None,
                subject: Some("http://purl.obolibrary.org/obo/BFO_0000040".to_owned()),
            },
            FieldValueDto::Annotation {
                property: Some("rdfs:label".to_owned()),
                value: Some("changed".to_owned()),
                value_type: Some(ValueTypeDto::Plain),
            },
            view.revision,
        ))
        .err()
        .unwrap_or_else(|| panic!("BFO is read-only"));
    let dto = ErrorDto::from(&error);
    assert_eq!(dto.code, ErrorCode::Rejected, "{error}");
}

#[test]
fn copy_to_current_ontology() {
    let open = project();
    let main = doc(&open, "main.ttl");
    let view = open
        .core
        .view_entity("http://purl.obolibrary.org/obo/BFO_0000040")
        .unwrap_or_else(|e| panic!("{e}"));
    let read_only = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.rows)
        .find(|r| !r.provenance.editable && r.annotation.is_some())
        .unwrap_or_else(|| panic!("a read-only annotation"));
    let applied = open
        .core
        .copy_to_current(&[read_only.id], view.revision)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(applied.created.len(), 1);
    assert_eq!(applied.created[0].doc, DocIdDto::from(main));
    let snapshot = open.core.snapshots().latest();
    assert_eq!(
        snapshot.component(applied.created[0].into()),
        snapshot.component(read_only.id.into()),
        "the same axiom, annotations included"
    );
}

/// Copying leaves out what the current ontology has already; with nothing left it says so.
#[test]
fn copying_rows_leaves_out_those_the_current_ontology_has() {
    let open = project();
    let main = doc(&open, "main.ttl");
    let view = open
        .core
        .view_entity("http://purl.obolibrary.org/obo/BFO_0000040")
        .unwrap_or_else(|e| panic!("{e}"));
    let ids: Vec<_> = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.rows)
        .filter(|r| !r.provenance.editable && r.annotation.is_some())
        .map(|r| r.id)
        .take(2)
        .collect();
    let [first, second] = ids[..] else {
        panic!("two read-only annotations: {ids:?}")
    };
    let latest = || open.core.snapshots().latest().revision().into();
    let copy = |ids: &[_]| open.core.copy_to_current(ids, latest());
    copy(&[first]).unwrap_or_else(|e| panic!("{e}"));
    let applied = copy(&[first, second]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(applied.created.len(), 1);
    assert_eq!(applied.created[0].doc, DocIdDto::from(main));
    let snapshot = open.core.snapshots().latest();
    assert_eq!(
        snapshot.component(applied.created[0].into()),
        snapshot.component(second.into())
    );
    let none = copy(&[first, second]);
    assert!(matches!(none, Err(ApiError::Invalid(_))), "{none:?}");
}

#[test]
fn field_edit_on_changed_axiom_conflicts() {
    let open = project();
    let view = entity(&open, "B");
    let id = row(&view, "class.subClassOf", "A").id;
    // Someone else changes the axiom first.
    open.core
        .edit_field(edit(row_target(id, "B"), text("C"), view.revision))
        .unwrap_or_else(|e| panic!("{e}"));
    let error = open
        .core
        .edit_field(edit(
            row_target(id, "B"),
            text("hasPart some C"),
            view.revision,
        ))
        .err()
        .unwrap_or_else(|| panic!("planned on an older revision of the same axiom"));
    let dto = ErrorDto::from(&error);
    assert!(
        matches!(
            dto.rejection.as_deref(),
            Some(api::dto::RejectionDto::Conflict { .. })
        ),
        "{dto:?}"
    );
}

#[test]
fn field_parse_error_is_structured() {
    let open = project();
    let view = entity(&open, "B");
    let id = row(&view, "class.subClassOf", "A").id;
    for (typed, range) in [
        ("hasPart some", Some((12, 12))),
        ("A and nope:Ä", Some((6, 12))),
        ("A, C", None),
    ] {
        let error = open
            .core
            .edit_field(edit(row_target(id, "B"), text(typed), view.revision))
            .err()
            .unwrap_or_else(|| panic!("`{typed}` does not read"));
        let ApiError::Field(field) = &error else {
            panic!("a field error: {error:?}");
        };
        assert_eq!(field.part, FieldPart::Text);
        assert_eq!(
            field.range.map(|r| (r.from, r.to)),
            range,
            "{typed}: {field:?}"
        );
        let dto = ErrorDto::from(&error);
        assert_eq!(dto.code, ErrorCode::Field);
        assert_eq!(dto.field.as_deref(), Some(field));
    }
    // An unknown prefix of the property is an error of the property.
    let label = row(&view, "annotations", "rdfs:label \"B\"@en").id;
    let error = open
        .core
        .edit_field(edit(
            FieldTarget::Row {
                id: label,
                annotation: None,
                subject: None,
            },
            FieldValueDto::Annotation {
                property: Some("nope:label".to_owned()),
                value: Some("B".to_owned()),
                value_type: Some(ValueTypeDto::Plain),
            },
            view.revision,
        ))
        .err()
        .unwrap_or_else(|| panic!("unknown prefix"));
    assert!(
        matches!(&error, ApiError::Field(f) if f.part == FieldPart::Property),
        "{error:?}"
    );
}

/// The labels and comments of `B` as `text@type`, sorted.
fn values_of_b(open: &Open) -> Vec<String> {
    let view = entity(open, "B");
    let mut out: Vec<String> = rows(&view, "annotations")
        .into_iter()
        .filter_map(|row| row.annotation.as_ref())
        .map(|cell| format!("{} {}", cell.value.text, cell.value.type_label))
        .collect();
    out.sort();
    out
}

#[test]
fn several_annotations_take_one_value_type_in_one_step() {
    let node = "@prefix : <http://example.org/main#> .\n\
        @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
        @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
        <http://example.org/main> a owl:Ontology .\n\
        :B a owl:Class ; rdfs:label \"B\"@en ; rdfs:seeAlso _:node .\n\
        _:node a owl:NamedIndividual .\n";
    let dir = folder();
    fs::write(dir.path.join("main.ttl"), node).unwrap_or_else(|e| panic!("{e}"));
    let open = open(&dir.path.join("main.ttl"));
    let language = |tag: &str| ValueTypeDto::Language {
        tag: tag.to_owned(),
    };
    for (value, tag) in [("B", "de"), ("Bee", "de")] {
        let revision = entity(&open, "B").revision;
        let target = FieldTarget::AddToEntity {
            doc: current(&open).map(Into::into),
            iri: format!("{MAIN}B"),
            group: "annotations".to_owned(),
        };
        let value = FieldValueDto::Annotation {
            property: Some("rdfs:label".to_owned()),
            value: Some(value.to_owned()),
            value_type: Some(language(tag)),
        };
        open.core
            .edit_field(edit(target, value, revision))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let before = values_of_b(&open);
    let view = entity(&open, "B");
    let (nodes, literals): (Vec<&Row>, Vec<&Row>) =
        rows(&view, "annotations").into_iter().partition(|r| {
            r.annotation
                .as_ref()
                .is_some_and(|a| a.value.value_type == ValueTypeDto::Anonymous)
        });
    let ids: Vec<AxiomIdDto> = literals.iter().map(|r| r.id).collect();
    // An anonymous individual is no text: its node would be lost.
    let with_node = [ids.clone(), vec![nodes[0].id]].concat();
    let refused = open
        .core
        .change_value_types(&with_node, &language("fr"), view.revision);
    assert!(matches!(refused, Err(ApiError::Field(_))), "{refused:?}");
    assert_eq!(values_of_b(&open), before);
    assert!(ids.len() >= 3, "{before:?}");
    // One value that is no IRI: none changes.
    let refused = open
        .core
        .change_value_types(&ids, &ValueTypeDto::Iri, view.revision);
    assert!(matches!(refused, Err(ApiError::Field(_))), "{refused:?}");
    assert_eq!(values_of_b(&open), before);
    // "B"@en and "B"@de say the same then.
    let applied = open
        .core
        .change_value_types(&ids, &language("fr"), view.revision)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(applied.effect);
    let after = values_of_b(&open);
    let french = after.iter().filter(|v| v.ends_with("@fr")).count();
    assert_eq!(french, ids.len() - 1, "{after:?}");
    assert_eq!(
        after.iter().filter(|v| *v == "B @fr").count(),
        1,
        "{after:?}"
    );
    assert!(after.contains(&"Bee @fr".to_owned()), "{after:?}");
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(values_of_b(&open), before);
}

#[test]
fn value_type_iri_takes_only_an_iri() {
    let open = project();
    let view = entity(&open, "B");
    let label = row(&view, "annotations", "rdfs:label \"B\"@en").id;
    let target = || FieldTarget::Row {
        id: label,
        annotation: None,
        subject: None,
    };
    let as_iri = |value: &str| FieldValueDto::Annotation {
        property: Some("rdfs:label".to_owned()),
        value: Some(value.to_owned()),
        value_type: Some(ValueTypeDto::Iri),
    };
    // A literal whose text is no IRI keeps its value: the type change does not make one of it with the default
    // prefix.
    let error = open
        .core
        .edit_field(edit(target(), as_iri("B"), view.revision))
        .err()
        .unwrap_or_else(|| panic!("no IRI"));
    assert!(
        matches!(&error, ApiError::Field(f) if f.part == FieldPart::Text && f.message.english().contains("`B` is no valid IRI")),
        "{error:?}"
    );
    let view = entity(&open, "B");
    let same = row(&view, "annotations", "rdfs:label \"B\"@en");
    assert_eq!(same.id, label, "unchanged");
    // A prefixed name is an IRI.
    open.core
        .edit_field(edit(target(), as_iri(":B"), view.revision))
        .unwrap_or_else(|e| panic!("{e}"));
    let view = entity(&open, "B");
    let cell = rows(&view, "annotations")
        .into_iter()
        .find_map(|r| {
            r.annotation
                .as_ref()
                .filter(|a| a.value.type_label == "IRI")
        })
        .unwrap_or_else(|| panic!("IRI value: {:#?}", rows(&view, "annotations")));
    assert_eq!(cell.value.text, format!("{MAIN}B"));
}

#[test]
fn axiom_annotation_edit() {
    let open = project();
    let view = entity(&open, "B");
    let axiom = row(&view, "class.subClassOf", "A");
    let nested = &axiom.annotations[0];
    assert_eq!(nested.path, vec![0]);
    assert_eq!(nested.cell.value.text, "Because.");
    assert_eq!(nested.fields[0].kind, FieldKind::Annotation);
    let id = axiom.id;
    let mark = Some(nested.mark.clone());
    open.core
        .edit_field(edit(
            FieldTarget::Row {
                id,
                annotation: mark,
                subject: None,
            },
            FieldValueDto::Annotation {
                property: Some("rdfs:comment".to_owned()),
                value: Some("Because of A.".to_owned()),
                value_type: Some(ValueTypeDto::Language {
                    tag: "en".to_owned(),
                }),
            },
            view.revision,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let view = entity(&open, "B");
    let axiom = row(&view, "class.subClassOf", "A");
    assert_eq!(axiom.id, id, "same axiom");
    assert_eq!(axiom.annotations[0].cell.value.text, "Because of A.");
    assert_eq!(axiom.annotations[0].cell.value.type_label, "@en");
    // A nested annotation of the annotation (depth 2), then removed again.
    let mark = Some(axiom.annotations[0].mark.clone());
    open.core
        .edit_field(edit(
            FieldTarget::AddAnnotation {
                id,
                annotation: mark,
            },
            FieldValueDto::Annotation {
                property: Some("rdfs:seeAlso".to_owned()),
                value: Some("<http://example.org/main#C>".to_owned()),
                value_type: Some(ValueTypeDto::Iri),
            },
            view.revision,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let view = entity(&open, "B");
    let axiom = row(&view, "class.subClassOf", "A");
    let inner = &axiom.annotations[0].annotations[0];
    assert_eq!(inner.path, vec![0, 0]);
    assert_eq!(inner.cell.value.text, format!("{MAIN}C"));
    let mark = Some(inner.mark.clone());
    open.core
        .edit_field(edit(
            FieldTarget::Row {
                id,
                annotation: mark,
                subject: None,
            },
            FieldValueDto::Delete,
            view.revision,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let view = entity(&open, "B");
    assert!(
        row(&view, "class.subClassOf", "A").annotations[0]
            .annotations
            .is_empty()
    );
}

/// An annotation is named by what it says: another one that takes its place is not edited for it.
#[test]
fn an_edit_of_an_annotation_never_reaches_another_one() {
    let open = project();
    let axiom = || row(&entity(&open, "B"), "class.subClassOf", "A").clone();
    let id = axiom().id;
    let note = |value: &str| FieldValueDto::Annotation {
        property: Some("rdfs:comment".to_owned()),
        value: Some(value.to_owned()),
        value_type: Some(ValueTypeDto::Plain),
    };
    let send = |target: FieldTarget, value: FieldValueDto| {
        let revision = entity(&open, "B").revision;
        open.core.edit_field(edit(target, value, revision))
    };
    let add = |value: &str| {
        let target = FieldTarget::AddAnnotation {
            id,
            annotation: None,
        };
        send(target, note(value)).unwrap_or_else(|e| panic!("{e}"));
    };
    let of = |annotation: &NestedAnnotation| FieldTarget::Row {
        id,
        annotation: Some(annotation.mark.clone()),
        subject: None,
    };
    let texts = || -> Vec<String> {
        let annotations = axiom().annotations;
        annotations.into_iter().map(|a| a.cell.value.text).collect()
    };
    let at = |text: &str| -> NestedAnnotation {
        let annotations = axiom().annotations;
        let found = annotations.into_iter().find(|a| a.cell.value.text == text);
        found.unwrap_or_else(|| panic!("no {text}"))
    };
    for text in ["b", "d"] {
        add(text);
    }
    let (first, edited) = (at("b"), at("d"));
    let place = edited.path.clone();

    // One before it goes, and one comes: it has another place, and the edit still finds it.
    send(of(&first), FieldValueDto::Delete).unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(at("d").path, place);
    send(of(&edited), note("e")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(texts(), ["Because.", "e"]);
    let edited = at("e");
    add("c");
    assert_ne!(at("e").path, edited.path);
    send(of(&edited), note("f")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(texts(), ["Because.", "c", "f"]);

    // It goes itself: nothing else is changed, deleted or annotated for it.
    let gone = at("c");
    send(of(&gone), FieldValueDto::Delete).unwrap_or_else(|e| panic!("{e}"));
    let left = axiom().annotations;
    let to = FieldTarget::AddAnnotation {
        id,
        annotation: Some(gone.mark.clone()),
    };
    let edits = [
        (of(&gone), note("x")),
        (of(&gone), FieldValueDto::Delete),
        (to, note("x")),
    ];
    for (target, value) in edits {
        let error = send(target, value).err().unwrap_or_else(|| panic!("taken"));
        assert!(error.to_string().contains("no longer exists"), "{error}");
        assert_eq!(axiom().annotations, left);
    }
}

/// An edit names the part that was typed in; the rest is that of the annotation it is for.
#[test]
fn an_edit_of_one_part_of_an_annotation_leaves_the_others() {
    let open = project();
    let axiom = || row(&entity(&open, "B"), "class.subClassOf", "A").clone();
    let id = axiom().id;
    let send = |target: FieldTarget, value: FieldValueDto| {
        let revision = entity(&open, "B").revision;
        open.core.edit_field(edit(target, value, revision))
    };
    let part = |property: Option<&str>, value: Option<&str>, value_type: Option<ValueTypeDto>| {
        FieldValueDto::Annotation {
            property: property.map(str::to_owned),
            value: value.map(str::to_owned),
            value_type,
        }
    };
    let de = ValueTypeDto::Language {
        tag: "de".to_owned(),
    };
    let to_axiom = FieldTarget::AddAnnotation {
        id,
        annotation: None,
    };
    send(
        to_axiom.clone(),
        part(Some("rdfs:label"), Some("eins"), Some(de.clone())),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let annotation = |property: &str| -> NestedAnnotation {
        let annotations = axiom().annotations;
        let found = annotations
            .into_iter()
            .find(|a| a.cell.property.text() == property);
        found.unwrap_or_else(|| panic!("no {property}"))
    };
    let says = |property: &str| {
        let cell = annotation(property).cell;
        (cell.value.text, cell.value.value_type)
    };
    let of = |property: &str| FieldTarget::Row {
        id,
        annotation: Some(annotation(property).mark),
        subject: None,
    };
    let edits = [
        (
            part(None, Some("zwei"), None),
            "rdfs:label",
            ("zwei", de.clone()),
        ),
        (
            part(Some("rdfs:seeAlso"), None, None),
            "rdfs:seeAlso",
            ("zwei", de),
        ),
        (
            part(None, None, Some(ValueTypeDto::Plain)),
            "rdfs:seeAlso",
            ("zwei", ValueTypeDto::Plain),
        ),
        (
            part(None, Some(":A"), Some(ValueTypeDto::Iri)),
            "rdfs:seeAlso",
            (&*format!("{MAIN}A"), ValueTypeDto::Iri),
        ),
        // The IRI itself stays, however it is written.
        (
            part(Some("rdfs:label"), None, None),
            "rdfs:label",
            (&*format!("{MAIN}A"), ValueTypeDto::Iri),
        ),
    ];
    let mut property = "rdfs:label";
    for (value, now, (text, value_type)) in edits {
        send(of(property), value).unwrap_or_else(|e| panic!("{e}"));
        property = now;
        assert_eq!(says(property), (text.to_owned(), value_type));
        assert_eq!(axiom().annotations.len(), 2);
    }
    // A new one has nothing to leave: it needs its property.
    let error = send(to_axiom, part(None, Some("x"), None)).err();
    assert!(
        matches!(&error, Some(ApiError::Field(f)) if f.part == FieldPart::Property),
        "{error:?}"
    );
}

/// The answer names the marks as they are after the edit: also those of the annotations around the changed one and
/// inside it.
#[test]
fn an_edit_tells_the_marks_it_changed() {
    let dir = folder();
    // RDF does not hold annotations of annotations in every combination.
    let path = dir.path.join("notes.ofn");
    let text = format!(
        "Prefix(:=<{MAIN}>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://example.org/notes>\n\
         Declaration(Class(<{MAIN}A>))\nDeclaration(Class(<{MAIN}B>))\n\
         SubClassOf(Annotation(rdfs:comment \"Because.\") <{MAIN}B> <{MAIN}A>)\n)\n"
    );
    fs::write(&path, text).unwrap_or_else(|e| panic!("{e}"));
    let open = open(&path);
    let axiom = || row(&entity(&open, "B"), "class.subClassOf", "A").clone();
    let id = axiom().id;
    let note = |value: &str| FieldValueDto::Annotation {
        property: Some("rdfs:comment".to_owned()),
        value: Some(value.to_owned()),
        value_type: None,
    };
    let send = |target: FieldTarget, value: FieldValueDto| {
        let revision = entity(&open, "B").revision;
        let applied = open.core.edit_field(edit(target, value, revision));
        applied.unwrap_or_else(|e| panic!("{e}"))
    };
    /// Every annotation of `list` as (text, mark).
    fn all(list: &[NestedAnnotation]) -> Vec<(String, String)> {
        list.iter()
            .flat_map(|a| {
                let own = (a.cell.value.text.clone(), a.mark.clone());
                std::iter::once(own).chain(all(&a.annotations))
            })
            .collect()
    }
    let marks = || all(&axiom().annotations);
    let mark = |text: &str| {
        let found = marks().into_iter().find(|(known, _)| known == text);
        found.unwrap_or_else(|| panic!("no {text}")).1
    };
    let on = |text: &str| FieldTarget::AddAnnotation {
        id,
        annotation: Some(mark(text)),
    };
    let of = |text: &str| FieldTarget::Row {
        id,
        annotation: Some(mark(text)),
        subject: None,
    };
    let to_axiom = FieldTarget::AddAnnotation {
        id,
        annotation: None,
    };
    // One of the axiom's own changes no other.
    assert_eq!(send(to_axiom, note("beside")).renamed, []);
    send(on("beside"), note("in it"));
    send(on("in it"), note("innermost"));

    for (old, new) in [("in it", "in between"), ("beside", "besides")] {
        let before = marks();
        let told = send(of(old), note(new)).renamed;
        let mut expected: Vec<(String, String)> = before
            .iter()
            .filter(|(text, _)| text != "Because.")
            .map(|(text, was)| (was.clone(), mark(if text == old { new } else { text })))
            .collect();
        let mut told: Vec<(String, String)> =
            told.into_iter().map(|m| (m.before, m.after)).collect();
        expected.sort();
        told.sort();
        assert_eq!(told, expected, "{old}");
    }
    // Taken out, it has no mark any more; the one it was in has another.
    let (around, gone) = (mark("besides"), mark("in between"));
    let told = send(of("in between"), FieldValueDto::Delete).renamed;
    assert_eq!(told.len(), 1);
    assert_eq!(
        (&told[0].before, &told[0].after),
        (&around, &mark("besides"))
    );
    assert_ne!(told[0].before, gone);

    // Undone and redone, each is the one it was; one that comes back is no other one.
    let step = |applied: Result<AppliedDto, ApiError>| {
        let told = applied.unwrap_or_else(|e| panic!("{e}")).renamed;
        assert!(told.iter().all(|one| one.axiom == Some(id)), "{told:?}");
        let mut told: Vec<_> = told.into_iter().map(|m| (m.before, m.after)).collect();
        told.sort();
        told
    };
    let now = mark("besides");
    assert_eq!(step(open.core.undo()), [(now.clone(), around.clone())]);
    let before = marks();
    let told = step(open.core.undo());
    let mut expected: Vec<_> = before
        .iter()
        .filter(|(text, _)| text != "Because.")
        .map(|(text, was)| {
            let text = if text == "besides" { "beside" } else { text };
            (was.clone(), mark(text))
        })
        .collect();
    expected.sort();
    assert_eq!(told, expected);
    let mut back: Vec<_> = told.into_iter().map(|(was, is)| (is, was)).collect();
    back.sort();
    assert_eq!(step(open.core.redo()), back);
    assert_eq!(step(open.core.redo()), [(around, now)]);
}

/// A row to add that waited while the last axioms about its entity went.
#[test]
fn a_row_for_an_entity_that_is_gone_does_not_make_it_again() {
    let open = project();
    let add = |name: &str, group: &str, value: FieldValueDto| {
        let revision = open.core.snapshots().latest().revision().into();
        open.core.edit_field(edit(
            FieldTarget::AddToEntity {
                doc: current(&open).map(Into::into),
                iri: format!("{MAIN}{name}"),
                group: group.to_owned(),
            },
            value,
            revision,
        ))
    };
    let label = || FieldValueDto::Annotation {
        property: Some("rdfs:label".to_owned()),
        value: Some("Late".to_owned()),
        value_type: None,
    };
    for (group, value) in [("class.subClassOf", text("A")), ("annotations", label())] {
        let before = open.core.snapshots().latest().revision();
        let refused = add("Gone", group, value);
        assert!(
            matches!(&refused, Err(ApiError::UnknownEntity(iri)) if iri.ends_with("Gone")),
            "{refused:?}"
        );
        assert_eq!(open.core.snapshots().latest().revision(), before);
    }
    // One that is only used, without a declaration, is there.
    add("A", "class.subClassOf", text("Used")).unwrap_or_else(|e| panic!("{e}"));
    add("Used", "annotations", label()).unwrap_or_else(|e| panic!("{e}"));
}

/// A text typed on in the row to add goes to what the add made: there is one axiom, with the later text.
#[test]
fn an_added_row_is_changed_by_what_it_created() {
    let open = project();
    let iri = format!("{MAIN}A");
    let count = || {
        let snapshot = open.core.snapshots().latest();
        let main = snapshot.document(doc(&open, "main.ttl")).unwrap();
        main.store().iter().count()
    };
    let before = count();
    let added = open
        .core
        .edit_field(edit(
            FieldTarget::AddToEntity {
                doc: current(&open).map(Into::into),
                iri: iri.clone(),
                group: "class.subClassOf".to_owned(),
            },
            text("not A"),
            open.core.snapshots().latest().revision().into(),
        ))
        .unwrap();
    assert_eq!(count(), before + 1);
    let changed = open
        .core
        .edit_field(edit(
            FieldTarget::Row {
                id: added.created[0],
                annotation: None,
                subject: Some(iri),
            },
            text("B or A"),
            added.revision,
        ))
        .unwrap();
    assert!(changed.effect);
    assert_eq!(count(), before + 1);
}

/// An add row belongs to the ontology that was the current one when it was filled in.
#[test]
fn an_added_row_goes_to_the_ontology_it_names() {
    let open = project();
    let (main, extra) = (doc(&open, "main.ttl"), doc(&open, "extra.ttl"));
    assert_eq!(current(&open), Some(main));
    let add = |doc: Option<DocIdDto>| {
        open.core.edit_field(edit(
            FieldTarget::AddToEntity {
                doc,
                iri: format!("{MAIN}C"),
                group: "class.subClassOf".to_owned(),
            },
            text("A"),
            entity(&open, "C").revision,
        ))
    };
    let applied = add(Some(extra.into())).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(applied.created[0].doc, extra.into());
    let error = add(None).err();
    assert!(
        matches!(&error, Some(ApiError::Field(f)) if f.part == FieldPart::Field),
        "{error:?}"
    );
}

#[test]
fn model_changed_names_changed_axioms() {
    let open = project();
    let view = entity(&open, "B");
    let id = row(&view, "class.subClassOf", "A").id;
    model_events(&open.events);
    open.core
        .edit_field(edit(row_target(id, "B"), text("C"), view.revision))
        .unwrap_or_else(|e| panic!("{e}"));
    let events = model_events(&open.events);
    let [changed] = events.as_slice() else {
        panic!("one event: {events:?}");
    };
    assert_eq!(changed.axioms.replaced, vec![id]);
    assert!(changed.axioms.added.is_empty() && changed.axioms.removed.is_empty());
    assert!(!changed.rerender, "a row changed, nothing else");
    // A new prefix may change every row.
    let main = doc(&open, "main.ttl");
    open.core
        .execute(TransactionDto {
            label: api::foreign("Prefix"),
            commands: vec![CommandDto::SetPrefix {
                doc: main.into(),
                prefix: "ex".to_owned(),
                namespace: MAIN.to_owned(),
            }],
            expected: changed.revision,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let events = model_events(&open.events);
    assert!(events.iter().all(|e| e.rerender), "{events:?}");
}

#[test]
fn patch_returns_order_and_only_requested_rows() {
    let open = project();
    let view = entity(&open, "B");
    let id = row(&view, "class.subClassOf", "A").id;
    let label = row(&view, "annotations", "rdfs:label \"B\"@en").id;
    let patch = open
        .core
        .view_entity_patch(&format!("{MAIN}B"), &[id])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(patch.revision, view.revision);
    assert_eq!(patch.rows.len(), 1);
    assert_eq!(patch.rows[0], *row(&view, "class.subClassOf", "A"));
    let order: Vec<(String, Vec<AxiomIdDto>)> = patch
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .map(|g| (g.id.clone(), g.ids.clone()))
        .collect();
    let full: Vec<(String, Vec<AxiomIdDto>)> = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .map(|g| (g.id.clone(), g.rows.iter().map(|r| r.id).collect()))
        .collect();
    assert_eq!(order, full, "the order of every group");
    assert!(order.iter().any(|(_, ids)| ids.contains(&label)));
    // The ontology view the same way.
    let main = doc(&open, "main.ttl");
    let ontology = open
        .core
        .view_ontology(main)
        .unwrap_or_else(|e| panic!("{e}"));
    let patch = open
        .core
        .view_ontology_patch(main, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(patch.rows.is_empty());
    assert_eq!(patch.imports, ontology.imports);
    assert_eq!(
        patch.general_class_axioms,
        ontology
            .general_class_axioms
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>()
    );
}

#[test]
fn reference_view_lists_annotations() {
    let open = project();
    let reference = open
        .core
        .view_reference(&format!("{MAIN}B"), None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(reference.name, "B");
    assert_eq!(reference.kinds, vec![api::view::EntityKindDto::Class]);
    assert_eq!(
        reference.declared_in.as_ref().map(|d| d.name.as_str()),
        Some("main")
    );
    assert!(reference.editable);
    let values: Vec<&str> = reference
        .annotations
        .iter()
        .map(|a| a.cell.value.text.as_str())
        .collect();
    assert!(values.contains(&"B"), "{values:?}");
    assert!(
        values.contains(&"B extra"),
        "from the imported document: {values:?}"
    );
    // An IRI that is no entity: no kinds, still a popup.
    let iri = open
        .core
        .view_reference("http://example.org/nothing", None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(iri.kinds.is_empty() && iri.annotations.is_empty());
    let document = open
        .core
        .view_document(doc(&open, "extra.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(document.doc.name, "extra", "named after the ontology IRI");
    assert_eq!(
        document.ontology_iri.as_deref(),
        Some("http://example.org/extra")
    );
    assert_eq!(document.format, "Turtle");
}

fn comment_runs(open: &Open) -> Vec<TextRun> {
    let view = entity(open, "B");
    let comment = rows(&view, "annotations")
        .into_iter()
        .find_map(|r| {
            r.annotation
                .as_ref()
                .filter(|a| a.property.text() == "rdfs:comment")
        })
        .unwrap_or_else(|| panic!("the comment"));
    assert!(comment.value.display.markdown, "rdfs:comment is Markdown");
    fn runs(blocks: &[TextBlock], out: &mut Vec<TextRun>) {
        for block in blocks {
            match block {
                TextBlock::Paragraph { runs, .. } | TextBlock::Heading { runs, .. } => {
                    out.extend(runs.iter().cloned());
                }
                TextBlock::List { items, .. } => items.iter().for_each(|item| runs(item, out)),
                TextBlock::Quote { blocks } => runs(blocks, out),
                TextBlock::Table { head, rows, .. } => {
                    let cells = head.iter().chain(rows.iter().flatten());
                    cells.for_each(|cell| out.extend(cell.iter().cloned()));
                }
                TextBlock::Code { .. } | TextBlock::Rule { .. } => {}
            }
        }
    }
    let mut out = Vec::new();
    runs(&comment.value.display.blocks, &mut out);
    out
}

#[test]
fn markdown_segments() {
    let open = project();
    let runs = comment_runs(&open);
    assert!(
        runs.iter().any(|r| matches!(
            r,
            TextRun::Text { text, bold: true, .. } if text == "A"
        )),
        "**A** is bold: {runs:?}"
    );
    // Plain literals are no Markdown.
    let view = entity(&open, "B");
    let label = row(&view, "annotations", "rdfs:label \"B\"@en");
    let display = &label
        .annotation
        .as_ref()
        .unwrap_or_else(|| panic!("cell"))
        .value
        .display;
    assert!(!display.markdown);
}

#[test]
fn references_in_literals_resolve() {
    let open = project();
    let runs = comment_runs(&open);
    let entities: Vec<(&str, &str)> = runs
        .iter()
        .filter_map(|r| match r {
            TextRun::Entity { iri, text, .. } => Some((iri.as_str(), text.as_str())),
            _ => None,
        })
        .collect();
    let c = format!("{MAIN}C");
    let a = format!("{MAIN}A");
    let has_part = format!("{MAIN}hasPart");
    // `<IRI>` is a Markdown autolink in a Markdown literal; it shows without the brackets.
    assert!(
        entities.contains(&(c.as_str(), "http://example.org/main#C")),
        "{entities:?}"
    );
    assert!(
        entities.contains(&(a.as_str(), ":A")),
        "CURIE: {entities:?}"
    );
    assert!(
        entities.contains(&(has_part.as_str(), "http://example.org/main#hasPart")),
        "bare IRI: {entities:?}"
    );
}

#[test]
fn input_is_coalesced_per_line() {
    let open = project();
    let main = doc(&open, "main.ttl");
    let opened = open
        .core
        .open_source(main, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = &opened.view;
    assert!(source.editable && source.language.as_deref() == Some("turtle"));
    let at = source
        .text
        .find(":A a owl:Class")
        .unwrap_or_else(|| panic!("A"))
        + ":A a owl:Class".len();
    let at = source.text[..at].encode_utf16().count();
    let mut base = source.version;
    let mut seq = 0;
    let mut offset = at;
    for typed in [" ;", "\n    rdfs:label \"A\"", "@en"] {
        seq += 1;
        let result = open
            .core
            .input_text(
                InputDto {
                    editor: opened.editor,
                    seq,
                    base,
                    edits: vec![TextEditDto {
                        from: offset,
                        to: offset,
                        text: typed.to_owned(),
                    }],
                },
                "main",
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(result.applied, "{result:?}");
        assert_eq!(result.seq, seq);
        base = result.version;
        offset += typed.encode_utf16().count();
    }
    let view = entity(&open, "A");
    row(&view, "annotations", "rdfs:label \"A\"@en");
    // The first line is one undo step, the second line another.
    let state = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state.undo_len, 2, "{state:?}");
    // The event names the input.
    let events = model_events(&open.events);
    assert!(
        events.iter().any(|e| e.input.map(|i| i.seq) == Some(3)),
        "{events:?}"
    );
}

#[test]
fn conflict_replans_pending_input() {
    let open = project();
    let main = doc(&open, "main.ttl");
    let opened = open
        .core
        .open_source(main, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = &opened.view;
    // The structured editor changes B (further down) while the source editor still has the old text.
    let view = entity(&open, "B");
    let id = row(&view, "class.subClassOf", "A").id;
    open.core
        .edit_field(edit(row_target(id, "B"), text("C"), view.revision))
        .unwrap_or_else(|e| panic!("{e}"));
    let at = source
        .text
        .find(":hasPart a")
        .unwrap_or_else(|| panic!("hasPart"));
    let at = source.text[..at].encode_utf16().count();
    let result = open
        .core
        .input_text(
            InputDto {
                editor: opened.editor,
                seq: 1,
                base: source.version,
                edits: vec![TextEditDto {
                    from: at,
                    to: at,
                    text: ":D a owl:Class .\n\n".to_owned(),
                }],
            },
            "main",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(result.applied && result.resync.is_none(), "{result:?}");
    entity(&open, "D");
    let view = entity(&open, "B");
    row(&view, "class.subClassOf", "C");
    // Typing where the other change was: the editor takes the core's text.
    let opened = open
        .core
        .open_source(main, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = &opened.view;
    let old_base = source.version;
    let view = entity(&open, "B");
    let id = row(&view, "class.subClassOf", "C").id;
    open.core
        .edit_field(edit(row_target(id, "B"), text("A"), view.revision))
        .unwrap_or_else(|e| panic!("{e}"));
    let at = source
        .text
        .find("rdfs:subClassOf :C")
        .unwrap_or_else(|| panic!("C"))
        + "rdfs:subClassOf :".len();
    let at = source.text[..at].encode_utf16().count();
    let result = open
        .core
        .input_text(
            InputDto {
                editor: opened.editor,
                seq: 2,
                base: old_base,
                edits: vec![TextEditDto {
                    from: at,
                    to: at + 1,
                    text: "X".to_owned(),
                }],
            },
            "main",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!result.applied, "{result:?}");
    let latest = open
        .core
        .view_source(main)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(result.resync.as_deref(), Some(latest.text.as_str()));
}

#[test]
fn input_into_a_read_only_import_comes_back_as_a_draft() {
    // A Turtle import outside the project folder is read-only.
    let dir = folder();
    let project = dir.path.join("project");
    let lib = dir.path.join("lib");
    for path in [&project, &lib] {
        fs::create_dir_all(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    let write = |path: Utf8PathBuf, text: &str| {
        fs::write(&path, text).unwrap_or_else(|e| panic!("{path}: {e}"));
    };
    write(
        project.join("main.ttl"),
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<http://example.org/main> a owl:Ontology ;\n    owl:imports <http://example.org/lib> .\n",
    );
    write(
        project.join("catalog-v001.xml"),
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/lib" uri="../lib/lib.ttl"/>
</catalog>
"#,
    );
    write(
        lib.join("lib.ttl"),
        "@prefix : <http://example.org/lib#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<http://example.org/lib> a owl:Ontology .\n\n:L a owl:Class .\n",
    );
    let mut open = open(&project);
    open._dir = Some(dir);
    let imported = doc(&open, "lib.ttl");
    let opened = open
        .core
        .open_source(imported, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = &opened.view;
    let end = source.text.encode_utf16().count();
    let input = |seq: u64, text: &str| {
        open.core
            .input_text(
                InputDto {
                    editor: opened.editor,
                    seq,
                    base: source.version,
                    edits: vec![TextEditDto {
                        from: end,
                        to: end,
                        text: text.to_owned(),
                    }],
                },
                "main",
            )
            .unwrap_or_else(|e| panic!("{e}"))
    };
    // Not taken, with the reason; what was typed comes back in place.
    let refused = input(1, "\n:M\u{1F600} a owl:Class .\n");
    assert!(!refused.applied, "{refused:?}");
    assert_eq!(refused.resync.as_ref(), Some(&source.text), "{refused:?}");
    assert_eq!(refused.message, source.reason);
    let drafts = refused.drafts.unwrap_or_else(|| panic!("placed"));
    assert_eq!(drafts.len(), 1, "{drafts:?}");
    assert_eq!(
        (drafts[0].at, drafts[0].text.as_str()),
        (end, "\n:M\u{1F600} a owl:Class .\n")
    );
    assert_eq!(refused.version, source.version);
    let unchanged = open
        .core
        .view_source(imported)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(unchanged.text, source.text);
    assert_eq!(unchanged.version, source.version);
    // The base is still the one the editor knows: typed again, it is placed again.
    let again = input(2, "\n:N a owl:Class .\n");
    assert!(!again.applied, "{again:?}");
    assert_eq!(again.drafts.map(|d| d.len()), Some(1));
}

#[test]
fn broken_ranges_in_decorations() {
    let open = project();
    let main = doc(&open, "main.ttl");
    let opened = open
        .core
        .open_source(main, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = &opened.view;
    let at = source
        .text
        .find("rdfs:label \"B\"@en ;")
        .unwrap_or_else(|| panic!("B"))
        + "rdfs:label \"B\"@en ".len();
    let at = source.text[..at].encode_utf16().count();
    let result = open
        .core
        .input_text(
            InputDto {
                editor: opened.editor,
                seq: 1,
                base: source.version,
                edits: vec![TextEditDto {
                    from: at,
                    to: at + 1,
                    text: String::new(),
                }],
            },
            "main",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(result.applied, "{result:?}");
    let length = open
        .core
        .view_source(main)
        .unwrap_or_else(|e| panic!("{e}"))
        .text
        .encode_utf16()
        .count();
    let decorations = open
        .core
        .source_decorations(main, 0, length)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decorations.version, result.version);
    assert_eq!(decorations.broken.len(), 1, "{decorations:?}");
    let broken = &decorations.broken[0];
    assert!(broken.region.from <= broken.range.from && broken.range.to <= broken.region.to);
    assert!(
        broken.message.english().starts_with("Syntax error"),
        "{broken:?}"
    );
    assert!(!decorations.highlights.is_empty() && !decorations.folds.is_empty());
    // Only the visible part.
    let part = open
        .core
        .source_decorations(main, 0, 40)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(part.highlights.len() < decorations.highlights.len());
    assert!(part.highlights.iter().all(|h| h.from <= 40));
}

/// The line of a broken region follows lines a structured edit inserts before it, and its undo.
#[test]
fn broken_line_follows_inserted_lines() {
    let open = project();
    let main = doc(&open, "main.ttl");
    let opened = open
        .core
        .open_source(main, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = &opened.view;
    let at = source
        .text
        .find("rdfs:label \"B\"@en ;")
        .unwrap_or_else(|| panic!("B"))
        + "rdfs:label \"B\"@en ".len();
    let at = source.text[..at].encode_utf16().count();
    let result = open
        .core
        .input_text(
            InputDto {
                editor: opened.editor,
                seq: 1,
                base: source.version,
                edits: vec![TextEditDto {
                    from: at,
                    to: at + 1,
                    text: String::new(),
                }],
            },
            "main",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(result.applied, "{result:?}");
    // The line of the first error as the current text has it.
    let check = |when: &str| {
        let text = open
            .core
            .view_source(main)
            .unwrap_or_else(|e| panic!("{e}"))
            .text;
        let decorations = open
            .core
            .source_decorations(main, 0, usize::MAX)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decorations.broken.len(), 1, "{when}: {decorations:?}");
        let broken = &decorations.broken[0];
        let before: Vec<u16> = text.encode_utf16().take(broken.range.from).collect();
        String::from_utf16_lossy(&before).matches('\n').count() + 1
    };
    let first = check("broken");
    let applied = open
        .core
        .execute(TransactionDto {
            label: api::foreign("Set Prefix"),
            expected: open
                .core
                .view_ontology(main)
                .unwrap_or_else(|e| panic!("{e}"))
                .revision,
            commands: vec![CommandDto::SetPrefix {
                doc: main.into(),
                prefix: "ex".to_owned(),
                namespace: "http://example.org/ex#".to_owned(),
            }],
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(applied.effect, "{applied:?}");
    assert!(check("after the prefix") > first);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(check("after undo"), first);
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(check("after redo") > first);
}

/// After an edit in the structured editor, typing after the closing quote of a header literal of `mfg.ttl` breaks
/// the header block; the ontology keeps its IRI, because the stale id stays.
#[test]
fn broken_header_keeps_ontology_iri() {
    let open = open(&corpus("acme-mfg"));
    let mfg = doc(&open, "mfg.ttl");
    let machine = "https://w3id.org/acme/mfg#Machine";
    let view = open
        .core
        .view_entity(machine)
        .unwrap_or_else(|e| panic!("{e}"));
    let asset = rows(&view, "class.subClassOf")
        .into_iter()
        .find(|r| plain(r) == "Asset")
        .unwrap_or_else(|| panic!("Asset"))
        .id;
    open.core
        .edit_field(edit(
            FieldTarget::Row {
                id: asset,
                annotation: None,
                subject: Some(machine.to_owned()),
            },
            text("Asset and (hasComponent some Spindle)"),
            view.revision,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let opened = open
        .core
        .open_source(mfg, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = &opened.view;
    let title = "dcterms:title \"ACME Manufacturing Ontology\"";
    let at = source.text.find(title).unwrap_or_else(|| panic!("title")) + title.len();
    let at = source.text[..at].encode_utf16().count();
    for (seq, typed) in [(1, "X"), (2, "Y")] {
        let base = open
            .core
            .view_source(mfg)
            .unwrap_or_else(|e| panic!("{e}"))
            .version;
        let offset = at + usize::try_from(seq - 1).unwrap_or(0);
        let result = open
            .core
            .input_text(
                InputDto {
                    editor: opened.editor,
                    seq,
                    base,
                    edits: vec![TextEditDto {
                        from: offset,
                        to: offset,
                        text: typed.to_owned(),
                    }],
                },
                "main",
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(result.applied, "{result:?}");
    }
    let view = open
        .core
        .view_ontology(mfg)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        view.header.ontology_iri.as_deref(),
        Some("https://w3id.org/acme/mfg")
    );
}

#[test]
fn entity_source_separates_class_and_individual_frames() {
    let dir = folder();
    let path = dir.path.join("roles.ofn");
    fs::write(
        &path,
        "Prefix(:=<http://example.org/main#>)
Ontology(<http://example.org/main>
Declaration(Class(:A))
Declaration(Class(:B))
Declaration(NamedIndividual(:B))
SubClassOf(:B :A)
ClassAssertion(:A :B)
)",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let open = open(&path);
    assert_eq!(entity(&open, "B").kinds.len(), 2);
    let source = open
        .core
        .view_entity_source(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"));
    let text = source.text;
    assert!(
        text.contains("SubClassOf:") && text.contains("Types:"),
        "{text}"
    );
    let mut frame = "";
    for line in text.lines() {
        if line.starts_with("Class:") || line.starts_with("Individual:") {
            frame = line;
        }
        if line.trim() == "Types:" {
            assert_eq!(frame, "Individual: B", "wrong frame for types in {text}");
        }
        if line.trim() == "SubClassOf:" {
            assert_eq!(frame, "Class: B", "wrong frame for superclass in {text}");
        }
    }
}

/// The labels in the source of the class `:B` of a file `name` with `text`, in their order there.
fn labels_in_entity_source(name: &str, text: &str) -> Vec<String> {
    let dir = folder();
    let path = dir.path.join(name);
    fs::write(&path, text).unwrap_or_else(|e| panic!("{e}"));
    let source = open(&path)
        .core
        .view_entity_source(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"))
        .text;
    source
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

/// `item` for each of the labels `h` to `a`, joined by `between`.
fn labels_backwards(between: &str, item: impl Fn(char) -> String) -> String {
    let items: Vec<String> = ('a'..='h').rev().map(item).collect();
    items.join(between)
}

#[test]
fn the_source_of_an_entity_has_the_same_order_each_time_its_file_opens() {
    let turtle = format!(
        "@prefix : <{MAIN}> .\n\
         @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         <http://example.org/main> a owl:Ontology .\n\
         :B a owl:Class ; {} .\n",
        labels_backwards(" ; ", |c| format!("rdfs:label \"{c}\""))
    );
    let rdf_xml = format!(
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
         xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
         <owl:Ontology rdf:about=\"http://example.org/main\"/>\n\
         <owl:Class rdf:about=\"{MAIN}B\">{}</owl:Class>\n</rdf:RDF>\n",
        labels_backwards("", |c| format!("<rdfs:label>{c}</rdfs:label>"))
    );
    for (name, text) in [("main.ttl", turtle), ("main.rdf", rdf_xml)] {
        let first = labels_in_entity_source(name, &text);
        assert_eq!(first.len(), 8, "{name}: {first:?}");
        for _ in 0..4 {
            assert_eq!(labels_in_entity_source(name, &text), first, "{name}");
        }
    }
}

#[test]
fn the_source_of_an_entity_follows_a_file_whose_reader_keeps_its_order() {
    let functional = format!(
        "Prefix(:=<{MAIN}>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/main>\nDeclaration(Class(:B))\n{}\n)\n",
        labels_backwards("\n", |c| format!(
            "AnnotationAssertion(rdfs:label :B \"{c}\")"
        ))
    );
    let manchester = format!(
        "Prefix: : <{MAIN}>\nPrefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
         Ontology: <http://example.org/main>\n\nClass: :B\n    Annotations: {}\n",
        labels_backwards(", ", |c| format!("rdfs:label \"{c}\""))
    );
    let owl_xml = format!(
        "<?xml version=\"1.0\"?>\n<Ontology xmlns=\"http://www.w3.org/2002/07/owl#\" \
         ontologyIRI=\"http://example.org/main\">\n\
         <Declaration><Class IRI=\"{MAIN}B\"/></Declaration>\n{}\n</Ontology>\n",
        labels_backwards("\n", |c| format!(
            "<AnnotationAssertion><AnnotationProperty IRI=\"http://www.w3.org/2000/01/rdf-schema#label\"/>\
             <IRI>{MAIN}B</IRI><Literal>{c}</Literal></AnnotationAssertion>"
        ))
    );
    let expected: Vec<String> = ('a'..='h').rev().map(String::from).collect();
    for (name, text) in [
        ("main.ofn", functional),
        ("main.omn", manchester),
        ("main.owx", owl_xml),
    ] {
        assert_eq!(labels_in_entity_source(name, &text), expected, "{name}");
    }
}

#[test]
fn entity_source_lines_carry_origin() {
    let open = project();
    let main = doc(&open, "main.ttl");
    let extra = doc(&open, "extra.ttl");
    let source = open
        .core
        .view_entity_source(&format!("{MAIN}B"))
        .unwrap_or_else(|e| panic!("{e}"));
    let lines: Vec<&str> = source.text.lines().collect();
    assert_eq!(lines.len(), source.lines.len());
    assert_eq!(lines[0], "Class: B", "{}", source.text);
    let origin = |needle: &str| {
        let i = lines
            .iter()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{needle} in\n{}", source.text));
        source.lines[i].doc
    };
    assert_eq!(origin("\"B extra\"@de"), Some(extra.into()));
    assert_eq!(origin("\"B\"@en"), Some(main.into()));
    assert!(!source.highlights.is_empty());
    // Axioms of other frames below the separator: A's view lists `B SubClassOf A`.
    let a = open
        .core
        .view_entity_source(&format!("{MAIN}A"))
        .unwrap_or_else(|e| panic!("{e}"));
    let (own, other) = a
        .text
        .split_once(syntax::OTHER_FRAMES)
        .unwrap_or_else(|| panic!("{}", a.text));
    assert!(!own.contains("Class: B"));
    assert!(other.contains("Class: B"), "{}", a.text);
}

#[test]
fn rdf_xml_source_is_read_only() {
    let open = project();
    let bfo = doc(&open, "bfo-core.owl");
    let source = open.core.view_source(bfo).unwrap_or_else(|e| panic!("{e}"));
    assert!(!source.editable);
    assert_eq!(source.language.as_deref(), Some("rdfxml"));
    assert!(
        source
            .reason
            .is_some_and(|r| r.english().contains("RDF/XML"))
    );
    assert!(!source.text.is_empty());
}

/// Every editable row of the entity and ontology views of acme-mfg and Pizza, confirmed unchanged, has no effect:
/// the text shown reads as the same axiom.
#[test]
fn unchanged_fields_have_no_effect_on_the_corpus() {
    for (target, files) in [
        ("acme-mfg", vec!["mfg.ttl", "mfg-de.ttl"]),
        ("pizza/pizza.ttl", vec!["pizza.ttl"]),
        ("pizza/pizza.omn", vec!["pizza.omn"]),
    ] {
        let open = open(&corpus(target));
        let snapshot = open.core.snapshots().latest();
        let mut iris = std::collections::BTreeSet::new();
        for file in &files {
            let document = snapshot
                .document(doc(&open, file))
                .unwrap_or_else(|| panic!("{file}"));
            for (_, comp) in document.store().iter() {
                if let Some((_, iri)) = model::declared(&comp.component) {
                    iris.insert(iri.to_string());
                }
            }
        }
        let mut checked = 0;
        for iri in &iris {
            let view = open
                .core
                .view_entity(iri)
                .unwrap_or_else(|e| panic!("{iri}: {e}"));
            for row in view
                .sections
                .iter()
                .flat_map(|s| &s.groups)
                .flat_map(|g| &g.rows)
            {
                for field in &row.fields {
                    let value = match field.kind {
                        FieldKind::Expression => text(&field.text),
                        FieldKind::Annotation => {
                            let cell = row.annotation.as_ref().unwrap_or_else(|| panic!("cell"));
                            FieldValueDto::Annotation {
                                property: Some(cell.property.text().to_owned()),
                                value: Some(field.text.clone()),
                                value_type: Some(cell.value.value_type.clone()),
                            }
                        }
                        other => panic!("{other:?} in an entity view"),
                    };
                    let applied = open
                        .core
                        .edit_field(edit(
                            FieldTarget::Row {
                                id: row.id,
                                annotation: None,
                                subject: Some(iri.clone()),
                            },
                            value,
                            view.revision,
                        ))
                        .unwrap_or_else(|e| panic!("{iri}: `{}`: {e}", field.text));
                    assert!(!applied.effect, "{iri}: `{}` changed the axiom", field.text);
                    checked += 1;
                }
            }
        }
        for file in &files {
            let doc = doc(&open, file);
            let view = open
                .core
                .view_ontology(doc)
                .unwrap_or_else(|e| panic!("{e}"));
            for row in &view.header.annotations {
                let cell = row.annotation.as_ref().unwrap_or_else(|| panic!("cell"));
                let applied = open
                    .core
                    .edit_field(edit(
                        FieldTarget::Row {
                            id: row.id,
                            annotation: None,
                            subject: None,
                        },
                        FieldValueDto::Annotation {
                            property: Some(cell.property.text().to_owned()),
                            value: Some(cell.value.text.clone()),
                            value_type: Some(cell.value.value_type.clone()),
                        },
                        view.revision,
                    ))
                    .unwrap_or_else(|e| panic!("{file}: {e}"));
                assert!(!applied.effect);
                checked += 1;
            }
            for import in &view.imports {
                let applied = open
                    .core
                    .edit_field(edit(
                        FieldTarget::Row {
                            id: import.row.id,
                            annotation: None,
                            subject: None,
                        },
                        text(&import.iri),
                        view.revision,
                    ))
                    .unwrap_or_else(|e| panic!("{file}: {e}"));
                assert!(!applied.effect);
                checked += 1;
            }
        }
        assert!(checked > 50, "{target}: only {checked} fields");
    }
}

/// The data of the data view benchmark (`just data-view-bench`): the view of its class has about 10 000 rows from
/// both files, and the patch of 50 moved rows is small. Slow in debug builds, so `--run-ignored`.
#[test]
#[ignore = "builds and loads 1.4 MB of Turtle; run in release"]
fn data_view_has_10000_rows() {
    let sizes = testkit::data_view_bench::Sizes::default();
    assert!(sizes.rows() >= 9_900, "{} rows", sizes.rows());
    data_view_has_the_rows_of(sizes);
}

/// The number of rows the generator reports is that of the view, also without annotated superclasses; small enough
/// for every run.
#[test]
fn data_view_has_the_reported_rows() {
    for annotated in [0, 5] {
        data_view_has_the_rows_of(testkit::data_view_bench::Sizes {
            annotations: 20,
            sub_class_of: 60,
            equivalent: 5,
            disjoint: 5,
            usages: 10,
            annotated,
        });
    }
}

/// Opens the data of `sizes` and compares the rows of its view with those `sizes` reports; reads the patch of the
/// first 50 rows, too.
fn data_view_has_the_rows_of(sizes: testkit::data_view_bench::Sizes) {
    let dir = folder();
    let (a, b) = testkit::data_view_bench::files(sizes);
    fs::write(dir.path.join("a.ttl"), a).unwrap_or_else(|e| panic!("{e}"));
    fs::write(dir.path.join("b.ttl"), b).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        dir.path.join("catalog-v001.xml"),
        testkit::data_view_bench::catalog(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let start = std::time::Instant::now();
    let open = open(&dir.path.join("a.ttl"));
    let loaded = start.elapsed();
    let start = std::time::Instant::now();
    let view = open
        .core
        .view_entity(testkit::data_view_bench::ENTITY)
        .unwrap_or_else(|e| panic!("{e}"));
    let viewed = start.elapsed();
    // Long groups come with their first rows only: the ids name all of them, the UI asks
    // for the others with `view_rows`.
    let all: Vec<AxiomIdDto> = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| g.ids.iter().copied())
        .collect();
    let start = std::time::Instant::now();
    let fetched = open
        .core
        .view_rows(
            &ViewRef::Entity {
                iri: testkit::data_view_bench::ENTITY.into(),
            },
            &all,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let rows: Vec<&Row> = fetched.rows.iter().collect();
    let docs: std::collections::BTreeSet<_> = rows.iter().map(|r| r.provenance.doc).collect();
    println!(
        "loaded in {loaded:?}, view in {viewed:?}, all rows in {:?}, {} rows",
        start.elapsed(),
        rows.len()
    );
    for g in view.sections.iter().flat_map(|s| &s.groups) {
        println!("{} {}/{}", g.id, g.rows.len(), g.ids.len());
    }
    assert_eq!(rows.len(), all.len(), "every id has its row");
    assert_eq!(rows.len(), sizes.rows(), "{sizes:?}");
    assert_eq!(docs.len(), 2, "rows from both files");
    assert!(rows.iter().all(|r| r.provenance.editable));
    let ids: Vec<AxiomIdDto> = rows.iter().take(50).map(|r| r.id).collect();
    let start = std::time::Instant::now();
    let patch = open
        .core
        .view_entity_patch(testkit::data_view_bench::ENTITY, &ids)
        .unwrap_or_else(|e| panic!("{e}"));
    println!("patch in {:?}", start.elapsed());
    assert_eq!(patch.rows.len(), 50);
}

#[test]
fn confirming_an_unchanged_field_named_like_a_keyword_changes_nothing() {
    let dir = folder();
    fs::write(
        dir.path.join("o.ttl"),
        "@prefix : <http://example.org/main#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         <http://example.org/main> a owl:Ontology .\n\
         :B a owl:Class ; rdfs:subClassOf :not , :and , :Some , :value , :12 .\n\
         :not a owl:Class .\n:and a owl:Class .\n:Some a owl:Class .\n:value a owl:Class .\n:12 a owl:Class .\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let open = open(&dir.path);
    let view = entity(&open, "B");
    let supers = rows(&view, "class.subClassOf");
    assert_eq!(supers.len(), 5, "{supers:#?}");
    for row in supers {
        let field = &row.fields[0];
        let applied = open
            .core
            .edit_field(edit(
                row_target(row.id, "B"),
                text(&field.text),
                view.revision,
            ))
            .unwrap_or_else(|e| panic!("{}: {e}", field.text));
        assert!(!applied.effect, "{}", field.text);
    }
}

#[test]
fn toggling_a_characteristic_adds_and_undo_removes_it() {
    let open = project();
    let group = "objectProperty.transitive";
    let view = entity(&open, "hasPart");
    assert!(
        view.sections
            .iter()
            .flat_map(|s| &s.groups)
            .any(|g| g.id == group),
        "no group {group}"
    );
    assert!(rows(&view, group).is_empty());
    let toggle = |on: bool, revision: RevisionDto| {
        open.core.edit_field(edit(
            FieldTarget::AddToEntity {
                doc: current(&open).map(Into::into),
                iri: format!("{MAIN}hasPart"),
                group: group.to_owned(),
            },
            FieldValueDto::Toggle { on },
            revision,
        ))
    };
    let applied = toggle(true, view.revision).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(applied.created.len(), 1);
    let view = entity(&open, "hasPart");
    assert_eq!(rows(&view, group).len(), 1);
    // On again: nothing to do.
    let again = toggle(true, view.revision).unwrap_or_else(|e| panic!("{e}"));
    assert!(again.created.is_empty());
    assert_eq!(rows(&entity(&open, "hasPart"), group).len(), 1);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(rows(&entity(&open, "hasPart"), group).is_empty());
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    let view = entity(&open, "hasPart");
    assert_eq!(rows(&view, group).len(), 1);
    toggle(false, view.revision).unwrap_or_else(|e| panic!("{e}"));
    assert!(rows(&entity(&open, "hasPart"), group).is_empty());
}

#[test]
fn setting_ontology_and_version_iri_round_trips() {
    use api::edit::HeaderField;
    let open = project();
    let main = doc(&open, "main.ttl");
    let header = |open: &Open| {
        let view = open
            .core
            .view_ontology(main)
            .unwrap_or_else(|e| panic!("{e}"));
        (
            view.header.ontology_iri.clone(),
            view.header.version_iri.clone(),
            view.revision,
        )
    };
    let set = |field: HeaderField, value: &str, revision: RevisionDto| {
        open.core
            .edit_field(edit(
                FieldTarget::Header {
                    doc: main.into(),
                    field,
                },
                text(value),
                revision,
            ))
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let (iri, version, revision) = header(&open);
    assert_eq!(iri.as_deref(), Some("http://example.org/main"));
    assert_eq!(version, None);
    set(
        HeaderField::VersionIri,
        "http://example.org/main/1.0",
        revision,
    );
    let (_, version, revision) = header(&open);
    assert_eq!(version.as_deref(), Some("http://example.org/main/1.0"));
    set(
        HeaderField::OntologyIri,
        "http://example.org/renamed",
        revision,
    );
    let (iri, version, _) = header(&open);
    assert_eq!(iri.as_deref(), Some("http://example.org/renamed"));
    assert_eq!(version.as_deref(), Some("http://example.org/main/1.0"));
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    let (iri, version, _) = header(&open);
    assert_eq!(iri.as_deref(), Some("http://example.org/main"));
    assert_eq!(version, None);
}

/// A class and an individual of one IRI, declared in different files: with an import between them each frame has the
/// file that declares it as that kind, and the annotations of the IRI stand once; without, the source is that of the
/// current ontology alone.
#[test]
fn entity_source_frames_name_the_file_of_their_declaration() {
    let prefixes = "Prefix(:=<http://example.org/main#>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)";
    let class = "Declaration(Class(:A)) Declaration(Class(:B)) SubClassOf(:B :A)
AnnotationAssertion(rdfs:label :B \"Bee\")";
    let individual = "Declaration(NamedIndividual(:B)) ClassAssertion(:A :B)";
    for (class_first, imported) in [(true, true), (false, true), (true, false), (false, false)] {
        let dir = folder();
        let import = if imported {
            "Import(<http://example.org/two>)"
        } else {
            ""
        };
        let (one, two) = if class_first {
            (class, individual)
        } else {
            (individual, class)
        };
        for (name, text) in [("one", format!("{import}\n{one}")), ("two", two.to_owned())] {
            fs::write(
                dir.path.join(format!("{name}.ofn")),
                format!("{prefixes}\nOntology(<http://example.org/{name}>\n{text}\n)"),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }
        let open = open(&dir.path);
        let (first, second) = (doc(&open, "one.ofn"), doc(&open, "two.ofn"));
        assert_eq!(
            open.core.snapshots().latest().current_ontology(),
            Some(first)
        );
        let source = open
            .core
            .view_entity_source(&format!("{MAIN}B"))
            .unwrap_or_else(|e| panic!("{e}"));
        let heads: Vec<(&str, Option<DocId>)> = source
            .text
            .lines()
            .zip(&source.lines)
            .filter(|(line, _)| line.ends_with(": B"))
            .map(|(line, origin)| (line, origin.doc.map(DocId::from)))
            .collect();
        let (of_class, of_individual) = if class_first {
            (first, second)
        } else {
            (second, first)
        };
        let mut expected = vec![
            ("Class: B", Some(of_class)),
            ("Individual: B", Some(of_individual)),
        ];
        expected.retain(|(_, doc)| imported || *doc == Some(first));
        assert_eq!(heads, expected, "{}", source.text);
        let labelled = imported || class_first;
        assert_eq!(
            source.text.matches("Bee").count(),
            usize::from(labelled),
            "{}",
            source.text
        );
        let view = entity(&open, "B");
        let outside: Vec<DocId> = view.outside.iter().map(|doc| (*doc).into()).collect();
        let expected = if imported { Vec::new() } else { vec![second] };
        assert_eq!(outside, expected);
    }
}

/// The head of an entity's source is written with the prefixes of the text below it, those of the current ontology,
/// so that the copied frame is about that entity: also where another file has a prefix for it that means something
/// else here, and for names that alone read as a keyword or a number.
#[test]
fn the_head_of_an_entity_source_reads_back_as_the_entity() {
    let owl = "@prefix owl: <http://www.w3.org/2002/07/owl#> .";
    let dir = folder();
    let core_ttl = format!(
        "@prefix : <http://e/ns#> .\n@prefix x: <http://e/one#> .\n{owl}\n
<http://e/core> a owl:Ontology .
:Machine a owl:Class . :Spindle a owl:Class ; <http://www.w3.org/2000/01/rdf-schema#subClassOf> :Machine .
:some a owl:Class . :42 a owl:Class . <http://e/two#Tool> a owl:Class .\n"
    );
    let app_ttl = format!(
        "@prefix core: <http://e/ns#> .\n@prefix x: <http://e/two#> .\n{owl}\n
<http://e/app> a owl:Ontology ; owl:imports <http://e/core> .\n"
    );
    for (name, text) in [("core.ttl", core_ttl), ("app.ttl", app_ttl)] {
        fs::write(dir.path.join(name), text).unwrap_or_else(|e| panic!("{e}"));
    }
    for (current, heads) in [
        (
            "core.ttl",
            ["Machine", "Spindle", ":some", ":42", "<http://e/two#Tool>"],
        ),
        (
            "app.ttl",
            [
                "core:Machine",
                "core:Spindle",
                "core:some",
                "core:42",
                "x:Tool",
            ],
        ),
    ] {
        let open = open_with(
            &dir.path,
            Some(CurrentOntology {
                ontology_iri: None,
                path: Some(current.into()),
            }),
        );
        let snapshot = open.core.snapshots().latest();
        let document = snapshot
            .document(doc(&open, current))
            .unwrap_or_else(|| panic!("{current}"));
        let prefixes: String = model::tokens::with_built_in(document.prefixes())
            .iter()
            .map(|(name, namespace)| format!("Prefix: {name}: <{namespace}>\n"))
            .collect();
        let locals = ["ns#Machine", "ns#Spindle", "ns#some", "ns#42", "two#Tool"];
        for (local, head) in locals.into_iter().zip(heads) {
            let iri = format!("http://e/{local}");
            let source = open
                .core
                .view_entity_source(&iri)
                .unwrap_or_else(|e| panic!("{e}"))
                .text;
            assert_eq!(
                source.lines().next(),
                Some(format!("Class: {head}").as_str()),
                "{current}"
            );
            let frame = source
                .split(syntax::OTHER_FRAMES)
                .next()
                .unwrap_or_default();
            let read = model::load(
                format!("{prefixes}Ontology: <http://e/copy>\n{frame}").as_bytes(),
                &model::LoadOptions {
                    format: Some(model::Format::Manchester),
                    ..model::LoadOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("{e}:\n{source}"));
            let declared: Vec<&str> = read
                .components
                .iter()
                .filter_map(|comp| model::store::declared(&comp.component))
                .map(|(_, iri)| iri.as_ref())
                .collect();
            assert!(
                declared.contains(&iri.as_str()),
                "{iri} in {declared:?}:\n{source}"
            );
        }
    }
}
