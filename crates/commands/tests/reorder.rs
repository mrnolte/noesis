//! Moving items in the text without changing the model.

use std::collections::HashSet;

use commands::{Command, ConflictCause, Rejection, Transaction, ViolationKind, Writer};
use model::{Comp, ComponentKind, DocId, Format, Kinded, LoadOptions};
use proptest::prelude::*;
use syntax::{SyntaxLanguage, TextGroup, TextItem};

mod common;

use common::{apply, reject, tx};

fn ok<T, E: std::fmt::Display>(value: Result<T, E>) -> T {
    match value {
        Ok(value) => value,
        Err(err) => panic!("{err}"),
    }
}

/// A writer with `text` loaded in `language`, with its source text.
fn open(language: SyntaxLanguage, text: &str) -> (Writer, DocId) {
    let (parsed, source) = ok(syntax::read_tolerant(language, text, &[]));
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source("o".into(), Default::default(), parsed, source);
    (writer, doc)
}

fn turtle(text: &str) -> (Writer, DocId) {
    open(SyntaxLanguage::Turtle, text)
}

fn rdf_xml(text: &str) -> (Writer, DocId) {
    open(SyntaxLanguage::RdfXml, text)
}

fn text_of(writer: &Writer, doc: DocId) -> String {
    match writer.sources().get(doc) {
        Some(source) => source.text().to_string(),
        None => panic!("no source text"),
    }
}

/// The items of `group`, in text order.
fn items(writer: &Writer, doc: DocId, group: TextGroup) -> Vec<TextItem> {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let (Some(document), Some(source)) = (snapshot.document(doc), sources.get(doc)) else {
        panic!("no document or source text");
    };
    syntax::group_items(document, source, group)
}

/// The item of `group` whose text (its first span) contains `needle`.
fn item(writer: &Writer, doc: DocId, group: TextGroup, needle: &str) -> TextItem {
    let (_, sources) = writer.snapshots().latest_with_sources();
    let Some(source) = sources.get(doc) else {
        panic!("no source text");
    };
    let text = source.text().to_string();
    for item in items(writer, doc, group) {
        let found = match &item {
            TextItem::Prefix(name) => name == needle,
            TextItem::Component(key) => source.spans(*key).iter().any(|span| {
                span.ranges
                    .iter()
                    .any(|r| text.get(r.clone()).is_some_and(|t| t.contains(needle)))
            }),
        };
        if found {
            return item;
        }
    }
    panic!("no item with {needle} in\n{text}")
}

fn components(writer: &Writer, doc: DocId) -> HashSet<Comp> {
    let snapshot = writer.snapshot();
    let Some(document) = snapshot.document(doc) else {
        panic!("no document");
    };
    document.store().iter().map(|(_, c)| (*c).clone()).collect()
}

/// Horned-OWL reads the text to the components of the model.
fn assert_text_is_model(writer: &Writer, doc: DocId, format: Format) {
    let text = text_of(writer, doc);
    let options = LoadOptions {
        format: Some(format),
        ..LoadOptions::default()
    };
    let read: HashSet<Comp> = match model::load(text.as_bytes(), &options) {
        Ok(parsed) => parsed
            .components
            .iter()
            .filter(|c| c.kind() != ComponentKind::DocIRI)
            .map(|c| (**c).clone())
            .collect(),
        Err(err) => panic!("{err}\n{text}"),
    };
    let model: HashSet<Comp> = components(writer, doc)
        .into_iter()
        .filter(|c| c.kind() != ComponentKind::DocIRI)
        .collect();
    assert_eq!(read, model, "{text}");
}

fn move_in_text(doc: DocId, item: TextItem, before: Option<TextItem>) -> Command {
    Command::MoveInText { doc, item, before }
}

/// Positions of `needles` in `text`, which must be increasing.
fn assert_order(text: &str, needles: &[&str]) {
    let at: Vec<usize> = needles
        .iter()
        .map(|n| match text.find(n) {
            Some(at) => at,
            None => panic!("{n} not in\n{text}"),
        })
        .collect();
    assert!(
        at.windows(2).all(|w| w[0] < w[1]),
        "{needles:?} not in this order:\n{text}"
    );
}

/// Applies the move, checks the model is unchanged and the text reads to it, undoes and checks the old text is back,
/// redoes and checks the moved text is back. Returns the moved text.
fn moved(
    writer: &mut Writer,
    doc: DocId,
    format: Format,
    item: TextItem,
    before: Option<TextItem>,
) -> String {
    let old = text_of(writer, doc);
    let model = components(writer, doc);
    apply(writer, vec![move_in_text(doc, item, before)]);
    let new = text_of(writer, doc);
    assert_ne!(old, new, "the text changed");
    assert_eq!(components(writer, doc), model, "the model stays");
    assert_text_is_model(writer, doc, format);
    ok(writer.undo());
    assert_eq!(text_of(writer, doc), old, "undo brings the old text back");
    ok(writer.redo());
    assert_eq!(text_of(writer, doc), new, "redo brings the moved text back");
    new
}

const HEADER_TTL: &str = r#"@prefix : <http://example.org/o#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o> a owl:Ontology ;
    owl:imports <http://example.org/a> ;
    owl:imports <http://example.org/b> ;
    rdfs:label "Alpha" ;
    # About the comment.
    rdfs:comment "Beta" ;
    owl:versionInfo "Gamma" .

:A a owl:Class .
"#;

#[test]
fn move_annotation_turtle() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let g = TextGroup::OntologyAnnotations;
    let gamma = item(&writer, doc, g, "Gamma");
    let alpha = item(&writer, doc, g, "Alpha");
    let text = moved(&mut writer, doc, Format::Turtle, gamma, Some(alpha));
    assert_order(&text, &["Gamma", "Alpha", "Beta"]);
    assert!(text.contains("\"Gamma\" ;"), "{text}");
    assert!(text.ends_with("\"Beta\" .\n\n:A a owl:Class .\n"), "{text}");
    // To the end of the group.
    let alpha = item(&writer, doc, g, "Alpha");
    let text = moved(&mut writer, doc, Format::Turtle, alpha, None);
    assert_order(&text, &["Gamma", "Beta", "Alpha"]);
}

#[test]
fn move_keeps_comments() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let g = TextGroup::OntologyAnnotations;
    let beta = item(&writer, doc, g, "Beta");
    let alpha = item(&writer, doc, g, "Alpha");
    let text = moved(&mut writer, doc, Format::Turtle, beta, Some(alpha));
    assert_order(&text, &["# About the comment.", "Beta", "Alpha", "Gamma"]);
}

#[test]
fn move_import() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let g = TextGroup::Imports;
    let b = item(&writer, doc, g, "example.org/b");
    let a = item(&writer, doc, g, "example.org/a");
    let text = moved(&mut writer, doc, Format::Turtle, b, Some(a));
    assert_order(&text, &["example.org/b", "example.org/a", "Alpha"]);
}

#[test]
fn move_within_object_list() {
    let (mut writer, doc) = turtle(
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o> a owl:Ontology ;
    rdfs:label "a", "b", "c" ;
    rdfs:comment "d" .
"#,
    );
    let g = TextGroup::OntologyAnnotations;
    let c = item(&writer, doc, g, "\"c\"");
    let a = item(&writer, doc, g, "\"a\"");
    let text = moved(&mut writer, doc, Format::Turtle, c, Some(a));
    assert!(text.contains("rdfs:label \"c\", \"a\", \"b\" ;"), "{text}");
}

#[test]
fn move_object_out_of_list() {
    let (mut writer, doc) = turtle(
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o> a owl:Ontology ;
    rdfs:label "a", "b" ;
    rdfs:comment "d" .
"#,
    );
    let g = TextGroup::OntologyAnnotations;
    let a = item(&writer, doc, g, "\"a\"");
    let text = moved(&mut writer, doc, Format::Turtle, a, None);
    assert_order(
        &text,
        &["rdfs:label \"b\"", "rdfs:comment \"d\"", "rdfs:label \"a\""],
    );
    assert!(text.ends_with("rdfs:label \"a\" .\n"), "{text}");
}

#[test]
fn move_gca_turtle() {
    let (mut writer, doc) = turtle(
        r#"@prefix : <http://example.org/o#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o> a owl:Ontology .

:p a owl:ObjectProperty .
:A a owl:Class .
:B a owl:Class .

# First GCA.
[ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :A ] rdfs:subClassOf :B .

# Second GCA.
[ a owl:Restriction ; owl:onProperty :p ; owl:allValuesFrom :B ] rdfs:subClassOf :A .
"#,
    );
    let g = TextGroup::GeneralClassAxioms;
    assert_eq!(items(&writer, doc, g).len(), 2);
    let second = item(&writer, doc, g, "allValuesFrom");
    let first = item(&writer, doc, g, "someValuesFrom");
    let text = moved(&mut writer, doc, Format::Turtle, second, Some(first));
    assert_order(
        &text,
        &[
            "# Second GCA.",
            "allValuesFrom",
            "# First GCA.",
            "someValuesFrom",
        ],
    );
}

#[test]
fn move_prefix_turtle() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let g = TextGroup::Prefixes;
    let rdfs = item(&writer, doc, g, "rdfs");
    let empty = item(&writer, doc, g, "");
    let text = moved(&mut writer, doc, Format::Turtle, rdfs, Some(empty));
    assert!(
        text.starts_with(
            "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n@prefix : <http://example.org/o#> .\n@prefix owl:"
        ),
        "{text}"
    );
}

const HEADER_XML: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns="http://example.org/o#"
     xml:base="http://example.org/o"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
    <owl:Ontology rdf:about="http://example.org/o">
        <owl:imports rdf:resource="http://example.org/a"/>
        <rdfs:label>Alpha</rdfs:label>
        <!-- About the comment. -->
        <rdfs:comment>Beta</rdfs:comment>
    </owl:Ontology>

    <owl:ObjectProperty rdf:about="http://example.org/o#p"/>
    <owl:Class rdf:about="http://example.org/o#A"/>
    <owl:Class rdf:about="http://example.org/o#B"/>

    <owl:Restriction>
        <owl:onProperty rdf:resource="http://example.org/o#p"/>
        <owl:someValuesFrom rdf:resource="http://example.org/o#A"/>
        <rdfs:subClassOf rdf:resource="http://example.org/o#B"/>
    </owl:Restriction>

    <owl:Restriction>
        <owl:onProperty rdf:resource="http://example.org/o#p"/>
        <owl:allValuesFrom rdf:resource="http://example.org/o#B"/>
        <rdfs:subClassOf rdf:resource="http://example.org/o#A"/>
    </owl:Restriction>
</rdf:RDF>
"#;

#[test]
fn move_annotation_rdf_xml() {
    let (mut writer, doc) = rdf_xml(HEADER_XML);
    let g = TextGroup::OntologyAnnotations;
    let beta = item(&writer, doc, g, "Beta");
    let alpha = item(&writer, doc, g, "Alpha");
    let text = moved(&mut writer, doc, Format::RdfXml, beta, Some(alpha));
    assert_order(&text, &["imports", "Beta", "Alpha", "</owl:Ontology>"]);
}

#[test]
fn move_gca_rdf_xml() {
    let (mut writer, doc) = rdf_xml(HEADER_XML);
    let g = TextGroup::GeneralClassAxioms;
    assert_eq!(items(&writer, doc, g).len(), 2);
    let second = item(&writer, doc, g, "allValuesFrom");
    let first = item(&writer, doc, g, "someValuesFrom");
    let text = moved(&mut writer, doc, Format::RdfXml, second, Some(first));
    assert_order(&text, &["allValuesFrom", "someValuesFrom", "</rdf:RDF>"]);
}

#[test]
fn move_prefix_rdf_xml() {
    let (mut writer, doc) = rdf_xml(HEADER_XML);
    let g = TextGroup::Prefixes;
    let rdfs = item(&writer, doc, g, "rdfs");
    let owl = item(&writer, doc, g, "owl");
    let text = moved(&mut writer, doc, Format::RdfXml, rdfs, Some(owl));
    assert_order(&text, &["xmlns:rdfs", "xmlns:owl", "xmlns:rdf="]);
}

fn not_writable(rejection: Rejection) -> syntax::NotWritable {
    match rejection {
        Rejection::Invalid(violations) => match violations.into_iter().next().map(|v| v.kind) {
            Some(ViolationKind::NotWritable { reason, .. }) => reason,
            other => panic!("not a NotWritable: {other:?}"),
        },
        other => panic!("not invalid: {other:?}"),
    }
}

#[test]
fn move_rejected_without_order() {
    // Manchester: no spans of single frame entries.
    let (mut writer, doc) = open(
        SyntaxLanguage::Manchester,
        "Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nOntology: <http://example.org/o>\n    Annotations: rdfs:label \"a\", rdfs:comment \"b\"\n",
    );
    let snapshot = writer.snapshot();
    let Some(document) = snapshot.document(doc) else {
        panic!("no document");
    };
    let keys: Vec<_> = document
        .store()
        .by_kind(ComponentKind::OntologyAnnotation)
        .collect();
    assert_eq!(keys.len(), 2);
    let rejection = reject(
        &mut writer,
        vec![move_in_text(
            doc,
            TextItem::Component(keys[1]),
            Some(TextItem::Component(keys[0])),
        )],
    );
    assert_eq!(
        not_writable(rejection),
        syntax::NotWritable::NoOwnOrder(syntax::NoOwnOrder {
            format: model::Format::Manchester
        })
    );
    // OWL/XML, Functional, OBO: no source text, written in canonical order.
    let mut writer = Writer::new();
    let parsed = ok(model::load(
        HEADER_TTL.as_bytes(),
        &LoadOptions {
            format: Some(Format::Turtle),
            ..LoadOptions::default()
        },
    ));
    let doc = writer.add_document("o".into(), Default::default(), parsed);
    let snapshot = writer.snapshot();
    let Some(document) = snapshot.document(doc) else {
        panic!("no document");
    };
    let keys: Vec<_> = document
        .store()
        .by_kind(ComponentKind::OntologyAnnotation)
        .collect();
    let rejection = reject(
        &mut writer,
        vec![move_in_text(doc, TextItem::Component(keys[1]), None)],
    );
    assert!(matches!(
        not_writable(rejection),
        syntax::NotWritable::NoForm(_)
    ));
}

#[test]
fn move_other_group_rejected() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let alpha = item(&writer, doc, TextGroup::OntologyAnnotations, "Alpha");
    let a = item(&writer, doc, TextGroup::Imports, "example.org/a");
    let rejection = reject(&mut writer, vec![move_in_text(doc, alpha, Some(a))]);
    assert!(matches!(
        not_writable(rejection),
        syntax::NotWritable::Partial(_)
    ));
}

#[test]
fn move_to_same_place_is_no_step() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let g = TextGroup::OntologyAnnotations;
    let alpha = item(&writer, doc, g, "Alpha");
    let beta = item(&writer, doc, g, "Beta");
    let old = text_of(&writer, doc);
    apply(&mut writer, vec![move_in_text(doc, alpha, Some(beta))]);
    assert_eq!(text_of(&writer, doc), old);
    assert!(writer.undo_state().undo.is_none());
}

#[test]
fn move_in_text_conflict() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let g = TextGroup::OntologyAnnotations;
    let gamma = item(&writer, doc, g, "Gamma");
    let alpha = item(&writer, doc, g, "Alpha");
    let planned = tx(&writer, vec![move_in_text(doc, gamma, Some(alpha.clone()))]);
    // Meanwhile `alpha` goes.
    let TextItem::Component(key) = alpha else {
        panic!("a component");
    };
    apply(
        &mut writer,
        vec![Command::RemoveComponent {
            id: model::AxiomId { doc, key },
        }],
    );
    match writer.apply(planned) {
        Err(Rejection::Conflict {
            cause: ConflictCause::Overlap(touches),
            ..
        }) => assert!(!touches.is_empty()),
        other => panic!("expected a conflict, got {other:?}"),
    }
    // A change elsewhere is no conflict.
    let (mut writer, doc) = turtle(HEADER_TTL);
    let gamma = item(&writer, doc, g, "Gamma");
    let alpha = item(&writer, doc, g, "Alpha");
    let planned: Transaction = tx(&writer, vec![move_in_text(doc, gamma, Some(alpha))]);
    let beta = item(&writer, doc, g, "Beta");
    let TextItem::Component(key) = beta else {
        panic!("a component");
    };
    apply(
        &mut writer,
        vec![Command::RemoveComponent {
            id: model::AxiomId { doc, key },
        }],
    );
    ok(writer.apply(planned));
    assert_order(&text_of(&writer, doc), &["Gamma", "Alpha"]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A move and its inverse give the old text back; the model stays.
    #[test]
    fn move_in_text_undo(
        moves in proptest::collection::vec((0usize..5, 0usize..6, 0usize..3), 1..4),
    ) {
        let text = r#"@prefix : <http://example.org/o#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o> a owl:Ontology ;
    rdfs:label "a", "b" ;
    # c
    rdfs:comment "c" ;
    owl:versionInfo "d" ;
    rdfs:seeAlso :e .
"#;
        let (mut writer, doc) = turtle(text);
        let model = components(&writer, doc);
        let mut texts = vec![text_of(&writer, doc)];
        for (from, to, group) in moves {
            let group = [TextGroup::OntologyAnnotations, TextGroup::Prefixes, TextGroup::OntologyAnnotations][group];
            let list = items(&writer, doc, group);
            let item = list[from % list.len()].clone();
            let before = list.get(to).cloned();
            apply(&mut writer, vec![move_in_text(doc, item, before)]);
            prop_assert_eq!(components(&writer, doc), model.clone());
            assert_text_is_model(&writer, doc, Format::Turtle);
            let now = text_of(&writer, doc);
            if texts.last() != Some(&now) {
                texts.push(now);
            }
        }
        // Undo all, each step back to the text before.
        texts.pop();
        while let Some(previous) = texts.pop() {
            ok(writer.undo());
            prop_assert_eq!(text_of(&writer, doc), previous);
        }
        prop_assert_eq!(components(&writer, doc), model);
    }
}

// New components of the groups go on top of their group; an empty group has fixed places.

mod on_top {
    use std::sync::Arc;

    use horned_owl::model::{
        Annotation, AnnotationValue, Build, ClassExpression, Component, Import, Literal,
        OntologyAnnotation, SubClassOf,
    };
    use model::Comp;

    pub fn comp(c: impl Into<Component<model::ArcStr>>) -> Arc<Comp> {
        Arc::new(c.into().into())
    }

    pub fn label(text: &str) -> Arc<Comp> {
        comp(OntologyAnnotation(Annotation {
            ap: Build::new_arc().annotation_property("http://www.w3.org/2000/01/rdf-schema#label"),
            av: AnnotationValue::Literal(Literal::Simple {
                literal: text.to_owned(),
            }),
            ann: model::Annotations::new(),
        }))
    }

    pub fn import(iri: &str) -> Arc<Comp> {
        comp(Import(Build::new_arc().iri(iri)))
    }

    pub fn gca() -> Arc<Comp> {
        let b = Build::new_arc();
        let class = |n: &str| ClassExpression::Class(b.class(format!("http://example.org/o#{n}")));
        comp(SubClassOf {
            sub: ClassExpression::ObjectIntersectionOf(vec![class("A"), class("B")]),
            sup: class("Newest"),
        })
    }
}

fn add(writer: &mut Writer, doc: DocId, component: std::sync::Arc<Comp>) -> String {
    apply(writer, vec![Command::AddComponent { doc, component }]);
    text_of(writer, doc)
}

const GCA_TTL: &str = r#"@prefix : <http://example.org/o#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o> a owl:Ontology .

:p a owl:ObjectProperty .
:A a owl:Class .
:B a owl:Class .

[ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :A ] rdfs:subClassOf :B .
"#;

#[test]
fn new_annotation_on_top() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let text = add(&mut writer, doc, on_top::label("New"));
    assert_order(&text, &["example.org/b", "\"New\"", "Alpha"]);
    assert_text_is_model(&writer, doc, Format::Turtle);
    let (mut writer, doc) = rdf_xml(HEADER_XML);
    let text = add(&mut writer, doc, on_top::label("New"));
    assert_order(&text, &["imports", ">New<", "Alpha"]);
    assert_text_is_model(&writer, doc, Format::RdfXml);
}

#[test]
fn new_import_on_top() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    let text = add(&mut writer, doc, on_top::import("http://example.org/c"));
    assert_order(&text, &["example.org/c", "example.org/a", "example.org/b"]);
    assert_text_is_model(&writer, doc, Format::Turtle);
    let (mut writer, doc) = rdf_xml(HEADER_XML);
    let text = add(&mut writer, doc, on_top::import("http://example.org/c"));
    assert_order(&text, &["example.org/c", "example.org/a\"", "Alpha"]);
    assert_text_is_model(&writer, doc, Format::RdfXml);
}

#[test]
fn new_gca_on_top() {
    let (mut writer, doc) = turtle(GCA_TTL);
    let text = add(&mut writer, doc, on_top::gca());
    assert_order(&text, &["Newest", "someValuesFrom"]);
    assert_text_is_model(&writer, doc, Format::Turtle);
    let (mut writer, doc) = rdf_xml(HEADER_XML);
    let text = add(&mut writer, doc, on_top::gca());
    assert_order(&text, &["Newest", "someValuesFrom", "allValuesFrom"]);
    assert_text_is_model(&writer, doc, Format::RdfXml);
}

#[test]
fn new_prefix_on_top() {
    let (mut writer, doc) = turtle(HEADER_TTL);
    apply(
        &mut writer,
        vec![Command::SetPrefix {
            doc,
            prefix: "ex".to_owned(),
            namespace: "http://example.org/ex#".to_owned(),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.starts_with("@prefix ex: <http://example.org/ex#> .\n@prefix : "),
        "{text}"
    );
    let (mut writer, doc) = rdf_xml(HEADER_XML);
    apply(
        &mut writer,
        vec![Command::SetPrefix {
            doc,
            prefix: "ex".to_owned(),
            namespace: "http://example.org/ex#".to_owned(),
        }],
    );
    let text = text_of(&writer, doc);
    assert_order(
        &text,
        &["<rdf:RDF xmlns:ex=", "xmlns=\"http://example.org/o#\""],
    );
}

#[test]
fn empty_group_places() {
    // Turtle: an import right after `a owl:Ontology`, an annotation after the imports.
    let (mut writer, doc) = turtle(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\n<http://example.org/o> a owl:Ontology ;\n    rdfs:comment \"x\" .\n",
    );
    let text = add(&mut writer, doc, on_top::import("http://example.org/c"));
    assert_order(&text, &["a owl:Ontology", "example.org/c", "rdfs:comment"]);
    assert_text_is_model(&writer, doc, Format::Turtle);
    let (mut writer, doc) = turtle(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<http://example.org/o> a owl:Ontology ;\n    owl:imports <http://example.org/c> ;\n    owl:versionIRI <http://example.org/o/1> .\n",
    );
    let text = add(&mut writer, doc, on_top::label("New"));
    assert_order(&text, &["example.org/c", "\"New\"", "versionIRI"]);
    assert_text_is_model(&writer, doc, Format::Turtle);
    // RDF/XML: an import as the first child of `owl:Ontology`, an annotation after the imports.
    let xml = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
    <owl:Ontology rdf:about="http://example.org/o">
        <owl:imports rdf:resource="http://example.org/a"/>
        <owl:versionIRI rdf:resource="http://example.org/o/1"/>
    </owl:Ontology>
</rdf:RDF>
"#;
    let (mut writer, doc) = rdf_xml(xml);
    let text = add(&mut writer, doc, on_top::label("New"));
    assert_order(&text, &["example.org/a", ">New<", "versionIRI"]);
    assert_text_is_model(&writer, doc, Format::RdfXml);
    let (mut writer, doc) = rdf_xml(&xml.replace(
        "        <owl:imports rdf:resource=\"http://example.org/a\"/>\n",
        "",
    ));
    let text = add(&mut writer, doc, on_top::import("http://example.org/c"));
    assert_order(&text, &["<owl:Ontology", "example.org/c", "versionIRI"]);
    assert_text_is_model(&writer, doc, Format::RdfXml);
    // GCAs at the end of the document, as before.
    let (mut writer, doc) = turtle(
        "@prefix : <http://example.org/o#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<http://example.org/o> a owl:Ontology .\n\n:A a owl:Class .\n",
    );
    let text = add(&mut writer, doc, on_top::gca());
    assert_order(&text, &[":A a owl:Class", "Newest"]);
    assert_text_is_model(&writer, doc, Format::Turtle);
}

/// Every order of the entries of a header keeps each comment once, with its entry; so does a new entry.
#[test]
fn reordering_keeps_each_comment_once() {
    let list = HEADER_TTL.replace(
        "    owl:imports <http://example.org/a> ;\n    owl:imports <http://example.org/b> ;\n",
        "    owl:imports <http://example.org/a> , # core\n        # above b\n        <http://example.org/b> , # extra\n        <http://example.org/c> ;\n",
    );
    let entries = HEADER_TTL.replace(
        "    owl:imports <http://example.org/b> ;\n",
        "    # above b\n    owl:imports # why\n        <http://example.org/b> ; # beside b\n",
    );
    let xml = HEADER_XML.replace(
        "        <rdfs:label>Alpha</rdfs:label>\n",
        "        <!-- About the label. -->\n        <rdfs:label>Alpha</rdfs:label> <!-- beside -->\n",
    );
    for (language, text, comments) in [
        (
            SyntaxLanguage::Turtle,
            list,
            &["# core", "# above b", "# extra", "# About the comment."][..],
        ),
        (
            SyntaxLanguage::Turtle,
            entries,
            &["# above b", "# why", "# beside b", "# About the comment."][..],
        ),
        (
            SyntaxLanguage::RdfXml,
            xml,
            &[
                "<!-- About the label. -->",
                "<!-- beside -->",
                "<!-- About the comment. -->",
            ][..],
        ),
    ] {
        let format = language.format();
        let once = |text: &str| {
            for comment in comments {
                assert_eq!(text.matches(comment).count(), 1, "{comment}\n{text}");
            }
        };
        once(&text);
        for group in [TextGroup::Imports, TextGroup::OntologyAnnotations] {
            let count = {
                let (writer, doc) = open(language, &text);
                items(&writer, doc, group).len()
            };
            for from in 0..count {
                for to in (0..=count).filter(|to| *to != from && *to != from + 1) {
                    let (mut writer, doc) = open(language, &text);
                    let items = items(&writer, doc, group);
                    let new = moved(
                        &mut writer,
                        doc,
                        format,
                        items[from].clone(),
                        items.get(to).cloned(),
                    );
                    once(&new);
                }
            }
        }
        let (mut writer, doc) = open(language, &text);
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: std::sync::Arc::new(
                    model::annotation::import("http://example.org/new").into(),
                ),
            }],
        );
        assert_text_is_model(&writer, doc, format);
        once(&text_of(&writer, doc));
    }
}

/// A comment above the first child of an RDF/XML header goes with it.
#[test]
fn moving_a_header_child_takes_its_comments_along() {
    let text = HEADER_XML.replace(
        "        <owl:imports",
        "        <!-- About the import. -->\n        <owl:imports",
    );
    let (mut writer, doc) = rdf_xml(&text);
    let g = TextGroup::OntologyAnnotations;
    let beta = item(&writer, doc, g, "Beta");
    let alpha = item(&writer, doc, g, "Alpha");
    let new = moved(&mut writer, doc, Format::RdfXml, beta, Some(alpha));
    assert_order(
        &new,
        &[
            "About the import",
            "imports",
            "About the comment",
            "Beta",
            "Alpha",
        ],
    );
    let (mut writer, doc) = rdf_xml(&text);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: std::sync::Arc::new(
                model::annotation::import("http://example.org/new").into(),
            ),
        }],
    );
    assert_order(
        &text_of(&writer, doc),
        &[
            "example.org/new",
            "About the import",
            "example.org/a",
            "Alpha",
            "About the comment",
            "Beta",
        ],
    );
}
