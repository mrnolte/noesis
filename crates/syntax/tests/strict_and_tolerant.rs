//! The strict reader (Horned-OWL on the whole text) and the tolerant reader, through which projects and `check`
//! load, judge a text alike and as its syntax says: a text the syntax rejects leaves the strict reader with an error
//! and the tolerant one with a broken region; a text it accepts reads to the same components in both. Each case of
//! the catalog is a boundary of one of the readers.

use std::sync::Arc;

use model::{Comp, LoadOptions};
use quick_xml::events::Event;
use syntax::{SyntaxLanguage, read_tolerant};

/// Whether the syntax accepts a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Accept,
    Reject,
}

struct Case {
    name: &'static str,
    language: SyntaxLanguage,
    text: String,
    verdict: Verdict,
}

const TURTLE_HEAD: &str = "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                           @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                           <http://e/o> a owl:Ontology .\n\
                           <http://e/A> a owl:Class .\n";

/// A Turtle document whose last statement labels `<http://e/A>` with the string token `literal`.
fn turtle_label(literal: &str) -> String {
    format!("{TURTLE_HEAD}<http://e/A> rdfs:label {literal} .\n")
}

const RDF_XML_HEAD: &str = "<rdf:RDF xml:base=\"http://e/o\" xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
                            xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" \
                            xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
                            <owl:Ontology rdf:about=\"http://e/o\"/>\n";

/// An RDF/XML document with `body` after the ontology header.
fn rdf_xml(body: &str) -> String {
    format!("<?xml version=\"1.0\"?>\n{RDF_XML_HEAD}{body}\n</rdf:RDF>\n")
}

/// An RDF/XML document with the internal DTD subset `dtd` and `body`.
fn rdf_xml_with_dtd(dtd: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE rdf:RDF [\n{dtd}\n]>\n{RDF_XML_HEAD}{body}\n</rdf:RDF>\n"
    )
}

/// An RDF/XML class with an `rdfs:comment` of type `rdf:XMLLiteral` holding `content`.
fn xml_literal(content: &str) -> String {
    rdf_xml(&format!(
        "<owl:Class rdf:about=\"http://e/A\"><rdfs:comment rdf:parseType=\"Literal\">{content}</rdfs:comment>\
         </owl:Class>"
    ))
}

fn catalog() -> Vec<Case> {
    use SyntaxLanguage::{RdfXml, Turtle};
    use Verdict::{Accept, Reject};
    let case = |name, language, text, verdict| Case {
        name,
        language,
        text,
        verdict,
    };
    vec![
        case(
            "surrogate escape",
            Turtle,
            turtle_label(r#""\uD800""#),
            Reject,
        ),
        case(
            "escape above U+10FFFF",
            Turtle,
            turtle_label(r#""\U00110000""#),
            Reject,
        ),
        case(
            "escape in a long string",
            Turtle,
            turtle_label(r#""""a\uDFFFb""""#),
            Reject,
        ),
        case(
            "escape in an IRI",
            Turtle,
            format!("{TURTLE_HEAD}<http://e/\\uD800> a owl:Class .\n"),
            Reject,
        ),
        case(
            "astral escape",
            Turtle,
            turtle_label(r#""\U0001F600""#),
            Accept,
        ),
        case(
            "highest scalar escape",
            Turtle,
            turtle_label(r#""\U0010FFFF""#),
            Accept,
        ),
        case(
            "escaped backslash before u",
            Turtle,
            turtle_label(r#""\\uD800""#),
            Accept,
        ),
        case(
            "valid escape in an IRI",
            Turtle,
            format!("{TURTLE_HEAD}<http://e/\\u00E9> a owl:Class .\n"),
            Accept,
        ),
        case(
            "about and nodeID",
            RdfXml,
            rdf_xml("<owl:Class rdf:about=\"http://e/A\" rdf:nodeID=\"n\"/>"),
            Reject,
        ),
        case(
            "about and ID",
            RdfXml,
            rdf_xml("<owl:Class rdf:about=\"http://e/A\" rdf:ID=\"B\"/>"),
            Reject,
        ),
        case(
            "ID twice",
            RdfXml,
            rdf_xml("<owl:Class rdf:ID=\"A\"/>\n<owl:Class rdf:ID=\"A\"/>"),
            Reject,
        ),
        case(
            "ID not a name",
            RdfXml,
            rdf_xml("<owl:Class rdf:ID=\"1A\"/>"),
            Reject,
        ),
        case(
            "nodeID not a name",
            RdfXml,
            rdf_xml("<owl:Class><rdfs:subClassOf rdf:nodeID=\"1n\"/></owl:Class>"),
            Reject,
        ),
        case("ID", RdfXml, rdf_xml("<owl:Class rdf:ID=\"A\"/>"), Accept),
        case(
            "empty xml:lang takes the language away",
            RdfXml,
            rdf_xml(
                "<owl:Class rdf:about=\"http://e/A\" xml:lang=\"de\"><rdfs:label xml:lang=\"\">a</rdfs:label><rdfs:comment>b</rdfs:comment></owl:Class>
<owl:Class rdf:about=\"http://e/B\" xml:lang=\"\"><rdfs:label>c</rdfs:label></owl:Class>",
            ),
            Accept,
        ),
        case(
            "entity used before its declaration",
            RdfXml,
            rdf_xml_with_dtd(
                "<!ENTITY a \"&b;A\">\n<!ENTITY b \"http://e/\">",
                "<owl:Class rdf:about=\"&a;\"/>",
            ),
            Accept,
        ),
        case(
            "forbidden character reference",
            RdfXml,
            rdf_xml(
                "<owl:Class rdf:about=\"http://e/A\"><rdfs:comment>x&#1;y</rdfs:comment></owl:Class>",
            ),
            Reject,
        ),
        case(
            "non-character reference",
            RdfXml,
            rdf_xml(
                "<owl:Class rdf:about=\"http://e/A\"><rdfs:comment>x&#xFFFF;y</rdfs:comment></owl:Class>",
            ),
            Reject,
        ),
        case(
            "XML literal with quotes and a namespace",
            RdfXml,
            xml_literal("<x xmlns='urn:x' a='\"'/>"),
            Accept,
        ),
        case(
            "XML literal with an entity in an attribute",
            RdfXml,
            xml_literal("<x a=\"&lt;&amp;\">t</x>"),
            Accept,
        ),
    ]
}

/// The components as sorted text.
fn normalized(components: &[Arc<Comp>]) -> Vec<String> {
    let mut out: Vec<String> = components.iter().map(|c| format!("{c:?}")).collect();
    out.sort_unstable();
    out
}

/// What is wrong with the `rdf:XMLLiteral` values of `components` as XML; empty if nothing.
fn invalid_xml_literals(components: &[Arc<Comp>]) -> Vec<String> {
    const XML_LITERAL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#XMLLiteral";
    let mut out = Vec::new();
    for comp in components {
        for triple in model::rdf::triples(comp, None).unwrap_or_default() {
            let model::rdf::Term::Literal(literal) = triple.object else {
                continue;
            };
            if literal.datatype != XML_LITERAL {
                continue;
            }
            let wrapped = format!("<r>{}</r>", literal.value);
            let mut reader = quick_xml::Reader::from_str(&wrapped);
            reader.config_mut().check_end_names = true;
            loop {
                match reader.read_event() {
                    Ok(Event::Eof) => break,
                    Ok(Event::Start(e) | Event::Empty(e)) => {
                        if let Some(Err(error)) =
                            e.attributes().with_checks(true).find(Result::is_err)
                        {
                            out.push(format!("{}: {error}", literal.value));
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        out.push(format!("{}: {error}", literal.value));
                        break;
                    }
                }
            }
        }
    }
    out
}

#[test]
fn readers_judge_as_the_syntax_does() {
    let mut wrong = Vec::new();
    for case in catalog() {
        let name = case.name;
        let strict = model::load(
            case.text.as_bytes(),
            &LoadOptions {
                format: Some(case.language.format()),
                ..LoadOptions::default()
            },
        );
        let tolerant = read_tolerant(case.language, case.text.as_str(), &[]);
        let tolerant = match tolerant {
            Ok((parsed, loaded)) if loaded.broken().is_empty() => Ok(parsed),
            Ok(_) => Err("a broken region".to_owned()),
            Err(error) => Err(error.to_string()),
        };
        match (&strict, case.verdict) {
            (Ok(_), Verdict::Reject) => wrong.push(format!("{name}: the strict reader accepts")),
            (Err(error), Verdict::Accept) => {
                wrong.push(format!("{name}: the strict reader rejects: {error}"))
            }
            _ => {}
        }
        match (&tolerant, case.verdict) {
            (Ok(_), Verdict::Reject) => wrong.push(format!("{name}: the tolerant reader accepts")),
            (Err(error), Verdict::Accept) => {
                wrong.push(format!("{name}: the tolerant reader rejects: {error}"))
            }
            _ => {}
        }
        if let (Ok(strict), Ok(tolerant)) = (&strict, &tolerant)
            && normalized(&strict.components) != normalized(&tolerant.components)
        {
            wrong.push(format!(
                "{name}: the readers differ\n strict:   {:?}\n tolerant: {:?}",
                normalized(&strict.components),
                normalized(&tolerant.components)
            ));
        }
        for (reader, parsed) in [("strict", strict.ok()), ("tolerant", tolerant.ok())] {
            for invalid in parsed.map_or_else(Vec::new, |p| invalid_xml_literals(&p.components)) {
                wrong.push(format!(
                    "{name}: the {reader} reader reads an XML literal that is no XML: {invalid}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
