//! Whole-document output: component preservation and stable repeated formatting.

use std::collections::BTreeSet;
use std::sync::Arc;

use camino::Utf8PathBuf;
use model::{Comp, DocId, Document, Editable, LineEnd, ParsedOntology};
use syntax::{NotWritable, PendingSource, SyntaxLanguage, write_new};
use testkit::{Expect, Group};

/// Files the writer refuses to write in an RDF language, because their text would read back differently, and why.
const KNOWN_RDF_REFUSALS: &[(&str, &str)] = &[(
    "edge-cases/omn/unicode.omn",
    "the RDF readers give the language tag `de-CH-1996` in lower case",
)];

fn language(format: &str) -> Option<SyntaxLanguage> {
    match format {
        "turtle" => Some(SyntaxLanguage::Turtle),
        "manchester" => Some(SyntaxLanguage::Manchester),
        "rdfxml" => Some(SyntaxLanguage::RdfXml),
        _ => None,
    }
}

/// Reads `text` without mapping its spans, which these tests do not look at.
fn read(
    language: SyntaxLanguage,
    text: impl Into<String>,
) -> Result<(ParsedOntology, PendingSource), String> {
    let tree = syntax::parse(language, text).map_err(|e| e.to_string())?;
    syntax::read_tree_pending(tree, &[]).map_err(|e| e.to_string())
}

/// The document as the writer adds it: RDF formats take their prefixes from the syntax tree.
fn document(path: &str, mut parsed: ParsedOntology, source: &PendingSource) -> Document {
    if parsed.prefixes.is_none() {
        parsed.prefixes = Some(source.prefixes());
    }
    Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from(path),
        Editable::default(),
        parsed,
    )
}

fn set(components: &[Arc<Comp>]) -> BTreeSet<Comp> {
    components.iter().map(|c| (**c).clone()).collect()
}

fn first_difference(a: &str, b: &str) -> String {
    let (mut la, mut lb) = (a.lines(), b.lines());
    let mut n = 1;
    loop {
        match (la.next(), lb.next()) {
            (Some(x), Some(y)) if x == y => n += 1,
            (x, y) => return format!("line {n}: {x:?} / {y:?}"),
        }
    }
}

/// Every loadable file of the corpus in a language with source text, written anew in each of these languages,
/// reads back to the same components and is written the same again; or the writer says why it cannot write it.
#[test]
fn written_anew_reads_back_to_model() {
    let entries: Vec<_> = testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|e| e.expect == Expect::Ok && testkit::known_horned_gap(e).is_none())
        .filter(|e| language(&e.format).is_some() && !e.is_copy())
        .collect();
    testkit::require_present(&entries);
    let mut not_writable = Vec::new();
    let mut refused = BTreeSet::new();
    for entry in &entries {
        let Some(from) = language(&entry.format) else {
            continue;
        };
        let Ok(text) = String::from_utf8(entry.read()) else {
            continue;
        };
        let (parsed, source) = read(from, text).unwrap_or_else(|e| panic!("{entry}: {e}"));
        let original = set(&parsed.components);
        let doc = document(&entry.path, parsed, &source);
        for to in SyntaxLanguage::ALL {
            let written = match write_new(&doc, to.format(), LineEnd::Lf) {
                Ok(written) => written,
                Err(NotWritable::NoForm(what)) => {
                    not_writable.push(format!("{entry} as {to}: {what}"));
                    continue;
                }
                Err(NotWritable::ReadsDifferently { .. })
                    if matches!(to, SyntaxLanguage::Turtle | SyntaxLanguage::RdfXml)
                        && KNOWN_RDF_REFUSALS.iter().any(|(p, _)| *p == entry.path) =>
                {
                    refused.insert(entry.path.clone());
                    continue;
                }
                Err(err) => panic!("{entry} as {to}: {err}"),
            };
            let (back, source) = read(to, written.clone())
                .unwrap_or_else(|e| panic!("{entry} as {to}: {e}\n{written}"));
            let back_set = set(&back.components);
            assert!(
                back_set == original,
                "{entry} as {to} reads back differently; lost {:?}",
                original.difference(&back_set).next()
            );
            let again = document(&entry.path, back, &source);
            let twice = write_new(&again, to.format(), LineEnd::Lf)
                .unwrap_or_else(|e| panic!("{entry} as {to}: {e}"));
            assert!(
                twice == written,
                "{entry} as {to}: a second run changes the text: {}",
                first_difference(&written, &twice)
            );
        }
    }
    for (path, why) in KNOWN_RDF_REFUSALS {
        assert!(refused.contains(*path), "{path} ({why}) is written now");
    }
    println!("not writable:\n{}", not_writable.join("\n"));
}

/// A language tag keeps its case in Manchester and Functional Syntax; the RDF readers give it in lower case, so the
/// writer refuses RDF for it rather than change the tag.
#[test]
fn language_tag_case_is_kept_or_refused() {
    let text = "Prefix: : <http://e/o#>
Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>
                Ontology: <http://e/o>
Class: :A
    Annotations: rdfs:label \"Strasse\"@de-CH
";
    let (parsed, source) =
        read(SyntaxLanguage::Manchester, text.to_owned()).unwrap_or_else(|e| panic!("{e}"));
    let original = set(&parsed.components);
    let doc = document("o.omn", parsed, &source);
    for to in SyntaxLanguage::ALL {
        match write_new(&doc, to.format(), LineEnd::Lf) {
            Ok(written) => {
                let (back, _) = read(to, written).unwrap_or_else(|e| panic!("{to}: {e}"));
                assert_eq!(set(&back.components), original, "{to}");
            }
            Err(NotWritable::ReadsDifferently { .. }) => {}
            Err(err) => panic!("{to}: {err}"),
        }
        let refused = matches!(
            write_new(&doc, to.format(), LineEnd::Lf),
            Err(NotWritable::ReadsDifferently { .. })
        );
        assert_eq!(
            refused,
            matches!(to, SyntaxLanguage::Turtle | SyntaxLanguage::RdfXml),
            "{to}"
        );
    }
}

/// Line breaks and carriage returns in a literal survive RDF/XML in both kinds of file, read back by the
/// independent reader.
#[test]
fn line_breaks_in_literals_survive_rdf_xml() {
    let text = "@prefix : <http://e/o#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                <http://e/o> a owl:Ontology .\n:A a owl:Class ; rdfs:comment \"a\\r\\nb\\rc\\nd\" .\n";
    let (parsed, source) =
        read(SyntaxLanguage::Turtle, text.to_owned()).unwrap_or_else(|e| panic!("{e}"));
    let original = set(&parsed.components);
    assert!(
        original
            .iter()
            .any(|c| format!("{:?}", c.component).contains(r"a\r\nb\rc\nd")),
        "{original:?}"
    );
    let doc = document("o.ttl", parsed, &source);
    for eol in [LineEnd::Lf, LineEnd::CrLf] {
        let written = write_new(&doc, model::Format::RdfXml, eol).unwrap_or_else(|e| panic!("{e}"));
        let options = model::LoadOptions {
            format: Some(model::Format::RdfXml),
            ..model::LoadOptions::default()
        };
        let back = model::load(written.as_bytes(), &options).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(set(&back.components), original, "{eol:?}:\n{written}");
        let (ours, _) =
            read(SyntaxLanguage::RdfXml, written.clone()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(set(&ours.components), original, "{eol:?}: own reading");
    }
}

/// `DisjointClasses` of more than two classes is written to RDF as `owl:AllDisjointClasses` and read back the same.
#[test]
fn nary_disjointness_is_written_to_rdf() {
    let entry = testkit::entry("pizza/pizza.omn");
    testkit::require_present(std::slice::from_ref(&entry));
    let text = String::from_utf8(entry.read()).unwrap_or_else(|e| panic!("{e}"));
    let (parsed, source) =
        read(SyntaxLanguage::Manchester, text).unwrap_or_else(|e| panic!("{entry}: {e}"));
    let nary = |comps: &[std::sync::Arc<model::Comp>]| {
        comps
            .iter()
            .filter(
                |c| matches!(&c.component, model::Component::DisjointClasses(d) if d.0.len() > 2),
            )
            .count()
    };
    let expected = nary(&parsed.components);
    assert!(expected > 0);
    let doc = document(&entry.path, parsed, &source);
    for to in [SyntaxLanguage::Turtle, SyntaxLanguage::RdfXml] {
        let written =
            write_new(&doc, to.format(), LineEnd::Lf).unwrap_or_else(|e| panic!("{to}: {e}"));
        assert!(written.contains("AllDisjointClasses"), "{to}");
        let (back, _) = read(to, written).unwrap_or_else(|e| panic!("{to}: {e}"));
        assert_eq!(nary(&back.components), expected, "{to}");
    }
}

/// An annotated axiom whose class expression is also its `owl:annotatedTarget` is written with a labelled blank
/// node, which Turtle needs for a node referenced twice.
#[test]
fn shared_blank_node_gets_a_label() {
    let text = "@prefix : <http://e/o#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
        @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n\
        @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
        <http://e/o> a owl:Ontology .\n:p a owl:ObjectProperty .\n:A a owl:Class .\n:B a owl:Class .\n\
        :B rdfs:subClassOf _:r .\n_:r a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :A .\n\
        [ a owl:Axiom ; owl:annotatedSource :B ; owl:annotatedProperty rdfs:subClassOf ; \
        owl:annotatedTarget _:r ; rdfs:comment \"c\" ] .\n";
    let (parsed, source) =
        read(SyntaxLanguage::Turtle, text.to_owned()).unwrap_or_else(|e| panic!("{e}"));
    let original = set(&parsed.components);
    let doc = document("x.ttl", parsed, &source);
    let written =
        write_new(&doc, model::Format::Turtle, LineEnd::Lf).unwrap_or_else(|e| panic!("{e}"));
    assert!(written.contains("\n_:"), "{written}");
    let (back, _) = read(SyntaxLanguage::Turtle, written.clone()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(set(&back.components), original, "{written}");
}

/// A name a prefix abbreviates reads back as the same IRI in every language: names whose characters the grammars
/// do not take as a local name are written in full.
#[test]
fn abbreviated_names_read_back() {
    for local in [
        "²",
        "a²",
        "a½",
        "ä",
        "𝐀",
        "_a",
        "1a",
        "a.b",
        "a-b",
        "a·b",
        "a\u{301}",
        "Ⅻ",
        "a\u{2028}",
    ] {
        let text = format!(
            "@prefix ex: <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
             <http://e/o> a owl:Ontology .\n<http://e/{local}> a owl:Class .\n"
        );
        let (parsed, source) =
            read(SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{local:?}: {e}"));
        let original = set(&parsed.components);
        let doc = document("names.ttl", parsed, &source);
        for to in [SyntaxLanguage::Turtle, SyntaxLanguage::Manchester] {
            let written = write_new(&doc, to.format(), LineEnd::Lf)
                .unwrap_or_else(|e| panic!("{local:?} as {to}: {e}"));
            let (back, _) = read(to, written.clone())
                .unwrap_or_else(|e| panic!("{local:?} as {to}: {e}\n{written}"));
            assert_eq!(
                set(&back.components),
                original,
                "{local:?} as {to}:\n{written}"
            );
        }
    }
}

/// A document without ontology IRI, written whole in every format with a writer, reads back to itself.
#[test]
fn anonymous_ontology_is_written_whole_in_every_format() {
    let text = "Prefix(:=<http://e/>)\nOntology(Declaration(Class(:A)) SubClassOf(:A :B))";
    let parsed = model::load(text.as_bytes(), &model::LoadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let doc = Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from("o.ofn"),
        Editable::default(),
        parsed,
    );
    for format in [
        model::Format::Turtle,
        model::Format::Manchester,
        model::Format::RdfXml,
        model::Format::Functional,
        model::Format::OwlXml,
    ] {
        for line_end in [LineEnd::Lf, LineEnd::CrLf] {
            if let Err(err) = syntax::write_whole(
                &doc,
                format,
                true,
                line_end,
                &[],
                model::MissingDeclarations::Reject,
                model::ReadBack::Check,
            ) {
                panic!("{format} {line_end:?}: {err}");
            }
        }
    }
}

/// A document of prefixes and an ontology IRI alone is written in each language and reads back.
#[test]
fn prefixes_alone_are_written_anew() {
    let text = "@prefix ex: <http://example.org/ex#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
                <http://example.org/o> a owl:Ontology .
";
    let (parsed, source) = read(SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
    let original = set(&parsed.components);
    let doc = document("o.ttl", parsed, &source);
    for to in SyntaxLanguage::ALL {
        let written =
            write_new(&doc, to.format(), LineEnd::Lf).unwrap_or_else(|e| panic!("{to}: {e}"));
        let (back, _) = read(to, written.clone()).unwrap_or_else(|e| {
            panic!(
                "{to}: {e}
{written}"
            )
        });
        assert_eq!(set(&back.components), original, "{to}: {written}");
        assert!(
            written.contains("http://example.org/ex#"),
            "{to}: {written}"
        );
    }
}

/// A prefix the format cannot declare is left out: with it the text would not read back.
#[test]
fn prefixes_a_format_does_not_allow_are_left_out() {
    let owl = "http://www.w3.org/2002/07/owl#";
    let rdf = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    let rdf_xml = format!(
        "<rdf:RDF xmlns:owl=\"{owl}\" xmlns:rdf=\"{rdf}\" xmlns:_ex=\"http://e/x#\" \
         xmlns:a.=\"http://e/a#\">\n    <owl:Class rdf:about=\"http://e/x#C\"/>\n</rdf:RDF>\n"
    );
    let turtle = format!(
        "@prefix owl: <{owl}> .\n@prefix xml: <http://e/x#> .\n@prefix xmlns: <http://e/a#> .\n\
         xml:C a owl:Class .\n"
    );
    for (from, text) in [
        (SyntaxLanguage::RdfXml, rdf_xml),
        (SyntaxLanguage::Turtle, turtle),
    ] {
        let (parsed, source) = read(from, text).unwrap_or_else(|e| panic!("{from}: {e}"));
        let original = set(&parsed.components);
        let doc = document("o", parsed, &source);
        for to in SyntaxLanguage::ALL {
            let written = write_new(&doc, to.format(), LineEnd::Lf)
                .unwrap_or_else(|e| panic!("{from} as {to}: {e}"));
            let (back, _) = read(to, written.clone())
                .unwrap_or_else(|e| panic!("{from} as {to}: {e}\n{written}"));
            assert_eq!(
                set(&back.components),
                original,
                "{from} as {to}:\n{written}"
            );
        }
    }
}

/// Written whole, each kind of entity stands under one banner, in the order the OWL API writes them.
#[test]
fn each_rubric_is_written_anew_under_one_banner() {
    let text = "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         :b a owl:NamedIndividual .\n:C a owl:Class .\n:q a owl:DatatypeProperty .\n\
         :p2 a owl:ObjectProperty .\n:a a owl:NamedIndividual .\n:p1 a owl:ObjectProperty .\n";
    let (parsed, source) = read(SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
    let written = write_new(
        &document("o.ttl", parsed, &source),
        SyntaxLanguage::RdfXml.format(),
        LineEnd::Lf,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut at = 0;
    for part in [
        "// Object Properties",
        "rdf:about=\"http://e/p1\"",
        "rdf:about=\"http://e/p2\"",
        "// Data properties",
        "// Classes",
        "// Individuals",
        "rdf:about=\"http://e/a\"",
        "rdf:about=\"http://e/b\"",
    ] {
        assert_eq!(written.matches(part).count(), 1, "{part}: {written}");
        let next = written.find(part).unwrap_or_default();
        assert!(next > at, "{part}: {written}");
        at = next;
    }
}
