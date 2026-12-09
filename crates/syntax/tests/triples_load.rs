//! Loading from our evaluation's triples: Horned-OWL maps the triples of the RDF/XML and
//! Turtle evaluation to OWL instead of parsing the text through oxrdfio. Its components must be the ones Horned-OWL reads
//! from the text itself, which stays the reference here.

use std::sync::Arc;

use model::{Comp, LoadOptions};
use syntax::{SyntaxLanguage, parse, read_tree};
use testkit::{Entry, Expect, Group};

/// The components as sorted text, anonymous individuals under canonical names: the two loads name blank nodes
/// differently, but each individual stays one.
fn normalized(components: &[Arc<Comp>]) -> Vec<String> {
    let mut out: Vec<String> =
        model::rdf::with_canonical_anonymous_names(components.iter().map(|c| &**c))
            .iter()
            .map(|comp| format!("{comp:?}"))
            .collect();
    out.sort_unstable();
    out
}

fn triples_load_matches_text_load(entry: &Entry, language: SyntaxLanguage) {
    matches_text_load(&entry.to_string(), entry.read(), language);
}

/// Loading `bytes` (named `entry`) from our evaluation's triples gives the components Horned-OWL reads from the text.
fn matches_text_load(entry: &str, bytes: Vec<u8>, language: SyntaxLanguage) {
    let reference = model::load(
        &bytes,
        &LoadOptions {
            format: Some(language.format()),
            ..LoadOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{entry}: {e}"));
    let text = String::from_utf8(bytes).unwrap_or_else(|e| panic!("{entry}: {e}"));
    let tree = parse(language, text).unwrap_or_else(|e| panic!("{entry}: {e}"));
    let (ours, _) = read_tree(tree, &[]).unwrap_or_else(|e| panic!("{entry}: {e}"));
    assert_eq!(
        ours.components.len(),
        reference.components.len(),
        "{entry}: number of components"
    );
    assert_eq!(ours.unmapped, reference.unmapped, "{entry}: unmapped parts");
    let (ours, reference) = (
        normalized(&ours.components),
        normalized(&reference.components),
    );
    let differ: Vec<(&String, &String)> = ours
        .iter()
        .zip(&reference)
        .filter(|(a, b)| a != b)
        .take(3)
        .collect();
    assert!(differ.is_empty(), "{entry}: components differ: {differ:#?}");
}

fn corpus(format: &str, group: Group) -> Vec<Entry> {
    let entries: Vec<Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| {
            e.format == format && e.expect == Expect::Ok && e.group == group && !e.is_copy()
        })
        .collect();
    testkit::require_present(&entries);
    entries
}

#[test]
fn rdf_xml_triples_load_matches_text_load() {
    let entries = corpus("rdfxml", Group::Small);
    assert!(entries.len() >= 8);
    for entry in entries {
        triples_load_matches_text_load(&entry, SyntaxLanguage::RdfXml);
    }
}

/// The same for Turtle.
#[test]
fn turtle_triples_load_matches_text_load() {
    let entries = corpus("turtle", Group::Small);
    assert!(entries.len() >= 8);
    for entry in entries {
        triples_load_matches_text_load(&entry, SyntaxLanguage::Turtle);
    }
}

/// Well-formed XML that is not valid RDF/XML costs its node element only: the block is unreadable, the rest loads
/// (as a broken block in Turtle). Ill-formed XML still does not load.
#[test]
fn rdf_xml_invalid_block_stays_unreadable() {
    let head = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
        xmlns:owl=\"http://www.w3.org/2002/07/owl#\" xml:base=\"http://e/o\">\n\
        <owl:Ontology rdf:about=\"http://e/o\"/>\n<owl:Class rdf:about=\"#A\"/>\n";
    let text = format!(
        "{head}<owl:Class rdf:about=\"#B\" unqualified=\"x\"/>\n<owl:Class rdf:about=\"#C\"/>\n</rdf:RDF>\n"
    );
    let tree = parse(SyntaxLanguage::RdfXml, text.clone()).unwrap_or_else(|e| panic!("{e}"));
    assert!(tree.errors().is_empty());
    let (parsed, loaded) = read_tree(tree, &[]).unwrap_or_else(|e| panic!("{e}"));
    let read = |name: &str| {
        parsed
            .components
            .iter()
            .any(|c| format!("{c:?}").contains(&format!("\"http://e/o#{name}\"")))
    };
    assert!(read("A") && read("C") && !read("B"));
    let broken: Vec<&str> = loaded
        .broken()
        .iter()
        .map(|b| &text[b.range.clone()])
        .collect();
    assert_eq!(
        broken,
        vec!["<owl:Class rdf:about=\"#B\" unqualified=\"x\"/>"]
    );

    let ill_formed = format!("{head}<owl:Class rdf:about=\"#B\">\n</rdf:RDF>\n");
    let tree = parse(SyntaxLanguage::RdfXml, ill_formed).unwrap_or_else(|e| panic!("{e}"));
    assert!(read_tree(tree, &[]).is_err());
}

#[test]
fn rdf_xml_invalid_language_tag_marks_its_element_broken() {
    let text = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
        xmlns:owl=\"http://www.w3.org/2002/07/owl#\" \
        xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\">\n\
        <owl:Ontology rdf:about=\"http://e/o\"/>\n\
        <owl:Class rdf:about=\"http://e/B\" xml:lang=\"p\"><rdfs:label>b</rdfs:label></owl:Class>\n\
        <owl:Class rdf:about=\"http://e/C\" xml:lang=\"en\"><rdfs:label xml:lang=\"\">c</rdfs:label></owl:Class>\n\
        </rdf:RDF>";
    let options = LoadOptions {
        format: Some(model::Format::RdfXml),
        ..LoadOptions::default()
    };
    assert!(model::load(text.as_bytes(), &options).is_err());
    let (parsed, source) = syntax::read_tolerant(SyntaxLanguage::RdfXml, text.to_owned(), &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(source.broken().len(), 1);
    assert!(text[source.broken()[0].range.clone()].contains("http://e/B"));
    let mut readable = text.to_owned();
    readable.replace_range(source.broken()[0].range.clone(), "");
    let reference = model::load(readable.as_bytes(), &options).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        normalized(&parsed.components),
        normalized(&reference.components)
    );

    let bad_root = readable.replacen("<rdf:RDF ", "<rdf:RDF xml:lang=\"p\" ", 1);
    assert!(model::load(bad_root.as_bytes(), &options).is_err());
    assert!(syntax::read_tolerant(SyntaxLanguage::RdfXml, bad_root, &[]).is_err());
}

/// The same on the large files (GO, about 160 MB); slow, run with `--ignored` (nightly run).
#[test]
#[ignore = "needs `just fetch-all`; slow"]
fn rdf_xml_triples_load_matches_text_load_large() {
    for entry in corpus("rdfxml", Group::Large) {
        triples_load_matches_text_load(&entry, SyntaxLanguage::RdfXml);
    }
}

/// The anonymous individuals of the components read from `text`, each once.
fn individuals(language: SyntaxLanguage, text: &str) -> Vec<String> {
    let tree = parse(language, text).unwrap_or_else(|e| panic!("{e}"));
    let (parsed, _) = read_tree(tree, &[]).unwrap_or_else(|e| panic!("{e}"));
    let mut names: Vec<String> = parsed
        .components
        .iter()
        .flat_map(|c| model::rdf::anonymous_names(c))
        .map(|name| name.to_string())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

const TTL_HEAD: &str = "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                        <http://e/o> a owl:Ontology .\n:A a owl:Class .\n:p a owl:ObjectProperty .\n";

const XML_HEAD: &str = "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns=\"http://e/\" \
                        xmlns:owl=\"http://www.w3.org/2002/07/owl#\" \
                        xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
                        <owl:Ontology rdf:about=\"http://e/o\"/>\n<owl:Class rdf:about=\"http://e/A\"/>\n\
                        <owl:ObjectProperty rdf:about=\"http://e/p\"/>\n";

/// Equal statement texts with a prefix bound to different namespaces state different things: their individuals
/// without label stay different.
#[test]
fn equal_statements_under_other_prefixes_name_different_individuals() {
    let statement = ":i :p [ a :A ] .\n";
    let text = format!(
        "{TTL_HEAD}{statement}@prefix : <http://f/> .\n:A a owl:Class .\n:p a owl:ObjectProperty .\n{statement}"
    );
    let names = individuals(SyntaxLanguage::Turtle, &text);
    assert_eq!(names.len(), 2, "{names:?}");
}

/// A prefix a statement does not use, or a base where all its IRIs are absolute, leaves the names of its
/// individuals without label.
#[test]
fn unused_bindings_keep_the_names_of_individuals() {
    for statement in [
        ":i :p [ a :A ] .\n",
        "<http://e/i> :p [ a <http://e/A> ] .\n",
        "<http\\u003A//e/i> :p [ a <http://e/A> ] .\n",
    ] {
        let alone = individuals(SyntaxLanguage::Turtle, &format!("{TTL_HEAD}{statement}"));
        for binding in ["@prefix x: <http://x/> .\n", "@base <http://x/> .\n"] {
            let with = individuals(
                SyntaxLanguage::Turtle,
                &format!("{TTL_HEAD}{binding}{statement}"),
            );
            assert_eq!(alone, with, "{binding}{statement}");
        }
    }
}

/// Equal statement texts with relative IRIs under different bases state different things: their individuals
/// without label stay different.
#[test]
fn equal_statements_under_other_bases_name_different_individuals() {
    let statement = "<i> <p> [ a <A> ] .\n";
    let text = format!(
        "{TTL_HEAD}@base <http://e/> .\n{statement}@base <http://f/> .\n<A> a owl:Class .\n<p> a owl:ObjectProperty .\n{statement}"
    );
    let names = individuals(SyntaxLanguage::Turtle, &text);
    assert_eq!(names.len(), 2, "{names:?}");
}

/// Nested blank nodes and lists name their individuals from the statement too; a statement that does not evaluate
/// names none.
#[test]
fn nested_blank_nodes_are_named_from_their_statement() {
    let text = format!(
        "{TTL_HEAD}:i :p [ a :A ; :p [ a :A ] ] .\n:j :p [ a :A ] , <a b> .\n:k a [ a owl:Class ; owl:unionOf ( :A [ a owl:Class ] ) ] .\n"
    );
    let names = individuals(SyntaxLanguage::Turtle, &text);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().all(|n| n.starts_with("_:i-p-")), "{names:?}");
    assert!(names.iter().all(|n| !n.contains('\u{1}')), "{names:?}");
}

/// A blank node label of the text names its anonymous individual, one for all statements that use it.
#[test]
fn labelled_blank_node_names_its_individual() {
    let turtle = format!("{TTL_HEAD}_:x a :A .\n:i :p _:x .\n");
    assert_eq!(individuals(SyntaxLanguage::Turtle, &turtle), ["_:x"]);
    let xml = format!(
        "{XML_HEAD}<rdf:Description rdf:nodeID=\"x\"><rdf:type rdf:resource=\"http://e/A\"/></rdf:Description>\n\
         <rdf:Description rdf:about=\"http://e/i\"><p rdf:nodeID=\"x\"/></rdf:Description>\n</rdf:RDF>\n"
    );
    assert_eq!(individuals(SyntaxLanguage::RdfXml, &xml), ["_:x"]);
}

/// The name of an anonymous individual without label comes from its statement alone: a statement before it does
/// not change it unless it proposes the same label, and it reads from the subject and predicate it hangs under.
#[test]
fn unlabelled_individual_name_does_not_depend_on_other_statements() {
    let statement = ":i :p [ a :A ] .\n";
    let alone = individuals(SyntaxLanguage::Turtle, &format!("{TTL_HEAD}{statement}"));
    let after = individuals(
        SyntaxLanguage::Turtle,
        &format!("{TTL_HEAD}:j :p [ a :A ; a :A ] .\n{statement}"),
    );
    assert_eq!(alone.len(), 1, "{alone:?}");
    assert!(after.contains(&alone[0]), "{alone:?} {after:?}");
    assert!(alone[0].starts_with("_:i-p-"), "{alone:?}");
    let element = "<rdf:Description rdf:about=\"http://e/i\"><p><rdf:Description>\
                   <rdf:type rdf:resource=\"http://e/A\"/></rdf:Description></p></rdf:Description>\n";
    let alone = individuals(
        SyntaxLanguage::RdfXml,
        &format!("{XML_HEAD}{element}</rdf:RDF>\n"),
    );
    let after = individuals(
        SyntaxLanguage::RdfXml,
        &format!("{XML_HEAD}<owl:Class rdf:about=\"http://e/B\"/>\n{element}</rdf:RDF>\n"),
    );
    assert_eq!(alone, after);
    assert!(alone[0].starts_with("_:i-p-"), "{alone:?}");
}

/// Equal statements with blank nodes without label read as Horned-OWL reads them from the text, as in RDF: each
/// states what it states alone, structure and anonymous individuals alike.
#[test]
fn equal_statements_read_like_the_text() {
    let lists = String::from_utf8(testkit::entry("edge-cases/ttl/blank-node-lists.ttl").read())
        .unwrap_or_else(|e| panic!("{e}"));
    let colour = ":Colour rdf:type owl:Class ;\n    owl:equivalentClass [ rdf:type owl:Class ;\n                          owl:oneOf ( :red :green :blue )\n                        ] ;\n    owl:hasKey ( :hasCode ) .\n";
    assert!(lists.contains(colour));
    let copied = lists.replacen(colour, &format!("{colour}{colour}"), 1);
    matches_text_load(
        "copied statement",
        copied.into_bytes(),
        SyntaxLanguage::Turtle,
    );
    let statement = ":i :p [ a :A ] .\n";
    let turtle = format!("{TTL_HEAD}{statement}{statement}");
    matches_text_load(
        "equal statements",
        turtle.clone().into_bytes(),
        SyntaxLanguage::Turtle,
    );
    assert_eq!(individuals(SyntaxLanguage::Turtle, &turtle).len(), 2);
    let element = "<rdf:Description rdf:about=\"http://e/i\"><p><rdf:Description>\
                   <rdf:type rdf:resource=\"http://e/A\"/></rdf:Description></p></rdf:Description>\n";
    let xml = format!("{XML_HEAD}{element}{element}</rdf:RDF>\n");
    matches_text_load(
        "equal elements",
        xml.clone().into_bytes(),
        SyntaxLanguage::RdfXml,
    );
    assert_eq!(individuals(SyntaxLanguage::RdfXml, &xml).len(), 2);
}
