//! Writing a whole document in a format that needs declarations the document lacks: rejected, or written with
//! them, never written without what it says.

use camino::Utf8PathBuf;
use model::Kinded;
use model::{
    DocId, Document, Editable, Format, LineEnd, LoadOptions, MissingDeclarations, ParsedOntology,
};
use syntax::WriteError;

/// Undeclared entities in every kind of position that a format may need a declaration for.
const AXIOMS: &[&str] = &[
    "SubClassOf(:A :B)",
    "SubClassOf(:A ObjectSomeValuesFrom(:p :B))",
    "SubClassOf(:A DataSomeValuesFrom(:d xsd:integer))",
    "SubClassOf(:A DataSomeValuesFrom(:d :dt))",
    "ClassAssertion(:A :i)",
    "ObjectPropertyAssertion(:p :i :j)",
    "DataPropertyAssertion(:d :i \"1\")",
    "AnnotationAssertion(:n :A \"x\")",
    "SubObjectPropertyOf(:p :q)",
    "SubDataPropertyOf(:d :e)",
    "SubAnnotationPropertyOf(:n :m)",
    "ObjectPropertyDomain(:p :A)",
    "DataPropertyRange(:d xsd:integer)",
    "AnnotationPropertyDomain(:n :A)",
    "InverseObjectProperties(:p :q)",
    "FunctionalObjectProperty(:p)",
    "FunctionalDataProperty(:d)",
    "TransitiveObjectProperty(:p)",
    "EquivalentClasses(:A :B)",
    "SameIndividual(:i :j)",
    "DatatypeDefinition(:dt xsd:integer)",
    "SubClassOf(:A ObjectHasValue(:p :i))",
    "SubClassOf(Annotation(:n \"x\") :A :B)",
    "SubObjectPropertyOf(ObjectPropertyChain(:p :q) :r)",
];

/// The formats whose readers need declarations.
const FORMATS: [Format; 3] = [Format::Turtle, Format::RdfXml, Format::Manchester];

fn parsed(axioms: &str) -> ParsedOntology {
    let text = format!(
        "Prefix(:=<http://e/>)\nPrefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
         Ontology(<http://e/o>\n{axioms}\n)\n"
    );
    model::load(text.as_bytes(), &LoadOptions::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn document(axioms: &str) -> Document {
    Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from("o.ofn"),
        Editable::default(),
        parsed(axioms),
    )
}

fn write(
    doc: &Document,
    format: Format,
    imports: &[&ParsedOntology],
    missing: MissingDeclarations,
) -> Result<model::Written, WriteError> {
    syntax::write_whole(
        doc,
        format,
        false,
        LineEnd::Lf,
        imports,
        missing,
        model::ReadBack::Check,
    )
}

#[test]
fn every_axiom_reads_back_with_the_declarations_added() {
    for axiom in AXIOMS {
        let doc = document(axiom);
        for format in FORMATS {
            let written = match write(&doc, format, &[], MissingDeclarations::Add) {
                Ok(written) => written,
                // An annotation of a bare IRI has no frame in Manchester Syntax: refused, not lost.
                Err(WriteError::NotWritable(syntax::NotWritable::NoForm(_)))
                    if format == Format::Manchester && axiom.starts_with("AnnotationAssertion") =>
                {
                    continue;
                }
                Err(e) => panic!("{format} {axiom}: {e}"),
            };
            let read = model::load(
                written.bytes(),
                &LoadOptions {
                    format: Some(format),
                    ..LoadOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("{format} {axiom}: {e}"));
            let logical = |components: &mut dyn Iterator<Item = &model::Comp>| {
                components.filter(|c| model::is_logical(c.kind())).count()
            };
            assert_eq!(
                logical(&mut read.components.iter().map(|c| &**c)),
                logical(&mut doc.store().iter().map(|(_, c)| c)),
                "{format} {axiom}"
            );
        }
    }
}

#[test]
fn undeclared_properties_are_rejected_for_rdf_and_manchester() {
    let cases = [
        ("SubClassOf(:A ObjectSomeValuesFrom(:p :B))", "http://e/p"),
        ("DataPropertyAssertion(:d :i \"1\")", "http://e/d"),
        ("AnnotationAssertion(:n :A \"x\")", "http://e/n"),
        ("DatatypeDefinition(:dt xsd:integer)", "http://e/dt"),
    ];
    for (axiom, iri) in cases {
        let doc = document(axiom);
        for format in FORMATS {
            match write(&doc, format, &[], MissingDeclarations::Reject) {
                Err(WriteError::MissingDeclarations {
                    format: f,
                    entities,
                }) => {
                    assert_eq!(f, format);
                    assert!(
                        entities.iter().any(|(_, e)| e.as_ref() == iri),
                        "{format} {axiom}: {entities:?}"
                    );
                }
                other => panic!("{format} {axiom}: {:?}", other.map(|w| w.into_bytes())),
            }
        }
        // Functional Syntax and OWL/XML name the kind of every entity.
        for format in [Format::Functional, Format::OwlXml] {
            write(&doc, format, &[], MissingDeclarations::Reject)
                .unwrap_or_else(|e| panic!("{format} {axiom}: {e}"));
        }
    }
}

#[test]
fn a_declaration_in_an_import_is_enough_for_rdf() {
    let doc = document("SubClassOf(:A ObjectSomeValuesFrom(:p :B))");
    let import = parsed("Declaration(ObjectProperty(:p))");
    for format in [Format::Turtle, Format::RdfXml] {
        let written = write(&doc, format, &[&import], MissingDeclarations::Reject)
            .unwrap_or_else(|e| panic!("{format}: {e}"));
        let text = String::from_utf8_lossy(written.bytes()).into_owned();
        assert!(
            !text.contains("ObjectProperty"),
            "{format} declares it again: {text}"
        );
    }
}

#[test]
fn rdf_reads_ontology_and_axiom_annotations_without_declarations() {
    let text = "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nAnnotation(:n \"x\")\n\
        Declaration(Class(:A))\nDeclaration(Class(:B))\nSubClassOf(Annotation(:m \"y\") :A :B)\n)\n";
    let parsed =
        model::load(text.as_bytes(), &LoadOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let doc = Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from("o.ofn"),
        Editable::default(),
        parsed,
    );
    for format in [Format::Turtle, Format::RdfXml] {
        write(&doc, format, &[], MissingDeclarations::Reject)
            .unwrap_or_else(|e| panic!("{format}: {e}"));
    }
}
