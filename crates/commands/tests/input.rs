//! Input in the source view becomes model changes: ids kept, broken blocks stale, undo and coalescing.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use commands::{
    Coalesce, Command, ConflictCause, Rejection, Touch, Transaction, Violation, ViolationKind,
    Writer, plan_input,
};
use model::{AxiomId, AxiomKey, Comp, DocId, Format};
use syntax::{NotWritable, TextEdit};

mod common;

use common::input::*;
use common::*;

const TURTLE: &str = "@prefix : <http://example.org/> .\n\
                      @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                      @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                      \n\
                      <http://example.org/o> a owl:Ontology .\n\
                      \n\
                      :A a owl:Class .\n\
                      \n\
                      # B is special.\n\
                      :B a owl:Class ;\n    rdfs:subClassOf :A ;  # keep me\n    rdfs:label \"b\" .\n\
                      \n\
                      :C a owl:Class .\n";

const MANCHESTER: &str = "Prefix: : <http://example.org/>\n\
                          Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
                          \n\
                          Ontology: <http://example.org/o>\n\
                          \n\
                          Class: :A\n\
                          \n\
                          # B is special.\n\
                          Class: :B\n    SubClassOf:\n        :A\n    Annotations:\n        rdfs:label \"b\"\n\
                          \n\
                          Class: :C\n";

/// Both formats with their text.
const BOTH: [(Format, &str); 2] = [(Format::Turtle, TURTLE), (Format::Manchester, MANCHESTER)];

/// The key of `comp` in `doc`.
fn find_key(writer: &Writer, doc: DocId, comp: &Comp) -> Option<AxiomKey> {
    writer.snapshot().document(doc)?.store().find(comp)
}

fn id_of(writer: &Writer, doc: DocId, comp: &Comp) -> AxiomId {
    match find_key(writer, doc, comp) {
        Some(key) => AxiomId { doc, key },
        None => panic!("{comp:?} not in the model\n{}", text_of(writer, doc)),
    }
}

/// `B SubClassOf A` in the text of `format`, as written there.
fn b_sub_a(format: Format) -> &'static str {
    match format {
        Format::Turtle => "rdfs:subClassOf :A",
        _ => "SubClassOf:\n        :A",
    }
}

fn b_sub(format: Format, sup: &str) -> String {
    match format {
        Format::Turtle => format!("rdfs:subClassOf :{sup}"),
        _ => format!("SubClassOf:\n        :{sup}"),
    }
}

/// Breaks the block of B: Turtle loses its final dot, Manchester gets an unbalanced parenthesis. (A dangling
/// `and` would not do in Manchester: tree-sitter and Horned-OWL read the next keyword `Annotations` as a class
/// name, and only the colon after it is an error, outside the frame.)
fn break_b(writer: &mut Writer, doc: DocId, format: Format) -> commands::Applied {
    match format {
        Format::Turtle => type_over(writer, doc, "\"b\" .", "\"b\""),
        _ => type_over(writer, doc, "        :A\n", "        (:A\n"),
    }
}

#[test]
fn edit_in_block_replaces_component_keeps_id() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let old = id_of(&writer, doc, &sub_class_of("B", "A"));
        let applied = type_over(&mut writer, doc, b_sub_a(format), &b_sub(format, "C"));
        assert_eq!(
            id_of(&writer, doc, &sub_class_of("B", "C")),
            old,
            "{format}"
        );
        assert!(find_key(&writer, doc, &sub_class_of("B", "A")).is_none());
        assert_eq!(
            applied.changed.replaced.iter().collect::<Vec<_>>(),
            vec![&old]
        );
        assert!(applied.changed.added.is_empty() && applied.changed.removed.is_empty());
        assert!(applied.changed.texts.contains(&doc));
        assert_eq!(
            text_of(&writer, doc),
            text.replacen(b_sub_a(format), &b_sub(format, "C"), 1)
        );
        assert_model_follows_text(&writer, doc);
    }
}

#[test]
fn readable_blank_node_is_checked_apart_from_stale_components() {
    let text = format!("{TURTLE}\n[] a :C .\n\n_:b1 a :A ; rdfs:label \"stale\" .\n");
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, &text);
    assert_model_follows_text(&writer, doc);

    let original = writer.snapshot();
    let before = original.document(doc).unwrap().store();
    type_over(&mut writer, doc, "\"stale\"", "\"stale");
    let sources = writer.sources();
    let source = sources.get(doc).unwrap();
    let snapshot = writer.snapshot();
    let after = snapshot.document(doc).unwrap().store();
    let keys: Vec<_> = source.stale_keys().collect();
    assert!(!keys.is_empty());
    for key in keys {
        let previous = before.get(key).unwrap();
        assert_eq!(after.get(key), Some(previous));
    }
    let mut b1 = after.by_anonymous("b1").peekable();
    assert!(b1.peek().is_some());
    assert!(b1.all(|key| source.stale(key).is_some()));
    assert_model_follows_text(&writer, doc);
}

#[test]
fn splitting_a_language_tag_marks_its_statement_broken() {
    let original = TURTLE.replace("\"b\" .", "\"b\"@pt , \"another label\"@en .");
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, &original);
    let neighbor = id_of(&writer, doc, &declare_class("C"));
    let subclass = id_of(&writer, doc, &sub_class_of("B", "A"));

    type_over(&mut writer, doc, "@pt", "@p.t");
    assert_eq!(text_of(&writer, doc), original.replace("@pt", "@p.t"));
    assert_model_follows_text(&writer, doc);
    assert_eq!(id_of(&writer, doc, &declare_class("C")), neighbor);
    assert_eq!(id_of(&writer, doc, &sub_class_of("B", "A")), subclass);
    assert!(
        writer
            .sources()
            .get(doc)
            .unwrap()
            .stale(subclass.key)
            .is_some()
    );

    writer.undo().unwrap();
    assert_eq!(text_of(&writer, doc), original);
    assert!(writer.sources().get(doc).unwrap().broken().is_empty());
    assert_model_follows_text(&writer, doc);
    writer.redo().unwrap();
    assert_model_follows_text(&writer, doc);

    type_over(&mut writer, doc, "@p.t", "@pt");
    assert!(writer.sources().get(doc).unwrap().broken().is_empty());
    assert_model_follows_text(&writer, doc);
}

#[test]
fn new_and_deleted_statements() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let addition = match format {
            Format::Turtle => ":D a owl:Class ;\n    rdfs:subClassOf :C .\n",
            _ => "Class: :D\n    SubClassOf:\n        :C\n",
        };
        let end = text_of(&writer, doc).len();
        let applied = input(
            &mut writer,
            doc,
            TextEdit {
                range: end..end,
                text: format!("\n{addition}"),
            },
        );
        assert_eq!(
            applied.changed.added.len(),
            2,
            "{format}: declaration and axiom"
        );
        assert!(find_key(&writer, doc, &sub_class_of("D", "C")).is_some());
        assert_model_follows_text(&writer, doc);

        let a = id_of(&writer, doc, &declare_class("A"));
        let block = match format {
            Format::Turtle => ":A a owl:Class .\n",
            _ => "Class: :A\n",
        };
        let applied = type_over(&mut writer, doc, block, "");
        assert_eq!(applied.changed.removed.iter().collect::<Vec<_>>(), vec![&a]);
        assert_model_follows_text(&writer, doc);
    }
}

#[test]
fn whitespace_and_comments_change_only_text() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let revision = writer.revision();
        let applied = type_over(
            &mut writer,
            doc,
            "# B is special.",
            "# B is special.\n# Really.",
        );
        assert!(applied.revision > revision, "{format}");
        assert_eq!(
            applied.changed.texts.iter().collect::<Vec<_>>(),
            vec![&doc],
            "{format}"
        );
        assert!(
            applied.changed.added.is_empty()
                && applied.changed.removed.is_empty()
                && applied.changed.replaced.is_empty()
        );
        assert_eq!(writer.undo_state().undo_len, 1, "an undo step of its own");
        assert_model_follows_text(&writer, doc);
        writer.undo().unwrap();
        assert_eq!(text_of(&writer, doc), text);
    }
}

#[test]
fn broken_block_keeps_stale_components() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let before = writer.snapshot();
        let sub = id_of(&writer, doc, &sub_class_of("B", "A"));
        let applied = break_b(&mut writer, doc, format);
        assert!(
            applied.changed.added.is_empty()
                && applied.changed.removed.is_empty()
                && applied.changed.replaced.is_empty(),
            "{format}: the model keeps its last valid state"
        );
        let after = writer.snapshot();
        let (old, new) = (before.document(doc).unwrap(), after.document(doc).unwrap());
        assert_eq!(old.store().len(), new.store().len());
        let sources = writer.sources();
        let source = sources.get(doc).unwrap();
        let broken = source
            .stale(sub.key)
            .unwrap_or_else(|| panic!("{format}: not stale"));
        let line = broken.line(source.text());
        assert!((10..=14).contains(&line), "{format}: line {line}");
        assert!(source.spans(sub.key).is_empty());
        let c = id_of(&writer, doc, &declare_class("C"));
        assert!(source.stale(c.key).is_none() && !source.spans(c.key).is_empty());
        assert_model_follows_text(&writer, doc);

        // Other blocks still take input while B is broken.
        let applied = match format {
            Format::Turtle => type_over(
                &mut writer,
                doc,
                ":C a owl:Class .",
                ":C a owl:Class ; rdfs:subClassOf :A .",
            ),
            _ => type_over(
                &mut writer,
                doc,
                "Class: :C\n",
                "Class: :C\n    SubClassOf: :A\n",
            ),
        };
        assert_eq!(applied.changed.added.len(), 1, "{format}");
        assert!(writer.sources().get(doc).unwrap().stale(sub.key).is_some());
        assert_model_follows_text(&writer, doc);
    }
}

#[test]
fn fixed_block_restores_ids() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let sub = id_of(&writer, doc, &sub_class_of("B", "A"));
        break_b(&mut writer, doc, format);
        assert!(writer.sources().get(doc).unwrap().stale(sub.key).is_some());
        // Repair the block and change the superclass in the same input.
        let current = text_of(&writer, doc);
        let repaired = text.replacen(b_sub_a(format), &b_sub(format, "C"), 1);
        input(&mut writer, doc, TextEdit::between(&current, &repaired));
        assert_eq!(
            id_of(&writer, doc, &sub_class_of("B", "C")),
            sub,
            "{format}"
        );
        let sources = writer.sources();
        let source = sources.get(doc).unwrap();
        assert_eq!(source.stale_keys().count(), 0);
        assert!(source.broken().is_empty());
        assert_model_follows_text(&writer, doc);
    }
}

#[test]
fn command_on_stale_component_is_rejected() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let sub = id_of(&writer, doc, &sub_class_of("B", "A"));
        break_b(&mut writer, doc, format);
        let sources = writer.sources();
        let source = sources.get(doc).unwrap();
        let line = source.stale(sub.key).unwrap().line(source.text());
        let tx = Transaction {
            label: "Remove".to_owned(),
            commands: vec![Command::RemoveComponent { id: sub }],
            expected: writer.revision(),
        };
        assert_eq!(
            writer.apply(tx),
            Err(Rejection::Invalid(vec![Violation {
                command: 0,
                kind: ViolationKind::NotWritable {
                    doc,
                    reason: NotWritable::SyntaxError { line },
                },
            }])),
            "{format}"
        );
    }
}

#[test]
fn undefined_prefix_counts_as_broken() {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, TURTLE);
    let sub = id_of(&writer, doc, &sub_class_of("B", "A"));
    let applied = type_over(
        &mut writer,
        doc,
        "rdfs:subClassOf :A",
        "rdfs:subClassOf ex:A",
    );
    assert!(applied.changed.removed.is_empty() && applied.changed.replaced.is_empty());
    assert!(writer.sources().get(doc).unwrap().stale(sub.key).is_some());
    assert_model_follows_text(&writer, doc);
}

#[test]
fn prefix_edit_reparses_document_and_sets_prefix() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let applied = type_over(
            &mut writer,
            doc,
            "<http://example.org/>",
            "<http://example.com/>",
        );
        assert!(
            applied.changed.prefixes.contains(&(doc, String::new())),
            "{format}"
        );
        let snapshot = writer.snapshot();
        assert_eq!(
            snapshot.document(doc).unwrap().prefixes().get(""),
            Some("http://example.com/")
        );
        assert!(
            find_key(&writer, doc, &declare_class("A")).is_none(),
            "{format}"
        );
        assert_model_follows_text(&writer, doc);
        // Undo brings back prefix, components and their ids.
        writer.undo().unwrap();
        assert_eq!(text_of(&writer, doc), text);
        assert_eq!(
            writer.snapshot().document(doc).unwrap().prefixes().get(""),
            Some("http://example.org/")
        );
        assert_model_follows_text(&writer, doc);
    }
}

#[test]
fn location_matches_within_reparsed_block() {
    // A changed annotation value and a changed superclass in one input: both keep their ids (stage 2 and 3).
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let sub = id_of(&writer, doc, &sub_class_of("B", "A"));
        let current = text_of(&writer, doc);
        let edited = current
            .replacen(b_sub_a(format), &b_sub(format, "C"), 1)
            .replacen("\"b\"", "\"bee\"", 1);
        let applied = input(&mut writer, doc, TextEdit::between(&current, &edited));
        assert_eq!(
            id_of(&writer, doc, &sub_class_of("B", "C")),
            sub,
            "{format}"
        );
        assert_eq!(
            applied.changed.replaced.len(),
            2,
            "{format}: {:?}",
            applied.changed
        );
        assert!(applied.changed.added.is_empty() && applied.changed.removed.is_empty());
        assert_model_follows_text(&writer, doc);
    }
}

#[test]
fn input_on_changed_text_conflicts() {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, TURTLE);
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let edit = replacing(
        &text_of(&writer, doc),
        ":C a owl:Class .",
        ":C a owl:Class ; rdfs:label \"c\" .",
    );
    let tx = plan_input(&snapshot, &sources, doc, vec![edit], &[], "Typing").unwrap();
    // Meanwhile a command changes the document, and with it the text.
    writer
        .apply(Transaction {
            label: "Add".to_owned(),
            commands: vec![Command::AddComponent {
                doc,
                component: declare_class("D"),
            }],
            expected: writer.revision(),
        })
        .unwrap();
    match writer.apply(tx) {
        Err(Rejection::Conflict {
            cause: ConflictCause::Overlap(touches),
            ..
        }) => assert_eq!(touches, vec![Touch::Text(doc)]),
        other => panic!("{other:?}"),
    }
}

#[test]
fn input_needs_source_text_and_fitting_edits() {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, TURTLE);
    let plain = writer.add_document("x.ofn".into(), Default::default(), ontology(1, &[]));
    let edit = |range: Range<usize>| TextEdit {
        range,
        text: String::new(),
    };
    let tx = Transaction {
        label: "Typing".to_owned(),
        commands: vec![
            Command::ApplyTextEdits {
                doc: plain,
                edits: vec![edit(0..1)],
                rejected: vec![],
            },
            Command::ApplyTextEdits {
                doc,
                edits: vec![edit(5..9), edit(0..1)],
                rejected: vec![],
            },
            Command::ApplyTextEdits {
                doc,
                edits: vec![edit(0..100_000)],
                rejected: vec![],
            },
        ],
        expected: writer.revision(),
    };
    match writer.apply(tx) {
        Err(Rejection::Invalid(violations)) => {
            let kinds: Vec<(usize, bool)> = violations
                .iter()
                .map(|v| {
                    (
                        v.command,
                        matches!(v.kind, ViolationKind::InvalidTextEdits { .. }),
                    )
                })
                .collect();
            assert_eq!(kinds, vec![(0, false), (1, true), (2, true)]);
            assert_eq!(violations[0].kind, ViolationKind::NoSourceText(plain));
        }
        other => panic!("{other:?}"),
    }
    // An edit whose model changes are missing does not apply: the text must carry the model. (Manchester: the
    // writer reads the touched frames itself. Turtle trusts the planner, see `syntax::input_document`.)
    let doc = read_document(&mut writer, Format::Manchester, MANCHESTER);
    let current = text_of(&writer, doc);
    let tx = Transaction {
        label: "Typing".to_owned(),
        commands: vec![Command::ApplyTextEdits {
            doc,
            edits: vec![replacing(&current, "Class: :C\n", "")],
            rejected: vec![],
        }],
        expected: writer.revision(),
    };
    assert!(matches!(
        writer.apply(tx),
        Err(Rejection::Invalid(v)) if matches!(v[0].kind, ViolationKind::NotWritable { .. })
    ));
}

#[test]
fn typing_merges_into_one_undo_step() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let sub = id_of(&writer, doc, &sub_class_of("B", "A"));
        let start = Instant::now();
        // Type ` and :C` after the superclass, one character at a time.
        let anchor = match format {
            Format::Turtle => "rdfs:subClassOf :A",
            _ => "        :A",
        };
        let at = text_of(&writer, doc).find(anchor).unwrap() + anchor.len();
        let typed = match format {
            Format::Turtle => ", :C",
            _ => " and :C",
        };
        for (i, ch) in typed.char_indices() {
            let edit = TextEdit {
                range: at + i..at + i,
                text: ch.to_string(),
            };
            let coalesce = Coalesce {
                key: "tab 1, line 11".to_owned(),
                at: start + Duration::from_millis(100 * i as u64),
            };
            if let Err(err) = try_input(&mut writer, doc, vec![edit], Some(coalesce)) {
                panic!("{format}: {err:?}");
            }
            assert_model_follows_text(&writer, doc);
        }
        assert_eq!(writer.undo_state().undo_len, 1, "{format}");
        // The merged step holds one text edit, not one per character.
        writer.undo().unwrap();
        assert_eq!(text_of(&writer, doc), text);
        assert_eq!(id_of(&writer, doc, &sub_class_of("B", "A")), sub);
        assert_model_follows_text(&writer, doc);
        writer.redo().unwrap();
        assert_eq!(
            text_of(&writer, doc),
            text.replacen(anchor, &format!("{anchor}{typed}"), 1)
        );
        assert_model_follows_text(&writer, doc);
    }
}

#[test]
fn undo_of_input_restores_text_byte_exact() {
    for (format, text) in BOTH {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let model_before = writer.snapshot();
        let sub = id_of(&writer, doc, &sub_class_of("B", "A"));
        type_over(&mut writer, doc, b_sub_a(format), &b_sub(format, "C"));
        type_over(&mut writer, doc, "\"b\"", "\"b\"@en");
        let changed = text_of(&writer, doc);
        writer.undo().unwrap();
        writer.undo().unwrap();
        assert_eq!(text_of(&writer, doc), text, "{format}");
        let now = writer.snapshot();
        let (old, new) = (
            model_before.document(doc).unwrap().store(),
            now.document(doc).unwrap().store(),
        );
        let pairs = |s: &model::ComponentStore| -> Vec<(AxiomKey, Comp)> {
            s.iter().map(|(k, c)| (k, c.clone())).collect()
        };
        assert_eq!(pairs(old), pairs(new), "same components under the same ids");
        writer.redo().unwrap();
        writer.redo().unwrap();
        assert_eq!(text_of(&writer, doc), changed);
        assert_eq!(id_of(&writer, doc, &sub_class_of("B", "C")), sub);
        assert_model_follows_text(&writer, doc);
    }
}

/// A statement that parses but Horned-OWL rejects in context: `:x`, a data property, is equivalent to `:p`, an object
/// property, which makes Horned-OWL reject the whole document ("types of two properties do not match"). Since our
/// Horned-OWL variant, an undeclared subject of `owl:equivalentClass` reads (horned-owl#339) and is no example any
/// more.
const REJECTED: &str = "@prefix : <http://example.org/> .\n\
                        @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                        @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n\
                        \n\
                        <http://example.org/o> rdf:type owl:Ontology .\n\
                        \n\
                        :A rdf:type owl:Class .\n\
                        :p rdf:type owl:ObjectProperty .\n\
                        :x rdf:type owl:DatatypeProperty ;\n    \
                        owl:equivalentProperty :p .\n";

fn declare_object_property(name: &str) -> Arc<model::Comp> {
    use horned_owl::model::{Build, Component, DeclareObjectProperty};
    Arc::new(
        Component::from(DeclareObjectProperty(
            Build::new_arc().object_property(format!("{EX}{name}")),
        ))
        .into(),
    )
}

#[test]
fn statement_horned_rejects_counts_as_broken() {
    let options = model::LoadOptions {
        format: Some(Format::Turtle),
        ..Default::default()
    };
    assert!(model::load(REJECTED.as_bytes(), &options).is_err());
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, REJECTED);
    let statement = REJECTED.find(":x rdf:type").unwrap()..REJECTED.len() - 1;
    assert_eq!(writer.sources().get(doc).unwrap().rejected(), &[statement]);
    assert!(
        find_key(&writer, doc, &declare_class("A")).is_some(),
        "the rest reads"
    );
    assert_model_follows_text(&writer, doc);

    // Making `:x` an object property makes the statement read; a data property again makes its components stale.
    let applied = type_over(
        &mut writer,
        doc,
        "owl:DatatypeProperty ;",
        "owl:ObjectProperty ;",
    );
    assert_eq!(applied.changed.added.len(), 2, "declaration, equivalence");
    assert!(writer.sources().get(doc).unwrap().rejected().is_empty());
    assert_model_follows_text(&writer, doc);
    let key = id_of(&writer, doc, &declare_object_property("x"));
    let applied = type_over(
        &mut writer,
        doc,
        "owl:ObjectProperty ;",
        "owl:DatatypeProperty ;",
    );
    assert!(applied.changed.removed.is_empty(), "stale, not removed");
    let sources = writer.sources();
    let source = sources.get(doc).unwrap();
    assert_eq!(source.rejected().len(), 1);
    assert!(source.stale(key.key).is_some());
    assert_model_follows_text(&writer, doc);
    writer.undo().unwrap();
    assert!(writer.sources().get(doc).unwrap().stale(key.key).is_none());
    assert_model_follows_text(&writer, doc);
}

#[test]
fn deleting_a_stale_declaration_rereads_its_uses() {
    let text = "@prefix : <http://example.org/> .
                @prefix owl: <http://www.w3.org/2002/07/owl#> .
                
                <http://example.org/o> a owl:Ontology .
                :p a owl:DatatypeProperty .
                :x a owl:NamedIndividual ;
    :p \"1\" .
";
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, text);
    // The broken declaration stays (stale), and so does the assertion that needs it.
    type_over(
        &mut writer,
        doc,
        "a owl:DatatypeProperty",
        "a DatatypeProperty",
    );
    assert_model_follows_text(&writer, doc);
    // Deleting it undeclares `:p`: the statement with the assertion reads differently, though it did not change.
    type_over(
        &mut writer,
        doc,
        ":p a DatatypeProperty .
",
        "",
    );
    assert_model_follows_text(&writer, doc);
    while writer.undo().unwrap().is_some() {
        assert_model_follows_text(&writer, doc);
    }
}

#[test]
fn tolerant_read_skips_broken_blocks() {
    for (path, format, intact) in [
        ("edge-cases/ttl/broken-blocks.ttl", Format::Turtle, 4),
        ("edge-cases/omn/broken-frame.omn", Format::Manchester, 3),
        ("edge-cases/ofn/broken.ofn", Format::Functional, 3),
    ] {
        let entry = testkit::entry(path);
        let text = String::from_utf8(entry.read()).unwrap();
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &text);
        let snapshot = writer.snapshot();
        let store = snapshot.document(doc).unwrap().store();
        let declared: Vec<String> = store
            .iter()
            .filter_map(|(_, c)| match &c.component {
                model::Component::DeclareClass(d) => Some(d.0.0.to_string()),
                _ => None,
            })
            .filter(|iri| iri.contains("#Intact"))
            .collect();
        assert_eq!(declared.len(), intact, "{path}: {declared:?}");
        let sources = writer.sources();
        assert!(!sources.get(doc).unwrap().broken().is_empty(), "{path}");
        assert_model_follows_text(&writer, doc);
    }
}

/// RDF/XML allows each `rdf:ID` once: the element that repeats one is broken. Removing the first one would heal it,
/// which the writer cannot do without changing the model there too, so it rejects the change.
#[test]
fn repeated_rdf_id_breaks_its_element_and_keeps_the_first() {
    let text = "<?xml version=\"1.0\"?>\n\
                <rdf:RDF xml:base=\"http://example.org/o\" \
                xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
                xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" \
                xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
                <owl:Ontology rdf:about=\"http://example.org/o\"/>\n\
                <owl:Class rdf:ID=\"A\"><rdfs:comment>first</rdfs:comment></owl:Class>\n\
                <rdf:Description rdf:ID=\"A\"><rdfs:label>second</rdfs:label></rdf:Description>\n\
                </rdf:RDF>\n";
    let (mut writer, ..) = writer();
    let doc = read_document(&mut writer, Format::RdfXml, text);
    let has = |writer: &Writer, needle: &str| {
        writer
            .snapshot()
            .document(doc)
            .unwrap()
            .store()
            .iter()
            .any(|(_, comp)| format!("{comp:?}").contains(needle))
    };
    assert_eq!(writer.sources().get(doc).unwrap().broken().len(), 1);
    assert!(has(&writer, "first") && !has(&writer, "second"));
    assert_model_follows_text(&writer, doc);

    let snapshot = writer.snapshot();
    let first: Vec<Command> = snapshot
        .document(doc)
        .unwrap()
        .store()
        .iter()
        .filter(|(_, comp)| {
            format!("{comp:?}").contains("first")
                || matches!(comp.component, model::Component::DeclareClass(_))
        })
        .map(|(key, _)| Command::RemoveComponent {
            id: AxiomId { doc, key },
        })
        .collect();
    let rejection = reject(&mut writer, first);
    let Rejection::Invalid(violations) = &rejection else {
        panic!("{rejection:?}");
    };
    assert!(
        violations.iter().any(|v| matches!(
            &v.kind,
            ViolationKind::NotWritable {
                reason: NotWritable::ChangesElsewhere { line: 4 },
                ..
            }
        )),
        "{rejection:?}"
    );
    assert!(text_of(&writer, doc).contains("first"));
    assert_eq!(writer.sources().get(doc).unwrap().broken().len(), 1);
    assert_model_follows_text(&writer, doc);
}

/// The rejected ranges and the broken ranges of `doc`.
fn rejected_and_broken(writer: &Writer, doc: DocId) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let sources = writer.sources();
    let Some(source) = sources.get(doc) else {
        panic!("the document has no source text");
    };
    let broken = source.broken().iter().map(|b| b.range.clone()).collect();
    (source.rejected().to_vec(), broken)
}

/// Asserts that loading `text` and then an input elsewhere (`:B` to `:C`) give the same rejected and broken
/// ranges; returns those of loading.
fn assert_load_and_input_agree(text: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, text);
    let loaded = rejected_and_broken(&writer, doc);
    assert_model_follows_text(&writer, doc);
    type_over(&mut writer, doc, ":B a owl:Class .", ":C a owl:Class .");
    assert_eq!(rejected_and_broken(&writer, doc), loaded, "after an input");
    assert_model_follows_text(&writer, doc);
    loaded
}

/// A prefix declaration with an invalid IRI, next to a statement Horned-OWL rejects: loading reads the text as an
/// input does. The declaration and the statement using its prefix are broken, the other statement is rejected.
#[test]
fn invalid_prefix_declaration_reads_alike_on_load_and_input() {
    let text = "@prefix : <http://example.org/> .\n\
                @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n\
                @prefix ex: <http://example.org/%zz#> .\n\
                \n\
                ex:E a owl:Class .\n\
                :p rdf:type owl:ObjectProperty .\n\
                :x rdf:type owl:DatatypeProperty ;\n    \
                owl:equivalentProperty :p .\n\
                \n\
                :B a owl:Class .\n";
    let (rejected, broken) = assert_load_and_input_agree(text);
    let starts: Vec<usize> = rejected.iter().map(|r| r.start).collect();
    assert_eq!(starts, [text.find(":x rdf:type").unwrap()]);
    for at in [
        text.find("@prefix ex:").unwrap(),
        text.find("ex:E").unwrap(),
    ] {
        assert!(broken.iter().any(|b| b.contains(&at)), "{broken:?}");
    }
}

/// `@prefixrdf:` is no prefix declaration in Turtle (`@prefixrdf` is a language tag): it and the statement using
/// `rdf:` are broken, on loading as after an input elsewhere.
#[test]
fn prefix_keyword_glued_to_its_name_reads_alike_on_load_and_input() {
    let text = "@prefix : <http://example.org/> .\n\
                @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                @prefixrdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n\
                \n\
                :A rdf:type owl:Class .\n\
                \n\
                :B a owl:Class .\n";
    let (rejected, broken) = assert_load_and_input_agree(text);
    assert!(rejected.is_empty(), "{rejected:?}");
    for at in [
        text.find("@prefixrdf:").unwrap(),
        text.find(":A rdf:type").unwrap(),
    ] {
        assert!(broken.iter().any(|b| b.contains(&at)), "{broken:?}");
    }
}

/// The statements written again, as (start, start of the first).
fn duplicates_of(source: &syntax::SourceText) -> Vec<(usize, usize)> {
    source
        .duplicate_statements()
        .iter()
        .map(|d| (d.range.start, d.first.start))
        .collect()
}

/// After input, the statements written again are those a fresh reading of the text finds: typing one statement
/// equal to another, and back.
#[test]
fn duplicate_statements_follow_input() {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, TURTLE);
    let fresh = |writer: &Writer| {
        let (parsed, loaded) = read_text(Format::Turtle, &text_of(writer, doc));
        let (store, _) = model::ComponentStore::from_components(parsed.components.iter().cloned());
        duplicates_of(&loaded.into_source_text(&parsed.components, |c| store.find(c)))
    };
    let current = |writer: &Writer| match writer.sources().get(doc) {
        Some(source) => duplicates_of(source),
        None => panic!("no source text"),
    };
    assert_eq!(current(&writer), []);
    type_over(&mut writer, doc, ":C a owl:Class .", ":A a owl:Class .");
    assert_eq!(current(&writer).len(), 1);
    assert_eq!(current(&writer), fresh(&writer));
    type_over(
        &mut writer,
        doc,
        "# B is special.",
        "# B is special, A too.",
    );
    assert_eq!(current(&writer), fresh(&writer));
    let text = text_of(&writer, doc);
    let last = text
        .rfind(":A a owl:Class .")
        .unwrap_or_else(|| panic!("{text}"));
    input(
        &mut writer,
        doc,
        TextEdit {
            range: last..last + ":A a owl:Class .".len(),
            text: ":D a owl:Class .".to_owned(),
        },
    );
    assert_eq!(current(&writer), []);
    assert_eq!(current(&writer), fresh(&writer));
}

/// A prefix declared over two lines: changing only its second line changes the names that use it as a fresh reading
/// does, and undo brings them back.
#[test]
fn a_prefix_declared_over_two_lines_follows_a_change_of_its_second_line() {
    let texts = [
        (
            Format::Functional,
            "Prefix(p:=\n<http://a/>)\nOntology(<http://o/>\nDeclaration(Class(p:A))\nDeclaration(DataProperty(p:d))\n)\n",
        ),
        (
            Format::Manchester,
            "Prefix: p:\n    <http://a/>\nOntology: <http://o/>\nClass: p:A\nDataProperty: p:d\n",
        ),
    ];
    for (format, text) in texts {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        assert_model_follows_text(&writer, doc);
        type_over(&mut writer, doc, "<http://a/>", "<http://b/>");
        assert_model_follows_text(&writer, doc);
        let iris: Vec<String> = writer
            .snapshot()
            .document(doc)
            .unwrap()
            .store()
            .iter()
            .flat_map(|(_, c)| model::component_iris(c))
            .map(|iri| iri.to_string())
            .collect();
        assert!(
            iris.iter().any(|i| i == "http://b/A")
                && iris.iter().all(|i| !i.starts_with("http://a/")),
            "{format}: {iris:?}"
        );
        writer.undo().unwrap();
        assert_eq!(text_of(&writer, doc), text, "{format}");
        assert_model_follows_text(&writer, doc);
    }
}

/// Frames that use only the default prefix, beside another prefix that an input changes together with an error in
/// or right after the declaration of the default prefix: the model follows the text as a fresh reading has it.
#[test]
fn an_error_at_a_prefix_declaration_keeps_text_and_model_together() {
    let text = "Prefix: : <http://a/>\nPrefix: p: <http://b/>\nOntology: <http://o/>\n\n\
                Class: :A\n\nClass: p:B\n";
    let inputs = [
        // The second declaration loses its keyword and follows the first on its line.
        ("\nPrefix: p:", "p:"),
        // The first has an error inside, the second another name.
        (": <http://a/>\nPrefix: p:", ": , <http://a/>\nPrefix: q:"),
    ];
    for (from, to) in inputs {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, Format::Manchester, text);
        type_over(&mut writer, doc, from, to);
        assert_model_follows_text(&writer, doc);
        writer.undo().unwrap();
        assert_eq!(text_of(&writer, doc), text);
        assert_model_follows_text(&writer, doc);
    }
}

/// A typed prefix declaration goes into the prefix table as loading the text takes it, also one the dialogs refuse: a
/// table that keeps the namespace before would show and write names the text does not mean.
#[test]
fn a_typed_prefix_is_what_loading_the_text_takes() {
    let texts = [
        (
            Format::Functional,
            "Prefix(p:=<http://a/>)\nOntology(<http://o/>\n)\n",
            "<http://a/>",
            "<e#>",
        ),
        (
            Format::Manchester,
            "Prefix: p: <http://a/>\nOntology: <http://o/>\n",
            "<http://a/>",
            "<e#>",
        ),
    ];
    for (format, text, from, to) in texts {
        let table = |writer: &Writer, doc| -> Vec<(String, String)> {
            writer
                .snapshot()
                .document(doc)
                .unwrap()
                .prefixes()
                .iter()
                .map(|(name, namespace)| (name.to_owned(), namespace.to_owned()))
                .collect()
        };
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, text);
        let before = table(&writer, doc);
        type_over(&mut writer, doc, from, to);
        let mut fresh = Writer::new();
        let read = read_document(&mut fresh, format, &text_of(&writer, doc));
        let loaded = table(&fresh, read);
        assert_ne!(loaded, before, "{format}");
        assert_eq!(table(&writer, doc), loaded, "{format}");
        // Taken out of the text, it leaves the table.
        let whole = to.trim_matches(['<', '>', '"']);
        type_over(&mut writer, doc, whole, "http://b/");
        assert!(table(&writer, doc).contains(&("p".to_owned(), "http://b/".to_owned())));
        writer.undo().unwrap();
        assert_eq!(table(&writer, doc), loaded, "{format}: undone once");
        writer.undo().unwrap();
        assert_eq!(table(&writer, doc), before, "{format}: undone");
        assert_eq!(text_of(&writer, doc), text);
    }
}
