//! Writing whole documents: every writer's output is read back and must hold the components it was written from.

mod common;

use model::{DocId, Document, Editable, Format, SerializeError, read_back, serialize};

/// The document `text` (Functional Syntax) holds, as a document of `format`.
fn document(text: &str, format: Format) -> Document {
    let mut parsed = common::parse(text);
    parsed.format = format;
    Document::from_parsed(DocId::from_raw(0), "o".into(), Editable::default(), parsed)
}

#[test]
fn obo_rejects_what_it_cannot_write() {
    let text = "Ontology(<http://e/o> Declaration(Class(<http://e/A>)))";
    let doc = document(text, Format::Obo);
    let bytes = serialize(&doc, Format::Obo).unwrap_or_else(|e| panic!("{e}"));
    match read_back(Format::Obo, bytes, &doc, &[]) {
        Err(SerializeError::Lost { components, .. }) => {
            assert_eq!(
                components,
                vec!["Declaration(Class(<http://e/A>))".to_owned()]
            );
        }
        other => panic!(
            "{:?}",
            other.map(|w| String::from_utf8_lossy(w.bytes()).into_owned())
        ),
    }
    // The formats that keep it read it back.
    for format in [Format::Functional, Format::OwlXml, Format::RdfXml] {
        let doc = document(text, format);
        let bytes = serialize(&doc, format).unwrap_or_else(|e| panic!("{e}"));
        let written =
            read_back(format, bytes, &doc, &[]).unwrap_or_else(|e| panic!("{format}: {e}"));
        assert!(!written.bytes().is_empty());
    }
}

#[test]
fn read_back_names_the_same_component_whatever_the_store_order() {
    use horned_owl::model::{Build, ClassExpression, SubClassOf};
    let b = Build::new_arc();
    let class = |name: &str| ClassExpression::Class(b.class(format!("http://e/{name}")));
    // A one-operand intersection is malformed; the writer leaves the intersection out.
    let malformed = |sub: &str, sup: &str| -> std::sync::Arc<model::Comp> {
        let comp: model::Comp = model::Component::SubClassOf(SubClassOf {
            sub: ClassExpression::ObjectIntersectionOf(vec![class(sub)]),
            sup: class(sup),
        })
        .into();
        std::sync::Arc::new(comp)
    };
    let errors: Vec<String> = [false, true]
        .into_iter()
        .map(|reversed| {
            let mut parsed = common::parse("Ontology(<http://e/o>)");
            parsed.components.push(malformed("A", "B"));
            parsed.components.push(malformed("C", "D"));
            if reversed {
                parsed.components.reverse();
            }
            let doc =
                Document::from_parsed(DocId::from_raw(0), "o".into(), Editable::default(), parsed);
            let bytes = serialize(&doc, Format::Functional).unwrap_or_else(|e| panic!("{e}"));
            match read_back(Format::Functional, bytes, &doc, &[]) {
                Err(err) => err.to_string(),
                Ok(_) => panic!("a one-operand intersection reads back"),
            }
        })
        .collect();
    assert_eq!(errors[0], errors[1]);
}

#[test]
fn reading_back_compares_anonymous_individuals_by_what_is_said_of_them() {
    let head = "Prefix(:=<http://e/>)\nOntology(<http://e/o>\n";
    let of = |body: &str| format!("{head}{body}\n)");
    let check = |doc: &str, written: &str| {
        let doc = document(&of(doc), Format::Functional);
        read_back(Format::Functional, of(written).into_bytes(), &doc, &[])
    };
    let two = "ClassAssertion(:A _:x)\nClassAssertion(:A _:y)\nObjectPropertyAssertion(:p _:x :i)";
    let renamed =
        "ObjectPropertyAssertion(:p _:b1 :i)\nClassAssertion(:A _:b2)\nClassAssertion(:A _:b1)";
    assert!(check(two, renamed).is_ok());
    // Names count for nothing, also where the text swaps them.
    assert!(check(two, &two.replace("_:x :i", "_:y :i")).is_ok());
    // One of two assertions that differ only in the individual is lost: one component is named, not every one
    // about the individuals.
    let one = "ClassAssertion(:A _:x)\nObjectPropertyAssertion(:p _:x :i)";
    match check(two, one) {
        Err(SerializeError::Lost {
            components, more, ..
        }) => {
            assert_eq!((components.len(), more), (1, 0), "{components:?}");
            assert!(
                components[0].starts_with("ClassAssertion"),
                "{components:?}"
            );
        }
        other => panic!("{}", other.is_ok()),
    }
    // Two individuals fell together, or one came apart.
    let joined = "ClassAssertion(:A _:x)\nObjectPropertyAssertion(:p _:x :i)";
    let apart = "ClassAssertion(:A _:x)\nObjectPropertyAssertion(:p _:y :i)";
    assert!(check(joined, apart).is_err());
    assert!(check(apart, joined).is_err());
}
