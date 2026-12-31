//! Model changes written into the source text.

use std::collections::HashSet;
use std::sync::Arc;

use commands::{Accept, Command, ReadBack, Rejection, ViolationKind, Writer};
use horned_owl::model::{
    Build, Class, ClassExpression, Component, DeclareClass, EquivalentClasses, ObjectProperty,
    ObjectPropertyExpression, SubClassOf,
};
use model::{Comp, ComponentKind, DocId, Format, Kinded, LoadOptions};
use syntax::LoadedSource;

mod common;

use common::*;

fn text_of(writer: &Writer, doc: DocId) -> String {
    match writer.sources().get(doc) {
        Some(source) => source.text().to_string(),
        None => panic!("no source text"),
    }
}

/// Horned-OWL reads the text to exactly the components of the store, anonymous individuals up to their names (a
/// reader without the source text names blank nodes its own way), and every component has a span.
fn assert_text_is_model(writer: &Writer, doc: DocId, format: Format) {
    let text = text_of(writer, doc);
    let options = LoadOptions {
        format: Some(format),
        ..LoadOptions::default()
    };
    let read: HashSet<Comp> = match model::load(text.as_bytes(), &options) {
        Ok(parsed) => parsed
            .components
            .iter()
            .filter(|c| c.kind() != ComponentKind::DocIRI)
            .map(|c| (**c).clone())
            .collect(),
        Err(err) => panic!("{err}\n{text}"),
    };
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let model: HashSet<Comp> = store
        .iter()
        .filter(|(_, c)| c.kind() != ComponentKind::DocIRI)
        .map(|(_, c)| c.clone())
        .collect();
    let canonical = |set: &HashSet<Comp>| -> HashSet<Comp> {
        model::rdf::with_canonical_anonymous_names(set.iter())
            .into_iter()
            .collect()
    };
    assert_eq!(canonical(&read), canonical(&model), "text:\n{text}");
    let sources = writer.sources();
    let source = some(sources.get(doc), "source text");
    for (key, comp) in store.iter() {
        if comp.kind() != ComponentKind::DocIRI {
            assert!(
                !source.spans(key).is_empty(),
                "no span for {comp:?}\n{text}"
            );
        }
    }
    // The spans the writer carried along equal a fresh mapping of the text.
    let comps: Vec<Arc<Comp>> = store.iter().map(|(_, c)| Arc::new(c.clone())).collect();
    let tree = ok(syntax::parse(source.tree().language(), text.clone()));
    let fresh = LoadedSource::new(tree, &comps).into_source_text(&comps, |c| store.find(c));
    assert_eq!(fresh.blocks(), source.blocks(), "blocks differ\n{text}");
    if let Err(err) = source.check_facts() {
        panic!("facts differ: {err}\n{text}");
    }
    assert_eq!(
        fresh.fingerprint(),
        source.fingerprint(),
        "fingerprints differ\n{text}"
    );
    for (key, comp) in store.iter() {
        assert_eq!(
            fresh.spans(key),
            source.spans(key),
            "spans of {comp:?} differ\n{text}"
        );
        assert_eq!(
            fresh.location(key),
            source.location(key),
            "location of {comp:?} differs\n{text}"
        );
    }
}

const TURTLE: &str = "@prefix : <http://example.org/> .\n\
                      @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                      @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                      \n\
                      <http://example.org/o> a owl:Ontology .\n\
                      \n\
                      :p a owl:ObjectProperty .\n\
                      \n\
                      :A a owl:Class .\n\
                      \n\
                      # B is special.\n\
                      :B a owl:Class ;\n    rdfs:subClassOf :A ;  # keep me\n    rdfs:label \"b\" .\n\
                      \n\
                      :C a owl:Class .\n";

fn class(name: &str) -> ClassExpression<model::ArcStr> {
    ClassExpression::Class(Build::new_arc().class(format!("{EX}{name}")))
}

fn sub(sub: &str, sup: ClassExpression<model::ArcStr>) -> Arc<Comp> {
    Arc::new(
        Component::from(SubClassOf {
            sub: class(sub),
            sup,
        })
        .into(),
    )
}

#[test]
fn replace_in_place_keeps_the_rest_of_the_statement() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "A"));
    apply(
        &mut writer,
        vec![Command::ReplaceComponent {
            id,
            component: sub_class_of("B", "C"),
        }],
    );
    let text = text_of(&writer, doc);
    assert_eq!(
        text,
        TURTLE.replace("rdfs:subClassOf :A ;", "rdfs:subClassOf :C ;")
    );
    assert_text_is_model(&writer, doc, Format::Turtle);
}

#[test]
fn new_triples_join_the_statement_of_their_subject() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: sub_class_of("C", "A"),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.ends_with(":C a owl:Class ;\n    rdfs:subClassOf :A .\n"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Turtle);
    // A second object of the same predicate goes next to the first.
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: sub_class_of("B", "C"),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains("rdfs:subClassOf :A ,\n                    :C ;  # keep me"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Turtle);
}

#[test]
fn new_block_at_end_of_rubric() {
    let mut writer = Writer::new();
    let text = TURTLE.replace(
        ":C a owl:Class .\n",
        ":C a owl:Class .\n\n:p a owl:ObjectProperty .\n",
    );
    let doc = input::read_document(&mut writer, Format::Turtle, &text);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare_class("D"),
        }],
    );
    let after = text_of(&writer, doc);
    assert!(
        after.contains(":C a owl:Class .\n\n:D a owl:Class .\n\n:p a owl:ObjectProperty .\n"),
        "{after}"
    );
    assert_text_is_model(&writer, doc, Format::Turtle);
}

#[test]
fn statement_without_triples_goes_with_its_line() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    let id = key_of(&writer.snapshot(), doc, &declare_class("A"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let text = text_of(&writer, doc);
    assert_eq!(text, TURTLE.replace(":A a owl:Class .\n\n", ""));
    assert_text_is_model(&writer, doc, Format::Turtle);
}

#[test]
fn nested_expressions_follow_the_neighbours() {
    let mut writer = Writer::new();
    // Horned-OWL reads a restriction only on a declared property (strict mode).
    let text = format!("{TURTLE}\n:p a owl:ObjectProperty .\n");
    let doc = input::read_document(&mut writer, Format::Turtle, &text);
    let b = Build::new_arc();
    let some = ClassExpression::ObjectSomeValuesFrom {
        ope: ObjectPropertyExpression::ObjectProperty(ObjectProperty(b.iri(format!("{EX}p")))),
        bce: Box::new(class("B")),
    };
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: sub("A", some),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains(
            ":A a owl:Class ;\n    rdfs:subClassOf [ a owl:Restriction ;\n                      owl:onProperty :p ;\n"
        ),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Turtle);
}

#[test]
fn annotated_axiom_gets_a_reification_after_its_statement() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "A"));
    apply(
        &mut writer,
        vec![Command::SetAxiomAnnotations {
            id,
            annotations: annotations(&["why"]),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(text.contains("owl:annotatedSource :B"), "{text}");
    assert_text_is_model(&writer, doc, Format::Turtle);
    // And back: the reification goes, the statement stays.
    apply(
        &mut writer,
        vec![Command::SetAxiomAnnotations {
            id,
            annotations: annotations(&[]),
        }],
    );
    assert_eq!(text_of(&writer, doc), TURTLE);
    assert_text_is_model(&writer, doc, Format::Turtle);
}

/// One transaction that changes distant places of the text: the writer edits the tree once per place, and undo
/// and redo replay the separate edits, not one edit spanning the text between them.
#[test]
fn undo_of_distant_edits_restores_text_byte_exact() {
    let mut filler = String::new();
    for i in 0..200 {
        filler.push_str(&format!(
            ":F{i} a owl:Class ;
    rdfs:label \"filler {i}\" .

"
        ));
    }
    let text = TURTLE.replace(
        ":C a owl:Class .
",
        &format!(
            "{filler}:C a owl:Class .
"
        ),
    );
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, &text);
    let snapshot = writer.snapshot();
    let a = key_of(&snapshot, doc, &declare_class("A"));
    let c = key_of(&snapshot, doc, &declare_class("C"));
    apply(
        &mut writer,
        vec![
            Command::RemoveComponent { id: a },
            Command::ReplaceComponent {
                id: c,
                component: declare_class("E"),
            },
        ],
    );
    let changed = text_of(&writer, doc);
    assert!(!changed.contains(":A a owl:Class"), "{changed}");
    assert!(changed.contains(":E a owl:Class"), "{changed}");
    assert!(changed.contains(":F199 a owl:Class"), "{changed}");
    assert_text_is_model(&writer, doc, Format::Turtle);
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), text);
    assert_text_is_model(&writer, doc, Format::Turtle);
    writer.redo().unwrap();
    assert_eq!(text_of(&writer, doc), changed);
    assert_text_is_model(&writer, doc, Format::Turtle);

    // A new prefix at the top and a component far below in one transaction: pieces of both phases.
    writer.undo().unwrap();
    apply(
        &mut writer,
        vec![
            Command::SetPrefix {
                doc,
                prefix: "ex".to_owned(),
                namespace: "http://example.org/ex#".to_owned(),
            },
            Command::ReplaceComponent {
                id: c,
                component: declare_class("E"),
            },
        ],
    );
    let changed = text_of(&writer, doc);
    assert!(changed.contains("@prefix ex:"), "{changed}");
    assert!(changed.contains(":E a owl:Class"), "{changed}");
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), text);
    writer.redo().unwrap();
    assert_eq!(text_of(&writer, doc), changed);
    assert_text_is_model(&writer, doc, Format::Turtle);
}

#[test]
fn undo_restores_text_byte_exact() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    let id = key_of(&writer.snapshot(), doc, &declare_class("C"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare_class("E"),
        }],
    );
    let changed = text_of(&writer, doc);
    assert_ne!(changed, TURTLE);
    writer.undo().unwrap();
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), TURTLE);
    assert_text_is_model(&writer, doc, Format::Turtle);
    writer.redo().unwrap();
    writer.redo().unwrap();
    assert_eq!(text_of(&writer, doc), changed);
}

#[test]
fn new_text_uses_file_line_endings() {
    let mut writer = Writer::new();
    let crlf = TURTLE.replace('\n', "\r\n");
    let doc = input::read_document(&mut writer, Format::Turtle, &crlf);
    apply(
        &mut writer,
        vec![
            Command::AddComponent {
                doc,
                component: declare_class("D"),
            },
            Command::AddComponent {
                doc,
                component: sub_class_of("D", "A"),
            },
        ],
    );
    let text = text_of(&writer, doc);
    assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
    assert!(text.contains(":D a owl:Class ;\r\n"), "{text:?}");
    assert_text_is_model(&writer, doc, Format::Turtle);
}

#[test]
fn prefix_changes_write_out_names() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    apply(
        &mut writer,
        vec![Command::SetPrefix {
            doc,
            prefix: "ex".to_owned(),
            namespace: EX.to_owned(),
        }],
    );
    assert!(
        // A new prefix goes on top of the directives.
        text_of(&writer, doc).starts_with(
            "@prefix ex: <http://example.org/> .\n@prefix : <http://example.org/> .\n"
        )
    );
    apply(
        &mut writer,
        vec![Command::RemovePrefix {
            doc,
            prefix: String::new(),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(!text.contains("@prefix : "), "{text}");
    assert!(
        text.contains("<http://example.org/B> a owl:Class ;"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Turtle);
    writer.undo().unwrap();
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), TURTLE);
}

/// Removes the prefixes `gone` of `text` and sets as many others, in one transaction, the new ones first with `first`;
/// checks the text, undo and redo. The problem, if there is one.
fn replace_prefixes(format: Format, text: &str, gone: &[&str], first: bool) -> Option<String> {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, format, text);
    let removed = gone.iter().map(|name| Command::RemovePrefix {
        doc,
        prefix: (*name).to_owned(),
    });
    let set = (0..gone.len()).map(|i| Command::SetPrefix {
        doc,
        prefix: format!("new{i}"),
        namespace: format!("http://example.org/new{i}#"),
    });
    let commands: Vec<Command> = if first {
        set.chain(removed).collect()
    } else {
        removed.chain(set).collect()
    };
    let transaction = tx(&writer, commands);
    if let Err(rejection) = writer.apply(transaction) {
        return Some(format!("{format:?} {gone:?}: {rejection}"));
    }
    let snapshot = writer.snapshot();
    let prefixes = some(snapshot.document(doc), "document").prefixes();
    for (i, name) in gone.iter().enumerate() {
        assert_eq!(prefixes.get(name), None, "{format:?} {gone:?}");
        let namespace = format!("http://example.org/new{i}#");
        assert_eq!(
            prefixes.get(&format!("new{i}")),
            Some(namespace.as_str()),
            "{format:?} {gone:?}"
        );
    }
    let after = text_of(&writer, doc);
    assert_eq!(after.matches("example.org/new").count(), gone.len());
    assert_text_is_model(&writer, doc, format);
    ok(writer.undo());
    assert_eq!(text_of(&writer, doc), text, "{format:?} {gone:?}");
    ok(writer.redo());
    assert_eq!(text_of(&writer, doc), after, "{format:?} {gone:?}");
    None
}

#[test]
fn a_prefix_gives_way_to_another_wherever_it_stands() {
    let mut wrong = Vec::new();
    for (format, text) in [
        (Format::Turtle, TURTLE),
        (Format::Manchester, MANCHESTER),
        (Format::Functional, FUNCTIONAL),
        (Format::RdfXml, RDF_XML),
    ] {
        // The first and the last declaration, and all but those of the vocabularies RDF/XML needs.
        for gone in [&[""][..], &["rdfs"], &["", "rdfs"]] {
            for text in [text.to_owned(), text.replace('\n', "\r\n")] {
                for first in [false, true] {
                    wrong.extend(replace_prefixes(format, &text, gone, first));
                }
            }
        }
    }
    // The only declaration, also as all there is before the end of the text.
    for text in [
        "@prefix a: <http://example.org/a#> .",
        "@prefix a: <http://example.org/a#> .\n",
        "\n@prefix a: <http://example.org/a#> . # why\n\n<http://example.org/o> a <http://www.w3.org/2002/07/owl#Ontology> .\n",
    ] {
        wrong.extend(replace_prefixes(Format::Turtle, text, &["a"], false));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `text` with its prefix `a`, declared last, replaced by `new0`, after the checks of [`replace_prefixes`].
fn with_a_replaced(text: &str) -> String {
    let problem = replace_prefixes(Format::Turtle, text, &["a"], false);
    assert_eq!(problem, None, "{text}");
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, text);
    apply(
        &mut writer,
        vec![
            Command::RemovePrefix {
                doc,
                prefix: "a".to_owned(),
            },
            Command::SetPrefix {
                doc,
                prefix: "new0".to_owned(),
                namespace: "http://example.org/new0#".to_owned(),
            },
        ],
    );
    text_of(&writer, doc)
}

#[test]
fn a_replaced_last_prefix_leaves_what_stands_beside_it() {
    const REST: &str = "<http://example.org/o> a <http://www.w3.org/2002/07/owl#Ontology> .\n";
    for (before, after) in [
        // The base before and behind it, by which nothing is resolved anew.
        (
            "@base <http://example.org/b/> .\n@prefix a: <http://example.org/a#> .\n\n",
            "@base <http://example.org/b/> .\n@prefix new0: <http://example.org/new0#> .\n\n",
        ),
        (
            "@prefix a: <http://example.org/a#> .\n@base <http://example.org/b/> .\n\n",
            "@prefix new0: <http://example.org/new0#> .\n@base <http://example.org/b/> .\n\n",
        ),
        // Several on a line, also with the base. A new one goes above those that stay.
        (
            "@prefix b: <http://example.org/b#> . @prefix a: <http://example.org/a#> . # two\n\n",
            "@prefix new0: <http://example.org/new0#> .\n@prefix b: <http://example.org/b#> . # two\n\n",
        ),
        (
            "@prefix a: <http://example.org/a#> . @base <http://example.org/b/> .\n",
            "@prefix new0: <http://example.org/new0#> . @base <http://example.org/b/> .\n",
        ),
        // Written as in SPARQL, in either case, which the new one keeps to.
        (
            "PREFIX b: <http://example.org/b#>\nPREFIX a: <http://example.org/a#>\n\n",
            "PREFIX new0: <http://example.org/new0#>\nPREFIX b: <http://example.org/b#>\n\n",
        ),
        (
            "BASE <http://example.org/b/>\nprefix a: <http://example.org/a#> # why\n\n",
            "BASE <http://example.org/b/>\nPREFIX new0: <http://example.org/new0#> # why\n\n",
        ),
        (
            "PREFIX b: <http://example.org/b#> PREFIX a: <http://example.org/a#> # two\n",
            "PREFIX new0: <http://example.org/new0#>\nPREFIX b: <http://example.org/b#> # two\n",
        ),
    ] {
        assert_eq!(
            with_a_replaced(&format!("{before}{REST}")),
            format!("{after}{REST}")
        );
        let crlf = |text: &str| text.replace('\n', "\r\n");
        assert_eq!(
            with_a_replaced(&crlf(&format!("{before}{REST}"))),
            crlf(&format!("{after}{REST}"))
        );
    }
}

/// RDF/XML as the OWL API writes it, with a comment inside a node element.
const RDF_XML: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns="http://example.org/"
     xml:base="http://example.org/"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
    <owl:Ontology rdf:about="http://example.org/o"/>

    <owl:ObjectProperty rdf:about="http://example.org/p"/>

    <owl:Class rdf:about="http://example.org/A"/>

    <!-- B is special. -->
    <owl:Class rdf:about="http://example.org/B">
        <rdfs:subClassOf rdf:resource="http://example.org/A"/><!-- keep me -->
        <rdfs:label>b</rdfs:label>
    </owl:Class>

    <owl:Class rdf:about="http://example.org/C"/>
</rdf:RDF>
"#;

const MANCHESTER: &str = "Prefix: : <http://example.org/>\n\
                          Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
                          \n\
                          Ontology: <http://example.org/o>\n\
                          \n\
                          ObjectProperty: :p\n\
                          \n\
                          Class: :A\n\
                          \n\
                          Class: :B\n\
                          \n    Annotations: \n        rdfs:label \"b\"\n    \n\
                          \x20   SubClassOf: \n        # first\n        :A,\n        :p some :A\n\
                          \n\
                          Class: :C\n";

#[test]
fn frame_keeps_unchanged_entries() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Manchester, MANCHESTER);
    let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "A"));
    apply(
        &mut writer,
        vec![Command::ReplaceComponent {
            id,
            component: sub_class_of("B", "C"),
        }],
    );
    let text = text_of(&writer, doc);
    assert_eq!(text, MANCHESTER.replace("        :A,\n", "        :C,\n"));
    assert_text_is_model(&writer, doc, Format::Manchester);

    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: sub_class_of("C", "A"),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.ends_with("Class: :C\n    \n    SubClassOf: \n        :A\n"),
        "{text:?}"
    );
    assert_text_is_model(&writer, doc, Format::Manchester);

    let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "C"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let text = text_of(&writer, doc);
    assert!(
        text.contains("SubClassOf: \n        # first\n        :p some :A\n"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Manchester);
}

#[test]
fn manchester_new_frame_and_removed_frame() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Manchester, MANCHESTER);
    apply(
        &mut writer,
        vec![
            Command::AddComponent {
                doc,
                component: declare_class("D"),
            },
            Command::AddComponent {
                doc,
                component: sub_class_of("D", "A"),
            },
        ],
    );
    let text = text_of(&writer, doc);
    assert!(text.contains("Class: :C\n\nClass: :D"), "{text}");
    assert_text_is_model(&writer, doc, Format::Manchester);
    let id = key_of(&writer.snapshot(), doc, &declare_class("A"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let text = text_of(&writer, doc);
    assert!(!text.contains("Class: :A\n"), "{text}");
    assert_text_is_model(&writer, doc, Format::Manchester);
    writer.undo().unwrap();
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), MANCHESTER);
}

#[test]
fn gci_in_manchester_is_rejected() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Manchester, MANCHESTER);
    let b = Build::new_arc();
    let gci: Arc<Comp> = Arc::new(
        Component::from(SubClassOf {
            sub: ClassExpression::ObjectIntersectionOf(vec![class("A"), class("B")]),
            sup: ClassExpression::Class(Class(b.iri(format!("{EX}C")))),
        })
        .into(),
    );
    let revision = writer.revision();
    let rejection = reject(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: gci,
        }],
    );
    let Rejection::Invalid(violations) = rejection else {
        panic!("{rejection:?}");
    };
    assert!(matches!(
        violations[0].kind,
        ViolationKind::NotWritable { doc: d, .. } if d == doc
    ));
    assert_eq!(writer.revision(), revision);
    assert_eq!(text_of(&writer, doc), MANCHESTER);
}

#[test]
fn frame_cannot_lose_its_declaration_alone() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Manchester, MANCHESTER);
    let id = key_of(&writer.snapshot(), doc, &declare_class("B"));
    let rejection = reject(&mut writer, vec![Command::RemoveComponent { id }]);
    assert!(
        format!("{rejection}").contains("declaration"),
        "{rejection}"
    );
    let declare: Arc<Comp> = Arc::new(
        Component::from(DeclareClass(Class(Build::new_arc().iri(format!("{EX}B"))))).into(),
    );
    assert_eq!(declare, declare_class("B"));
}

/// One random step for the property test; indexes are taken modulo the current choices.
#[derive(Clone, Debug)]
enum Op {
    Declare(usize),
    Sub(usize, usize),
    Remove(usize),
    Replace(usize, usize),
    Annotate(usize, usize),
    /// Sets the nth of [`PREFIXES`] to the mth of [`NAMESPACES`].
    SetPrefix(usize, usize),
    /// Removes the nth of [`PREFIXES`].
    RemovePrefix(usize),
    Undo,
    Redo,
}

/// Prefix names for the property test: a new one, the default prefix and ones the texts use.
const PREFIXES: [&str; 5] = ["zz", "", "ex", "owl", "rdfs"];

/// Namespaces for the property test: one the texts use for their entities, one of the vocabulary, one nobody uses.
const NAMESPACES: [&str; 3] = [
    EX,
    "http://www.w3.org/2002/07/owl#",
    "http://example.net/other#",
];

fn op() -> impl proptest::strategy::Strategy<Value = Op> {
    use proptest::prelude::*;
    prop_oneof![
        (0..6usize).prop_map(Op::Declare),
        (0..8usize, 0..8usize).prop_map(|(a, b)| Op::Sub(a, b)),
        (0..16usize).prop_map(Op::Remove),
        (0..16usize, 0..8usize).prop_map(|(a, b)| Op::Replace(a, b)),
        (0..16usize, 0..3usize).prop_map(|(a, b)| Op::Annotate(a, b)),
        (0..5usize, 0..3usize).prop_map(|(a, b)| Op::SetPrefix(a, b)),
        (0..5usize).prop_map(Op::RemovePrefix),
        Just(Op::Undo),
        Just(Op::Redo),
    ]
}

const NAMES: [&str; 6] = ["A", "B", "C", "D", "E", "F"];

/// Runs `ops` on a document read from `text`; after every step Horned-OWL reads the text as the model, and undoing
/// everything gives the text back byte for byte.
fn run_ops(format: Format, text: &str, ops: &[Op]) {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, format, text);
    for op in ops {
        let snapshot = writer.snapshot();
        let store = some(snapshot.document(doc), "document").store();
        let declared: Vec<&'static str> = NAMES
            .iter()
            .copied()
            .filter(|n| store.find(&declare_class(n)).is_some())
            .collect();
        // Axioms other than declarations and the header: removing a declaration would leave triples that Horned-OWL
        // reads differently (Turtle) or a frame without declaration (Manchester).
        let axioms: Vec<model::AxiomId> = store
            .iter()
            .filter(|(_, c)| {
                !matches!(
                    c.component,
                    Component::DeclareClass(_)
                        | Component::DeclareObjectProperty(_)
                        | Component::OntologyID(_)
                        | Component::DocIRI(_)
                )
            })
            .map(|(key, _)| model::AxiomId { doc, key })
            .collect();
        let pick = |list: &[&'static str], i: usize| list[i % list.len()];
        let commands = match op {
            Op::Declare(i) => vec![Command::AddComponent {
                doc,
                component: declare_class(NAMES[*i % NAMES.len()]),
            }],
            Op::Sub(a, b) if !declared.is_empty() => vec![Command::AddComponent {
                doc,
                component: sub_class_of(pick(&declared, *a), pick(&declared, *b)),
            }],
            Op::Remove(i) if !axioms.is_empty() => vec![Command::RemoveComponent {
                id: axioms[i % axioms.len()],
            }],
            Op::Replace(i, b) if !axioms.is_empty() && !declared.is_empty() => {
                let id = axioms[i % axioms.len()];
                match &some(store.get(id.key), "component").component {
                    Component::SubClassOf(axiom) => {
                        let ClassExpression::Class(sub) = &axiom.sub else {
                            continue;
                        };
                        let name = sub.0.as_ref().trim_start_matches(EX).to_owned();
                        vec![Command::ReplaceComponent {
                            id,
                            component: sub_class_of(&name, pick(&declared, *b)),
                        }]
                    }
                    _ => continue,
                }
            }
            Op::Annotate(i, n) if !axioms.is_empty() => {
                let texts: Vec<String> = (0..*n).map(|k| format!("note {k}")).collect();
                let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
                vec![Command::SetAxiomAnnotations {
                    id: axioms[i % axioms.len()],
                    annotations: annotations(&refs),
                }]
            }
            Op::SetPrefix(n, m) => vec![Command::SetPrefix {
                doc,
                prefix: PREFIXES[*n % PREFIXES.len()].to_owned(),
                namespace: NAMESPACES[*m % NAMESPACES.len()].to_owned(),
            }],
            Op::RemovePrefix(n) => vec![Command::RemovePrefix {
                doc,
                prefix: PREFIXES[*n % PREFIXES.len()].to_owned(),
            }],
            Op::Undo => {
                let _ = writer.undo();
                assert_text_is_model(&writer, doc, format);
                continue;
            }
            Op::Redo => {
                let _ = writer.redo();
                assert_text_is_model(&writer, doc, format);
                continue;
            }
            _ => continue,
        };
        let revision = writer.revision();
        let before = text_of(&writer, doc);
        if writer.apply(tx(&writer, commands)).is_err() {
            assert_eq!(writer.revision(), revision);
            assert_eq!(text_of(&writer, doc), before);
        }
        assert_text_is_model(&writer, doc, format);
    }
    while ok(writer.undo()).is_some() {}
    assert_eq!(text_of(&writer, doc), text);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]

    #[test]
    fn text_matches_model_after_commands_turtle(ops in proptest::collection::vec(op(), 1..12)) {
        run_ops(Format::Turtle, TURTLE, &ops);
    }

    #[test]
    fn text_matches_model_after_commands_manchester(ops in proptest::collection::vec(op(), 1..12)) {
        run_ops(Format::Manchester, MANCHESTER, &ops);
    }

    #[test]
    fn text_matches_model_after_commands_rdf_xml(ops in proptest::collection::vec(op(), 1..12)) {
        run_ops(Format::RdfXml, RDF_XML, &ops);
    }

    #[test]
    fn text_matches_model_after_commands_functional(ops in proptest::collection::vec(op(), 1..12)) {
        run_ops(Format::Functional, FUNCTIONAL, &ops);
    }
}

const FUNCTIONAL: &str = "Prefix(:=<http://example.org/>)\n\
                          Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
                          \n\
                          Ontology(<http://example.org/o>\n\
                          \n\
                          Declaration(ObjectProperty(:p))\n\
                          Declaration(Class(:A))\n\
                          Declaration(Class(:B))\n\
                          Declaration(Class(:C))\n\
                          \n\
                          # B is special.\n\
                          SubClassOf(:B :A) # keep me\n\
                          SubClassOf(:B\n    ObjectSomeValuesFrom(:p :A))\n\
                          AnnotationAssertion(rdfs:label :B \"b\")\n\
                          )\n";

#[test]
fn functional_replace_changes_only_its_block() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Functional, FUNCTIONAL);
    let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "A"));
    apply(
        &mut writer,
        vec![Command::ReplaceComponent {
            id,
            component: sub_class_of("B", "C"),
        }],
    );
    assert_eq!(
        text_of(&writer, doc),
        FUNCTIONAL.replace("SubClassOf(:B :A) #", "SubClassOf(:B :C) #")
    );
    assert_text_is_model(&writer, doc, Format::Functional);
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), FUNCTIONAL);
}

#[test]
fn functional_new_axiom_follows_its_kind_and_removed_axiom_takes_its_line() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Functional, FUNCTIONAL);
    apply(
        &mut writer,
        vec![
            Command::AddComponent {
                doc,
                component: declare_class("D"),
            },
            Command::AddComponent {
                doc,
                component: sub_class_of("D", "A"),
            },
        ],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains("Declaration(Class(:C))\nDeclaration(Class(:D))\n"),
        "{text}"
    );
    assert!(
        text.contains("ObjectSomeValuesFrom(:p :A))\nSubClassOf(:D :A)\nAnnotationAssertion"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Functional);
    let id = key_of(&writer.snapshot(), doc, &declare_class("A"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let text = text_of(&writer, doc);
    assert!(
        text.contains("Declaration(ObjectProperty(:p))\nDeclaration(Class(:B))\n"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Functional);
    writer.undo().unwrap();
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), FUNCTIONAL);
}

#[test]
fn header_changes_functional() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Functional, FUNCTIONAL);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: import("other"),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains("Ontology(<http://example.org/o>\nImport(:other)\n"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Functional);
    apply(
        &mut writer,
        vec![Command::SetVersionIri {
            doc,
            iri: Some(iri("o/1")),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains("Ontology(<http://example.org/o> <http://example.org/o/1>\n"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Functional);
    let id = key_of(&writer.snapshot(), doc, &import("other"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    assert!(!text_of(&writer, doc).contains("Import("));
    assert_text_is_model(&writer, doc, Format::Functional);
    writer.undo().unwrap();
    writer.undo().unwrap();
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), FUNCTIONAL);
}

#[test]
fn functional_import_replaced_in_one_change() {
    let text = FUNCTIONAL.replace(
        "Ontology(<http://example.org/o>\n",
        "Ontology(<http://example.org/o>\nImport(<http://example.org/first>)\n",
    );
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Functional, &text);
    let id = key_of(&writer.snapshot(), doc, &import("first"));
    apply(
        &mut writer,
        vec![
            Command::RemoveComponent { id },
            Command::AddComponent {
                doc,
                component: import("second"),
            },
        ],
    );
    let written = text_of(&writer, doc);
    assert!(
        written.contains("Ontology(<http://example.org/o>\nImport(:second)\n"),
        "{written}"
    );
    assert!(!written.contains("first"), "{written}");
    assert_text_is_model(&writer, doc, Format::Functional);
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), text);
}

#[test]
fn functional_axiom_changes_while_the_header_is_broken() {
    let text = FUNCTIONAL.replace(
        "Ontology(<http://example.org/o>\n",
        "Ontology(<http://example.org/o>\nImport(\n",
    );
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Functional, &text);
    let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "A"));
    apply(
        &mut writer,
        vec![Command::ReplaceComponent {
            id,
            component: sub_class_of("B", "C"),
        }],
    );
    assert_eq!(
        text_of(&writer, doc),
        text.replace("SubClassOf(:B :A) #", "SubClassOf(:B :C) #")
    );
}

#[test]
fn prefix_changes_functional() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Functional, FUNCTIONAL);
    apply(
        &mut writer,
        vec![Command::RemovePrefix {
            doc,
            prefix: String::new(),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(!text.contains("Prefix(:="), "{text}");
    assert!(
        text.contains("Declaration(Class(<http://example.org/B>))"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Functional);
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), FUNCTIONAL);
}

// The header and the prefix declarations are in the first segment; the other segments are parsed in a wrapper of
// their own, and no tree is kept but the one in use.
#[test]
fn functional_header_and_prefix_changes_in_small_segments() {
    syntax::set_segmenting(0, 1);
    let budget = syntax::set_tree_budget(0);
    header_changes_functional();
    functional_import_replaced_in_one_change();
    functional_axiom_changes_while_the_header_is_broken();
    prefix_changes_functional();
    syntax::set_tree_budget(budget);
}

/// `SubClassOf(:B :A)` annotated, next to the same axiom without annotation that the text has: both have the triple
/// `:B rdfs:subClassOf :A`, which the text holds once, and a reader takes it for the annotated axiom alone.
#[test]
fn axiom_with_and_without_annotations_is_rejected_in_rdf() {
    let mut annotated = (*sub_class_of("B", "A")).clone();
    annotated.ann = annotations(&["why"]);
    let annotated = Arc::new(annotated);
    for (format, text) in RDF_TEXTS {
        let reads_as = assert_reads_differently(format, text, &[Arc::clone(&annotated)]);
        assert_eq!(reads_as, [Arc::clone(&annotated)], "{format:?}");
    }
}

/// The components of `doc`.
fn components_of(writer: &Writer, doc: DocId) -> HashSet<Arc<Comp>> {
    match writer.snapshot().document(doc) {
        Some(document) => document
            .store()
            .iter()
            .map(|(_, c)| Arc::new(c.clone()))
            .collect(),
        None => panic!("no document {doc}"),
    }
}

/// Applies `commands` taking what RDF reads back where it differs.
fn apply_accepting(writer: &mut Writer, commands: Vec<Command>) -> commands::Applied {
    let tx = tx(writer, commands);
    match writer.apply_accepting(tx) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    }
}

/// Accepted, `EquivalentClasses(:A :B :C)` becomes the two equivalences its triples read as, in model and text alike;
/// undo brings back the text and the model before, redo the two equivalences.
#[test]
fn accepted_equivalence_of_three_classes_becomes_two_of_two() {
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        let before = components_of(&writer, doc);
        let applied = apply_accepting(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: equivalent(&["A", "B", "C"]),
            }],
        );
        let pairs = [equivalent(&["A", "B"]), equivalent(&["A", "C"])];
        let mut expected = before.clone();
        expected.extend(pairs.iter().cloned());
        assert_eq!(components_of(&writer, doc), expected, "{format:?}");
        assert_eq!(applied.created.len(), 2, "{format:?}");
        assert_text_is_model(&writer, doc, format);
        ok(writer.undo());
        assert_eq!(text_of(&writer, doc), text, "{format:?}");
        assert_eq!(components_of(&writer, doc), before, "{format:?}");
        ok(writer.redo());
        assert_eq!(components_of(&writer, doc), expected, "{format:?}");
        assert_text_is_model(&writer, doc, format);
    }
}

/// Accepted, an annotated axiom beside the same axiom without annotations is the annotated one alone, as RDF reads
/// their shared triple.
#[test]
fn accepted_axiom_beside_its_annotated_form_reads_back() {
    let mut annotated = (*sub_class_of("B", "A")).clone();
    annotated.ann = annotations(&["why"]);
    let annotated = Arc::new(annotated);
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        apply_accepting(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: Arc::clone(&annotated),
            }],
        );
        let comps = components_of(&writer, doc);
        assert!(comps.contains(&annotated), "{format:?}");
        assert!(!comps.contains(&sub_class_of("B", "A")), "{format:?}");
        assert_text_is_model(&writer, doc, format);
    }
}

fn import(target: &str) -> Arc<Comp> {
    Arc::new(Component::Import(horned_owl::model::Import(iri(target))).into())
}

#[test]
fn header_changes_turtle() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: import("other"),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains("<http://example.org/o> a owl:Ontology ;\n    owl:imports :other .\n"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Turtle);
    apply(
        &mut writer,
        vec![
            Command::SetOntologyIri {
                doc,
                iri: Some(iri("o2")),
            },
            Command::SetVersionIri {
                doc,
                iri: Some(iri("o2/1")),
            },
        ],
    );
    let text = text_of(&writer, doc);
    assert!(!text.contains("<http://example.org/o> "), "{text}");
    assert!(text.contains(":o2 a owl:Ontology"), "{text}");
    assert_text_is_model(&writer, doc, Format::Turtle);
    writer.undo().unwrap();
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), TURTLE);
}

#[test]
fn header_changes_manchester() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Manchester, MANCHESTER);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: import("other"),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains("Ontology: <http://example.org/o>\nImport: :other\n"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Manchester);
    apply(
        &mut writer,
        vec![Command::SetVersionIri {
            doc,
            iri: Some(iri("o/1")),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains("Ontology: <http://example.org/o> <http://example.org/o/1>"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Manchester);
    apply(
        &mut writer,
        vec![Command::SetOntologyIri {
            doc,
            iri: Some(iri("o2")),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(!text.contains("<http://example.org/o> "), "{text}");
    assert!(text.contains(" <http://example.org/o/1>\n"), "{text}");
    assert_text_is_model(&writer, doc, Format::Manchester);
    writer.undo().unwrap();
    writer.undo().unwrap();
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), MANCHESTER);
}

#[test]
fn prefix_changes_manchester() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Manchester, MANCHESTER);
    apply(
        &mut writer,
        vec![Command::RemovePrefix {
            doc,
            prefix: String::new(),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(!text.contains("Prefix: : "), "{text}");
    assert!(text.contains("Class: <http://example.org/B>"), "{text}");
    assert_text_is_model(&writer, doc, Format::Manchester);
    apply(
        &mut writer,
        vec![Command::SetPrefix {
            doc,
            prefix: "ex".to_owned(),
            namespace: EX.to_owned(),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(
        text.contains("Prefix: ex: <http://example.org/>\n"),
        "{text}"
    );
    assert_text_is_model(&writer, doc, Format::Manchester);
    writer.undo().unwrap();
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), MANCHESTER);
}

/// `value`, or a panic naming `what`.
fn some<T>(value: Option<T>, what: &str) -> T {
    match value {
        Some(value) => value,
        None => panic!("no {what}"),
    }
}

/// `value`, or a panic with the error.
fn ok<T, E: std::fmt::Display>(value: Result<T, E>) -> T {
    match value {
        Ok(value) => value,
        Err(err) => panic!("{err}"),
    }
}

#[test]
fn version_iri_alone_turtle() {
    // Only the version IRI changes (the header row of the ontology view).
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    apply(
        &mut writer,
        vec![Command::SetVersionIri {
            doc,
            iri: Some(iri("o/1")),
        }],
    );
    let text = text_of(&writer, doc);
    assert!(text.contains("owl:versionIRI"), "{text}");
    assert_text_is_model(&writer, doc, Format::Turtle);
    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), TURTLE);
}

/// `B SubClassOf p some <filler>`, annotated: its class expression is a blank node with a label of its own.
fn annotated_restriction(sub: &str, filler: &str) -> Arc<Comp> {
    let b = Build::new_arc();
    Arc::new(Comp {
        component: SubClassOf {
            sub: class(sub),
            sup: ClassExpression::ObjectSomeValuesFrom {
                ope: ObjectPropertyExpression::ObjectProperty(b.object_property(format!("{EX}p"))),
                bce: Box::new(class(filler)),
            },
        }
        .into(),
        ann: annotations(&["why"]),
    })
}

/// The blank node labels (`_:x`) written in `text`.
fn blank_labels(text: &str) -> Vec<String> {
    let mut labels: Vec<String> = text
        .match_indices("_:")
        .map(|(at, _)| {
            text[at..]
                .chars()
                .take_while(|c| !c.is_whitespace() && !matches!(c, ';' | ',' | '.' | ')' | ']'))
                .collect()
        })
        .collect();
    labels.sort();
    labels.dedup();
    labels
}

#[test]
fn new_blank_label_avoids_existing() {
    let base = TURTLE.replace(
        ":A a owl:Class .\n",
        ":A a owl:Class .\n\n:p a owl:ObjectProperty .\n",
    );
    // The labels the writer gives the blank nodes of new components.
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, &base);
    let restrictions = [
        annotated_restriction("B", "A"),
        annotated_restriction("C", "B"),
    ];
    let add = |doc| {
        restrictions
            .iter()
            .map(|r| Command::AddComponent {
                doc,
                component: r.clone(),
            })
            .collect::<Vec<_>>()
    };
    apply(&mut writer, add(doc));
    let labels = blank_labels(&text_of(&writer, doc));
    assert!(!labels.is_empty(), "{}", text_of(&writer, doc));
    // A document whose own restrictions already use these labels.
    let mut text = base.clone();
    for label in &labels {
        text.push_str(&format!(
            "\n:C rdfs:subClassOf {label} .\n{label} a owl:Restriction ;\n    owl:onProperty :p ;\n    owl:someValuesFrom :A .\n"
        ));
    }
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, &text);
    apply(&mut writer, add(doc));
    assert_text_is_model(&writer, doc, Format::Turtle);
    let ok_undo = writer.undo();
    assert!(matches!(ok_undo, Ok(Some(_))), "{ok_undo:?}");
    assert_eq!(text_of(&writer, doc), text);
}

/// `<sub> SubClassOf q some <filler>`, with the property `q` that the documents of these tests do not declare.
fn undeclared_restriction(sub: &str, filler: &str) -> Arc<Comp> {
    let b = Build::new_arc();
    Arc::new(
        Component::from(SubClassOf {
            sub: class(sub),
            sup: ClassExpression::ObjectSomeValuesFrom {
                ope: ObjectPropertyExpression::ObjectProperty(b.object_property(format!("{EX}q"))),
                bce: Box::new(class(filler)),
            },
        })
        .into(),
    )
}

fn declare_q() -> Arc<Comp> {
    let b = Build::new_arc();
    Arc::new(
        Component::DeclareObjectProperty(horned_owl::model::DeclareObjectProperty(
            b.object_property(format!("{EX}q")),
        ))
        .into(),
    )
}

#[test]
fn undeclared_property_is_rejected_without_writing() {
    for (format, text) in [
        (Format::Turtle, TURTLE),
        (Format::RdfXml, RDF_XML),
        (Format::Manchester, MANCHESTER),
    ] {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        let revision = writer.revision();
        let rejection = reject(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: undeclared_restriction("C", "A"),
            }],
        );
        match rejection {
            Rejection::Invalid(violations) => match &violations[..] {
                [violation] => match &violation.kind {
                    ViolationKind::MissingDeclarations {
                        doc: d, entities, ..
                    } => {
                        assert_eq!(*d, doc);
                        assert!(
                            entities
                                .iter()
                                .any(|(_, iri)| iri.as_ref() == format!("{EX}q")),
                            "{format}: {entities:?}"
                        );
                    }
                    other => panic!("{format}: {other}"),
                },
                other => panic!("{format}: {other:?}"),
            },
            other => panic!("{format}: {other}"),
        }
        assert_eq!(writer.revision(), revision, "{format}");
        assert_eq!(text_of(&writer, doc), text, "{format}");
    }
}

#[test]
fn declarations_in_the_same_transaction_are_one_undo_step() {
    for (format, text) in [
        (Format::Turtle, TURTLE),
        (Format::RdfXml, RDF_XML),
        (Format::Manchester, MANCHESTER),
    ] {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        apply(
            &mut writer,
            vec![
                Command::AddComponent {
                    doc,
                    component: undeclared_restriction("C", "A"),
                },
                Command::AddComponent {
                    doc,
                    component: declare_q(),
                },
            ],
        );
        assert_text_is_model(&writer, doc, format);
        assert!(ok(writer.undo()).is_some(), "{format}");
        assert_eq!(text_of(&writer, doc), text, "{format}");
        assert!(ok(writer.redo()).is_some(), "{format}");
        assert_text_is_model(&writer, doc, format);
    }
}

#[test]
fn a_declaration_in_an_import_is_enough() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    let imported = writer.add_document(
        "q.ofn".into(),
        Default::default(),
        parse(&format!(
            "Prefix(:=<{EX}>)\nOntology(<{EX}q>\nDeclaration(ObjectProperty(:q)))"
        )),
    );
    writer.set_import_closure(Arc::new(move |_, d| {
        if d == doc {
            vec![doc, imported]
        } else {
            vec![d]
        }
    }));
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: undeclared_restriction("C", "A"),
        }],
    );
    assert!(!text_of(&writer, doc).contains(":q a owl:ObjectProperty"));
}

const Q_ONTOLOGY: &str = "Prefix(:=<http://example.org/>)\nOntology(<http://example.org/q>)";

/// `doc` and the document `imported`, if `doc` has an import: as the state asked about says.
fn import_as_declared(writer: &mut Writer, doc: DocId, imported: DocId) {
    writer.set_import_closure(Arc::new(move |snapshot, d| {
        let imports = snapshot
            .document(d)
            .is_some_and(|d| d.store().by_kind(ComponentKind::Import).next().is_some());
        if d == doc && imports {
            vec![doc, imported]
        } else {
            vec![d]
        }
    }));
}

/// Horned-OWL reads the text of `doc` with the declarations of `imported` to the components of the model.
fn assert_reads_with_import(writer: &Writer, doc: DocId, imported: DocId) {
    let import = parse(&text_of(writer, imported));
    let read = ok(model::load(
        text_of(writer, doc).as_bytes(),
        &LoadOptions {
            format: Some(Format::Turtle),
            imports: &[&import],
            ..LoadOptions::default()
        },
    ));
    let set = |comps: Vec<Comp>| -> HashSet<Comp> {
        comps
            .into_iter()
            .filter(|c| c.kind() != ComponentKind::DocIRI)
            .collect()
    };
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    assert_eq!(
        set(read.components.iter().map(|c| (**c).clone()).collect()),
        set(store.iter().map(|(_, c)| c.clone()).collect())
    );
}

#[test]
fn a_new_imported_declaration_counts_in_the_same_transaction() {
    for reversed in [false, true] {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
        let imported = input::read_document(&mut writer, Format::Functional, Q_ONTOLOGY);
        writer.set_import_closure(Arc::new(move |_, d| {
            if d == doc {
                vec![doc, imported]
            } else {
                vec![d]
            }
        }));
        let mut commands = vec![
            Command::AddComponent {
                doc: imported,
                component: declare_q(),
            },
            Command::AddComponent {
                doc,
                component: undeclared_restriction("C", "A"),
            },
        ];
        if reversed {
            commands.reverse();
        }
        let applied = apply(&mut writer, commands);
        assert_eq!(applied.created.len(), 2);
        let texts = [doc, imported].map(|d| text_of(&writer, d));
        assert!(!texts[0].contains(":q a owl:ObjectProperty"));
        for _ in 0..2 {
            assert_reads_with_import(&writer, doc, imported);
            assert!(ok(writer.undo()).is_some());
            assert_eq!(text_of(&writer, doc), TURTLE);
            assert_eq!(text_of(&writer, imported), Q_ONTOLOGY);
            assert!(ok(writer.redo()).is_some());
            assert_eq!([doc, imported].map(|d| text_of(&writer, d)), texts);
        }
        // The last declaration goes only with its last use.
        let snapshot = writer.snapshot();
        let declaration = key_of(&snapshot, imported, &declare_q());
        let usage = key_of(&snapshot, doc, &undeclared_restriction("C", "A"));
        let undo = writer.undo_state();
        let rejection = reject(
            &mut writer,
            vec![Command::RemoveComponent { id: declaration }],
        );
        assert!(
            matches!(
                &rejection,
                Rejection::Invalid(v) if matches!(&v[0].kind, ViolationKind::DeclarationStillUsed { .. })
            ),
            "{rejection}"
        );
        assert_eq!([doc, imported].map(|d| text_of(&writer, d)), texts);
        assert_eq!(writer.undo_state(), undo);
        apply(
            &mut writer,
            vec![
                Command::RemoveComponent { id: declaration },
                Command::RemoveComponent { id: usage },
            ],
        );
        assert!(ok(writer.undo()).is_some());
        assert_eq!([doc, imported].map(|d| text_of(&writer, d)), texts);
    }
}

/// The import closure is that of the state the transaction makes: an import it adds counts, one it removes does not.
#[test]
fn an_import_counts_from_the_transaction_that_adds_it() {
    let import = || {
        Arc::new(Comp::from(model::annotation::import(
            "http://example.org/q",
        )))
    };
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, TURTLE);
    let imported = input::read_document(&mut writer, Format::Functional, Q_ONTOLOGY);
    import_as_declared(&mut writer, doc, imported);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: imported,
            component: declare_q(),
        }],
    );
    let add = |component| Command::AddComponent { doc, component };
    let missing = |rejection: &Rejection| {
        matches!(
            rejection,
            Rejection::Invalid(v) if matches!(&v[0].kind, ViolationKind::MissingDeclarations { .. })
        )
    };
    // Not reachable: nothing changes.
    let (revision, undo) = (writer.revision(), writer.undo_state());
    let rejection = reject(&mut writer, vec![add(undeclared_restriction("C", "A"))]);
    assert!(missing(&rejection), "{rejection}");
    assert_eq!(text_of(&writer, doc), TURTLE);
    assert_eq!((writer.revision(), writer.undo_state()), (revision, undo));

    apply(
        &mut writer,
        vec![add(undeclared_restriction("C", "A")), add(import())],
    );
    assert_reads_with_import(&writer, doc, imported);
    let with_import = text_of(&writer, doc);
    assert!(ok(writer.undo()).is_some());
    assert_eq!(text_of(&writer, doc), TURTLE);
    assert!(ok(writer.redo()).is_some());
    assert_eq!(text_of(&writer, doc), with_import);

    let id = key_of(&writer.snapshot(), doc, &import());
    let rejection = reject(
        &mut writer,
        vec![
            Command::RemoveComponent { id },
            add(undeclared_restriction("B", "A")),
        ],
    );
    assert!(missing(&rejection), "{rejection}");
    assert_eq!(text_of(&writer, doc), with_import);
}

#[test]
fn removing_a_declaration_still_in_use_is_rejected() {
    for (format, text) in [
        (Format::Turtle, TURTLE),
        (Format::RdfXml, RDF_XML),
        (Format::Manchester, MANCHESTER),
    ] {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        let declaration = {
            let b = Build::new_arc();
            Comp::from(Component::DeclareObjectProperty(
                horned_owl::model::DeclareObjectProperty(b.object_property(format!("{EX}p"))),
            ))
        };
        let restriction = {
            let b = Build::new_arc();
            Arc::new(Comp::from(Component::from(SubClassOf {
                sub: class("C"),
                sup: ClassExpression::ObjectSomeValuesFrom {
                    ope: ObjectPropertyExpression::ObjectProperty(
                        b.object_property(format!("{EX}p")),
                    ),
                    bce: Box::new(class("A")),
                },
            })))
        };
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: restriction,
            }],
        );
        let before = text_of(&writer, doc);
        let id = key_of(&writer.snapshot(), doc, &declaration);
        let rejection = reject(&mut writer, vec![Command::RemoveComponent { id }]);
        assert!(
            matches!(
                &rejection,
                Rejection::Invalid(v) if matches!(&v[0].kind, ViolationKind::DeclarationStillUsed { .. })
            ),
            "{format}: {rejection}"
        );
        assert_eq!(text_of(&writer, doc), before, "{format}");
    }
}

const N_TRIPLES: &str = "<http://example.org/o> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> \
                         <http://www.w3.org/2002/07/owl#Ontology> .\n\
                         <http://example.org/p> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> \
                         <http://www.w3.org/2002/07/owl#ObjectProperty> .\n\
                         <http://example.org/A> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> \
                         <http://www.w3.org/2002/07/owl#Class> .\n\
                         <http://example.org/B> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> \
                         <http://www.w3.org/2002/07/owl#Class> .\n\
                         <http://example.org/B> <http://www.w3.org/2000/01/rdf-schema#subClassOf> \
                         <http://example.org/A> .\n";

#[test]
fn n_triples_text_stays_n_triples() {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::NTriples, N_TRIPLES);
    // A new triple of a subject with a statement, nested blank nodes and an annotation.
    apply(
        &mut writer,
        vec![
            Command::AddComponent {
                doc,
                component: annotated_restriction("A", "B"),
            },
            Command::AddComponent {
                doc,
                component: sub_class_of("A", "B"),
            },
        ],
    );
    assert_text_is_model(&writer, doc, Format::NTriples);
    let text = text_of(&writer, doc);
    for line in text.lines() {
        assert!(
            (line.starts_with('<') || line.starts_with("_:")) && line.ends_with(" ."),
            "{line:?}\n{text}"
        );
        assert!(
            !line.contains(';') && !line.contains('[') && !line.contains(" a "),
            "{text}"
        );
    }
    let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "A"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    assert_text_is_model(&writer, doc, Format::NTriples);
    assert!(
        !text_of(&writer, doc)
            .contains("<http://example.org/B> <http://www.w3.org/2000/01/rdf-schema#subClassOf>")
    );
    // N-Triples has no prefixes.
    let rejection = reject(
        &mut writer,
        vec![Command::SetPrefix {
            doc,
            prefix: "ex".to_owned(),
            namespace: EX.to_owned(),
        }],
    );
    assert!(
        matches!(&rejection, Rejection::Invalid(v) if matches!(
            &v[0].kind,
            ViolationKind::NotWritable { reason: syntax::NotWritable::NoForm(_), .. }
        )),
        "{rejection}"
    );
    ok(writer.undo());
    ok(writer.undo());
    assert_eq!(text_of(&writer, doc), N_TRIPLES);
}

/// The Turtle and the RDF/XML text.
const RDF_TEXTS: [(Format, &str); 2] = [(Format::Turtle, TURTLE), (Format::RdfXml, RDF_XML)];

fn equivalent(names: &[&str]) -> Arc<Comp> {
    Arc::new(Component::from(EquivalentClasses(names.iter().map(|n| class(n)).collect())).into())
}

/// Asserts that adding `components` to a document of `format` with `text` is rejected because the text would read
/// as other components, and returns what it would read as; the text stays.
fn assert_reads_differently(
    format: Format,
    text: &str,
    components: &[Arc<Comp>],
) -> Vec<Arc<Comp>> {
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, format, text);
    let commands = components
        .iter()
        .map(|c| Command::AddComponent {
            doc,
            component: Arc::clone(c),
        })
        .collect();
    let rejection = reject(&mut writer, commands);
    assert_eq!(text_of(&writer, doc), text, "{format:?}");
    let Rejection::Invalid(violations) = &rejection else {
        panic!("{format:?}: {rejection}");
    };
    match &violations[0].kind {
        ViolationKind::NotWritable {
            reason: syntax::NotWritable::ReadsDifferently { reads_as, .. },
            ..
        } => reads_as.clone(),
        _ => panic!("{format:?}: {rejection}"),
    }
}

/// Two Turtle documents, and the commands that add an equivalence of three classes to each.
fn two_equivalences(writer: &mut Writer) -> (DocId, DocId, Vec<Command>) {
    let first = input::read_document(writer, Format::Turtle, TURTLE);
    let second = input::read_document(writer, Format::Turtle, TURTLE);
    let add = |doc| Command::AddComponent {
        doc,
        component: equivalent(&["A", "B", "C"]),
    };
    (first, second, vec![add(first), add(second)])
}

/// A rejection names every document whose text would read the change back as other components, not only the first.
#[test]
fn every_reading_back_of_a_transaction_is_named() {
    let mut writer = Writer::new();
    let (first, second, commands) = two_equivalences(&mut writer);
    let rejection = reject(&mut writer, commands);
    let docs: Vec<DocId> = rejection.read_backs().iter().map(|r| r.doc).collect();
    assert_eq!(docs, vec![first, second], "{rejection}");
    assert_eq!(text_of(&writer, first), TURTLE);
    assert_eq!(text_of(&writer, second), TURTLE);
}

/// Agreeing to less than a rejection named, or to another reading back, takes nothing: the transaction is rejected
/// again with all of them, and agreeing to all takes all.
#[test]
fn taking_what_was_shown_takes_nothing_else() {
    let mut writer = Writer::new();
    let (first, second, commands) = two_equivalences(&mut writer);
    let shown = reject(&mut writer, commands.clone()).read_backs();
    assert_eq!(shown.len(), 2);
    let mut other = shown[1].clone();
    other.reads_as.truncate(1);
    let agreements: [Vec<ReadBack>; 4] = [
        Vec::new(),
        shown[..1].to_vec(),
        shown[1..].to_vec(),
        vec![shown[0].clone(), other],
    ];
    for agreed in agreements {
        let partly =
            writer.apply_reading_back(tx(&writer, commands.clone()), &Accept::These(agreed));
        let Err(rejection) = partly else {
            panic!("taken beyond what was agreed to: {partly:?}");
        };
        assert_eq!(rejection.read_backs(), shown);
        assert_eq!(text_of(&writer, first), TURTLE);
        assert_eq!(text_of(&writer, second), TURTLE);
    }
    ok(writer.apply_reading_back(tx(&writer, commands), &Accept::These(shown)));
    for doc in [first, second] {
        let comps = components_of(&writer, doc);
        assert!(
            comps.contains(&equivalent(&["A", "B"])) && comps.contains(&equivalent(&["A", "C"])),
            "{}",
            text_of(&writer, doc)
        );
        assert_text_is_model(&writer, doc, Format::Turtle);
    }
}

/// Taking all takes what every document reads back.
#[test]
fn accepting_takes_every_reading_back() {
    let mut writer = Writer::new();
    let (first, second, commands) = two_equivalences(&mut writer);
    apply_accepting(&mut writer, commands);
    for doc in [first, second] {
        assert!(components_of(&writer, doc).contains(&equivalent(&["A", "C"])));
    }
}

/// `EquivalentClasses(:A :B :C)` has no RDF form of its own: its two triples read back as two equivalences of two.
/// The writer rejects it and names what the text would read as.
#[test]
fn equivalence_of_three_classes_is_rejected_in_rdf() {
    for (format, text) in RDF_TEXTS {
        let reads_as = assert_reads_differently(format, text, &[equivalent(&["A", "B", "C"])]);
        let pairs: HashSet<Arc<Comp>> = reads_as.into_iter().collect();
        assert_eq!(
            pairs,
            HashSet::from([equivalent(&["A", "B"]), equivalent(&["A", "C"])]),
            "{format:?}"
        );
    }
}

/// Two new equivalences of two that share no triple are written and read back.
#[test]
fn new_equivalences_of_two_read_back() {
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        apply(
            &mut writer,
            vec![
                Command::AddComponent {
                    doc,
                    component: equivalent(&["A", "B"]),
                },
                Command::AddComponent {
                    doc,
                    component: equivalent(&["A", "C"]),
                },
            ],
        );
        assert_text_is_model(&writer, doc, format);
    }
}

/// Annotating an axiom leaves no axiom without annotations beside it: the text reads back to the model.
#[test]
fn annotating_an_axiom_reads_back_in_rdf() {
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "A"));
        apply(
            &mut writer,
            vec![Command::SetAxiomAnnotations {
                id,
                annotations: annotations(&["why"]),
            }],
        );
        assert_text_is_model(&writer, doc, format);
    }
}

/// Replacing an axiom by an annotated one reads back to the model.
#[test]
fn replacing_an_axiom_by_an_annotated_one_reads_back_in_rdf() {
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        let id = key_of(&writer.snapshot(), doc, &sub_class_of("B", "A"));
        let mut annotated = (*sub_class_of("C", "A")).clone();
        annotated.ann = annotations(&["because"]);
        apply(
            &mut writer,
            vec![Command::ReplaceComponent {
                id,
                component: Arc::new(annotated),
            }],
        );
        assert_text_is_model(&writer, doc, format);
    }
}

/// A new axiom of a subject that has others shares no triple with them and is written.
#[test]
fn new_axiom_beside_others_of_its_subject_reads_back_in_rdf() {
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: sub_class_of("B", "C"),
            }],
        );
        assert_text_is_model(&writer, doc, format);
    }
}

/// An ontology annotation has the ontology IRI as subject without naming it: an annotation assertion on the ontology
/// IRI with the same annotation shares its triple, and the change is rejected.
#[test]
fn annotation_assertion_on_the_ontology_beside_its_ontology_annotation_is_rejected_in_rdf() {
    let header: Arc<Comp> =
        Arc::new(Component::from(horned_owl::model::OntologyAnnotation(comment("about"))).into());
    let on_ontology: Arc<Comp> = Arc::new(
        Component::from(horned_owl::model::AnnotationAssertion {
            subject: Build::new_arc().iri(format!("{EX}o")).into(),
            ann: comment("about"),
        })
        .into(),
    );
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        let property = Build::new_arc().annotation_property(format!("{EX}comment"));
        apply(
            &mut writer,
            vec![
                Command::AddComponent {
                    doc,
                    component: Arc::new(
                        Component::from(horned_owl::model::DeclareAnnotationProperty(property))
                            .into(),
                    ),
                },
                Command::AddComponent {
                    doc,
                    component: Arc::clone(&header),
                },
            ],
        );
        let with_header = text_of(&writer, doc);
        let reads_as = assert_reads_differently(format, &with_header, &[Arc::clone(&on_ontology)]);
        assert_eq!(reads_as.len(), 1, "{format:?}: {reads_as:?}");
    }
}

/// A reader names anonymous individuals anew; an annotation with an anonymous value is written all the same.
#[test]
fn annotation_with_an_anonymous_value_is_written_in_rdf() {
    let b = Build::new_arc();
    let comp: Arc<Comp> = Arc::new(
        Component::from(horned_owl::model::AnnotationAssertion {
            subject: b.iri(format!("{EX}A")).into(),
            ann: horned_owl::model::Annotation {
                ap: b.annotation_property("http://www.w3.org/2000/01/rdf-schema#seeAlso"),
                av: horned_owl::model::AnnotationValue::AnonymousIndividual(b.anon("x")),
                ann: model::Annotations::new(),
            },
        })
        .into(),
    );
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: Arc::clone(&comp),
            }],
        );
        assert!(text_of(&writer, doc).contains("seeAlso"), "{format:?}");
    }
}

fn anonymous(name: &str) -> horned_owl::model::Individual<model::ArcStr> {
    Build::new_arc().anon(name).into()
}

fn class_assertion(
    class_name: &str,
    individual: horned_owl::model::Individual<model::ArcStr>,
) -> Arc<Comp> {
    Arc::new(
        Component::from(horned_owl::model::ClassAssertion {
            ce: class(class_name),
            i: individual,
        })
        .into(),
    )
}

fn object_assertion(
    from: horned_owl::model::Individual<model::ArcStr>,
    to: horned_owl::model::Individual<model::ArcStr>,
) -> Arc<Comp> {
    Arc::new(
        Component::from(horned_owl::model::ObjectPropertyAssertion {
            ope: Build::new_arc().object_property(format!("{EX}p")).into(),
            from,
            to,
        })
        .into(),
    )
}

/// The anonymous individual of the class assertion of `class_name` in `doc`.
fn individual_of(
    writer: &Writer,
    doc: DocId,
    class_name: &str,
) -> horned_owl::model::Individual<model::ArcStr> {
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let found = store.iter().find_map(|(_, c)| match &c.component {
        Component::ClassAssertion(ca) if ca.ce == class(class_name) => Some(ca.i.clone()),
        _ => None,
    });
    some(found, "class assertion")
}

/// `text` with `turtle` at its end (Turtle) or `xml` before the end of the root element (RDF/XML).
fn with_statement(format: Format, text: &str, turtle: &str, xml: &str) -> String {
    match format {
        Format::RdfXml => text.replace("</rdf:RDF>", &format!("{xml}</rdf:RDF>")),
        _ => format!("{text}{turtle}"),
    }
}

/// Assertions about one anonymous individual are about one blank node: the text reads back to one individual, not
/// one per assertion.
#[test]
fn assertions_about_one_anonymous_individual_share_its_node() {
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        let x = anonymous("_:x");
        apply(
            &mut writer,
            vec![
                Command::AddComponent {
                    doc,
                    component: class_assertion("A", x.clone()),
                },
                Command::AddComponent {
                    doc,
                    component: class_assertion("B", x.clone()),
                },
                Command::AddComponent {
                    doc,
                    component: object_assertion(x, anonymous("_:y")),
                },
            ],
        );
        assert_text_is_model(&writer, doc, format);
    }
}

/// Removing one assertion about an anonymous individual leaves the others of it in the text.
#[test]
fn removing_one_assertion_keeps_the_others_of_its_individual() {
    for (format, text) in RDF_TEXTS {
        let text = with_statement(
            format,
            text,
            "\n_:x a :A , :B .\n",
            "    <rdf:Description rdf:nodeID=\"x\">\n        <rdf:type rdf:resource=\"http://example.org/A\"/>\n        <rdf:type rdf:resource=\"http://example.org/B\"/>\n    </rdf:Description>\n",
        );
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, &text);
        let x = individual_of(&writer, doc, "A");
        let id = key_of(&writer.snapshot(), doc, &class_assertion("A", x.clone()));
        apply(&mut writer, vec![Command::RemoveComponent { id }]);
        assert_text_is_model(&writer, doc, format);
        assert_eq!(individual_of(&writer, doc, "B"), x, "{format:?}");
    }
}

/// A new assertion about an anonymous individual that the text writes without label (`[ … ]`) is about the same
/// individual when read back: its statement is written anew with the label.
#[test]
fn new_assertion_about_an_inline_individual_reads_back() {
    for (format, text) in RDF_TEXTS {
        let text = with_statement(
            format,
            text,
            "\n:i :p [ a :A ] .\n",
            "    <rdf:Description rdf:about=\"http://example.org/i\">\n        <p><rdf:Description><rdf:type rdf:resource=\"http://example.org/A\"/></rdf:Description></p>\n    </rdf:Description>\n",
        );
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, &text);
        let x = individual_of(&writer, doc, "A");
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: class_assertion("B", x.clone()),
            }],
        );
        assert_text_is_model(&writer, doc, format);
        assert_eq!(individual_of(&writer, doc, "B"), x, "{format:?}");
    }
}

/// An assertion about an anonymous individual with and without annotations shares its triple, as one about an IRI
/// does: the writer rejects it.
#[test]
fn assertion_about_an_anonymous_individual_with_and_without_annotations_is_rejected_in_rdf() {
    for (format, text) in RDF_TEXTS {
        let text = with_statement(
            format,
            text,
            "\n_:x a :A .\n",
            "    <rdf:Description rdf:nodeID=\"x\">\n        <rdf:type rdf:resource=\"http://example.org/A\"/>\n    </rdf:Description>\n",
        );
        let mut annotated = (*class_assertion("A", anonymous("_:x"))).clone();
        annotated.ann = annotations(&["why"]);
        let annotated = Arc::new(annotated);
        let reads_as = assert_reads_differently(format, &text, &[Arc::clone(&annotated)]);
        assert_eq!(reads_as, [annotated], "{format:?}");
    }
}

/// The labels of the anonymous individuals of `doc`.
fn anonymous_labels_of(writer: &Writer, doc: DocId) -> HashSet<Arc<str>> {
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let comps: Vec<Arc<Comp>> = store.iter().map(|(_, c)| Arc::new(c.clone())).collect();
    model::rdf::anonymous_labels(&comps)
}

/// Reading the text with its labels gives exactly the components of the store: the model names each anonymous
/// individual as the text does.
fn assert_names_are_the_texts(writer: &Writer, doc: DocId, format: Format) {
    let text = text_of(writer, doc);
    let (parsed, _) = input::read_text(format, &text);
    let read: HashSet<Comp> = parsed
        .components
        .iter()
        .filter(|c| c.kind() != ComponentKind::DocIRI)
        .map(|c| (**c).clone())
        .collect();
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let model: HashSet<Comp> = store
        .iter()
        .filter(|(_, c)| c.kind() != ComponentKind::DocIRI)
        .map(|(_, c)| c.clone())
        .collect();
    assert_eq!(read, model, "text:\n{text}");
}

/// An anonymous individual whose label the format does not allow (`1x` as `rdf:nodeID`, `x.` in Turtle) gets one
/// that fits when it enters the document, the same for all its assertions.
#[test]
fn individual_with_a_label_its_format_does_not_allow_gets_one_that_fits() {
    for (format, text) in RDF_TEXTS {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, text);
        apply(
            &mut writer,
            vec![
                Command::AddComponent {
                    doc,
                    component: class_assertion("A", anonymous("_:1x")),
                },
                Command::AddComponent {
                    doc,
                    component: class_assertion("B", anonymous("_:1x")),
                },
                Command::AddComponent {
                    doc,
                    component: class_assertion("C", anonymous("_:x.")),
                },
                Command::AddComponent {
                    doc,
                    component: class_assertion("C", anonymous("_:\u{10000}y")),
                },
            ],
        );
        assert_text_is_model(&writer, doc, format);
        assert_names_are_the_texts(&writer, doc, format);
        let labels = anonymous_labels_of(&writer, doc);
        assert_eq!(labels.len(), 3, "{format:?}: {labels:?}");
        assert!(
            labels.iter().all(|l| model::rdf::label_fits(format, l)),
            "{format:?}: {labels:?}"
        );
        let after = text_of(&writer, doc);
        assert!(ok(writer.undo()).is_some());
        assert_eq!(text_of(&writer, doc), text, "{format:?}");
        assert!(ok(writer.redo()).is_some());
        assert_eq!(text_of(&writer, doc), after, "{format:?}");
        assert_names_are_the_texts(&writer, doc, format);
    }
}

/// An anonymous individual is one only within its document: moved into a document with an individual of the same
/// label, it stays another one there, its assertions moved together still about one.
#[test]
fn moved_individual_stays_apart_from_one_of_the_same_label() {
    for (format, text) in RDF_TEXTS {
        let text = with_statement(
            format,
            text,
            "\n_:x a :A , :B .\n",
            "    <rdf:Description rdf:nodeID=\"x\">\n        <rdf:type rdf:resource=\"http://example.org/A\"/>\n        <rdf:type rdf:resource=\"http://example.org/B\"/>\n    </rdf:Description>\n",
        );
        let mut writer = Writer::new();
        let from = input::read_document(&mut writer, format, &text);
        let to = input::read_document(&mut writer, format, &text);
        let x = individual_of(&writer, from, "A");
        let snapshot = writer.snapshot();
        let ids = vec![
            key_of(&snapshot, from, &class_assertion("A", x.clone())),
            key_of(&snapshot, from, &class_assertion("B", x)),
        ];
        apply(&mut writer, vec![Command::MoveComponents { ids, to }]);
        assert_text_is_model(&writer, to, format);
        assert_names_are_the_texts(&writer, to, format);
        assert_eq!(anonymous_labels_of(&writer, to).len(), 2, "{format:?}");
        assert!(ok(writer.undo()).is_some());
        assert_eq!(text_of(&writer, from), text, "{format:?}");
        assert_eq!(text_of(&writer, to), text, "{format:?}");
        assert_names_are_the_texts(&writer, from, format);
    }
}

/// Individuals of the same label from two documents, moved by one command, stay two in the target.
#[test]
fn individuals_moved_from_two_documents_stay_two() {
    for (format, text) in RDF_TEXTS {
        let with_x = with_statement(
            format,
            text,
            "\n_:x a :A .\n",
            "    <rdf:Description rdf:nodeID=\"x\">\n        <rdf:type rdf:resource=\"http://example.org/A\"/>\n    </rdf:Description>\n",
        );
        let mut writer = Writer::new();
        let first = input::read_document(&mut writer, format, &with_x);
        let second = input::read_document(&mut writer, format, &with_x);
        let to = input::read_document(&mut writer, format, text);
        let snapshot = writer.snapshot();
        let ids = [first, second]
            .into_iter()
            .map(|doc| {
                let x = individual_of(&writer, doc, "A");
                key_of(&snapshot, doc, &class_assertion("A", x))
            })
            .collect();
        apply(&mut writer, vec![Command::MoveComponents { ids, to }]);
        assert_text_is_model(&writer, to, format);
        assert_names_are_the_texts(&writer, to, format);
        assert_eq!(anonymous_labels_of(&writer, to).len(), 2, "{format:?}");
    }
}

/// A label the text uses for a blank node of structure is not taken by an anonymous individual added with it.
#[test]
fn added_individual_does_not_take_a_label_of_structure() {
    for (format, text) in RDF_TEXTS {
        let text = with_statement(
            format,
            text,
            "\n:C owl:equivalentClass _:r .\n_:r a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :A .\n",
            "    <owl:Class rdf:about=\"http://example.org/C\">\n        <owl:equivalentClass rdf:nodeID=\"r\"/>\n    </owl:Class>\n    <owl:Restriction rdf:nodeID=\"r\">\n        <owl:onProperty rdf:resource=\"http://example.org/p\"/>\n        <owl:someValuesFrom rdf:resource=\"http://example.org/A\"/>\n    </owl:Restriction>\n",
        );
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, &text);
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: class_assertion("B", anonymous("_:r")),
            }],
        );
        assert_text_is_model(&writer, doc, format);
        assert_names_are_the_texts(&writer, doc, format);
        let labels = anonymous_labels_of(&writer, doc);
        assert!(!labels.contains("r"), "{format:?}: {labels:?}");
        // The same label in a later change names the same individual.
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: class_assertion("C", anonymous("_:r")),
            }],
        );
        assert_names_are_the_texts(&writer, doc, format);
        assert_eq!(anonymous_labels_of(&writer, doc), labels, "{format:?}");
    }
}

/// Input in one statement keeps the names of the anonymous individuals of the others, so their components stay.
#[test]
fn editing_one_statement_keeps_the_names_in_others() {
    let text = format!("{TURTLE}\n:i :p [ a :A ] .\n");
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, &text);
    let x = individual_of(&writer, doc, "A");
    common::input::input(
        &mut writer,
        doc,
        common::input::replacing(
            &text,
            ":C a owl:Class .",
            ":C a owl:Class .\n\n:D a owl:Class .",
        ),
    );
    assert_eq!(individual_of(&writer, doc, "A"), x);
    common::input::assert_model_follows_text(&writer, doc);
}

/// The labels of the anonymous individuals of `doc`, sorted.
fn individual_labels(writer: &Writer, doc: DocId) -> Vec<String> {
    let mut labels: Vec<String> = anonymous_labels_of(writer, doc)
        .iter()
        .map(|l| l.to_string())
        .collect();
    labels.sort();
    labels
}

/// The model names its anonymous individuals as a fresh reading of the text does, and follows the text.
fn assert_read_afresh(writer: &Writer, doc: DocId, format: Format) {
    assert_names_are_the_texts(writer, doc, format);
    assert_text_is_model(writer, doc, format);
}

/// A statement typed again after or before itself states what it states once more, as in RDF: the model holds both,
/// the later one numbered; deleting one, undo and redo keep the names those of a fresh reading of the text.
#[test]
fn copy_of_a_statement_keeps_both_in_the_model() {
    let statement = ":i :p [ a :A ] .\n";
    let text = format!("{TURTLE}\n{statement}");
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, &text);
    let one = individual_labels(&writer, doc);
    assert_eq!(one.len(), 1);
    let p = &one[0];
    let two = [p.clone(), format!("{p}-2")];
    let end = text.len();
    let at_end = syntax::TextEdit {
        range: end..end,
        text: statement.to_owned(),
    };
    common::input::input(&mut writer, doc, at_end);
    assert_eq!(individual_labels(&writer, doc), two);
    common::input::assert_model_follows_text(&writer, doc);
    assert_read_afresh(&writer, doc, Format::Turtle);
    // The original goes: the copy takes its label.
    common::input::type_over(&mut writer, doc, &format!("\n{statement}"), "\n");
    assert_eq!(individual_labels(&writer, doc), one);
    common::input::assert_model_follows_text(&writer, doc);
    assert_read_afresh(&writer, doc, Format::Turtle);
    writer.undo().unwrap();
    assert_eq!(individual_labels(&writer, doc), two);
    assert_read_afresh(&writer, doc, Format::Turtle);
    writer.redo().unwrap();
    assert_eq!(individual_labels(&writer, doc), one);
    assert_read_afresh(&writer, doc, Format::Turtle);
    // A copy before the statement takes the label; the statement after it is numbered.
    common::input::type_over(
        &mut writer,
        doc,
        ":C a owl:Class .\n",
        &format!(":C a owl:Class .\n{statement}"),
    );
    assert_eq!(individual_labels(&writer, doc), two);
    common::input::assert_model_follows_text(&writer, doc);
    assert_read_afresh(&writer, doc, Format::Turtle);
}

/// Equal node elements read as two anonymous individuals; removing the first one's assertions leaves the other,
/// named as a fresh reading of the text names it, also after undo and redo.
#[test]
fn copy_of_a_node_element_keeps_both_in_the_model() {
    let element = "    <rdf:Description rdf:about=\"http://example.org/i\">\n        <p><rdf:Description><rdf:type rdf:resource=\"http://example.org/A\"/></rdf:Description></p>\n    </rdf:Description>\n";
    let text = RDF_XML.replace("</rdf:RDF>", &format!("{element}{element}</rdf:RDF>"));
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::RdfXml, &text);
    let two = individual_labels(&writer, doc);
    assert_eq!(two.len(), 2, "{two:?}");
    assert_eq!(two[1], format!("{}-2", two[0]));
    assert_read_afresh(&writer, doc, Format::RdfXml);
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let first: Vec<Command> = store
        .by_anonymous(&two[0])
        .map(|key| Command::RemoveComponent {
            id: model::AxiomId { doc, key },
        })
        .collect();
    assert!(!first.is_empty());
    apply(&mut writer, first);
    assert_eq!(individual_labels(&writer, doc).len(), 1);
    assert_read_afresh(&writer, doc, Format::RdfXml);
    writer.undo().unwrap();
    assert_eq!(individual_labels(&writer, doc), two);
    assert_read_afresh(&writer, doc, Format::RdfXml);
    writer.redo().unwrap();
    assert_read_afresh(&writer, doc, Format::RdfXml);
}

/// Removing one assertion about an anonymous individual that the text writes without label changes its statement,
/// from which its name comes: the others of it are written under its label and keep their names.
#[test]
fn removing_an_assertion_of_an_inline_individual_keeps_its_name() {
    for (format, text) in RDF_TEXTS {
        let text = with_statement(
            format,
            text,
            "\n:i :p [ a :A , :B ] .\n",
            "    <rdf:Description rdf:about=\"http://example.org/i\">\n        <p><rdf:Description><rdf:type rdf:resource=\"http://example.org/A\"/><rdf:type rdf:resource=\"http://example.org/B\"/></rdf:Description></p>\n    </rdf:Description>\n",
        );
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, &text);
        let x = individual_of(&writer, doc, "A");
        let id = key_of(&writer.snapshot(), doc, &class_assertion("A", x.clone()));
        apply(&mut writer, vec![Command::RemoveComponent { id }]);
        assert_eq!(individual_of(&writer, doc, "B"), x, "{format:?}");
        assert_read_afresh(&writer, doc, format);
    }
}

/// After each input the labels of the blank nodes without label are those of a fresh reading of the text: a copy
/// typed before a statement, the statement deleted, a label of the text typed that equals a proposal, and taken
/// away again.
#[test]
fn labels_after_input_match_a_fresh_reading() {
    let statement = ":i :p [ a :A ] .\n";
    let text = format!("{TURTLE}\n{statement}");
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Turtle, &text);
    let p = individual_labels(&writer, doc).remove(0);
    let check = |writer: &Writer, expected: &[String]| {
        assert_eq!(individual_labels(writer, doc), expected);
        common::input::assert_model_follows_text(writer, doc);
        assert_read_afresh(writer, doc, Format::Turtle);
    };
    common::input::type_over(
        &mut writer,
        doc,
        ":C a owl:Class .\n",
        &format!(":C a owl:Class .\n{statement}"),
    );
    check(&writer, &[p.clone(), format!("{p}-2")]);
    let now = text_of(&writer, doc);
    let last = now.rfind(statement).unwrap_or_else(|| panic!("{now}"));
    common::input::input(
        &mut writer,
        doc,
        syntax::TextEdit {
            range: last..last + statement.len(),
            text: String::new(),
        },
    );
    check(&writer, std::slice::from_ref(&p));
    let labelled = format!("_:{p} a :B .\n");
    let end = text_of(&writer, doc).len();
    common::input::input(
        &mut writer,
        doc,
        syntax::TextEdit {
            range: end..end,
            text: labelled.clone(),
        },
    );
    check(&writer, &[p.clone(), format!("{p}-2")]);
    common::input::type_over(&mut writer, doc, &labelled, "");
    check(&writer, std::slice::from_ref(&p));
}

#[test]
fn an_axiom_written_twice_goes_and_changes_as_a_whole() {
    let once = "SubClassOf(:B :A) # keep me\n";
    let part = "Import(<http://example.org/lib>)\n";
    for (text, comp) in [
        (
            FUNCTIONAL.replace(
                once,
                &format!("{once}SubClassOf(:C :A)\nSubClassOf( :B  :A )\n"),
            ),
            sub_class_of("B", "A"),
        ),
        (
            FUNCTIONAL.replace(
                "Ontology(<http://example.org/o>\n",
                &format!("Ontology(<http://example.org/o>\n{part}{part}"),
            ),
            import("lib"),
        ),
    ] {
        for replace in [false, true] {
            let mut writer = Writer::new();
            let doc = input::read_document(&mut writer, Format::Functional, &text);
            let id = key_of(&writer.snapshot(), doc, &comp);
            let component = match comp.kind() {
                ComponentKind::Import => import("other"),
                _ => sub_class_of("B", "C"),
            };
            apply(
                &mut writer,
                vec![if replace {
                    Command::ReplaceComponent { id, component }
                } else {
                    Command::RemoveComponent { id }
                }],
            );
            assert_text_is_model(&writer, doc, Format::Functional);
            writer.undo().unwrap();
            assert_eq!(text_of(&writer, doc), text);
        }
    }
}

#[test]
fn a_new_declaration_does_not_change_how_other_frames_read() {
    let declare = |name: &str| {
        let b = Build::new_arc();
        Arc::new(Comp::from(Component::DeclareDataProperty(
            horned_owl::model::DeclareDataProperty(b.data_property(format!("{EX}{name}"))),
        )))
    };
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Manchester, MANCHESTER);
    // `:p some :A` would read as a restriction of the data property.
    let rejection = reject(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare("p"),
        }],
    );
    assert!(
        rejection
            .to_string()
            .contains("`:p` is used as an object property in the frame in line 10"),
        "{rejection}"
    );
    assert_eq!(text_of(&writer, doc), MANCHESTER);
    // Nothing uses the other name.
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare("q"),
        }],
    );
    assert_text_is_model(&writer, doc, Format::Manchester);
    // A name found in a frame that reads the same does not matter, in whatever order the reads give its axioms.
    let text = MANCHESTER.replace(
        "Class: :B\n",
        "Class: :B\n\n    Annotations: rdfs:comment \"quite\", rdfs:comment \"one\", rdfs:comment \"two\"\n",
    );
    assert_ne!(text, MANCHESTER);
    for _ in 0..8 {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, Format::Manchester, &text);
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc,
                component: declare("q"),
            }],
        );
        assert_text_is_model(&writer, doc, Format::Manchester);
    }
}

/// Refusing a declaration that would come or go says which entity stands in the way, as what, and where.
#[test]
fn a_refused_declaration_names_the_entity_and_its_use() {
    let b = Build::new_arc();
    let data = |name: &str| {
        Arc::new(Comp::from(Component::DeclareDataProperty(
            horned_owl::model::DeclareDataProperty(b.data_property(format!("{EX}{name}"))),
        )))
    };
    let datatype = |name: &str| {
        Arc::new(Comp::from(Component::DeclareDatatype(
            horned_owl::model::DeclareDatatype(b.datatype(format!("{EX}{name}"))),
        )))
    };
    let some_t = |rest: &str| {
        let text = MANCHESTER.replace(":p some :A", ":q some :T");
        format!("{text}{rest}")
    };
    // An import declares `:p` and `:T` too: what a removal takes is not missing, but the text alone reads differently.
    let imported = "Prefix: : <http://example.org/>\nOntology: <http://example.org/i>\n\n\
                    DataProperty: :p\n\nDatatype: :T\n";
    let refused = |text: &str, added: &[Arc<Comp>], removed: &[Arc<Comp>]| {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, Format::Manchester, text);
        input::read_document(&mut writer, Format::Manchester, imported);
        writer.set_import_closure(Arc::new(|snapshot, _| {
            snapshot.documents().map(|d| d.id()).collect()
        }));
        let snapshot = writer.snapshot();
        let added = added.iter().map(|component| Command::AddComponent {
            doc,
            component: Arc::clone(component),
        });
        let removed = removed.iter().map(|component| Command::RemoveComponent {
            id: key_of(&snapshot, doc, component),
        });
        let commands = added.chain(removed).collect();
        let rejection = reject(&mut writer, commands).to_string();
        assert_eq!(text_of(&writer, doc), text);
        rejection
    };
    let frame = "in the frame in line 10";
    for (rejection, named) in [
        (
            refused(
                &MANCHESTER.replace("ObjectProperty: :p", "DataProperty: :p"),
                &[],
                &[data("p")],
            ),
            "`:p` is used as a data property",
        ),
        (
            refused(&some_t(""), &[datatype("T")], &[]),
            "`:T` is used as a class",
        ),
        (
            refused(&some_t("\nDatatype: :T\n"), &[], &[datatype("T")]),
            "`:T` is used as a datatype",
        ),
        // Of two new declarations, the one in the way; the name of the other occurs in the frame too.
        (
            refused(
                &MANCHESTER.replace("\"b\"", "\"o\""),
                &[data("o"), data("p")],
                &[],
            ),
            "`:p` is used as an object property",
        ),
    ] {
        assert!(
            rejection.contains(&format!("{named} {frame}")),
            "{rejection}"
        );
    }
}

#[test]
fn the_last_blocks_go_together() {
    let turtle = |eol: &str| TURTLE.replace("# B is special.\n", "").replace('\n', eol);
    let manchester = |eol: &str| {
        MANCHESTER
            .replace("Class: :B\n\n    Annotations", "Class: :B\n    Annotations")
            .replace('\n', eol)
    };
    for (format, text) in [
        (Format::Turtle, turtle("\n")),
        (Format::Turtle, turtle("\r\n")),
        (Format::Manchester, manchester("\n")),
        (Format::Manchester, manchester("\r\n")),
    ] {
        let mut writer = Writer::new();
        let doc = input::read_document(&mut writer, format, &text);
        let snapshot = writer.snapshot();
        let store = some(snapshot.document(doc), "document").store();
        // All of B and C.
        let gone: Vec<Command> = store
            .iter()
            .filter(|(_, c)| {
                [declare_class("B"), declare_class("C")]
                    .iter()
                    .any(|d| **d == **c)
                    || matches!(&c.component, Component::SubClassOf(s) if s.sub == class("B"))
                    || c.kind() == ComponentKind::AnnotationAssertion
            })
            .map(|(key, _)| Command::RemoveComponent {
                id: model::AxiomId { doc, key },
            })
            .collect();
        assert!(gone.len() >= 4, "{gone:?}");
        apply(&mut writer, gone);
        let left = text_of(&writer, doc);
        assert!(
            !left.contains(":B") && !left.contains("\n:C"),
            "{format}: {left}"
        );
        assert_text_is_model(&writer, doc, format);
        writer.undo().unwrap();
        assert_eq!(text_of(&writer, doc), text, "{format}");
    }
}

/// The comments of `text` after `#`, in order.
fn hash_comments(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| {
            line.split_once(" # ")
                .map(|(_, comment)| comment.trim_end())
        })
        .collect()
}

/// Comments between the entries of a statement or a frame stay, each once and in order, whichever entries go and
/// whether a new one comes. In Turtle one may move: the comment beside the entry that is the last one now stays beside
/// it, after the full stop.
#[test]
fn comments_between_entries_stay() {
    let label = |value: &str| {
        let b = Build::new_arc();
        Arc::new(Comp::from(Component::from(
            horned_owl::model::AnnotationAssertion {
                subject: b.iri(format!("{EX}D")).into(),
                ann: horned_owl::model::Annotation {
                    ap: b.annotation_property("http://www.w3.org/2000/01/rdf-schema#label"),
                    av: horned_owl::model::Literal::Simple {
                        literal: value.to_owned(),
                    }
                    .into(),
                    ann: model::Annotations::new(),
                },
            },
        )))
    };
    let turtle = format!(
        "{TURTLE}\n:D a owl:Class ; # one\n    # two\n    rdfs:subClassOf :A , # three\n        :B , # four\n        # five\n        :C ; # six\n    rdfs:label # seven\n        \"d\" .\n"
    );
    let manchester = format!(
        "Prefix: : <{EX}>\nPrefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\nOntology: <{EX}o>\n\nClass: :A\n\nClass: :B\n\nClass: :C\n\nClass: :D\n    # two\n    Annotations: \n        rdfs:label \"d\" # three\n    SubClassOf: \n        :A, # four\n        # five\n        :B,\n        :C\n"
    );
    for (format, text) in [(Format::Turtle, turtle), (Format::Manchester, manchester)] {
        let expected = hash_comments(&text);
        let old = [
            sub_class_of("D", "A"),
            sub_class_of("D", "B"),
            sub_class_of("D", "C"),
            label("d"),
        ];
        for removed in 0..16u32 {
            for added in [
                None,
                Some(label("new")),
                Some(Arc::new(Comp::from(Component::from(EquivalentClasses(
                    vec![class("D"), class("B")],
                ))))),
            ] {
                let mut writer = Writer::new();
                let doc = input::read_document(&mut writer, format, &text);
                let snapshot = writer.snapshot();
                let commands: Vec<Command> = old
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| removed & (1 << i) != 0)
                    .map(|(_, comp)| Command::RemoveComponent {
                        id: key_of(&snapshot, doc, comp),
                    })
                    .chain(added.map(|component| Command::AddComponent { doc, component }))
                    .collect();
                if commands.is_empty() {
                    continue;
                }
                apply(&mut writer, commands);
                assert_text_is_model(&writer, doc, format);
                let new = text_of(&writer, doc);
                let found = hash_comments(&new);
                let without = |comments: &[&str], moved: &str| -> Vec<String> {
                    let rest = comments.iter().filter(|comment| **comment != moved);
                    rest.map(ToString::to_string).collect()
                };
                assert_eq!(found.len(), expected.len(), "{removed:b}\n{new}");
                let one_moved = format == Format::Turtle
                    && expected.iter().any(|moved| {
                        found.contains(moved) && without(&found, moved) == without(&expected, moved)
                    });
                assert!(found == expected || one_moved, "{removed:b}\n{new}");
                ok(writer.undo());
                assert_eq!(text_of(&writer, doc), text);
                ok(writer.redo());
                assert_eq!(text_of(&writer, doc), new);
            }
        }
    }
}

/// A comment before an IRI of a Manchester header stays when the IRI goes, on its own line.
#[test]
fn a_comment_in_the_head_of_a_header_stays_when_an_iri_goes() {
    let rest = "\n\nClass: :A\n";
    let annotations = "\n# note\nAnnotations: rdfs:label \"o\"\n\nClass: :A\n";
    for eol in ["\n", "\r\n"] {
        for (head, version, both) in [
            (
                "Ontology: <http://e/o>\n# As of 2024\n<http://e/o/1>",
                "Ontology: <http://e/o>\n# As of 2024",
                "Ontology:\n# As of 2024",
            ),
            (
                "Ontology: # first\n  <http://e/o> # second\n  <http://e/o/1>",
                "Ontology: # first\n  <http://e/o> # second",
                "Ontology: # first\n # second",
            ),
        ] {
            for tail in [
                rest,
                " Annotations: rdfs:label \"o\"\n\nClass: :A\n",
                annotations,
            ] {
                for (gone, kept) in [(1, version), (2, both)] {
                    let prefixes = format!(
                        "Prefix: : <{EX}>\nPrefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\n"
                    );
                    let text = format!("{prefixes}{head}{tail}").replace('\n', eol);
                    let mut writer = Writer::new();
                    let doc = input::read_document(&mut writer, Format::Manchester, &text);
                    let commands = [
                        Command::SetVersionIri { doc, iri: None },
                        Command::SetOntologyIri { doc, iri: None },
                    ];
                    apply(&mut writer, commands.into_iter().take(gone).collect());
                    let new = text_of(&writer, doc);
                    let comments = |text: &str| -> Vec<String> {
                        text.lines()
                            .filter_map(|line| line.split_once("# "))
                            .map(|(_, comment)| comment.trim_end().to_owned())
                            .collect()
                    };
                    assert_eq!(comments(&new), comments(&text), "{gone}\n{new}");
                    assert!(!new.contains("<http://e/o/1>"), "{new}");
                    if tail == rest {
                        let expected = format!("{prefixes}{kept}{tail}").replace('\n', eol);
                        assert_eq!(new, expected);
                    }
                    // Without any IRI the text has no ontology ID to read, the model an empty one.
                    if gone == 1 {
                        assert_text_is_model(&writer, doc, Format::Manchester);
                    }
                    ok(writer.undo());
                    assert_eq!(text_of(&writer, doc), text);
                }
            }
        }
    }
}

/// A new import goes before the annotations of a Manchester header and leaves the comment above them alone.
#[test]
fn a_new_import_keeps_the_comment_above_the_annotations() {
    let text = format!(
        "Prefix: : <{EX}>\nPrefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\nOntology: <{EX}o>\n# note\nAnnotations: rdfs:label \"o\"\n\nClass: :A\n"
    );
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, Format::Manchester, &text);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: Arc::new(Comp::from(model::annotation::import(
                "http://example.org/q",
            ))),
        }],
    );
    assert_text_is_model(&writer, doc, Format::Manchester);
    assert_eq!(
        text_of(&writer, doc),
        text.replace("# note", "Import: :q\n# note")
    );
}
