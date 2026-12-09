//! Directives give statements their meaning: a change of a directive or of its place must not change how text
//! outside the change reads.

use std::collections::HashSet;

use commands::{Command, Rejection, Transaction, Writer};
use model::{Comp, ComponentKind, DocId, Kinded};
use syntax::{SyntaxLanguage, TextItem};

fn open(text: &str) -> (Writer, DocId) {
    let (parsed, loaded) =
        syntax::read_tolerant(SyntaxLanguage::Turtle, text, &[]).unwrap_or_else(|e| panic!("{e}"));
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source("o.ttl".into(), Default::default(), parsed, loaded);
    (writer, doc)
}

fn text(writer: &Writer, doc: DocId) -> String {
    writer
        .sources()
        .get(doc)
        .map(|source| source.text().to_string())
        .unwrap_or_default()
}

fn apply(writer: &mut Writer, command: Command) -> Result<(), Rejection> {
    let tx = Transaction {
        label: "test".to_owned(),
        commands: vec![command],
        expected: writer.revision(),
    };
    writer.apply(tx).map(|_| ())
}

/// The model reads freshly from the text of `doc`.
fn assert_model_reads_from_text(writer: &Writer, doc: DocId) {
    let fresh: HashSet<Comp> =
        syntax::read_tolerant(SyntaxLanguage::Turtle, text(writer, doc), &[])
            .unwrap_or_else(|e| panic!("{e}"))
            .0
            .components
            .iter()
            .filter(|c| c.kind() != ComponentKind::DocIRI)
            .map(|c| (**c).clone())
            .collect();
    let snapshot = writer.snapshot();
    let model: HashSet<Comp> = snapshot
        .document(doc)
        .unwrap_or_else(|| panic!("no document"))
        .store()
        .iter()
        .filter(|(_, c)| c.kind() != ComponentKind::DocIRI)
        .map(|(_, c)| c.clone())
        .collect();
    assert_eq!(fresh, model, "{}", text(writer, doc));
}

#[test]
fn moving_a_prefix_behind_its_use_is_rejected() {
    let original = "@prefix ex: <http://e/> .\nex:A a <http://www.w3.org/2002/07/owl#Class> .\n\
                    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n";
    let (mut writer, doc) = open(original);
    let moved = apply(
        &mut writer,
        Command::MoveInText {
            doc,
            item: TextItem::Prefix("ex".into()),
            before: None,
        },
    );
    assert!(moved.is_err(), "{}", text(&writer, doc));
    assert_eq!(text(&writer, doc), original);
    assert_model_reads_from_text(&writer, doc);
}

#[test]
fn moving_a_prefix_that_keeps_the_meaning_is_accepted() {
    let original = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix ex: <http://e/> .\n\
                    ex:A a owl:Class .\n";
    let (mut writer, doc) = open(original);
    apply(
        &mut writer,
        Command::MoveInText {
            doc,
            item: TextItem::Prefix("ex".into()),
            before: Some(TextItem::Prefix("owl".into())),
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        text(&writer, doc).starts_with("@prefix ex:"),
        "{}",
        text(&writer, doc)
    );
    assert_model_reads_from_text(&writer, doc);
    writer.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&writer, doc), original);
    assert_model_reads_from_text(&writer, doc);
}

#[test]
fn changing_a_prefix_rewrites_or_rejects_every_use() {
    let original = "@prefix ex: <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                    ex:A a owl:Class .\nex:B a owl:Class .\n";
    let (mut writer, doc) = open(original);
    let result = apply(
        &mut writer,
        Command::SetPrefix {
            doc,
            prefix: "ex".into(),
            namespace: "http://other/".into(),
        },
    );
    if result.is_err() {
        assert_eq!(text(&writer, doc), original);
    }
    assert_model_reads_from_text(&writer, doc);
}
