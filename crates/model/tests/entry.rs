//! Reading field text as one component of a frame slot, including error locations.

use model::frame::Slot;
use model::manchester::{EntryContext, read_entry};
use model::{EntityKind, Prefixes, functional, iri};

fn prefixes() -> Prefixes {
    [("", "http://e/"), ("ex", "http://e/x/")]
        .into_iter()
        .collect()
}

fn read(kind: EntityKind, entity: &str, slot: Slot, text: &str) -> String {
    let prefixes = prefixes();
    let context = EntryContext {
        prefixes: &prefixes,
        data_properties: &["http://e/size".to_owned(), "http://e/name".to_owned()],
        datatypes: &["http://e/Code".to_owned()],
    };
    match read_entry(
        kind,
        &iri(&format!("http://e/{entity}")),
        slot,
        text,
        &context,
    ) {
        Ok(component) => functional(&component.into(), &prefixes),
        Err(err) => format!("error {:?}: {}", err.range, err.problem),
    }
}

#[test]
fn read_entry_for_every_slot() {
    use EntityKind as K;
    let cases: Vec<(EntityKind, &str, Slot, &str)> = vec![
        (
            K::Class,
            "A",
            Slot::SubClassOf,
            "hasPart some (B and not ex:C)",
        ),
        (
            K::Class,
            "A",
            Slot::SubClassOf,
            "size some xsd:integer[>= 0]",
        ),
        (K::Class, "A", Slot::SubClassOf, "hasPart min 2 B"),
        (K::Class, "A", Slot::EquivalentTo, "B or C"),
        (K::Class, "A", Slot::DisjointWith, "B"),
        (K::Class, "A", Slot::DisjointUnionOf, "B, C"),
        (K::Class, "A", Slot::HasKey, "name"),
        (K::ObjectProperty, "p", Slot::SubPropertyOf, "q"),
        (K::ObjectProperty, "p", Slot::EquivalentTo, "inverse q"),
        (K::ObjectProperty, "p", Slot::PropertyChain, "q o r"),
        (K::ObjectProperty, "p", Slot::InverseOf, "q"),
        (K::ObjectProperty, "p", Slot::Domain, "A"),
        (K::ObjectProperty, "p", Slot::Range, "A or B"),
        (K::ObjectProperty, "p", Slot::DisjointWith, "q"),
        (K::DataProperty, "size", Slot::SubPropertyOf, "name"),
        (K::DataProperty, "size", Slot::Domain, "A"),
        (K::DataProperty, "size", Slot::Range, "xsd:decimal"),
        (K::DataProperty, "size", Slot::DisjointWith, "name"),
        (
            K::AnnotationProperty,
            "note",
            Slot::SubPropertyOf,
            "rdfs:comment",
        ),
        (K::AnnotationProperty, "note", Slot::Domain, "<http://e/A>"),
        (
            K::NamedIndividual,
            "i",
            Slot::Type,
            "A and (hasPart value j)",
        ),
        (K::NamedIndividual, "i", Slot::SameAs, "j"),
        (K::NamedIndividual, "i", Slot::DifferentFrom, "j"),
        (
            K::NamedIndividual,
            "i",
            Slot::ObjectPropertyAssertion,
            "hasPart j",
        ),
        (
            K::NamedIndividual,
            "i",
            Slot::DataPropertyAssertion,
            "size 42",
        ),
        (
            K::NamedIndividual,
            "i",
            Slot::DataPropertyAssertion,
            "name \"x\"@en",
        ),
        (
            K::NamedIndividual,
            "i",
            Slot::NegativeObjectPropertyAssertion,
            "hasPart j",
        ),
        (
            K::Datatype,
            "Code",
            Slot::EquivalentTo,
            "xsd:string[length 4]",
        ),
        // Errors: no text, a syntax error with its place, a list, another slot, a group without a form.
        (K::Class, "A", Slot::SubClassOf, "  "),
        (K::Class, "A", Slot::SubClassOf, "hasPart some"),
        (K::Class, "A", Slot::SubClassOf, "B and nope:C"),
        (K::Class, "A", Slot::SubClassOf, "B, C"),
        (K::NamedIndividual, "i", Slot::SameAs, "j, k"),
        (K::Class, "A", Slot::Annotation, "rdfs:label \"x\""),
        (K::Class, "A", Slot::GeneralClassAxiom, "B"),
    ];
    let out: Vec<String> = cases
        .into_iter()
        .map(|(kind, entity, slot, text)| {
            format!(
                "{kind:?} {entity} {slot:?} `{text}` → {}",
                read(kind, entity, slot, text)
            )
        })
        .collect();
    insta::assert_snapshot!(out.join("\n"));
}

fn context_parts() -> (Prefixes, Vec<String>) {
    (prefixes(), vec!["http://e/size".to_owned()])
}

#[test]
fn error_range_stays_on_char_boundaries() {
    let (prefixes, data_properties) = context_parts();
    let context = EntryContext {
        prefixes: &prefixes,
        data_properties: &data_properties,
        datatypes: &[],
    };
    for text in [
        "<http://e/A>\u{a0}and",
        "\u{2003}bad:",
        "B and \u{3000}",
        "B and 𝐀𝐀 nope",
        "B and nope:𝐀",
    ] {
        let err = read_entry(
            EntityKind::Class,
            &iri("http://e/A"),
            Slot::SubClassOf,
            text,
            &context,
        )
        .expect_err(text);
        if let Some(range) = err.range {
            assert!(
                range.start <= range.end && range.end <= text.len(),
                "{text:?}: {range:?}"
            );
            assert!(text.is_char_boundary(range.start), "{text:?}: {range:?}");
            assert!(text.is_char_boundary(range.end), "{text:?}: {range:?}");
        }
    }
}

#[test]
fn general_class_axiom_error_points_into_its_side() {
    use model::manchester::read_general_class_axiom;
    let (prefixes, data_properties) = context_parts();
    let context = EntryContext {
        prefixes: &prefixes,
        data_properties: &data_properties,
        datatypes: &[],
    };
    let range_of = |text: &str| {
        read_general_class_axiom(text, &context)
            .expect_err(text)
            .range
            .unwrap_or_else(|| panic!("{text:?} has no range"))
    };
    // The right side ends early: the error lies at the end of the whole text.
    let text = "A and B SubClassOf hasPart some";
    assert_eq!(range_of(text), text.len()..text.len());
    let text = "A and B  SubClassOf   𝐀 and hasPart some";
    let range = range_of(text);
    assert!(
        range.start > text.find("SubClassOf").unwrap_or_default(),
        "{range:?}"
    );
    // An unknown prefix on either side is marked where it stands.
    for text in [
        "A and nope:X SubClassOf B and C",
        "A and B SubClassOf B and nope:X",
        "A and B EquivalentTo 𝐀 and nope:X",
    ] {
        let at = text.find("nope:X").unwrap_or_default();
        assert_eq!(range_of(text), at..at + "nope:X".len(), "{text:?}");
    }
}

#[test]
fn general_class_axiom_operator_inside_a_literal_is_text() {
    use model::manchester::read_general_class_axiom;
    let (prefixes, data_properties) = context_parts();
    let context = EntryContext {
        prefixes: &prefixes,
        data_properties: &data_properties,
        datatypes: &[],
    };
    for (text, operator) in [
        (
            r#"size value "x SubClassOf y" EquivalentTo B and C"#,
            "EquivalentTo",
        ),
        (
            r#"size value "x EquivalentTo y"  SubClassOf  B"#,
            "SubClassOf",
        ),
        (
            r#"size value "a \" SubClassOf b" SubClassOf B"#,
            "SubClassOf",
        ),
        ("(A and B)\tSubClassOf\nB", "SubClassOf"),
    ] {
        let read = read_general_class_axiom(text, &context)
            .unwrap_or_else(|e| panic!("{text:?}: {}", e.problem));
        let expected = if operator == "SubClassOf" {
            model::ComponentKind::SubClassOf
        } else {
            model::ComponentKind::EquivalentClasses
        };
        assert_eq!(model::Kinded::kind(&read), expected, "{text:?}");
    }
    // Facets with `<` and `>` are no IRIs; brackets need no spaces around them.
    for (text, sub) in [
        ("size some integer[>= 5, <= 10] SubClassOf B and C", true),
        ("B and C SubClassOf size some integer[< 5, > 2]", true),
        ("(A and B)SubClassOf(B or C)", true),
        ("(A and (B or C)) EquivalentTo D and E", false),
    ] {
        let read = read_general_class_axiom(text, &context)
            .unwrap_or_else(|e| panic!("{text:?}: {}", e.problem));
        let expected = if sub {
            model::ComponentKind::SubClassOf
        } else {
            model::ComponentKind::EquivalentClasses
        };
        assert_eq!(model::Kinded::kind(&read), expected, "{text:?}");
    }
    // An operator inside brackets, an open literal or an open IRI is none.
    for text in [
        "(A and B SubClassOf C)",
        r#"size value "x SubClassOf y"#,
        "<http://e/A SubClassOf B",
    ] {
        assert!(
            read_general_class_axiom(text, &context).is_err(),
            "{text:?}"
        );
    }
    // An operator only inside a literal is none.
    let text = r#"size value "x SubClassOf y""#;
    assert!(read_general_class_axiom(text, &context).is_err());
    // An error in the right side lies in the whole text.
    let text = r#"size value "x SubClassOf y" SubClassOf nope:X"#;
    let range = read_general_class_axiom(text, &context)
        .expect_err(text)
        .range
        .unwrap_or_else(|| panic!("no range"));
    let at = text.find("nope:X").unwrap_or_default();
    assert_eq!(range, at..at + "nope:X".len());
}

/// A prefix XML allows but Manchester Syntax does not hides nothing: other names still read, and an IRI in its
/// namespace is written so that it reads again.
#[test]
fn a_prefix_manchester_does_not_allow_is_not_used() {
    let prefixes: Prefixes = [
        ("", "http://e/"),
        ("_3", "http://e/x/"),
        ("a.", "http://e/y/"),
        ("rel", "relative/"),
    ]
    .into_iter()
    .collect();
    let context = EntryContext {
        prefixes: &prefixes,
        data_properties: &[],
        datatypes: &[],
    };
    for iri_text in ["http://e/B", "http://e/x/B", "http://e/y/B"] {
        let name = model::tokens::field_name(iri_text, &prefixes);
        let read = read_entry(
            EntityKind::Class,
            &iri("http://e/A"),
            Slot::SubClassOf,
            &name,
            &context,
        );
        let expected = horned_owl::model::SubClassOf {
            sub: horned_owl::model::Build::new_arc()
                .class("http://e/A")
                .into(),
            sup: horned_owl::model::Build::new_arc().class(iri_text).into(),
        };
        assert_eq!(read, Ok(expected.into()), "{name}");
    }
}

#[test]
fn what_the_field_cannot_take_is_refused_not_dropped() {
    let read = |text: &str| read(EntityKind::Class, "A", Slot::SubClassOf, text);
    assert!(!read("hasPart some B").starts_with("error"));
    let annotated = read("Annotations: rdfs:comment \"why\" hasPart some B");
    assert!(
        annotated.starts_with("error") && annotated.contains("nnotation"),
        "{annotated}"
    );
    let framed = read("B\nClass: C");
    assert!(framed.starts_with("error"), "{framed}");
}
