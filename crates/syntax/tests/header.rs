//! The header read before loading (`SyntaxTree::header`, which the resolver uses to learn the imports) says what
//! loading the document says: the same ontology IRI, version IRI and imports, however the text spells them.

use syntax::{SyntaxLanguage, parse, read_tolerant};

const OWL: &str = "http://www.w3.org/2002/07/owl#";

fn turtle(body: &str) -> String {
    format!("@prefix owl: <{OWL}> .\n@prefix : <http://e/> .\n{body}")
}

fn rdf_xml(dtd: &str, namespaces: &str, body: &str) -> String {
    let doctype = if dtd.is_empty() {
        String::new()
    } else {
        format!("<!DOCTYPE rdf:RDF [{dtd}]>\n")
    };
    format!(
        "<?xml version=\"1.0\"?>\n{doctype}<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
         xmlns:owl=\"{OWL}\"{namespaces}>\n{body}\n</rdf:RDF>\n"
    )
}

fn catalog() -> Vec<(&'static str, SyntaxLanguage, String)> {
    use SyntaxLanguage::{RdfXml, Turtle};
    vec![
        (
            "plain",
            Turtle,
            turtle(
                "<http://e/o> a owl:Ontology ; owl:versionIRI <http://e/o/1> ; owl:imports <http://e/i> .\n",
            ),
        ),
        (
            "escaped type",
            Turtle,
            turtle(&format!(
                "<http://e/o> a <{OWL}Ontolog\\u0079> .\n<http://e/o> owl:imports <http://e/i> .\n"
            )),
        ),
        (
            "escaped imports",
            Turtle,
            turtle(&format!(
                "<http://e/o> a owl:Ontology .\n<http://e/o> <{OWL}import\\u0073> <http://e/i> .\n"
            )),
        ),
        (
            "name split at a prefix",
            Turtle,
            format!(
                "@prefix o: <{OWL}Onto> .\n@prefix i: <{OWL}imp> .\n\
                 <http://e/o> a o:logy .\n<http://e/o> i:orts <http://e/i> .\n"
            ),
        ),
        (
            "imports of another subject",
            Turtle,
            turtle(
                "<http://e/o> a owl:Ontology .\n<http://e/p> owl:imports <http://e/foreign> .\n",
            ),
        ),
        (
            "imports before the type",
            Turtle,
            turtle("<http://e/o> owl:imports <http://e/i> .\n<http://e/o> a owl:Ontology .\n"),
        ),
        (
            "two ontology subjects",
            Turtle,
            turtle(
                "<http://e/o> a owl:Ontology ; owl:imports <http://e/i> .\n\
                 <http://e/p> a owl:Ontology ; owl:imports <http://e/j> .\n",
            ),
        ),
        (
            "imports twice",
            Turtle,
            turtle(
                "<http://e/o> a owl:Ontology ; owl:imports <http://e/i> .\n<http://e/o> owl:imports <http://e/i> .\n",
            ),
        ),
        (
            "no ontology",
            Turtle,
            turtle("<http://e/p> owl:imports <http://e/i> .\n"),
        ),
        (
            "version in its own statement",
            Turtle,
            turtle("<http://e/o> a owl:Ontology .\n<http://e/o> owl:versionIRI <http://e/o/1> .\n"),
        ),
        (
            "escaped version",
            Turtle,
            turtle(&format!(
                "<http://e/o> a owl:Ontology .\n<http://e/o> <{OWL}version\\u0049RI> <http://e/o/1> .\n"
            )),
        ),
        (
            "blank node typed as ontology",
            Turtle,
            turtle("[] a owl:Ontology ; owl:imports <http://e/i> .\n"),
        ),
        (
            "blank node and IRI typed as ontology",
            Turtle,
            turtle(
                "[] a owl:Ontology ; owl:imports <http://e/b> .\n\
                 <http://e/o> a owl:Ontology ; owl:imports <http://e/i> .\n",
            ),
        ),
        (
            "relative IRIs and SPARQL directives",
            Turtle,
            format!(
                "BASE <http://e/>\nPREFIX owl: <{OWL}>\n\
                 <o> a owl:Ontology ; owl:imports <i> ; owl:versionIRI <o/1> .\n"
            ),
        ),
        (
            "escaped prefix namespace",
            Turtle,
            "@prefix o: <http://www.w3.org/2002/07/owl\\u0023Onto> .\n\
             <http://e/o> a o:logy .\n"
                .to_owned(),
        ),
        (
            "relative prefix namespace",
            Turtle,
            "@base <http://www.w3.org/2002/07/> .\n@prefix o: <owl#Onto> .\n\
             <http://e/o> a o:logy .\n"
                .to_owned(),
        ),
        (
            "prefix for the whole name",
            Turtle,
            format!(
                "@prefix o: <{OWL}Ontology> .\n@prefix i: <{OWL}imports> .\n\
                 <http://e/o> a o: .\n<http://e/o> i: <http://e/i> .\n"
            ),
        ),
        (
            "RDF/XML plain",
            RdfXml,
            rdf_xml(
                "",
                "",
                "<owl:Ontology rdf:about=\"http://e/o\"><owl:imports rdf:resource=\"http://e/i\"/></owl:Ontology>",
            ),
        ),
        (
            "RDF/XML entity",
            RdfXml,
            rdf_xml(
                &format!("<!ENTITY o \"{OWL}Ontology\"><!ENTITY i \"{OWL}imports\">"),
                "",
                "<rdf:Description rdf:about=\"http://e/o\"><rdf:type rdf:resource=\"&o;\"/></rdf:Description>\n\
                 <rdf:Description rdf:about=\"http://e/o\"><owl:imports rdf:resource=\"http://e/i\"/></rdf:Description>",
            ),
        ),
        (
            "RDF/XML character reference",
            RdfXml,
            rdf_xml(
                "",
                "",
                &format!(
                    "<rdf:Description rdf:about=\"http://e/o\"><rdf:type rdf:resource=\"{OWL}Ontolog&#121;\"/>\
                     <owl:imports rdf:resource=\"http://e/i\"/></rdf:Description>"
                ),
            ),
        ),
        (
            "RDF/XML name split at a root namespace",
            RdfXml,
            rdf_xml(
                "",
                &format!(" xmlns:o=\"{OWL}Onto\" xmlns:i=\"{OWL}imp\""),
                "<o:logy rdf:about=\"http://e/o\"><i:orts rdf:resource=\"http://e/i\"/></o:logy>",
            ),
        ),
        (
            "RDF/XML name split at a local namespace",
            RdfXml,
            rdf_xml(
                "",
                "",
                &format!(
                    "<o:logy xmlns:o=\"{OWL}Onto\" xmlns:i=\"{OWL}imp\" rdf:about=\"http://e/o\">\
                     <i:orts rdf:resource=\"http://e/i\"/></o:logy>"
                ),
            ),
        ),
        (
            "RDF/XML version in its own element",
            RdfXml,
            rdf_xml(
                "",
                "",
                "<owl:Ontology rdf:about=\"http://e/o\"/>\n\
                 <rdf:Description rdf:about=\"http://e/o\"><owl:versionIRI rdf:resource=\"http://e/o/1\"/>\
                 </rdf:Description>",
            ),
        ),
        (
            "RDF/XML blank node typed as ontology",
            RdfXml,
            rdf_xml(
                "",
                "",
                "<owl:Ontology><owl:imports rdf:resource=\"http://e/i\"/></owl:Ontology>",
            ),
        ),
        (
            "RDF/XML type as property attribute",
            RdfXml,
            rdf_xml(
                "",
                "",
                &format!(
                    "<rdf:Description rdf:about=\"http://e/o\" rdf:type=\"{OWL}Ontology\"/>\n\
                     <rdf:Description rdf:about=\"http://e/o\"><owl:imports rdf:resource=\"http://e/i\"/>\
                     </rdf:Description>"
                ),
            ),
        ),
        (
            "RDF/XML default namespace split at the root",
            RdfXml,
            rdf_xml(
                "",
                &format!(" xmlns=\"{OWL}Onto\""),
                "<logy rdf:about=\"http://e/o\"/>",
            ),
        ),
        (
            "RDF/XML default namespace split locally",
            RdfXml,
            rdf_xml(
                "",
                "",
                &format!("<logy xmlns=\"{OWL}Onto\" rdf:about=\"http://e/o\"/>"),
            ),
        ),
        (
            "RDF/XML root namespace through an entity",
            RdfXml,
            rdf_xml(
                &format!("<!ENTITY owl \"{OWL}\">"),
                " xmlns:o=\"&owl;Onto\"",
                "<o:logy rdf:about=\"http://e/o\"/>",
            ),
        ),
        (
            "RDF/XML local namespace through an entity",
            RdfXml,
            rdf_xml(
                &format!("<!ENTITY on \"{OWL}Onto\">"),
                "",
                "<o:logy xmlns:o=\"&on;\" rdf:about=\"http://e/o\"/>",
            ),
        ),
        (
            "RDF/XML ampersand in CDATA and a comment",
            RdfXml,
            rdf_xml(
                "",
                "",
                "<owl:Ontology rdf:about=\"http://e/o\"/>\n\
                 <owl:Class rdf:about=\"http://e/A\"><!-- a & b -->\
                 <rdfs:comment xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\"><![CDATA[a & b]]></rdfs:comment>\
                 </owl:Class>",
            ),
        ),
        (
            "RDF/XML ID with a local base",
            RdfXml,
            rdf_xml(
                "",
                "",
                "<owl:Ontology rdf:ID=\"o\" xml:base=\"http://e/\"/>\n\
                 <rdf:Description rdf:about=\"http://e/#o\"><owl:imports rdf:resource=\"http://e/i\"/></rdf:Description>",
            ),
        ),
    ]
}

#[test]
fn header_matches_tolerant_reading() {
    let mut wrong = Vec::new();
    for (name, language, text) in catalog() {
        let tree = match parse(language, text.as_str()) {
            Ok(tree) => tree,
            Err(err) => panic!("{name}: {err}"),
        };
        let header = tree.header();
        let (parsed, _) = match read_tolerant(language, text.as_str(), &[]) {
            Ok(read) => read,
            Err(err) => panic!("{name}: {err}"),
        };
        let (ontology, version) = parsed.ontology_id();
        let mut imports = header.imports.clone();
        imports.sort();
        let read = (ontology, version, parsed.imports());
        let pre = (header.ontology.clone(), header.version.clone(), imports);
        if read != pre {
            wrong.push(format!("{name}:\n header: {pre:?}\n read:   {read:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
