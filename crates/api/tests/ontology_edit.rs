//! Ontology editing: annotations of ontology annotations,
//! empty literals, adding prefixes, the order of languages and the catalog of an unresolved import.

mod common;

use common::{Folder, folder};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use api::edit::{FieldEditDto, FieldPart, FieldTarget, FieldValueDto, OntologyGroup};
use api::view::{ImportSource, OntologyView, Row, ValueTypeDto};
use api::{ApiError, Core, DocId, OpenOptions, ProjectInfo, SaveRequest};
use camino::{Utf8Path, Utf8PathBuf};
use testkit::http::{Reply, Server};

struct Open {
    core: Core,
    info: ProjectInfo,
    _cache: Folder,
}

fn open(target: &Utf8PathBuf, system_languages: &[&str]) -> Open {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let cache = folder();
    let info = core
        .open_project(
            target,
            &OpenOptions {
                offline: true,
                cache: Some(cache.path.join("cache")),
                system_languages: system_languages.iter().map(|s| (*s).to_owned()).collect(),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    Open {
        core,
        info,
        _cache: cache,
    }
}

fn doc(open: &Open, file: &str) -> DocId {
    open.info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded: {:?}", open.info.documents))
}

fn view(open: &Open, doc: DocId) -> OntologyView {
    open.core
        .view_ontology(doc)
        .unwrap_or_else(|e| panic!("view: {e}"))
}

fn annotation(property: &str, value: &str, value_type: ValueTypeDto) -> FieldValueDto {
    FieldValueDto::Annotation {
        property: Some(property.to_owned()),
        value: Some(value.to_owned()),
        value_type: Some(value_type),
    }
}

fn edit(
    open: &Open,
    view: &OntologyView,
    target: FieldTarget,
    value: FieldValueDto,
) -> Result<(), ApiError> {
    open.core
        .edit_field(FieldEditDto {
            target,
            value,
            expected: view.revision,
        })
        .map(drop)
}

fn comment_row(view: &OntologyView) -> &Row {
    view.header
        .annotations
        .iter()
        .find(|r| {
            r.annotation
                .as_ref()
                .is_some_and(|a| a.value.text == "About the ontology.")
        })
        .unwrap_or_else(|| panic!("no comment: {:#?}", view.header.annotations))
}

const TURTLE: &str = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o> a owl:Ontology ;
    rdfs:comment "About the ontology." .
"#;

const RDF_XML: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
         xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#"
         xmlns:owl="http://www.w3.org/2002/07/owl#">
    <owl:Ontology rdf:about="http://example.org/o">
        <rdfs:comment>About the ontology.</rdfs:comment>
    </owl:Ontology>
</rdf:RDF>
"#;

const OWL_XML: &str = r#"<?xml version="1.0"?>
<Ontology xmlns="http://www.w3.org/2002/07/owl#" ontologyIRI="http://example.org/o">
    <Prefix name="rdfs" IRI="http://www.w3.org/2000/01/rdf-schema#"/>
    <Annotation>
        <AnnotationProperty abbreviatedIRI="rdfs:comment"/>
        <Literal>About the ontology.</Literal>
    </Annotation>
</Ontology>
"#;

const MANCHESTER: &str = r#"Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>

Ontology: <http://example.org/o>

Annotations:
    rdfs:comment "About the ontology."
"#;

const FUNCTIONAL: &str = r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)

Ontology(<http://example.org/o>
    Annotation(rdfs:comment "About the ontology.")
)
"#;

#[test]
fn ontology_annotation_nested_annotations_roundtrip() {
    // Ontology annotations carry their annotations inside the annotation, including in our OWL/XML variant.
    for (file, text) in [
        ("o.ttl", TURTLE),
        ("o.owl", RDF_XML),
        ("o.omn", MANCHESTER),
        ("o.ofn", FUNCTIONAL),
        ("o.owx", OWL_XML),
    ] {
        let dir = folder();
        let path = dir.path.join(file);
        fs::write(&path, text).unwrap_or_else(|e| panic!("{path}: {e}"));
        let project = open(&dir.path, &[]);
        let o = doc(&project, file);
        let before = view(&project, o);
        let row = comment_row(&before);
        edit(
            &project,
            &before,
            FieldTarget::AddAnnotation {
                id: row.id,
                annotation: None,
            },
            annotation("rdfs:label", "Why", ValueTypeDto::Plain),
        )
        .unwrap_or_else(|e| panic!("{file}: {e}"));
        let after = view(&project, o);
        let nested = &comment_row(&after).annotations;
        assert_eq!(nested.len(), 1, "{file}: {nested:#?}");
        assert_eq!(nested[0].cell.value.text, "Why", "{file}");
        let report = project
            .core
            .save(
                &[o],
                &SaveRequest {
                    allow_rewrite: true,
                },
            )
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(report.failed.is_empty(), "{file}: {:?}", report.failed);
        drop(project);
        let again = open(&dir.path, &[]);
        let reread = view(&again, doc(&again, file));
        let nested = &comment_row(&reread).annotations;
        assert_eq!(
            nested.len(),
            1,
            "{file} after saving:\n{}",
            fs::read_to_string(&path).unwrap_or_default()
        );
        assert_eq!(nested[0].cell.value.text, "Why", "{file}");
    }
}

fn turtle_project() -> (Folder, Open, DocId) {
    let dir = folder();
    fs::write(dir.path.join("o.ttl"), TURTLE).unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path, &["de-DE", "en-US"]);
    let o = doc(&project, "o.ttl");
    (dir, project, o)
}

#[test]
fn empty_annotation_value_is_empty_literal() {
    let (_dir, project, o) = turtle_project();
    let before = view(&project, o);
    edit(
        &project,
        &before,
        FieldTarget::AddToOntology {
            doc: o.into(),
            group: OntologyGroup::Annotations,
        },
        annotation("rdfs:label", "", ValueTypeDto::Plain),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let after = view(&project, o);
    assert!(
        after.header.annotations.iter().any(|r| r
            .annotation
            .as_ref()
            .is_some_and(|a| a.value.text.is_empty())),
        "{:#?}",
        after.header.annotations
    );
}

#[test]
fn any_uri_annotation_is_a_link() {
    let (_dir, project, o) = turtle_project();
    let before = view(&project, o);
    let url = "https://example.org/resource";
    edit(
        &project,
        &before,
        FieldTarget::AddToOntology {
            doc: o.into(),
            group: OntologyGroup::Annotations,
        },
        annotation(
            "rdfs:seeAlso",
            url,
            ValueTypeDto::Datatype {
                iri: "http://www.w3.org/2001/XMLSchema#anyURI".to_owned(),
            },
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let after = view(&project, o);
    let cell = after
        .header
        .annotations
        .iter()
        .filter_map(|r| r.annotation.as_ref())
        .find(|a| a.value.text == url)
        .unwrap_or_else(|| panic!("annotation missing"));
    assert!(
        matches!(&cell.value.display.blocks[..], [api::literal::TextBlock::Paragraph { runs, .. }]
        if matches!(&runs[..], [api::literal::TextRun::Link { href, text }] if href == url && text == url))
    );
}

#[test]
fn empty_iri_value_is_error() {
    let (_dir, project, o) = turtle_project();
    let before = view(&project, o);
    let error = edit(
        &project,
        &before,
        FieldTarget::AddToOntology {
            doc: o.into(),
            group: OntologyGroup::Annotations,
        },
        annotation("rdfs:seeAlso", "", ValueTypeDto::Iri),
    )
    .err()
    .unwrap_or_else(|| panic!("no error"));
    assert!(
        matches!(&error, ApiError::Field(f) if f.part == FieldPart::Text),
        "{error:?}"
    );
}

#[test]
fn add_general_class_axiom() {
    let (_dir, project, o) = turtle_project();
    let before = view(&project, o);
    edit(&project, &before, FieldTarget::AddToOntology { doc: o.into(), group: OntologyGroup::GeneralClassAxioms },
        FieldValueDto::Text { text: "<http://example.org/A> and <http://example.org/B> SubClassOf <http://example.org/C>".to_owned() })
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view(&project, o).general_class_axiom_ids.len(), 1);
}

/// A text typed on in a row to add of the ontology view goes to what the add made: there is one row, with the later text.
#[test]
fn an_added_row_of_each_group_is_changed_by_what_it_created() {
    let text = |text: &str| FieldValueDto::Text {
        text: text.to_owned(),
    };
    let axiom = |sup: &str| {
        text(&format!(
            "<http://example.org/A> and <http://example.org/B> SubClassOf <http://example.org/{sup}>"
        ))
    };
    let label = |value: &str| annotation("rdfs:label", value, ValueTypeDto::Plain);
    for (group, first, then) in [
        (OntologyGroup::Annotations, label("One"), label("One more")),
        (
            OntologyGroup::Imports,
            text("http://example.org/one"),
            text("http://example.org/one-more"),
        ),
        (OntologyGroup::GeneralClassAxioms, axiom("C"), axiom("D")),
    ] {
        let (_dir, project, o) = turtle_project();
        let axioms = || {
            let snapshot = project.core.snapshots().latest();
            let document = snapshot
                .document(o)
                .unwrap_or_else(|| panic!("no document"));
            document.store().iter().count()
        };
        let before = axioms();
        let send = |target, value, expected| {
            project
                .core
                .edit_field(FieldEditDto {
                    target,
                    value,
                    expected,
                })
                .unwrap_or_else(|e| panic!("{group:?}: {e}"))
        };
        let added = send(
            FieldTarget::AddToOntology {
                doc: o.into(),
                group,
            },
            first,
            view(&project, o).revision,
        );
        let [made] = added.created[..] else {
            panic!("{group:?}: {:?}", added.created);
        };
        let row = FieldTarget::Row {
            id: made,
            annotation: None,
            subject: None,
        };
        assert!(send(row, then, added.revision).effect, "{group:?}");
        assert_eq!(axioms(), before + 1, "{group:?}");
    }
}

const ENTITIES: &str = r#"@prefix : <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

<http://example.org/o> a owl:Ontology .
:A a owl:Class . :B a owl:Class . :C a owl:Class .
:p a owl:ObjectProperty . :q a owl:ObjectProperty . :r a owl:ObjectProperty .
:d a owl:DatatypeProperty . :e a owl:DatatypeProperty . :f a owl:DatatypeProperty .
:n a owl:AnnotationProperty . :m a owl:AnnotationProperty . :l a owl:AnnotationProperty .
:i a owl:NamedIndividual . :j a owl:NamedIndividual . :k a owl:NamedIndividual .
:t a rdfs:Datatype .
"#;

/// The same for the rows to add of an entity. Its general class axioms have none: they are added in the ontology view.
#[test]
fn an_added_row_of_each_group_of_an_entity_is_changed_by_what_it_created() {
    let dir = folder();
    fs::write(dir.path.join("o.ttl"), ENTITIES).unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path, &[]);
    let o = doc(&project, "o.ttl");
    let axioms = || {
        let snapshot = project.core.snapshots().latest();
        let document = snapshot
            .document(o)
            .unwrap_or_else(|| panic!("no document"));
        document.store().iter().count()
    };
    let mut wrong = Vec::new();
    for (name, group, first, then) in [
        ("A", "class.equivalentTo", "B", "B and C"),
        ("A", "class.subClassOf", "B", "B and C"),
        ("A", "class.hasKey", "p", "p, q"),
        ("A", "class.disjointWith", "B", "C"),
        ("A", "class.disjointUnionOf", "B, C", "B, C, not B"),
        ("p", "objectProperty.equivalentTo", "q", "r"),
        ("p", "objectProperty.subPropertyOf", "q", "r"),
        ("p", "objectProperty.propertyChains", "q o r", "r o q"),
        ("p", "objectProperty.inverseOf", "q", "r"),
        ("p", "objectProperty.domains", "A", "A and B"),
        ("p", "objectProperty.ranges", "A", "A and B"),
        ("p", "objectProperty.disjointWith", "q", "r"),
        ("d", "dataProperty.equivalentTo", "e", "f"),
        ("d", "dataProperty.subPropertyOf", "e", "f"),
        ("d", "dataProperty.domains", "A", "A and B"),
        ("d", "dataProperty.ranges", "xsd:string", "xsd:integer"),
        ("d", "dataProperty.disjointWith", "e", "f"),
        ("n", "annotationProperty.subPropertyOf", "m", "l"),
        ("n", "annotationProperty.domains", "A", "B"),
        ("n", "annotationProperty.ranges", "A", "B"),
        ("i", "individual.types", "A", "A and B"),
        ("i", "individual.sameAs", "j", "k"),
        ("i", "individual.differentFrom", "j", "k"),
        ("i", "individual.objectPropertyAssertions", "p j", "p k"),
        (
            "i",
            "individual.dataPropertyAssertions",
            "d \"one\"",
            "d \"two\"",
        ),
        (
            "i",
            "individual.negativeObjectPropertyAssertions",
            "q j",
            "q k",
        ),
        (
            "i",
            "individual.negativeDataPropertyAssertions",
            "e \"one\"",
            "e \"two\"",
        ),
        ("t", "datatype.equivalentTo", "xsd:string", "xsd:integer"),
    ] {
        let iri = format!("http://example.org/{name}");
        let before = axioms();
        let send = |target, text: &str| {
            project.core.edit_field(FieldEditDto {
                target,
                value: FieldValueDto::Text {
                    text: text.to_owned(),
                },
                expected: project.core.snapshots().latest().revision().into(),
            })
        };
        let add = FieldTarget::AddToEntity {
            doc: Some(o.into()),
            iri: iri.clone(),
            group: group.to_owned(),
        };
        let made = match send(add, first) {
            Ok(added) if added.created.len() == 1 => added.created[0],
            other => {
                wrong.push(format!("{group}: not added: {other:?}"));
                continue;
            }
        };
        let row = FieldTarget::Row {
            id: made,
            annotation: None,
            subject: Some(iri),
        };
        match send(row, then) {
            Ok(changed) if changed.effect && axioms() == before + 1 => {}
            other => wrong.push(format!("{group}: not changed: {other:?}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Without its subject only a general class axiom is one text: what another axiom shows depends on whose row it is.
#[test]
fn an_axiom_about_an_entity_is_not_changed_without_its_subject() {
    let dir = folder();
    let text = format!("{ENTITIES}:A rdfs:subClassOf :B .\n");
    fs::write(dir.path.join("o.ttl"), text).unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path, &[]);
    let before = view(&project, doc(&project, "o.ttl"));
    let entity = project
        .core
        .view_entity("http://example.org/A")
        .unwrap_or_else(|e| panic!("{e}"));
    let row = entity
        .sections
        .iter()
        .flat_map(|section| &section.groups)
        .find(|group| group.id == "class.subClassOf")
        .and_then(|group| group.rows.first())
        .unwrap_or_else(|| panic!("no superclass"));
    let refused = edit(
        &project,
        &before,
        FieldTarget::Row {
            id: row.id,
            annotation: None,
            subject: None,
        },
        FieldValueDto::Text {
            text: "A and B SubClassOf C".to_owned(),
        },
    );
    assert!(
        matches!(&refused, Err(ApiError::Field(f)) if f.part == FieldPart::Field),
        "{refused:?}"
    );
}

fn add_prefix(open: &Open, o: DocId, name: &str) -> Result<(), ApiError> {
    let before = view(open, o);
    edit(
        open,
        &before,
        FieldTarget::Prefix {
            doc: o.into(),
            name: None,
        },
        FieldValueDto::Prefix {
            name: Some(name.to_owned()),
            namespace: Some("http://bla.example/".to_owned()),
        },
    )
}

#[test]
fn an_edit_of_one_part_of_a_prefix_leaves_the_other() {
    let (_dir, project, o) = turtle_project();
    add_prefix(&project, o, "one").unwrap_or_else(|e| panic!("{e}"));
    let change = |of: &str, name: Option<&str>, namespace: Option<&str>| {
        let target = FieldTarget::Prefix {
            doc: o.into(),
            name: Some(of.to_owned()),
        };
        let value = FieldValueDto::Prefix {
            name: name.map(str::to_owned),
            namespace: namespace.map(str::to_owned),
        };
        edit(&project, &view(&project, o), target, value)
    };
    let namespace = |name: &str| {
        let prefixes = view(&project, o).prefixes;
        let found = prefixes.into_iter().find(|p| p.name == name);
        found.map(|p| p.namespace)
    };
    change("one", None, Some("http://new.example/")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(namespace("one").as_deref(), Some("http://new.example/"));
    change("one", Some("two"), None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(namespace("one"), None);
    assert_eq!(namespace("two").as_deref(), Some("http://new.example/"));
    // Gone, it does not come back.
    let error = change("one", None, Some("http://other.example/")).err();
    assert!(
        matches!(&error, Some(ApiError::Field(f)) if f.part == FieldPart::Field),
        "{error:?}"
    );
    assert_eq!(namespace("one"), None);
}

/// The row of a prefix takes another name wherever its declaration stands, also the last one.
#[test]
fn any_prefix_can_be_renamed() {
    for name in ["owl", "rdfs"] {
        let (_dir, project, o) = turtle_project();
        let target = FieldTarget::Prefix {
            doc: o.into(),
            name: Some(name.to_owned()),
        };
        let value = FieldValueDto::Prefix {
            name: Some("other".to_owned()),
            namespace: None,
        };
        edit(&project, &view(&project, o), target, value).unwrap_or_else(|e| panic!("{name}: {e}"));
        let names: Vec<String> = view(&project, o)
            .prefixes
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert!(names.contains(&"other".to_owned()), "{names:?}");
        assert!(!names.contains(&name.to_owned()), "{names:?}");
    }
}

#[test]
fn prefix_add_needs_name() {
    let (_dir, project, o) = turtle_project();
    let error = add_prefix(&project, o, "")
        .err()
        .unwrap_or_else(|| panic!("no error"));
    assert!(
        matches!(&error, ApiError::Field(f) if f.part == FieldPart::Name && f.message.english() == "Type a prefix name"),
        "{error:?}"
    );
    add_prefix(&project, o, "bla").unwrap_or_else(|e| panic!("{e}"));
    assert!(view(&project, o).prefixes.iter().any(|p| p.name == "bla"));
}

/// XML allows names Turtle does not, and reserves others.
#[test]
fn prefix_names_follow_the_format() {
    let dir = folder();
    for (file, text) in [("o.ttl", TURTLE), ("o.owl", RDF_XML)] {
        fs::write(dir.path.join(file), text).unwrap_or_else(|e| panic!("{e}"));
    }
    let project = open(&dir.path, &[]);
    let refused = |file: &str, name: &str| match add_prefix(&project, doc(&project, file), name) {
        Ok(()) => false,
        Err(ApiError::Field(error)) => {
            assert_eq!(error.part, FieldPart::Name, "{file} {name}");
            true
        }
        Err(error) => panic!("{file} {name}: {error}"),
    };
    for name in ["_ex", "ex."] {
        assert!(refused("o.ttl", name), "{name}");
        assert!(!refused("o.owl", name), "{name}");
    }
    for name in ["xmlns", "xml", "2x"] {
        assert!(refused("o.owl", name), "{name}");
    }
}

#[test]
fn prefix_add_existing_name_is_error() {
    let (_dir, project, o) = turtle_project();
    let error = add_prefix(&project, o, "rdfs")
        .err()
        .unwrap_or_else(|| panic!("no error"));
    assert!(
        matches!(&error, ApiError::Field(f) if f.part == FieldPart::Name && f.message.english().contains("already exists")),
        "{error:?}"
    );
    let rdfs = view(&project, o)
        .prefixes
        .into_iter()
        .find(|p| p.name == "rdfs")
        .unwrap_or_else(|| panic!("rdfs"));
    assert_eq!(
        rdfs.namespace, "http://www.w3.org/2000/01/rdf-schema#",
        "kept"
    );
}

#[test]
fn languages_content_first() {
    // Without languages in the settings the system's are the content languages: `de` and
    // `en` come first, in that order, before `fr`, which is used more.
    let dir = folder();
    fs::write(
        dir.path.join("o.ttl"),
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://example.org/o> a owl:Ontology ;
    rdfs:label "Un"@fr , "Deux"@fr , "One"@en .
"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path, &["de-DE", "en-US"]);
    let types = project
        .core
        .value_types(doc(&project, "o.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(types.languages, ["de", "en", "fr"]);
}

#[test]
fn import_info_catalog_of_unresolved() {
    // A catalog maps the import to a file that is not there: the pill „Unresolved“ opens that catalog.
    let dir = folder();
    fs::write(
        dir.path.join("o.ttl"),
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://example.org/o> a owl:Ontology ;
    owl:imports <http://example.org/missing> , <http://example.org/nowhere> .
"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let catalog = dir.path.join("catalog-v001.xml");
    fs::write(
        &catalog,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/missing" uri="gone.ttl"/>
</catalog>
"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path, &[]);
    let imports = view(&project, doc(&project, "o.ttl")).imports;
    let source = |iri: &str| {
        imports
            .iter()
            .find(|i| i.iri == iri)
            .map(|i| i.source.clone())
            .unwrap_or_else(|| panic!("{iri}: {imports:#?}"))
    };
    let ImportSource::Unresolved {
        catalog: Some(found),
    } = source("http://example.org/missing")
    else {
        panic!("a catalog names the missing file")
    };
    assert_eq!(found.path(), catalog);
    assert_eq!(
        source("http://example.org/nowhere"),
        ImportSource::Unresolved { catalog: None }
    );
}

fn web_ontology(label: &str) -> String {
    format!(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         <http://example.org/b> a owl:Ontology ;\n    rdfs:label \"{label}\" .\n"
    )
}

/// What a server answers next; the test changes it while the server runs.
#[derive(Clone)]
struct Next<T>(Arc<Mutex<T>>);

impl<T: Clone> Next<T> {
    fn new(value: T) -> Next<T> {
        Next(Arc::new(Mutex::new(value)))
    }

    fn get(&self) -> T {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set(&self, value: T) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = value;
    }
}

/// A server answering every request with the ontology labelled `label`.
fn labelled(label: &Next<&'static str>) -> Server {
    let label = label.clone();
    Server::start(move |_| Reply::ok("text/turtle", &web_ontology(label.get())))
}

/// The title of the first import of `file`.
fn import_title(project: &Open, file: &str) -> Option<String> {
    view(project, doc(project, file)).imports[0]
        .info
        .title
        .clone()
}

/// Refreshes the first import of `file` as its view offers it.
fn refresh(project: &Open, file: &str) -> Result<api::ReloadReport, ApiError> {
    match &view(project, doc(project, file)).imports[0].source {
        ImportSource::Web { address, .. } => project.core.refresh_import(address),
        other => panic!("no web import: {other:?}"),
    }
}

#[test]
fn offline_refresh_of_a_catalog_import_contacts_neither_server() {
    let original = Server::start(|_| Reply::status(404));
    let mapped = Server::start(|_| Reply::status(404));
    let target = mapped.url("/b");
    let dir = folder();
    let cache = folder();
    resolver::Cache::new(cache.path.join("cache"))
        .store(
            &resolver::Response {
                requested: &target,
                iri: &target,
                bytes: web_ontology("Cached").as_str().into(),
                content_type: Some("text/turtle".into()),
                ..Default::default()
            },
            std::time::SystemTime::now(),
        )
        .expect("seed cache");
    let project = open_import(&dir, &original.url("/b"), Some(&target), Some(cache));
    assert_eq!(import_title(&project, "o.ttl").as_deref(), Some("Cached"));
    assert!(refresh(&project, "o.ttl").is_err());
    assert!(original.requests().is_empty() && mapped.requests().is_empty());
    assert_eq!(import_title(&project, "o.ttl").as_deref(), Some("Cached"));
}

/// An ontology `file` in `dir` importing `iri`, which the catalog beside it maps to `target`.
fn write_import(dir: &Utf8Path, file: &str, iri: &str, target: Option<&str>) {
    if let Some(target) = target {
        fs::write(
            dir.join("catalog-v001.xml"),
            format!(r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"><uri name="{iri}" uri="{target}"/></catalog>"#),
        )
        .unwrap_or_else(|e| panic!("catalog: {e:?}"));
    }
    fs::write(
        dir.join(file),
        format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://example.org/{file}> a owl:Ontology ;\n    owl:imports <{iri}> .\n"
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

fn open_import(
    dir: &Folder,
    iri: &str,
    target: Option<&str>,
    offline_cache: Option<Folder>,
) -> Open {
    write_import(&dir.path, "o.ttl", iri, target);
    let offline = offline_cache.is_some();
    open_online(dir, offline_cache.unwrap_or_else(folder), offline)
}

fn open_online(dir: &Folder, cache: Folder, offline: bool) -> Open {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let info = core
        .open_project(
            &dir.path,
            &OpenOptions {
                offline,
                cache: Some(cache.path.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    Open {
        core,
        info,
        _cache: cache,
    }
}

/// A copy of the cache folder `cache`.
fn copy_of(cache: &Folder) -> Folder {
    fn copy(from: &Utf8Path, to: &Utf8Path) {
        fs::create_dir_all(to).unwrap_or_else(|e| panic!("{e}"));
        for entry in from.read_dir_utf8().unwrap_or_else(|e| panic!("{e}")) {
            let entry = entry.unwrap_or_else(|e| panic!("{e}"));
            let to = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(entry.path(), &to);
            } else {
                fs::copy(entry.path(), &to).unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }
    let to = folder();
    copy(&cache.path, &to.path);
    to
}

#[test]
fn refresh_uses_the_catalog_target() {
    let original = Server::start(|_| Reply::status(404));
    let label = Next::new("One");
    let mapped = labelled(&label);
    let dir = folder();
    let project = open_import(&dir, &original.url("/b"), Some(&mapped.url("/b")), None);
    assert_eq!(import_title(&project, "o.ttl").as_deref(), Some("One"));
    assert!(original.requests().is_empty());
    label.set("Two");
    let result = refresh(&project, "o.ttl");
    assert!(
        original.requests().is_empty(),
        "refresh contacted the original IRI"
    );
    result.expect("refresh");
    assert_eq!(import_title(&project, "o.ttl").as_deref(), Some("Two"));
}

#[test]
fn refresh_follows_a_changed_redirect_in_the_model() {
    let first = labelled(&Next::new("One"));
    let second = labelled(&Next::new("Two"));
    let target = Next::new(first.url("/b"));
    let location = target.clone();
    let redirecting =
        Server::start(move |_| Reply::status(302).header("Location", &location.get()));
    let iri = redirecting.url("/b");
    let dir = folder();
    let project = open_import(&dir, &iri, None, None);
    assert_eq!(import_title(&project, "o.ttl").as_deref(), Some("One"));
    target.set(second.url("/b"));
    refresh(&project, "o.ttl").expect("refresh");
    let cache = resolver::Cache::new(project._cache.path.join("cache"));
    assert_eq!(cache.lookup(&iri).expect("cached").iri, second.url("/b"));
    assert_eq!(
        import_title(&project, "o.ttl").as_deref(),
        Some("Two"),
        "model kept the previous redirect target"
    );
    assert_eq!(
        project
            .core
            .project_info()
            .unwrap_or_else(|e| panic!("{e}"))
            .documents
            .len(),
        2,
        "nothing imports the previous target any more"
    );
}

/// The problems of imports that resolve only from the web, each with the folder it is reported in, by folder.
fn web_only(project: &Open) -> Vec<(String, api::Diagnostic)> {
    let mut found: Vec<(String, api::Diagnostic)> = project
        .core
        .check()
        .unwrap_or_else(|e| panic!("{e}"))
        .diagnostics
        .iter()
        .filter(|d| d.rule == "catalog.no-local-copy")
        .filter_map(|d| {
            let folder = d.location()?.file.parent()?.file_name()?.to_owned();
            Some((folder, d.clone()))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

#[test]
fn a_local_copy_takes_the_target_of_its_own_catalog() {
    let server = Server::start(|request| {
        let title = if request.path == "/one" {
            "One"
        } else {
            "Other"
        };
        Reply::ok("text/turtle", &web_ontology(title))
    });
    let iri = server.url("/shared");
    let dir = folder();
    for sub in ["one", "two"] {
        let path = dir.path.join(sub);
        fs::create_dir(&path).unwrap_or_else(|e| panic!("{e}"));
        write_import(
            &path,
            &format!("{sub}.ttl"),
            &iri,
            Some(&server.url(&format!("/{sub}"))),
        );
    }
    let project = open_online(&dir, folder(), false);
    let problems = web_only(&project);
    let (folder, problem) = &problems[1];
    assert_eq!(folder, "two");
    let fix = &problem.fixes[0].key;
    let preview = project
        .core
        .preview_quick_fix(&problem.id, fix, None)
        .unwrap_or_else(|e| panic!("{e}"));
    project
        .core
        .apply_quick_fix(&problem.id, fix, None, &preview.key)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = |file: &str| {
        view(&project, doc(&project, file)).imports[0]
            .source
            .clone()
    };
    assert!(matches!(source("one.ttl"), ImportSource::Web { .. }));
    assert!(
        matches!(source("two.ttl"), ImportSource::Catalog { .. }),
        "{:?}",
        source("two.ttl")
    );
    assert_eq!(import_title(&project, "one.ttl").as_deref(), Some("One"));
    assert_eq!(import_title(&project, "two.ttl").as_deref(), Some("Other"));
}

/// Two catalogs send one IRI to `/one` and `/two`. `/one` redirects to `/v1`, then to `/v2`, then answers itself; every
/// resource has the same ETag.
#[test]
fn refresh_keeps_imports_of_one_iri_with_two_catalog_targets_apart() {
    let redirect = Next::new(Some("/v1"));
    let location = redirect.clone();
    let server = Server::start(move |request| {
        let title = match (request.path.as_str(), location.get()) {
            ("/one", Some(to)) => return Reply::status(302).header("Location", to),
            ("/one", None) => "Own",
            ("/v1", _) => "One",
            ("/v2", _) => "Two",
            ("/two", _) => "Other",
            _ => return Reply::status(404),
        };
        if request.headers.contains_key("if-none-match") {
            return Reply::status(304);
        }
        Reply::ok("text/turtle", &web_ontology(title)).header("ETag", "\"1\"")
    });
    let iri = server.url("/shared");
    let dir = folder();
    for sub in ["one", "two"] {
        let path = dir.path.join(sub);
        fs::create_dir(&path).unwrap_or_else(|e| panic!("{e}"));
        write_import(
            &path,
            &format!("{sub}.ttl"),
            &iri,
            Some(&server.url(&format!("/{sub}"))),
        );
    }
    let project = open_online(&dir, folder(), false);
    let titles =
        || ["one.ttl", "two.ttl"].map(|file| import_title(&project, file).unwrap_or_default());
    let reported = || -> Vec<String> {
        web_only(&project)
            .into_iter()
            .map(|(folder, _)| folder)
            .collect()
    };
    let asked = |from: usize| {
        server.requests()[from..]
            .iter()
            .map(|r| (r.path.clone(), r.headers.get("if-none-match").cloned()))
            .collect::<Vec<_>>()
    };
    let plain = |path: &str| (path.to_owned(), None);
    let known = |path: &str| (path.to_owned(), Some("\"1\"".to_owned()));
    assert_eq!(titles(), ["One", "Other"]);
    assert_eq!(reported(), ["one", "two"]);

    let mut seen = server.requests().len();
    refresh(&project, "one.ttl").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(asked(seen), [plain("/one"), known("/v1")]);
    assert_eq!(titles(), ["One", "Other"]);

    for (to, title, requests) in [
        (Some("/v2"), "Two", vec![plain("/one"), plain("/v2")]),
        (None, "Own", vec![plain("/one")]),
        // Back to a resource still in the cache: confirmed there, and the import leads to it again.
        (Some("/v1"), "One", vec![known("/one"), known("/v1")]),
        (None, "Own", vec![known("/one")]),
    ] {
        redirect.set(to);
        seen = server.requests().len();
        refresh(&project, "one.ttl").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(asked(seen), requests, "{title}");
        assert_eq!(titles(), [title, "Other"]);
        assert_eq!(reported(), ["one", "two"], "{title}");
        let info = project
            .core
            .project_info()
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(info.documents.len(), 4, "{title}");
        // What a fresh start finds in the cache is what the model shows.
        let reopened = open_online(&dir, copy_of(&project._cache), true);
        assert_eq!(import_title(&reopened, "one.ttl").as_deref(), Some(title));
    }
    seen = server.requests().len();
    refresh(&project, "two.ttl").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(asked(seen), [known("/two")]);
    assert_eq!(titles(), ["Own", "Other"]);
}

#[test]
fn a_late_refresh_does_not_reach_the_next_project() {
    let (arrived, arrival) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let (arrived, wait) = (Mutex::new(arrived), Mutex::new(wait));
    let calls = AtomicUsize::new(0);
    let server = Server::start(move |_| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return Reply::ok("text/turtle", &web_ontology("One"));
        }
        let _ = arrived.lock().expect("lock").send(());
        let _ = wait.lock().expect("lock").recv();
        Reply::ok("text/turtle", &web_ontology("Two"))
    });
    let first = folder();
    let iri = server.url("/b");
    let project = open_import(&first, &iri, None, None);
    let refreshing = {
        let core = project.core.clone();
        let iri = iri.clone();
        std::thread::spawn(move || core.refresh_import(&iri))
    };
    arrival
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the refresh asks the server");
    // Every window sees what is fetched.
    let fetched: Vec<Option<String>> = project
        .core
        .tasks()
        .tasks
        .into_iter()
        .map(|task| task.fetches)
        .collect();
    assert_eq!(fetched, [Some(iri.clone())]);
    let second = folder();
    write_import(&second.path, "o.ttl", "http://example.org/none", None);
    project
        .core
        .close_project(&api::CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    project
        .core
        .open_project(
            &second.path,
            &OpenOptions {
                offline: true,
                cache: Some(project._cache.path.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    project
        .core
        .wait_for_sources()
        .unwrap_or_else(|e| panic!("{e}"));
    let before = project.core.snapshots().latest().revision();
    go.send(()).expect("server waits");
    let result = refreshing
        .join()
        .unwrap_or_else(|_| panic!("refresh panicked"));
    assert!(result.is_err(), "{result:?}");
    assert_eq!(project.core.snapshots().latest().revision(), before);
}

#[test]
fn refresh_import() {
    // „Refresh“ asks the server again although the cache entry is fresh, and the import shows the new content.
    let label = Next::new("One");
    let server = labelled(&label);
    let dir = folder();
    let project = open_import(&dir, &server.url("/b"), None, None);
    assert_eq!(import_title(&project, "o.ttl").as_deref(), Some("One"));
    label.set("Two");
    refresh(&project, "o.ttl").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(import_title(&project, "o.ttl").as_deref(), Some("Two"));
    assert!(
        project.core.refresh_import("http://example.org/b").is_err(),
        "nothing was fetched there"
    );
}

#[test]
fn revalidation_updates_displayed_cache_time() {
    use std::time::{Duration, SystemTime};
    let server = Server::start(|request| {
        if request.headers.contains_key("if-none-match") {
            Reply::status(304)
        } else {
            Reply::ok("text/turtle", &web_ontology("One")).header("ETag", "\"one\"")
        }
    });
    let iri = server.url("/b");
    let dir = folder();
    let project = open_import(&dir, &iri, None, None);
    let cache = resolver::Cache::new(project._cache.path.join("cache"));
    let entry = cache
        .lookup(&iri)
        .unwrap_or_else(|| panic!("cache missing"));
    // The same version, last checked an hour ago.
    fs::remove_dir_all(entry.content.parent().unwrap_or_else(|| panic!("folder")))
        .unwrap_or_else(|e| panic!("{e}"));
    cache
        .store(
            &resolver::Response {
                requested: &iri,
                iri: &iri,
                bytes: entry.bytes,
                etag: entry.etag,
                content_type: entry.content_type,
                ..resolver::Response::default()
            },
            SystemTime::now() - Duration::from_secs(3600),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let cached = || {
        view(&project, doc(&project, "o.ttl")).imports[0]
            .info
            .cached_ms
            .unwrap_or_default()
    };
    let before = cached();
    refresh(&project, "o.ttl").unwrap_or_else(|e| panic!("{e}"));
    assert!(cached() > before + 3_000_000);
}

#[test]
fn a_view_does_not_wait_for_a_lock_on_the_cache() {
    use std::time::Duration;
    let server = Server::start(|_| Reply::ok("text/turtle", &web_ontology("One")));
    let dir = folder();
    let project = open_import(&dir, &server.url("/b"), None, None);
    let cache = project._cache.path.join("cache");
    let locks: Vec<fs::File> = cache
        .read_dir_utf8()
        .unwrap_or_else(|e| panic!("{e}"))
        .flatten()
        .filter(|entry| entry.file_name().ends_with(".lock"))
        .map(|entry| fs::File::open(entry.path()).unwrap_or_else(|e| panic!("{e}")))
        .collect();
    assert!(!locks.is_empty());
    for lock in &locks {
        lock.lock().unwrap_or_else(|e| panic!("{e}"));
    }
    let (sent, shown) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let cached = view(&project, doc(&project, "o.ttl")).imports[0]
            .info
            .cached_ms;
        let _ = sent.send(cached);
    });
    let cached = shown.recv_timeout(Duration::from_secs(20));
    assert!(matches!(cached, Ok(Some(_))), "{cached:?}");
}
