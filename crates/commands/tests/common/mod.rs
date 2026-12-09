//! Helpers shared by the integration tests of `commands`.

#![allow(dead_code)]

pub mod generate;
pub mod input;

use std::collections::BTreeMap;
use std::sync::Arc;

use camino::Utf8PathBuf;
use commands::{Applied, Command, Rejection, Transaction, Writer};
use horned_owl::model::{
    Annotation, AnnotationValue, Build, ClassExpression, DeclareClass, EquivalentClasses, Literal,
    SubClassOf,
};
use model::{
    AxiomId, AxiomKey, Comp, Component, DocId, Editable, Iri, LoadOptions, ParsedOntology,
    ReadOnlyReason, Snapshot, load,
};

pub const EX: &str = "http://example.org/";

pub fn iri(name: &str) -> Iri {
    Build::new_arc().iri(format!("{EX}{name}"))
}

pub fn declare_class(name: &str) -> Arc<Comp> {
    Arc::new(Component::from(DeclareClass(Build::new_arc().class(format!("{EX}{name}")))).into())
}

pub fn sub_class_of(sub: &str, sup: &str) -> Arc<Comp> {
    let b = Build::new_arc();
    Arc::new(
        Component::from(SubClassOf {
            sub: ClassExpression::Class(b.class(format!("{EX}{sub}"))),
            sup: ClassExpression::Class(b.class(format!("{EX}{sup}"))),
        })
        .into(),
    )
}

/// `EquivalentClasses` with a single operand: malformed.
pub fn malformed() -> Arc<Comp> {
    let b = Build::new_arc();
    Arc::new(
        Component::from(EquivalentClasses(vec![ClassExpression::Class(
            b.class(format!("{EX}A")),
        )]))
        .into(),
    )
}

/// The annotation `comment "text"`.
pub fn comment(text: &str) -> model::Annotation {
    Annotation {
        ap: Build::new_arc().annotation_property(format!("{EX}comment")),
        av: AnnotationValue::Literal(Literal::Simple {
            literal: text.to_owned(),
        }),
        ann: model::Annotations::new(),
    }
}

pub fn annotations(texts: &[&str]) -> model::Annotations {
    texts.iter().map(|text| comment(text)).collect()
}

pub fn parse(text: &str) -> ParsedOntology {
    match load(text.as_bytes(), &LoadOptions::default()) {
        Ok(parsed) => parsed,
        Err(err) => panic!("{err}"),
    }
}

/// An ontology `o<n>` with the default prefix, declaring the classes `names`.
pub fn ontology(n: u32, names: &[&str]) -> ParsedOntology {
    let decls: String = names
        .iter()
        .map(|name| format!("Declaration(Class(:{name}))\n"))
        .collect();
    parse(&format!("Prefix(:=<{EX}>)\nOntology(<{EX}o{n}>\n{decls})"))
}

/// A writer with two editable documents `o0` (classes A, B) and `o1` (class C) and a read-only `o2` (class D).
pub fn writer() -> (Writer, DocId, DocId, DocId) {
    let mut writer = Writer::new();
    let a = writer.add_document(
        Utf8PathBuf::from("o0.ofn"),
        Editable::default(),
        ontology(0, &["A", "B"]),
    );
    let b = writer.add_document(
        Utf8PathBuf::from("o1.ofn"),
        Editable::default(),
        ontology(1, &["C"]),
    );
    let ro = writer.add_document(
        Utf8PathBuf::from("o2.ofn"),
        [
            ReadOnlyReason::OutsideProject,
            ReadOnlyReason::WriteProtected,
        ]
        .into_iter()
        .collect(),
        ontology(2, &["D"]),
    );
    (writer, a, b, ro)
}

/// A transaction based on the writer's latest revision.
pub fn tx(writer: &Writer, commands: Vec<Command>) -> Transaction {
    Transaction {
        label: "test".to_owned(),
        commands,
        expected: writer.revision(),
    }
}

pub fn apply(writer: &mut Writer, commands: Vec<Command>) -> Applied {
    let tx = tx(writer, commands);
    match writer.apply(tx) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    }
}

pub fn reject(writer: &mut Writer, commands: Vec<Command>) -> Rejection {
    let tx = tx(writer, commands);
    match writer.apply(tx) {
        Ok(applied) => panic!("expected a rejection, got {applied:?}"),
        Err(rejection) => rejection,
    }
}

pub fn key_of(snapshot: &Snapshot, doc: DocId, comp: &Comp) -> AxiomId {
    match snapshot.document(doc).and_then(|d| d.store().find(comp)) {
        Some(key) => AxiomId { doc, key },
        None => panic!("{comp:?} not in {doc}"),
    }
}

/// A deep copy of what a snapshot shows: every document with its path, components and prefixes, and the
/// current ontology. Revisions and key counters are left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub docs: BTreeMap<DocId, DocContent>,
    pub current: Option<DocId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocContent {
    pub path: Utf8PathBuf,
    pub comps: BTreeMap<AxiomKey, Comp>,
    pub prefixes: BTreeMap<String, String>,
}

pub fn content(snapshot: &Snapshot) -> Content {
    Content {
        docs: snapshot
            .documents()
            .map(|doc| {
                let content = DocContent {
                    path: doc.path().to_owned(),
                    comps: doc
                        .store()
                        .iter()
                        .map(|(key, comp)| (key, comp.clone()))
                        .collect(),
                    prefixes: doc
                        .prefixes()
                        .iter()
                        .map(|(name, ns)| (name.to_owned(), ns.to_owned()))
                        .collect(),
                };
                (doc.id(), content)
            })
            .collect(),
        current: snapshot.current_ontology(),
    }
}

/// Checks the indexes of every store of `snapshot`.
pub fn assert_consistent(snapshot: &Snapshot) {
    for doc in snapshot.documents() {
        if let Err(err) = doc.store().check_invariants() {
            panic!("{}: {err}", doc.id());
        }
    }
}
