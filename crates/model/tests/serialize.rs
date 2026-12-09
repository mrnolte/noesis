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
