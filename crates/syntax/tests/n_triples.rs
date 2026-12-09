//! N-Triples as a format of its own: written without any Turtle abbreviation, read with the N-Triples parser.

use camino::Utf8PathBuf;
use model::{
    DocId, Document, Editable, Format, LineEnd, LoadOptions, MissingDeclarations, ParsedOntology,
};

const AXIOMS: &str = "Prefix(:=<http://e/>)\nPrefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
    Ontology(<http://e/o>\nDeclaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(ObjectProperty(:p))\n\
    Declaration(DataProperty(:d))\nSubClassOf(:A ObjectSomeValuesFrom(:p ObjectUnionOf(:A :B)))\n\
    SubClassOf(Annotation(<http://www.w3.org/2000/01/rdf-schema#comment> \"why\") :A :B)\n\
    DataPropertyAssertion(:d :i \"5\"^^xsd:integer)\n\
    AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#label> :A \"a\nb\"@en)\n)\n";

fn parsed(text: &str) -> ParsedOntology {
    model::load(text.as_bytes(), &LoadOptions::default()).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn whole_document_is_written_as_plain_triples() {
    let doc = Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from("o.ofn"),
        Editable::default(),
        parsed(AXIOMS),
    );
    for line_end in [LineEnd::Lf, LineEnd::CrLf] {
        let written = syntax::write_whole(
            &doc,
            Format::NTriples,
            false,
            line_end,
            &[],
            MissingDeclarations::Reject,
            model::ReadBack::Check,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let text = String::from_utf8_lossy(written.bytes()).into_owned();
        for line in text.lines() {
            assert!(
                (line.starts_with('<') || line.starts_with("_:")) && line.ends_with(" ."),
                "not one triple: {line:?}\n{text}"
            );
            assert!(
                !line.contains(" a ") && !line.contains(';') && !line.contains('['),
                "{line}"
            );
        }
        assert!(
            !text.contains("@prefix") && !text.contains("PREFIX"),
            "{text}"
        );
        assert!(
            text.contains("\"5\"^^<http://www.w3.org/2001/XMLSchema#integer>"),
            "{text}"
        );
        assert!(text.contains(r#""a\nb"@en"#), "{text}");
    }
}

#[test]
fn turtle_in_an_n_triples_file_fails_the_n_triples_reader() {
    let turtle = b"@prefix : <http://e/> .\n:A a <http://www.w3.org/2002/07/owl#Class> .\n";
    let options = LoadOptions {
        format: Some(Format::NTriples),
        ..LoadOptions::default()
    };
    assert!(model::load(turtle, &options).is_err());
    assert_eq!(model::detect(turtle, Some("nt")), Some(Format::NTriples));
}
