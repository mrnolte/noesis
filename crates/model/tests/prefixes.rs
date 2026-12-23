//! The prefix table of a document (`SetPrefix` / `RemovePrefix`).

mod common;

use common::parse;

use camino::Utf8PathBuf;
use model::prefixes::{Prefixes, is_prefix_name, name_fits, namespace_fits};
use model::{DocId, Document, Editable};

fn entries(prefixes: &Prefixes) -> Vec<(&str, &str)> {
    prefixes.iter().collect()
}

#[test]
fn prefixes_come_from_the_loaded_file() {
    let parsed = parse(
        "Prefix(:=<http://example.org/>)\nPrefix(ex2:=<http://example.org/2#>)\nOntology(<http://example.org/o>)",
    );
    let doc = Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from("o.ofn"),
        Editable::default(),
        parsed,
    );
    let table = doc.prefixes();
    assert_eq!(table.get(""), Some("http://example.org/"));
    assert_eq!(table.get("ex2"), Some("http://example.org/2#"));
    assert_eq!(table.get("missing"), None);
    assert!(table.len() >= 2);
}

#[test]
fn rdf_documents_start_without_prefixes() {
    let parsed = parse(
        "@prefix : <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://example.org/o> a owl:Ontology .",
    );
    assert!(parsed.prefixes.is_none());
    let doc = Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from("o.ttl"),
        Editable::default(),
        parsed,
    );
    assert!(doc.prefixes().is_empty());
}

#[test]
fn set_and_remove_prefix() {
    let mut table = Prefixes::default();
    assert_eq!(table.set("ex", "http://example.org/"), None);
    assert_eq!(
        table.set("ex", "http://example.org/2#"),
        Some("http://example.org/".to_owned())
    );
    assert_eq!(table.set("", "http://example.org/d#"), None);
    assert_eq!(
        entries(&table),
        vec![
            ("", "http://example.org/d#"),
            ("ex", "http://example.org/2#")
        ]
    );
    let copy = table.clone();
    assert_eq!(table.remove("ex"), Some("http://example.org/2#".to_owned()));
    assert_eq!(table.remove("ex"), None);
    assert_eq!(table.len(), 1);
    assert_eq!(copy.len(), 2, "clones are independent");
}

#[test]
fn prefix_name_syntax() {
    for name in ["", "ex", "ex2", "a.b", "a-b_c", "Größe", "rdfs", "ns1·x"] {
        assert!(is_prefix_name(name), "{name:?}");
    }
    for name in ["2ex", "_a", "a.", "-a", "a b", "a:b", ".a", "a/b"] {
        assert!(!is_prefix_name(name), "{name:?}");
    }
}

/// Predefined prefixes resolve without declarations; the stored table contains only explicit declarations.
#[test]
fn functional_syntax_knows_the_predefined_prefixes() {
    let parsed = parse(
        "Prefix(:=<http://example.org/>)\nOntology(<http://example.org/o>\nSubClassOf(:A owl:Thing)\n\
         DataPropertyRange(:p xsd:string)\nAnnotationAssertion(rdfs:label :A \"A\")\n\
         AnnotationAssertion(rdfs:seeAlso :A rdf:nil))",
    );
    let iris: Vec<String> = parsed
        .components
        .iter()
        .flat_map(|comp| model::component_iris(comp))
        .map(|iri| iri.to_string())
        .collect();
    for iri in [
        "http://www.w3.org/2002/07/owl#Thing",
        "http://www.w3.org/2001/XMLSchema#string",
        "http://www.w3.org/2000/01/rdf-schema#label",
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil",
    ] {
        assert!(iris.iter().any(|i| i == iri), "{iri} in {iris:?}");
    }
    let doc = Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from("o.ofn"),
        Editable::default(),
        parsed,
    );
    assert_eq!(entries(doc.prefixes()), vec![("", "http://example.org/")]);
}

/// RDF/XML takes the names of XML, the other formats those of Turtle; what XML reserves is no prefix of its own.
#[test]
fn prefix_rules_follow_the_format() {
    use model::Format;
    use model::vocab::{XML, XMLNS};

    const EX: &str = "http://example.org/";
    let fits = |format, name: &str, namespace: &str| {
        (
            name_fits(format, name, namespace),
            namespace_fits(format, name, namespace),
        )
    };
    for format in [
        Format::RdfXml,
        Format::Turtle,
        Format::Manchester,
        Format::Functional,
    ] {
        let xml = format == Format::RdfXml;
        for name in ["", "ex", "ä", "a.b", "𝐀"] {
            assert_eq!(fits(format, name, EX), (true, true), "{format} {name}");
        }
        for name in ["_ex", "a."] {
            assert_eq!(fits(format, name, EX), (xml, true), "{format} {name}");
        }
        for name in ["1a", "a b", "a:b"] {
            assert_eq!(fits(format, name, EX), (false, true), "{format} {name}");
        }
        assert_eq!(fits(format, "ex", "o#"), (true, false), "{format}");
        assert_eq!(fits(format, "xmlns", EX), (!xml, true), "{format}");
        assert_eq!(fits(format, "xml", EX), (!xml, true), "{format}");
        assert_eq!(fits(format, "xml", XML), (true, true), "{format}");
        assert_eq!(fits(format, "ex", XML), (true, !xml), "{format}");
        assert_eq!(fits(format, "ex", XMLNS), (true, !xml), "{format}");
    }
}
