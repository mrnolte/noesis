//! OWL 2 structural rules the Horned-OWL types do not enforce.

use horned_owl::model::{
    Annotation, AnnotationAssertion, AnnotationSubject, AnnotationValue, Build, ClassExpression,
    DataProperty, DataPropertyRange, DataRange, DeclareClass, DifferentIndividuals,
    DisjointClasses, DisjointUnion, EquivalentClasses, EquivalentDataProperties, FacetRestriction,
    HasKey, Individual, Literal, ObjectPropertyExpression, SameIndividual, SubClassOf,
    SubObjectPropertyExpression, SubObjectPropertyOf,
};
use horned_owl::vocab::Facet;
use model::wellformed::{Malformed, check, is_absolute_iri};
use model::{Comp, Component, LoadOptions, OntologyId, load};
use testkit::{Expect, Group};

use testkit::KNOWN_HORNED_GAPS;

const EX: &str = "http://example.org/";

fn class(name: &str) -> ClassExpression<model::ArcStr> {
    ClassExpression::Class(Build::new_arc().class(format!("{EX}{name}")))
}

fn data_property(name: &str) -> DataProperty<model::ArcStr> {
    Build::new_arc().data_property(format!("{EX}{name}"))
}

fn individual(name: &str) -> Individual<model::ArcStr> {
    Individual::Named(Build::new_arc().named_individual(format!("{EX}{name}")))
}

fn object_property(name: &str) -> ObjectPropertyExpression<model::ArcStr> {
    ObjectPropertyExpression::ObjectProperty(
        Build::new_arc().object_property(format!("{EX}{name}")),
    )
}

fn comp(component: impl Into<Component>) -> Comp {
    component.into().into()
}

fn too_few(construct: &'static str, min: usize, found: usize) -> Malformed {
    Malformed::TooFewOperands {
        construct,
        min,
        found,
    }
}

#[test]
fn wellformed_components_pass() {
    let cases = [
        comp(DeclareClass(Build::new_arc().class(format!("{EX}A")))),
        comp(EquivalentClasses(vec![class("A"), class("B")])),
        comp(SubClassOf {
            sub: ClassExpression::ObjectIntersectionOf(vec![class("A"), class("B")]),
            sup: ClassExpression::ObjectOneOf(vec![individual("i")]),
        }),
        comp(OntologyId {
            iri: Some(Build::new_arc().iri(format!("{EX}o"))),
            viri: Some(Build::new_arc().iri(format!("{EX}o/1"))),
        }),
        comp(OntologyId {
            iri: None,
            viri: None,
        }),
    ];
    for case in &cases {
        assert_eq!(check(case), vec![], "{case:?}");
    }
}

#[test]
fn wellformed_too_few_operands() {
    let b = Build::new_arc();
    let cases = [
        (
            comp(EquivalentClasses(vec![class("A")])),
            too_few("EquivalentClasses", 2, 1),
        ),
        (
            comp(DisjointClasses(vec![])),
            too_few("DisjointClasses", 2, 0),
        ),
        (
            comp(DisjointUnion(b.class(format!("{EX}A")), vec![class("B")])),
            too_few("DisjointUnion", 2, 1),
        ),
        (
            comp(SubClassOf {
                sub: ClassExpression::ObjectIntersectionOf(vec![class("A")]),
                sup: class("B"),
            }),
            too_few("ObjectIntersectionOf", 2, 1),
        ),
        (
            comp(SubClassOf {
                sub: class("A"),
                sup: ClassExpression::ObjectUnionOf(vec![]),
            }),
            too_few("ObjectUnionOf", 2, 0),
        ),
        (
            comp(SubClassOf {
                sub: class("A"),
                sup: ClassExpression::ObjectOneOf(vec![]),
            }),
            too_few("ObjectOneOf", 1, 0),
        ),
        (
            comp(SubObjectPropertyOf {
                sub: SubObjectPropertyExpression::ObjectPropertyChain(vec![object_property("p")]),
                sup: object_property("q"),
            }),
            too_few("ObjectPropertyChain", 2, 1),
        ),
        (
            comp(EquivalentDataProperties(vec![data_property("d")])),
            too_few("EquivalentDataProperties", 2, 1),
        ),
        (
            comp(HasKey {
                ce: class("A"),
                vpe: vec![],
            }),
            too_few("HasKey", 1, 0),
        ),
        (
            comp(SameIndividual(vec![individual("i")])),
            too_few("SameIndividual", 2, 1),
        ),
        (
            comp(DifferentIndividuals(vec![])),
            too_few("DifferentIndividuals", 2, 0),
        ),
        (
            comp(DataPropertyRange {
                dp: data_property("d"),
                dr: DataRange::DataIntersectionOf(vec![DataRange::Datatype(
                    b.datatype(format!("{EX}t")),
                )]),
            }),
            too_few("DataIntersectionOf", 2, 1),
        ),
        (
            comp(DataPropertyRange {
                dp: data_property("d"),
                dr: DataRange::DataOneOf(vec![]),
            }),
            too_few("DataOneOf", 1, 0),
        ),
        (
            comp(DataPropertyRange {
                dp: data_property("d"),
                dr: DataRange::DatatypeRestriction(b.datatype(format!("{EX}t")), vec![]),
            }),
            too_few("DatatypeRestriction", 1, 0),
        ),
    ];
    for (case, expected) in cases {
        assert_eq!(check(&case), vec![expected], "{case:?}");
    }
}

#[test]
fn wellformed_nested_expressions_are_checked() {
    let case = comp(SubClassOf {
        sub: ClassExpression::ObjectComplementOf(Box::new(ClassExpression::ObjectUnionOf(vec![
            class("A"),
        ]))),
        sup: ClassExpression::ObjectSomeValuesFrom {
            ope: object_property("p"),
            bce: Box::new(ClassExpression::ObjectIntersectionOf(vec![])),
        },
    });
    // Horned-OWL walks `sup` before `sub`.
    assert_eq!(
        check(&case),
        vec![
            too_few("ObjectIntersectionOf", 2, 0),
            too_few("ObjectUnionOf", 2, 1),
        ]
    );
}

#[test]
fn wellformed_valid_restriction_passes() {
    let b = Build::new_arc();
    let case = comp(DataPropertyRange {
        dp: data_property("d"),
        dr: DataRange::DatatypeRestriction(
            b.datatype("http://www.w3.org/2001/XMLSchema#integer"),
            vec![FacetRestriction {
                f: Facet::MinInclusive,
                l: Literal::Datatype {
                    literal: "1".to_owned(),
                    datatype_iri: b.iri("http://www.w3.org/2001/XMLSchema#integer"),
                },
            }],
        ),
    });
    assert_eq!(check(&case), vec![]);
}

#[test]
fn wellformed_relative_iris_are_reported() {
    let b = Build::new_arc();
    let case = Comp {
        component: SubClassOf {
            sub: ClassExpression::Class(b.class("A")),
            sup: class("B"),
        }
        .into(),
        ann: model::Annotations::from([Annotation {
            ap: b.annotation_property("has space"),
            av: AnnotationValue::IRI(b.iri("http://example.org/ok")),
            ann: model::Annotations::new(),
        }]),
    };
    assert_eq!(
        check(&case),
        vec![
            Malformed::NotAbsoluteIri(b.iri("A")),
            Malformed::NotAbsoluteIri(b.iri("has space")),
        ]
    );
    // An IRI used twice is reported once.
    let twice = comp(EquivalentClasses(vec![
        ClassExpression::Class(b.class("A")),
        ClassExpression::Class(b.class("A")),
    ]));
    assert_eq!(check(&twice), vec![Malformed::NotAbsoluteIri(b.iri("A"))]);
}

#[test]
fn wellformed_annotation_assertion_subject_is_checked() {
    let b = Build::new_arc();
    let case = comp(AnnotationAssertion {
        subject: AnnotationSubject::IRI(b.iri("rel")),
        ann: Annotation {
            ap: b.annotation_property("http://www.w3.org/2000/01/rdf-schema#label"),
            av: AnnotationValue::Literal(Literal::Simple {
                literal: "x".to_owned(),
            }),
            ann: model::Annotations::new(),
        },
    });
    assert_eq!(check(&case), vec![Malformed::NotAbsoluteIri(b.iri("rel"))]);
}

#[test]
fn wellformed_version_iri_requires_ontology_iri() {
    let case = comp(OntologyId {
        iri: None,
        viri: Some(Build::new_arc().iri(format!("{EX}o/1"))),
    });
    assert_eq!(check(&case), vec![Malformed::VersionWithoutOntologyIri]);
}

#[test]
fn wellformed_only_axioms_carry_annotations() {
    let b = Build::new_arc();
    let note = Annotation {
        ap: b.annotation_property(format!("{EX}note")),
        av: AnnotationValue::Literal(Literal::Simple {
            literal: "x".to_owned(),
        }),
        ann: model::Annotations::new(),
    };
    let annotated = |component: Component| Comp {
        component,
        ann: model::Annotations::from([note.clone()]),
    };
    let id = Component::from(OntologyId {
        iri: Some(b.iri(format!("{EX}o"))),
        viri: None,
    });
    let import = Component::from(horned_owl::model::Import(b.iri(format!("{EX}i"))));
    let header = Component::from(horned_owl::model::OntologyAnnotation(note.clone()));
    for (component, name) in [
        (id, "an ontology id"),
        (import, "an import"),
        (header, "an ontology annotation"),
    ] {
        assert!(check(&comp(component.clone())).is_empty(), "{name}");
        assert_eq!(
            check(&annotated(component)),
            vec![Malformed::NotAnnotatable(name)]
        );
    }
    let axiom = annotated(Component::from(DeclareClass(b.class(format!("{EX}A")))));
    assert!(check(&axiom).is_empty());
}

#[test]
fn absolute_iri_syntax() {
    for iri in [
        "http://example.org/A",
        "urn:x",
        "file:///c:/x.owl",
        "a+b-c.d:x",
        "http://example.org/Größe",
    ] {
        assert!(is_absolute_iri(iri), "{iri}");
    }
    for iri in [
        "",
        "A",
        ":A",
        "1http://x",
        "http://exa mple.org/",
        "http://x/<a>",
        "http://x/\"",
        "http://x/{a}",
        "http://x/a|b",
        "http://x/a\\b",
        "http://x/a^b",
        "http://x/a`b",
        "http://x/\u{7}",
    ] {
        assert!(!is_absolute_iri(iri), "{iri:?}");
    }
}

#[test]
fn small_corpus_is_wellformed() {
    let entries = testkit::ontologies(Group::Small);
    testkit::require_present(&entries);
    let mut checked = 0;
    for entry in &entries {
        if entry.expect != Expect::Ok
            || entry.is_copy()
            || KNOWN_HORNED_GAPS
                .iter()
                .any(|(path, _)| *path == entry.path)
        {
            continue;
        }
        let parsed = match load(
            &entry.read(),
            &LoadOptions {
                extension: entry.extension(),
                ..LoadOptions::default()
            },
        ) {
            Ok(parsed) => parsed,
            Err(err) => panic!("{entry}: {err}"),
        };
        for comp in &parsed.components {
            assert_eq!(check(comp), vec![], "{entry}: {comp:?}");
        }
        checked += 1;
    }
    assert!(checked > 0, "no corpus file checked");
}

/// Whether a reader of `format` takes a class declaration of `iri`.
fn reader_takes(format: model::Format, iri: &str) -> bool {
    let text = match format {
        model::Format::Functional => format!("Ontology(Declaration(Class(<{iri}>)))"),
        _ => format!("<{iri}> a <http://www.w3.org/2002/07/owl#Class> ."),
    };
    let options = LoadOptions {
        format: Some(format),
        ..LoadOptions::default()
    };
    load(text.as_bytes(), &options).is_ok_and(|parsed| !parsed.components.is_empty())
}

#[test]
fn iri_validation_agrees_with_the_readers() {
    for iri in [
        "http://example.org/A",
        "http://example.org/Größe",
        "http://example.org/%C3%A4",
        "http://example.org/%ZZ",
        "http://example.org/%4",
        "http://[::1]/a",
        "http://[broken",
        "http://example.org:8080/a",
        "http://example.org:port/a",
        "urn:x",
        "urn:x#one",
        "urn:x#one#two",
        "http://e/a?x=1&y=2",
        "http://e/𝐀",
        "file:///c:/x.owl",
        "mailto:a@b.c",
    ] {
        let valid = is_absolute_iri(iri);
        for format in [model::Format::Functional, model::Format::Turtle] {
            assert_eq!(valid, reader_takes(format, iri), "{iri} with {format:?}");
        }
    }
}
