//! Removing documents from the workspace: one revision without an undo step, ids never issued again,
//! and nothing of the removed documents left in the writer.

use std::collections::BTreeSet;

use camino::Utf8PathBuf;
use commands::{Command, Rejection, Transaction, Violation, ViolationKind, Writer};
use model::{DocId, Editable};
use proptest::prelude::*;

mod common;

use common::*;

fn remove(writer: &mut Writer, docs: &[DocId]) -> commands::ChangeSet {
    writer.remove_documents(&docs.iter().copied().collect())
}

#[test]
fn remove_documents_creates_one_revision_without_undo_step() {
    let (mut writer, a, b, ro) = writer();
    apply(
        &mut writer,
        vec![Command::SetCurrentOntology { doc: Some(a) }],
    );
    let before = writer.revision();
    let undo = writer.undo_state();
    let changed = remove(&mut writer, &[a, ro]);
    assert_eq!(writer.revision().raw(), before.raw() + 1);
    assert_eq!(writer.snapshots().latest().revision(), writer.revision());
    assert_eq!(changed.documents_removed, BTreeSet::from([a, ro]));
    assert!(changed.current_ontology, "a was the current ontology");
    assert_eq!(changed.documents(), BTreeSet::from([a, ro]));
    let snapshot = writer.snapshot();
    let left: Vec<DocId> = snapshot.documents().map(|d| d.id()).collect();
    assert_eq!(left, vec![b]);
    assert_eq!(snapshot.current_ontology(), None);
    assert_eq!(writer.undo_state(), undo, "removing is no undo step");
}

#[test]
fn remove_documents_without_effect_creates_no_revision() {
    let (mut writer, ..) = writer();
    let before = writer.revision();
    let changed = remove(&mut writer, &[DocId::from_raw(99)]);
    assert!(changed.is_empty());
    assert_eq!(writer.revision(), before);
}

#[test]
fn remove_documents_forgets_their_undo_steps() {
    let (mut writer, a, b, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: b,
            component: declare_class("X"),
        }],
    );
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("Y"),
        }],
    );
    assert_eq!(writer.undo_state().undo_len, 2);
    remove(&mut writer, &[a]);
    assert_eq!(writer.undo_state().undo_len, 1, "the step on b stays");
    let undone = writer.undo().unwrap_or_else(|r| panic!("{r}"));
    assert!(undone.is_some_and(|applied| applied.changed.documents() == BTreeSet::from([b])));
}

#[test]
fn stale_transaction_on_removed_document_is_rejected() {
    let (mut writer, a, b, _) = writer();
    let planned = tx(
        &writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let other = tx(
        &writer,
        vec![Command::AddComponent {
            doc: b,
            component: declare_class("X"),
        }],
    );
    remove(&mut writer, &[a]);
    assert_eq!(
        writer.apply(planned),
        Err(Rejection::Invalid(vec![Violation {
            command: 0,
            kind: ViolationKind::UnknownDocument(a),
        }]))
    );
    // Planned before the removal on a document that stays: the removal does not touch it.
    assert!(writer.apply(other).is_ok());
}

#[test]
fn removed_pending_document_takes_no_source_text() {
    let text = "@prefix : <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n:A a owl:Class .\n";
    let tree =
        syntax::parse(syntax::SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
    let (parsed, pending) = syntax::read_tree_pending(tree, &[]).unwrap_or_else(|e| panic!("{e}"));
    let components: Vec<std::sync::Arc<model::Comp>> = parsed.components.clone();
    let mut writer = Writer::new();
    let doc = writer.add_document_pending("o.ttl".into(), Editable::default(), parsed, &pending);
    let version = writer
        .snapshot()
        .document(doc)
        .cloned()
        .unwrap_or_else(|| panic!("no {doc}"));
    remove(&mut writer, &[doc]);
    assert!(!writer.is_pending(doc));
    // The mapping ended after the removal: its text is dropped.
    let store = version.store();
    let mapped = pending
        .into_source_text(&components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("not mapped"));
    let revision = writer.revision();
    assert_eq!(writer.attach_source(doc, &version, mapped), None);
    assert_eq!(writer.revision(), revision);
    assert!(writer.sources().get(doc).is_none());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn add_then_remove_documents_restores_content(
        added in prop::collection::vec(prop::sample::subsequence(vec!["P", "Q", "R", "S"], 0..4), 1..5),
        rounds in 1..4usize,
    ) {
        let (mut writer, ..) = writer();
        let before = content(&writer.snapshot());
        let mut seen = BTreeSet::new();
        for round in 0..rounds {
            let start = writer.revision();
            let docs: BTreeSet<DocId> = added
                .iter()
                .enumerate()
                .map(|(i, names)| {
                    writer.add_document(
                        Utf8PathBuf::from(format!("r{round}-{i}.ofn")),
                        Editable::default(),
                        ontology(u32::try_from(10 + i).unwrap_or(u32::MAX), names),
                    )
                })
                .collect();
            for doc in &docs {
                prop_assert!(seen.insert(*doc), "{doc} issued twice");
            }
            let changed = writer.remove_documents(&docs);
            prop_assert_eq!(&changed.documents_removed, &docs);
            prop_assert!(writer.revision() > start, "revisions keep rising");
            prop_assert_eq!(&content(&writer.snapshot()), &before);
            assert_consistent(&writer.snapshot());
        }
        // A transaction on a removed document finds no document.
        let gone = seen.iter().next().copied().unwrap_or_else(|| DocId::from_raw(0));
        let tx = Transaction {
            label: "late".to_owned(),
            commands: vec![Command::AddComponent { doc: gone, component: declare_class("Z") }],
            expected: writer.revision(),
        };
        prop_assert!(writer.apply(tx).is_err());
    }
}
