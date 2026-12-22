//! RDF/XML written format-preserving: changes go into the
//! node elements they touch, new text follows the neighbours and the OWL API.

use std::collections::HashSet;
use std::sync::Arc;

use commands::{Command, Rejection, ViolationKind, Writer};
use horned_owl::model::{
    Annotation, AnnotationAssertion, Build, ClassExpression, Component, DeclareClass,
    DeclareObjectProperty, Literal, SubClassOf,
};
use model::{ArcStr, AxiomId, Comp, ComponentKind, DocId, Format, Kinded, LoadOptions};
use syntax::{LoadedSource, SyntaxLanguage};

mod common;

use common::tx;

/// `value`, or a panic naming `what`.
fn some<T>(value: Option<T>, what: &str) -> T {
    match value {
        Some(value) => value,
        None => panic!("no {what}"),
    }
}

/// `value`, or a panic with the error.
fn ok<T, E: std::fmt::Display>(value: Result<T, E>) -> T {
    match value {
        Ok(value) => value,
        Err(err) => panic!("{err}"),
    }
}

/// A writer with `text` loaded as an RDF/XML document with source text.
fn open(text: &str) -> (Writer, DocId) {
    let (parsed, source) = ok(syntax::read_tolerant(SyntaxLanguage::RdfXml, text, &[]));
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source("o.owl".into(), Default::default(), parsed, source);
    (writer, doc)
}

fn open_corpus(path: &str) -> (Writer, DocId, String) {
    let text = ok(String::from_utf8(testkit::entry(path).read()));
    let (writer, doc) = open(&text);
    (writer, doc, text)
}

fn text_of(writer: &Writer, doc: DocId) -> String {
    some(writer.sources().get(doc), "source text")
        .text()
        .to_string()
}

fn apply(writer: &mut Writer, commands: Vec<Command>) -> Result<(), Rejection> {
    let tx = tx(writer, commands);
    writer.apply(tx).map(|_| ())
}

/// Horned-OWL reads the text to exactly the components of the model, and the spans equal a fresh mapping.
fn assert_text_is_model(writer: &Writer, doc: DocId) {
    let text = text_of(writer, doc);
    let options = LoadOptions {
        format: Some(Format::RdfXml),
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
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let model: HashSet<Comp> = store
        .iter()
        .filter(|(_, c)| c.kind() != ComponentKind::DocIRI)
        .map(|(_, c)| c.clone())
        .collect();
    assert_eq!(read, model, "text:\n{text}");
    let sources = writer.sources();
    let source = some(sources.get(doc), "source text");
    let comps: Vec<Arc<Comp>> = store.iter().map(|(_, c)| Arc::new(c.clone())).collect();
    let tree = ok(syntax::parse(SyntaxLanguage::RdfXml, text.clone()));
    let fresh = LoadedSource::new(tree, &comps).into_source_text(&comps, |c| store.find(c));
    assert_eq!(fresh.blocks(), source.blocks(), "blocks differ\n{text}");
    for (key, comp) in store.iter() {
        assert_eq!(
            fresh.spans(key),
            source.spans(key),
            "spans of {comp:?}\n{text}"
        );
    }
}

/// The changed lines of `new` against `old`: `-` removed, `+` added, with the line number of the first change.
fn diff(old: &str, new: &str) -> String {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let a = &a[prefix..a.len() - suffix];
    let b = &b[prefix..b.len() - suffix];
    // Longest common subsequence of the changed region.
    let mut lcs = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut out = format!("@@ line {}\n", prefix + 1);
    let (mut i, mut j) = (0, 0);
    let line = |s: &str| s.trim_end_matches(['\r', '\n']).to_owned();
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.push_str(&format!("  {}\n", line(a[i])));
            i += 1;
            j += 1;
        } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
            out.push_str(&format!("+ {}\n", line(b[j])));
            j += 1;
        } else {
            out.push_str(&format!("- {}\n", line(a[i])));
            i += 1;
        }
    }
    out
}

const EX: &str = "http://example.org/o#";

fn class(name: &str) -> ClassExpression<ArcStr> {
    ClassExpression::Class(Build::new_arc().class(format!("{EX}{name}")))
}

fn comp(c: impl Into<Component<ArcStr>>) -> Arc<Comp> {
    Arc::new(c.into().into())
}

fn declare(name: &str) -> Arc<Comp> {
    comp(DeclareClass(Build::new_arc().class(format!("{EX}{name}"))))
}

fn sub(a: &str, b: ClassExpression<ArcStr>) -> Arc<Comp> {
    comp(SubClassOf {
        sub: class(a),
        sup: b,
    })
}

fn label(subject: &str, property: &str, value: &str) -> Arc<Comp> {
    let b = Build::new_arc();
    comp(AnnotationAssertion {
        subject: b.iri(format!("{EX}{subject}")).into(),
        ann: Annotation {
            ap: b.annotation_property(property),
            av: Literal::Simple {
                literal: value.to_owned(),
            }
            .into(),
            ann: model::Annotations::new(),
        },
    })
}

fn key_of(writer: &Writer, doc: DocId, comp: &Comp) -> AxiomId {
    let snapshot = writer.snapshot();
    let key = some(
        some(snapshot.document(doc), "document").store().find(comp),
        "component",
    );
    AxiomId { doc, key }
}

/// Applies `commands`, checks the text against the model, snapshots the diff, undoes and checks the text is back.
fn change(name: &str, text: &str, commands: impl Fn(&Writer, DocId) -> Vec<Command>) -> String {
    let (mut writer, doc) = open(text);
    let commands = commands(&writer, doc);
    if let Err(rejection) = apply(&mut writer, commands) {
        panic!("{name}: {rejection}");
    }
    assert_text_is_model(&writer, doc);
    let new = text_of(&writer, doc);
    let changed = diff(text, &new);
    insta::assert_snapshot!(name, changed);
    assert!(ok(writer.undo()).is_some());
    assert_eq!(text_of(&writer, doc), text, "{name}: text after undo");
    new
}

/// An OWL API document: banners, `<!-- IRI -->` comments, absolute IRIs, classes sorted.
const OWLAPI: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns="http://example.org/o#"
     xml:base="http://example.org/o"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:xml="http://www.w3.org/XML/1998/namespace"
     xmlns:xsd="http://www.w3.org/2001/XMLSchema#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
    <owl:Ontology rdf:about="http://example.org/o"/>



    <!--
    ///////////////////////////////////////////////////////////////////////////////////////
    //
    // Classes
    //
    ///////////////////////////////////////////////////////////////////////////////////////
     -->




    <!-- http://example.org/o#A -->

    <owl:Class rdf:about="http://example.org/o#A">
        <rdfs:subClassOf rdf:resource="http://example.org/o#C"/>
        <rdfs:label xml:lang="en">a</rdfs:label>
    </owl:Class>



    <!-- http://example.org/o#C -->

    <owl:Class rdf:about="http://example.org/o#C"/>



    <!-- http://example.org/o#D -->

    <owl:Class rdf:about="http://example.org/o#D">
        <rdfs:label xml:lang="en">d</rdfs:label>
        <rdfs:subClassOf rdf:resource="http://example.org/o#C"/>
    </owl:Class>
</rdf:RDF>



<!-- Generated by the OWL API (version 4.5.29) https://github.com/owlcs/owlapi -->
"#;

#[test]
fn rdf_xml_new_block_in_rubric_alphabetical() {
    change("new_class_alphabetical", OWLAPI, |_, doc| {
        vec![Command::AddComponent {
            doc,
            component: declare("B"),
        }]
    });
    // A new rubric gets its banner, before the classes.
    change("new_rubric_with_banner", OWLAPI, |_, doc| {
        vec![Command::AddComponent {
            doc,
            component: comp(DeclareObjectProperty(
                Build::new_arc().object_property(format!("{EX}p")),
            )),
        }]
    });
}

#[test]
fn rdf_xml_new_property_in_owlapi_order() {
    // A is in OWL API order: a restriction goes after the named superclass, before the label.
    change("new_property_owlapi_order", OWLAPI, |_, doc| {
        vec![
            Command::AddComponent {
                doc,
                component: comp(DeclareObjectProperty(
                    Build::new_arc().object_property(format!("{EX}p")),
                )),
            },
            Command::AddComponent {
                doc,
                component: sub(
                    "A",
                    ClassExpression::ObjectSomeValuesFrom {
                        ope: Build::new_arc().object_property(format!("{EX}p")).into(),
                        bce: Box::new(class("D")),
                    },
                ),
            },
        ]
    });
    // D is not: the new element goes to the end.
    change("new_property_unsorted_block", OWLAPI, |_, doc| {
        vec![Command::AddComponent {
            doc,
            component: sub("D", class("A")),
        }]
    });
}

#[test]
fn rdf_xml_empty_element_expands() {
    let new = change("empty_element_expands", OWLAPI, |_, doc| {
        vec![Command::AddComponent {
            doc,
            component: sub("C", class("A")),
        }]
    });
    // Losing its last property element, it collapses again, as the OWL API writes it.
    let (mut writer, doc) = open(&new);
    let id = key_of(&writer, doc, &sub("C", class("A")));
    ok(apply(&mut writer, vec![Command::RemoveComponent { id }]));
    assert_eq!(text_of(&writer, doc), OWLAPI);
}

#[test]
fn rdf_xml_declaration_removed_renames_element() {
    let new = change("declaration_removed", OWLAPI, |writer, doc| {
        vec![Command::RemoveComponent {
            id: key_of(writer, doc, &declare("A")),
        }]
    });
    // A declaration that comes types the `rdf:Description` again.
    let (mut writer, doc) = open(&new);
    ok(apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare("A"),
        }],
    ));
    assert_eq!(text_of(&writer, doc), OWLAPI);
    // A block that keeps nothing goes with its comment and separator lines.
    change("declaration_removed_block_goes", OWLAPI, |writer, doc| {
        vec![Command::RemoveComponent {
            id: key_of(writer, doc, &declare("C")),
        }]
    });
}

#[test]
fn rdf_xml_reification_follows_axiom_block() {
    change("reification_follows_axiom", OWLAPI, |writer, doc| {
        vec![Command::SetAxiomAnnotations {
            id: key_of(writer, doc, &sub("A", class("C"))),
            annotations: common::annotations(&["why"]),
        }]
    });
}

/// A general class axiom whose blank node, shared by `rdf:nodeID`, carries two subclass axioms.
const SHARED: &str = r##"<?xml version="1.0"?>
<rdf:RDF xmlns="http://example.org/o#"
     xml:base="http://example.org/o"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
    <owl:Ontology rdf:about="http://example.org/o"/>
    <owl:Class rdf:about="#A"/>
    <owl:Class rdf:about="#B"/>
    <owl:Class rdf:about="#C"/>
    <owl:Class rdf:nodeID="gca">
        <owl:unionOf rdf:parseType="Collection">
            <rdf:Description rdf:about="#A"/>
            <rdf:Description rdf:about="#B"/>
        </owl:unionOf>
        <rdfs:subClassOf rdf:resource="#C"/>
    </owl:Class>
    <rdf:Description rdf:nodeID="gca">
        <rdfs:subClassOf rdf:resource="#A"/>
    </rdf:Description>
</rdf:RDF>
"##;

#[test]
fn rdf_xml_shared_node_id_is_rejected() {
    let (mut writer, doc) = open(SHARED);
    let union = ClassExpression::ObjectUnionOf(vec![class("A"), class("B")]);
    let gci = comp(SubClassOf {
        sub: union,
        sup: class("C"),
    });
    let id = key_of(&writer, doc, &gci);
    // The node carries the triples of two axioms: neither has an exact place, and the writer does not touch it
    // partly.
    let rejection = apply(&mut writer, vec![Command::RemoveComponent { id }]);
    assert!(
        matches!(
            &rejection,
            Err(Rejection::Invalid(v)) if matches!(
                &v[0].kind,
                ViolationKind::NotWritable {
                    reason: syntax::NotWritable::Partial(_) | syntax::NotWritable::NotLocated(_),
                    ..
                }
            )
        ),
        "{rejection:?}"
    );
    assert_eq!(text_of(&writer, doc), SHARED);

    // A restriction shared by two subclass axioms stays while one of them changes.
    let (mut writer, doc, text) = open_corpus("edge-cases/rdf/blank-node-lists.rdf");
    let iri = "http://example.org/noesis/edge-cases/rdf/blank-node-lists#";
    let b = Build::new_arc();
    let restriction = ClassExpression::ObjectAllValuesFrom {
        ope: b.object_property(format!("{iri}partOf")).into(),
        bce: Box::new(ClassExpression::Class(b.class(format!("{iri}Vehicle")))),
    };
    let wheel = |sup: ClassExpression<ArcStr>| {
        comp(SubClassOf {
            sub: ClassExpression::Class(b.class(format!("{iri}Wheel"))),
            sup,
        })
    };
    let id = key_of(&writer, doc, &wheel(restriction));
    let device = ClassExpression::Class(b.class(format!("{iri}Device")));
    ok(apply(
        &mut writer,
        vec![Command::ReplaceComponent {
            id,
            component: wheel(device),
        }],
    ));
    assert_text_is_model(&writer, doc);
    let new = text_of(&writer, doc);
    insta::assert_snapshot!("shared_node_stays", diff(&text, &new));
    let shared = "<owl:Restriction rdf:nodeID=\"partOfVehicle\">";
    assert!(new.contains(shared));
}

#[test]
fn rdf_xml_style_follows_neighbours() {
    // Entities, comments above entities (Protégé of old).
    let (_, _, comments) = open_corpus("edge-cases/rdf/comments.rdf");
    change("style_entities", &comments, |_, doc| {
        let iri = "http://example.org/noesis/edge-cases/rdf/comments#";
        vec![
            Command::AddComponent {
                doc,
                component: comp(DeclareClass(Build::new_arc().class(format!("{iri}AB")))),
            },
            Command::AddComponent {
                doc,
                component: comp(SubClassOf {
                    sub: ClassExpression::Class(Build::new_arc().class(format!("{iri}B"))),
                    sup: ClassExpression::Class(Build::new_arc().class(format!("{iri}A"))),
                }),
            },
        ]
    });
    // `#x` relative to `xml:base`, two-space indentation, no comments.
    let relative = r##"<rdf:RDF xmlns="http://example.org/o#" xml:base="http://example.org/o"
  xmlns:owl="http://www.w3.org/2002/07/owl#"
  xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
  xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
  <owl:Ontology rdf:about="http://example.org/o"/>
  <owl:Class rdf:about="#A">
    <rdfs:subClassOf rdf:resource="#C"/>
  </owl:Class>
  <owl:Class rdf:about="#C"/>
</rdf:RDF>
"##;
    change("style_relative", relative, |_, doc| {
        vec![
            Command::AddComponent {
                doc,
                component: declare("B"),
            },
            Command::AddComponent {
                doc,
                component: sub(
                    "B",
                    ClassExpression::ObjectComplementOf(Box::new(class("A"))),
                ),
            },
        ]
    });
}

#[test]
fn rdf_xml_bom_crlf_and_escapes() {
    let (_, _, text) = open_corpus("edge-cases/rdf/bom-crlf.rdf");
    let new = change("bom_crlf_escapes", &text, |_, doc| {
        let iri = "http://example.org/noesis/edge-cases/rdf/bom-crlf#";
        let b = Build::new_arc();
        vec![Command::AddComponent {
            doc,
            component: comp(AnnotationAssertion {
                subject: b.iri(format!("{iri}Asset")).into(),
                ann: Annotation {
                    ap: b.annotation_property("http://www.w3.org/2000/01/rdf-schema#comment"),
                    av: Literal::Simple {
                        literal: "a & <b>\r\nc".to_owned(),
                    }
                    .into(),
                    ann: model::Annotations::new(),
                },
            }),
        }]
    });
    assert!(new.starts_with('\u{feff}'));
    assert_eq!(new.matches('\n').count(), new.matches("\r\n").count());
}

#[test]
fn rdf_xml_new_prefix() {
    change("new_prefix", OWLAPI, |_, doc| {
        vec![Command::SetPrefix {
            doc,
            prefix: "ex".to_owned(),
            namespace: "http://example.org/x#".to_owned(),
        }]
    });
}

#[test]
#[should_panic(expected = "InvalidPrefixName")]
fn undo_restores_an_xml_prefix_starting_with_an_underscore() {
    let text = OWLAPI.replace(
        "     xmlns:rdfs=",
        "     xmlns:_ex=\"http://example.org/x#\"\n     xmlns:rdfs=",
    );
    let (mut writer, doc) = open(&text);
    assert_text_is_model(&writer, doc);
    ok(apply(
        &mut writer,
        vec![Command::RemovePrefix {
            doc,
            prefix: "_ex".to_owned(),
        }],
    ));
    assert!(!text_of(&writer, doc).contains("xmlns:_ex="));
    assert!(writer.undo().unwrap().is_some());
    assert_eq!(text_of(&writer, doc), text);
    let snapshot = writer.snapshot();
    let prefixes = some(snapshot.document(doc), "document").prefixes();
    assert_eq!(prefixes.get("_ex"), Some("http://example.org/x#"));
}

#[test]
#[should_panic(expected = "unused namespace retained")]
fn removing_an_unused_xml_prefix_leaves_no_replacement() {
    let namespace = "http://example.org/unused#";
    let text = OWLAPI.replace(
        "     xmlns:rdfs=",
        &format!("     xmlns:ex=\"{namespace}\"\n     xmlns:rdfs="),
    );
    let (mut writer, doc) = open(&text);
    ok(apply(
        &mut writer,
        vec![Command::RemovePrefix {
            doc,
            prefix: "ex".to_owned(),
        }],
    ));
    assert_text_is_model(&writer, doc);
    let new = text_of(&writer, doc);
    assert!(!new.contains("xmlns:ex="));
    assert!(!new.contains(namespace), "unused namespace retained: {new}");
    let snapshot = writer.snapshot();
    let prefixes = some(snapshot.document(doc), "document").prefixes();
    assert!(prefixes.iter().all(|(_, ns)| ns != namespace));
}

#[test]
fn rdf_xml_removed_prefix_in_use_like_owlapi() {
    let text = OWLAPI.replace(
        "<rdfs:label xml:lang=\"en\">a</rdfs:label>",
        "<rdfs:label xml:lang=\"en\">a</rdfs:label>\n        <ex:note>n</ex:note>",
    );
    let text = text.replace(
        "     xmlns:rdfs=",
        "     xmlns:ex=\"http://example.org/x#\"\n     xmlns:rdfs=",
    );
    let (mut writer, doc) = open(&text);
    ok(apply(
        &mut writer,
        vec![Command::RemovePrefix {
            doc,
            prefix: "ex".to_owned(),
        }],
    ));
    assert_text_is_model(&writer, doc);
    let new = text_of(&writer, doc);
    insta::assert_snapshot!("removed_prefix_in_use", diff(&text, &new));
    // The made-up prefix is in the prefix table too, and goes with undo.
    let snapshot = writer.snapshot();
    let prefixes = some(snapshot.document(doc), "document").prefixes();
    assert_eq!(prefixes.get("x"), Some("http://example.org/x#"));
    assert_eq!(prefixes.get("ex"), None);
    ok(writer.undo());
    assert_eq!(text_of(&writer, doc), text);
    let snapshot = writer.snapshot();
    let prefixes = some(snapshot.document(doc), "document").prefixes();
    assert_eq!(prefixes.get("x"), None);
    assert_eq!(prefixes.get("ex"), Some("http://example.org/x#"));
}

#[test]
fn rdf_xml_undeclared_namespace_gets_root_prefix() {
    let (mut writer, doc) = open(OWLAPI);
    // Horned-OWL reads the assertion as an annotation once the property is declared.
    ok(apply(
        &mut writer,
        vec![
            Command::AddComponent {
                doc,
                component: comp(horned_owl::model::DeclareAnnotationProperty(
                    Build::new_arc().annotation_property("http://purl.org/dc/terms/creator"),
                )),
            },
            Command::AddComponent {
                doc,
                component: label("C", "http://purl.org/dc/terms/creator", "R. N."),
            },
        ],
    ));
    assert_text_is_model(&writer, doc);
    let new = text_of(&writer, doc);
    insta::assert_snapshot!("undeclared_namespace", diff(OWLAPI, &new));
    let snapshot = writer.snapshot();
    assert_eq!(
        some(snapshot.document(doc), "document")
            .prefixes()
            .get("terms"),
        Some("http://purl.org/dc/terms/")
    );
    ok(writer.undo());
    assert_eq!(text_of(&writer, doc), OWLAPI);
    let snapshot = writer.snapshot();
    assert_eq!(
        some(snapshot.document(doc), "document")
            .prefixes()
            .get("terms"),
        None
    );
    // An IRI without an NCName local part has no element name.
    let rejection = apply(
        &mut writer,
        vec![
            Command::AddComponent {
                doc,
                component: comp(horned_owl::model::DeclareAnnotationProperty(
                    Build::new_arc().annotation_property("http://example.org/1"),
                )),
            },
            Command::AddComponent {
                doc,
                component: label("C", "http://example.org/1", "x"),
            },
        ],
    );
    assert!(
        matches!(
            &rejection,
            Err(Rejection::Invalid(v)) if matches!(
                &v[0].kind,
                ViolationKind::NotWritable { reason: syntax::NotWritable::NoForm(_), .. }
            )
        ),
        "{rejection:?}"
    );
}

#[test]
fn undo_restores_rdf_xml_text_byte_exact() {
    let (mut writer, doc, text) = open_corpus("fetched/pizza/pizza.owl");
    let p = "http://www.co-ode.org/ontologies/pizza/pizza.owl#";
    let b = Build::new_arc();
    let american = |sup: &str| {
        comp(SubClassOf {
            sub: ClassExpression::Class(b.class(format!("{p}American"))),
            sup: ClassExpression::Class(b.class(format!("{p}{sup}"))),
        })
    };
    let named = key_of(&writer, doc, &american("NamedPizza"));
    let steps = vec![
        vec![Command::AddComponent {
            doc,
            component: comp(DeclareClass(b.class(format!("{p}Calzone")))),
        }],
        vec![Command::ReplaceComponent {
            id: named,
            component: american("Food"),
        }],
        vec![Command::RemoveComponent { id: named }],
        vec![Command::SetAxiomAnnotations {
            id: key_of(
                &writer,
                doc,
                &comp(DeclareClass(b.class(format!("{p}Hot")))),
            ),
            annotations: common::annotations(&["spicy"]),
        }],
    ];
    let mut applied = 0;
    for commands in steps {
        if apply(&mut writer, commands).is_ok() {
            applied += 1;
            assert_text_is_model(&writer, doc);
        }
    }
    assert!(applied >= 3, "{applied}");
    while ok(writer.undo()).is_some() {}
    assert_eq!(text_of(&writer, doc), text);
}

/// The RDF/XML files of the corpus the OWL API wrote.
const OWLAPI_FILES: [&str; 4] = [
    "fetched/pizza/pizza.owl",
    "fetched/bfo/bfo-core.owl",
    "fetched/bfo/bfo-temporalized-relations.owl",
    "fetched/ro/ro.owl",
];

#[test]
fn owlapi_file_round_trip_no_diff() {
    for path in OWLAPI_FILES {
        let (mut writer, doc, text) = open_corpus(path);
        let snapshot = writer.snapshot();
        let document = some(snapshot.document(doc), "document");
        assert!(!document.dirty(), "{path}");
        // Saving an unchanged document writes nothing; its text is the file.
        let sources = writer.sources();
        let job = ok(commands::save::prepare(
            &snapshot,
            &sources,
            doc,
            &commands::save::SaveOptions::default(),
            &[],
        ));
        assert!(job.is_none(), "{path}");
        assert_eq!(text_of(&writer, doc), text, "{path}");
        // A change and its undo leave the text as the file, and the document clean.
        ok(apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: declare("RoundTrip"),
            }],
        ));
        ok(writer.undo());
        assert_eq!(text_of(&writer, doc), text, "{path}");
        let snapshot = writer.snapshot();
        assert!(!some(snapshot.document(doc), "document").dirty(), "{path}");
    }
}

#[test]
fn change_rewrites_only_block() {
    let (mut writer, doc, text) = open_corpus("fetched/pizza/pizza.owl");
    let p = "http://www.co-ode.org/ontologies/pizza/pizza.owl#";
    let b = Build::new_arc();
    let american = |sup: &str| {
        comp(SubClassOf {
            sub: ClassExpression::Class(b.class(format!("{p}American"))),
            sup: ClassExpression::Class(b.class(format!("{p}{sup}"))),
        })
    };
    let id = key_of(&writer, doc, &american("NamedPizza"));
    ok(apply(
        &mut writer,
        vec![Command::ReplaceComponent {
            id,
            component: american("Pizza"),
        }],
    ));
    let new = text_of(&writer, doc);
    let changed = diff(&text, &new);
    // One line replaced; a canonical rewrite by Horned-OWL changes about 90 % of the lines.
    assert_eq!(
        changed.lines().filter(|l| l.starts_with('-')).count(),
        1,
        "{changed}"
    );
    assert_eq!(
        changed.lines().filter(|l| l.starts_with('+')).count(),
        1,
        "{changed}"
    );
}

#[test]
fn rdf_xml_loads_with_source() {
    let entry = testkit::entry("edge-cases/rdf/comments.rdf");
    let text = ok(String::from_utf8(entry.read()));
    let (parsed, source) = ok(syntax::read_tolerant(
        SyntaxLanguage::RdfXml,
        text.clone(),
        &[],
    ));
    assert_eq!(parsed.format, Format::RdfXml);
    // The namespaces of the root element are the prefixes; Horned-OWL does not report them.
    let prefixes = some(parsed.prefixes.clone(), "prefixes");
    assert!(prefixes.contains(&(
        "rdfs".to_owned(),
        "http://www.w3.org/2000/01/rdf-schema#".to_owned()
    )));
    assert!(parsed.file.matches(text.as_bytes()));
    let comps = parsed.components.clone();
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source("c.rdf".into(), Default::default(), parsed, source);
    assert_eq!(text_of(&writer, doc), text);
    let sources = writer.sources();
    let source = some(sources.get(doc), "source text");
    assert_eq!(source.blocks()[0].kind, syntax::BlockKind::Namespaces);
    let in_text = comps
        .iter()
        .filter(|c| c.kind() != ComponentKind::DocIRI)
        .count();
    assert_eq!(
        source.mapped(),
        in_text,
        "every component in the text has a span"
    );
    assert_text_is_model(&writer, doc);
    // Ill-formed XML does not load.
    let broken = ok(String::from_utf8(
        testkit::entry("edge-cases/rdf/broken.rdf").read(),
    ));
    assert!(syntax::read_tolerant(SyntaxLanguage::RdfXml, broken, &[]).is_err());
}

#[test]
fn rdf_xml_saves_without_rewrite_hint() {
    let (mut writer, doc) = open(OWLAPI);
    ok(apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare("B"),
        }],
    ));
    let snapshot = writer.snapshot();
    assert!(some(snapshot.document(doc), "document").dirty());
    let sources = writer.sources();
    // No confirmation needed: the bytes are the source text, not a canonical rewrite.
    let job = some(
        ok(commands::save::prepare(
            &snapshot,
            &sources,
            doc,
            &commands::save::SaveOptions::default(),
            &[],
        )),
        "save job",
    );
    assert!(!job.rewrite);
    assert_eq!(job.bytes, text_of(&writer, doc).as_bytes());
    // Undo back to the file makes the document clean again: the dirty flag follows the text.
    ok(writer.undo());
    let snapshot = writer.snapshot();
    assert!(!some(snapshot.document(doc), "document").dirty());
}

#[test]
fn rdf_xml_input_is_rejected() {
    let (mut writer, doc) = open(OWLAPI);
    let edit = syntax::TextEdit {
        range: 0..0,
        text: " ".to_owned(),
    };
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let planned = commands::plan_input(&snapshot, &sources, doc, vec![edit.clone()], &[], "Typing");
    assert!(
        matches!(
            planned,
            Err(commands::InputError::Reparse(
                syntax::ReparseError::Unsupported(SyntaxLanguage::RdfXml)
            ))
        ),
        "{planned:?}"
    );
    // The writer refuses the command too, structured, and leaves the text as it is.
    let rejection = apply(
        &mut writer,
        vec![Command::ApplyTextEdits {
            doc,
            edits: vec![edit],
            rejected: Vec::new(),
        }],
    );
    assert_eq!(
        rejection,
        Err(Rejection::Invalid(vec![commands::Violation {
            command: 0,
            kind: ViolationKind::InputNotSupported {
                doc,
                language: SyntaxLanguage::RdfXml,
            },
        }]))
    );
    assert_eq!(text_of(&writer, doc), OWLAPI);
}

/// `text` is well-formed XML for a parser that also checks comments and end tags.
fn assert_xml_well_formed(text: &str) {
    let mut reader = quick_xml::Reader::from_str(text);
    let config = reader.config_mut();
    config.check_comments = true;
    config.check_end_names = true;
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Eof) => break,
            Ok(_) => {}
            Err(err) => panic!(
                "not well-formed at {}: {err}\n{text}",
                reader.error_position()
            ),
        }
    }
}

#[test]
fn iri_comment_stays_well_formed() {
    for iri in [
        "http://example.org/o#A--B",
        "http://example.org/o#B-",
        "http://example.org/o#B?x=1&y='2'",
        "http://example.org/o#B",
    ] {
        let (mut writer, doc) = open(OWLAPI);
        let declaration = comp(DeclareClass(Build::new_arc().class(iri)));
        ok(apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: declaration.clone(),
            }],
        ));
        assert_text_is_model(&writer, doc);
        assert_xml_well_formed(&text_of(&writer, doc));
        // Removing the class takes its comment along, whatever form the comment took.
        let id = key_of(&writer, doc, &declaration);
        ok(apply(&mut writer, vec![Command::RemoveComponent { id }]));
        assert_eq!(text_of(&writer, doc), OWLAPI, "{iri}");
        ok(writer.undo());
        ok(writer.undo());
        assert_eq!(text_of(&writer, doc), OWLAPI, "{iri}");
    }
}

#[test]
fn namespace_change_keeps_single_quoted_attribute_valid() {
    for (quoted, namespace) in [
        ("xmlns:ex='http://e/old#'", "http://e/new's#"),
        ("xmlns:ex=\"http://e/old#\"", "http://e/new's#"),
        ("xmlns:ex='http://e/old#'", "http://e/a&b'c#"),
    ] {
        let text = OWLAPI.replace(
            "     xmlns:rdfs=",
            &format!("     {quoted}\n     xmlns:rdfs="),
        );
        let (mut writer, doc) = open(&text);
        ok(apply(
            &mut writer,
            vec![Command::SetPrefix {
                doc,
                prefix: "ex".to_owned(),
                namespace: namespace.to_owned(),
            }],
        ));
        let new = text_of(&writer, doc);
        assert_xml_well_formed(&new);
        assert_text_is_model(&writer, doc);
        let snapshot = writer.snapshot();
        let prefixes = some(snapshot.document(doc), "document").prefixes();
        assert_eq!(prefixes.get("ex"), Some(namespace));
        ok(writer.undo());
        assert_eq!(text_of(&writer, doc), text);
    }
}

/// An RDF/XML document with `root` attributes on the root element and `body` as its node elements.
fn xml_document(root: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:owl=\"http://www.w3.org/2002/07/owl#\"\n     xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"\n     xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\"\n     {root}>\n    <owl:Ontology rdf:about=\"http://example.org/o\"/>\n{body}\n</rdf:RDF>\n"
    )
}

/// Applies `commands` to `text`, checks the text against the model and that undo restores it.
fn written(text: &str, commands: impl Fn(DocId) -> Vec<Command>) -> String {
    let (mut writer, doc) = open(text);
    if let Err(rejection) = apply(&mut writer, commands(doc)) {
        panic!("{rejection}\n{text}");
    }
    assert_text_is_model(&writer, doc);
    let new = text_of(&writer, doc);
    assert!(ok(writer.undo()).is_some());
    assert_eq!(text_of(&writer, doc), text);
    new
}

const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";

#[test]
fn plain_literal_under_inherited_language_stays_plain() {
    let class = "    <owl:Class rdf:about=\"http://example.org/o#A\"/>";
    let local = "    <owl:Class rdf:about=\"http://example.org/o#A\" xml:lang=\"de\">\n        <rdfs:comment>c</rdfs:comment>\n    </owl:Class>";
    for text in [
        xml_document("xml:lang=\"de\"", class),
        xml_document("xml:base=\"http://example.org/o\"", local),
    ] {
        written(&text, |doc| {
            vec![Command::AddComponent {
                doc,
                component: label("A", RDFS_LABEL, "plain"),
            }]
        });
    }
}

#[test]
fn local_namespace_binding_is_respected() {
    // `rdfs` names another namespace inside the node element, and a declared default namespace there too.
    let body = "    <owl:Class rdf:about=\"http://example.org/o#A\" xmlns:rdfs=\"http://example.org/other#\" xmlns=\"http://example.org/other#\">\n        <rdfs:note>n</rdfs:note>\n    </owl:Class>";
    let text = xml_document(
        "xmlns:other=\"http://example.org/other#\"",
        &format!(
            "    <owl:AnnotationProperty rdf:about=\"http://example.org/other#note\"/>\n{body}"
        ),
    );
    written(&text, |doc| {
        vec![
            Command::AddComponent {
                doc,
                component: label("A", RDFS_LABEL, "a"),
            },
            Command::AddComponent {
                doc,
                component: sub("A", class("B")),
            },
        ]
    });
}

#[test]
fn local_base_is_respected() {
    let text = xml_document(
        "xml:base=\"http://example.org/o\"",
        "    <owl:Class rdf:about=\"#A\"/>\n    <owl:Class rdf:about=\"#B\"/>\n    <owl:Class rdf:about=\"#D\"/>\n    <owl:Class rdf:about=\"#E\"/>\n    <owl:Class rdf:about=\"http://example.org/o#C\" xml:base=\"http://other.org/x\">\n        <rdfs:comment>c</rdfs:comment>\n    </owl:Class>",
    );
    written(&text, |doc| {
        vec![Command::AddComponent {
            doc,
            component: sub("C", class("B")),
        }]
    });
}

#[test]
fn removed_prefix_avoids_a_locally_rebound_alias() {
    let text = xml_document(
        "xmlns:ex=\"http://example.org/old#\" xmlns:x=\"http://example.org/old#\"",
        "    <owl:AnnotationProperty rdf:about=\"http://example.org/old#note\"/>\n    <owl:Class rdf:about=\"http://example.org/o#A\" xmlns:x=\"http://example.org/other#\">\n        <ex:note>n</ex:note>\n    </owl:Class>",
    );
    written(&text, |doc| {
        vec![Command::RemovePrefix {
            doc,
            prefix: "ex".to_owned(),
        }]
    });
}

fn add_label_to_class(body: &str) -> String {
    let class = format!(r#"<owl:Class rdf:about="{EX}A">{body}</owl:Class>"#);
    written(&xml_document("", &class), |doc| {
        vec![Command::AddComponent {
            doc,
            component: label("A", RDFS_LABEL, "new"),
        }]
    })
}

#[test]
#[should_panic(expected = "lost XML comment")]
fn first_property_preserves_xml_comment() {
    let new = add_label_to_class("<!-- review pending -->");
    assert!(new.contains("<!-- review pending -->"), "lost XML comment");
}

#[test]
#[should_panic(expected = "comment count was 2.")]
fn adding_a_property_does_not_copy_xml_comments() {
    let new = add_label_to_class(
        "<rdfs:label>one</rdfs:label>\n<!-- second -->\n<rdfs:label>two</rdfs:label>",
    );
    let count = new.matches("<!-- second -->").count();
    assert_eq!(count, 1, "comment count was {count}.");
}

#[test]
#[should_panic(expected = "banner count was 2.")]
fn two_properties_share_one_new_rubric_banner() {
    let new = written(OWLAPI, |doc| {
        ["p", "q"]
            .map(|name| Command::AddComponent {
                doc,
                component: comp(DeclareObjectProperty(
                    Build::new_arc().object_property(format!("{EX}{name}")),
                )),
            })
            .into()
    });
    let count = new.matches("// Object Properties").count();
    assert_eq!(count, 1, "banner count was {count}.");
}
