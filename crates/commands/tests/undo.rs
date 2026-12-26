//! The undo stack of the writer: one per workspace, labels, depth, coalesced input and forgetting after external
//! changes.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use camino::Utf8PathBuf;
use commands::{
    Applied, COALESCE_PAUSE, Coalesce, Command, DEFAULT_UNDO_DEPTH, Side, Transaction, UndoState,
    Writer,
};
use model::{AxiomId, DocId, Editable, Revision};
use proptest::prelude::*;

mod common;

use common::generate::*;
use common::*;

/// Applies `commands` under `label`.
fn labeled(writer: &mut Writer, label: &str, commands: Vec<Command>) -> Applied {
    let tx = Transaction {
        label: label.into(),
        ..tx(writer, commands)
    };
    match writer.apply(tx) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    }
}

/// Adds the declaration of class `name` to `doc` as one step and returns its id.
fn add(writer: &mut Writer, doc: DocId, name: &str) -> AxiomId {
    let applied = labeled(
        writer,
        &format!("Add {name}"),
        vec![Command::AddComponent {
            doc,
            component: declare_class(name),
        }],
    );
    applied.created[0]
}

/// Maps prefix `x` in `doc` to a namespace ending in `n`, as one step.
fn set_prefix(writer: &mut Writer, doc: DocId, n: usize) {
    labeled(
        writer,
        &format!("Prefix {n}"),
        vec![Command::SetPrefix {
            doc,
            prefix: "x".to_owned(),
            namespace: format!("{EX}{n}#"),
        }],
    );
}

fn undo(writer: &mut Writer) -> Applied {
    match writer.undo() {
        Ok(Some(applied)) => applied,
        other => panic!("expected an undo, got {other:?}"),
    }
}

fn redo(writer: &mut Writer) -> Applied {
    match writer.redo() {
        Ok(Some(applied)) => applied,
        other => panic!("expected a redo, got {other:?}"),
    }
}

fn assert_nothing_to_undo(writer: &mut Writer) {
    assert_eq!(writer.undo(), Ok(None));
}

fn assert_nothing_to_redo(writer: &mut Writer) {
    assert_eq!(writer.redo(), Ok(None));
}

fn lens(writer: &Writer) -> (usize, usize) {
    let state = writer.undo_state();
    (state.undo_len, state.redo_len)
}

/// What the writer shows without the current ontology, which undo leaves alone.
fn model(writer: &Writer) -> Content {
    let mut content = content(&writer.snapshot());
    content.current = None;
    content
}

/// Simulated typing in the source view: replaces `id` by the declaration of class `name`.
fn type_in(writer: &mut Writer, id: AxiomId, name: &str, key: &str, at: Instant) -> Applied {
    let tx = Transaction {
        label: format!("Type {name}").into(),
        ..tx(
            writer,
            vec![Command::ReplaceComponent {
                id,
                component: declare_class(name),
            }],
        )
    };
    match writer.apply_coalesced(
        tx,
        Coalesce {
            key: key.to_owned(),
            at,
        },
    ) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    }
}

fn ms(t0: Instant, ms: u64) -> Instant {
    t0 + Duration::from_millis(ms)
}

// --- One stack per workspace ---

#[test]
fn one_stack_across_documents() {
    let (mut writer, a, b, _) = writer();
    let s0 = content(&writer.snapshot());
    add(&mut writer, a, "X");
    let s1 = content(&writer.snapshot());
    add(&mut writer, b, "Y");
    let s2 = content(&writer.snapshot());
    add(&mut writer, a, "Z");
    assert_eq!(lens(&writer), (3, 0));

    assert_eq!(undo(&mut writer).inverse.label, "Add Z");
    assert_eq!(content(&writer.snapshot()), s2);
    assert_eq!(undo(&mut writer).inverse.label, "Add Y");
    assert_eq!(content(&writer.snapshot()), s1);
    assert_eq!(undo(&mut writer).inverse.label, "Add X");
    assert_eq!(content(&writer.snapshot()), s0);
    assert_nothing_to_undo(&mut writer);
    assert_eq!(lens(&writer), (0, 3));
}

#[test]
fn multi_document_transaction_is_one_step() {
    let (mut writer, a, b, _) = writer();
    let s0 = content(&writer.snapshot());
    let a_decl = key_of(&writer.snapshot(), a, &declare_class("A"));
    labeled(
        &mut writer,
        "Refactor",
        vec![
            Command::AddComponent {
                doc: b,
                component: sub_class_of("C", "A"),
            },
            Command::MoveComponents {
                ids: vec![a_decl],
                to: b,
            },
            Command::SetPrefix {
                doc: a,
                prefix: "x".to_owned(),
                namespace: format!("{EX}x#"),
            },
        ],
    );
    let after = content(&writer.snapshot());
    assert_eq!(lens(&writer), (1, 0));
    undo(&mut writer);
    assert_eq!(content(&writer.snapshot()), s0);
    assert_nothing_to_undo(&mut writer);
    redo(&mut writer);
    assert_eq!(content(&writer.snapshot()), after);
}

#[test]
fn depth_defaults_to_500() {
    assert_eq!(DEFAULT_UNDO_DEPTH, 500);
    let (mut writer, a, _, _) = writer();
    assert_eq!(writer.undo_depth(), DEFAULT_UNDO_DEPTH);
    for n in 0..=DEFAULT_UNDO_DEPTH {
        set_prefix(&mut writer, a, n);
    }
    assert_eq!(lens(&writer), (DEFAULT_UNDO_DEPTH, 0));
}

#[test]
fn full_stack_drops_oldest() {
    let (mut writer, a, _, _) = writer();
    writer.set_undo_depth(3);
    set_prefix(&mut writer, a, 1);
    let s1 = content(&writer.snapshot());
    for n in 2..=4 {
        set_prefix(&mut writer, a, n);
    }
    assert_eq!(lens(&writer), (3, 0));
    for _ in 0..3 {
        undo(&mut writer);
    }
    assert_eq!(content(&writer.snapshot()), s1);
    assert_nothing_to_undo(&mut writer);
}

#[test]
fn reducing_depth_trims() {
    let (mut writer, a, _, _) = writer();
    let mut states = vec![content(&writer.snapshot())];
    for n in 1..=4 {
        set_prefix(&mut writer, a, n);
        states.push(content(&writer.snapshot()));
    }
    undo(&mut writer);
    assert_eq!(lens(&writer), (3, 1));
    // The undo stack keeps the newest entries.
    writer.set_undo_depth(2);
    assert_eq!(writer.undo_depth(), 2);
    assert_eq!(lens(&writer), (2, 1));
    undo(&mut writer);
    undo(&mut writer);
    assert_eq!(content(&writer.snapshot()), states[1]);
    assert_nothing_to_undo(&mut writer);
    // The redo stack keeps the entries nearest to the present; it never holds more than the depth either.
    assert_eq!(lens(&writer), (0, 2));
    writer.set_undo_depth(1);
    assert_eq!(lens(&writer), (0, 1));
    redo(&mut writer);
    assert_eq!(content(&writer.snapshot()), states[2]);
    assert_nothing_to_redo(&mut writer);
}

#[test]
fn depth_zero_disables_undo() {
    let (mut writer, a, _, _) = writer();
    set_prefix(&mut writer, a, 1);
    undo(&mut writer);
    set_prefix(&mut writer, a, 2);
    set_prefix(&mut writer, a, 3);
    undo(&mut writer);
    assert_eq!(lens(&writer), (1, 1));
    writer.set_undo_depth(0);
    assert_eq!(writer.undo_state(), UndoState::default());
    set_prefix(&mut writer, a, 4);
    assert_eq!(writer.undo_state(), UndoState::default());
    assert_nothing_to_undo(&mut writer);
    assert_nothing_to_redo(&mut writer);
    // Turned on again, undo starts from the present.
    writer.set_undo_depth(DEFAULT_UNDO_DEPTH);
    let s4 = content(&writer.snapshot());
    set_prefix(&mut writer, a, 5);
    undo(&mut writer);
    assert_eq!(content(&writer.snapshot()), s4);
    assert_nothing_to_undo(&mut writer);
}

#[test]
fn new_change_clears_redo() {
    let (mut writer, a, _, _) = writer();
    set_prefix(&mut writer, a, 1);
    set_prefix(&mut writer, a, 2);
    undo(&mut writer);
    assert_eq!(lens(&writer), (1, 1));
    set_prefix(&mut writer, a, 3);
    assert_eq!(lens(&writer), (2, 0));
    assert_nothing_to_redo(&mut writer);
}

#[test]
fn ineffective_and_non_undoable_transactions_are_no_steps() {
    let (mut writer, a, b, ro) = writer();
    set_prefix(&mut writer, a, 1);
    set_prefix(&mut writer, a, 2);
    undo(&mut writer);
    let state = writer.undo_state();
    assert_eq!((state.undo_len, state.redo_len), (1, 1));

    // Without effect: no commands, the same value again, a change and back.
    labeled(&mut writer, "Empty", vec![]);
    let x = key_of(&writer.snapshot(), a, &declare_class("A"));
    labeled(
        &mut writer,
        "Same",
        vec![Command::ReplaceComponent {
            id: x,
            component: declare_class("A"),
        }],
    );
    labeled(
        &mut writer,
        "Back and forth",
        vec![
            Command::RemovePrefix {
                doc: a,
                prefix: "x".to_owned(),
            },
            Command::SetPrefix {
                doc: a,
                prefix: "x".to_owned(),
                namespace: format!("{EX}1#"),
            },
        ],
    );
    // Only the current ontology.
    labeled(
        &mut writer,
        "Current",
        vec![Command::SetCurrentOntology { doc: Some(b) }],
    );
    // Loading.
    writer.add_document(
        Utf8PathBuf::from("o3.ofn"),
        Editable::default(),
        ontology(3, &["E"]),
    );
    // Rejected.
    reject(
        &mut writer,
        vec![Command::AddComponent {
            doc: ro,
            component: declare_class("X"),
        }],
    );
    assert_eq!(writer.undo_state(), state);
    redo(&mut writer);
    assert_eq!(lens(&writer), (2, 0));
}

#[test]
fn current_ontology_is_not_undone() {
    let (mut writer, a, b, _) = writer();
    assert_eq!(writer.snapshot().current_ontology(), None);
    let s0 = model(&writer);
    labeled(
        &mut writer,
        "Add X and switch",
        vec![
            Command::SetCurrentOntology { doc: Some(b) },
            Command::AddComponent {
                doc: a,
                component: declare_class("X"),
            },
        ],
    );
    let s1 = model(&writer);
    let undone = undo(&mut writer);
    assert!(!undone.changed.current_ontology);
    assert_eq!(model(&writer), s0);
    assert_eq!(writer.snapshot().current_ontology(), Some(b));

    labeled(
        &mut writer,
        "Switch",
        vec![Command::SetCurrentOntology { doc: Some(a) }],
    );
    let redone = redo(&mut writer);
    assert!(!redone.changed.current_ontology);
    assert_eq!(model(&writer), s1);
    assert_eq!(writer.snapshot().current_ontology(), Some(a));
}

#[test]
fn undo_after_rebased_task_change() {
    let (mut writer, a, b, _) = writer();
    let s0 = content(&writer.snapshot());
    // A task plans on r0 while the user edits; the writer rebases its transaction.
    let planned_on = writer.revision();
    add(&mut writer, a, "User");
    let s1 = content(&writer.snapshot());
    let task = Transaction {
        label: "Task".into(),
        commands: vec![Command::AddComponent {
            doc: b,
            component: declare_class("Task"),
        }],
        expected: planned_on,
    };
    assert!(writer.apply(task).is_ok());
    assert_eq!(writer.undo_state().undo.as_deref(), Some("Task"));
    assert_eq!(undo(&mut writer).inverse.label, "Task");
    assert_eq!(content(&writer.snapshot()), s1);
    assert_eq!(undo(&mut writer).inverse.label, "Add User");
    assert_eq!(content(&writer.snapshot()), s0);
}

#[test]
fn nothing_to_undo_returns_none() {
    let (mut writer, _, _, _) = writer();
    let revision = writer.revision();
    assert_eq!(
        writer.undo_state(),
        UndoState {
            depth: DEFAULT_UNDO_DEPTH,
            ..UndoState::default()
        }
    );
    assert_nothing_to_undo(&mut writer);
    assert_nothing_to_redo(&mut writer);
    assert_eq!(writer.revision(), revision);
}

// --- Labels and ids ---

#[test]
fn label_survives_undo_and_redo() {
    let (mut writer, a, _, _) = writer();
    let label = "Rename `ToolWear` → `ToolCondition` (2 changes in 1 file)";
    labeled(
        &mut writer,
        label,
        vec![Command::SetPrefix {
            doc: a,
            prefix: "x".to_owned(),
            namespace: format!("{EX}x#"),
        }],
    );
    assert_eq!(
        writer.undo_state(),
        UndoState {
            undo: Some(label.into()),
            redo: None,
            undo_len: 1,
            redo_len: 0,
            depth: DEFAULT_UNDO_DEPTH,
            undo_external: None,
            redo_external: None,
        }
    );
    assert_eq!(undo(&mut writer).inverse.label, label);
    assert_eq!(
        writer.undo_state(),
        UndoState {
            undo: None,
            redo: Some(label.into()),
            undo_len: 0,
            redo_len: 1,
            depth: DEFAULT_UNDO_DEPTH,
            undo_external: None,
            redo_external: None,
        }
    );
    assert_eq!(redo(&mut writer).inverse.label, label);
    assert_eq!(writer.undo_state().undo.as_deref(), Some(label));
}

#[test]
fn redo_restores_same_ids() {
    let (mut writer, a, b, _) = writer();
    let a_decl = key_of(&writer.snapshot(), a, &declare_class("A"));
    let x = add(&mut writer, a, "X");
    let moved = labeled(
        &mut writer,
        "Move",
        vec![Command::MoveComponents {
            ids: vec![a_decl],
            to: b,
        }],
    )
    .created[0];
    labeled(
        &mut writer,
        "Remove X",
        vec![Command::RemoveComponent { id: x }],
    );
    let after = content(&writer.snapshot());
    for _ in 0..3 {
        undo(&mut writer);
    }
    assert!(writer.snapshot().component(a_decl).is_some());
    assert!(writer.snapshot().component(x).is_none());
    redo(&mut writer);
    assert_eq!(writer.snapshot().component(x), Some(&*declare_class("X")));
    redo(&mut writer);
    assert_eq!(
        writer.snapshot().component(moved),
        Some(&*declare_class("A"))
    );
    redo(&mut writer);
    assert_eq!(content(&writer.snapshot()), after);
}

// --- Forgetting after external changes ---

#[test]
fn forget_removes_entries_of_documents() {
    let (mut writer, a, b, _) = writer();
    add(&mut writer, a, "A1");
    add(&mut writer, b, "B1");
    add(&mut writer, a, "A2");
    undo(&mut writer);
    assert_eq!(lens(&writer), (2, 1));
    assert_eq!(writer.forget_undo(&BTreeSet::from([a])), 2);
    assert_eq!(lens(&writer), (1, 0));
    assert_eq!(writer.forget_undo(&BTreeSet::from([a])), 0);
    assert_eq!(writer.forget_undo(&BTreeSet::new()), 0);
}

#[test]
fn undo_still_possible_for_other_documents() {
    let (mut writer, a, b, _) = writer();
    add(&mut writer, a, "A1");
    let before_b = content(&writer.snapshot());
    add(&mut writer, b, "B1");
    add(&mut writer, a, "A2");
    let after = content(&writer.snapshot());
    writer.forget_undo(&BTreeSet::from([a]));
    assert_eq!(undo(&mut writer).inverse.label, "Add B1");
    assert_nothing_to_undo(&mut writer);
    // A2 stays; only B1 is gone.
    let mut expected = before_b;
    expected.docs.insert(a, after.docs[&a].clone());
    assert_eq!(content(&writer.snapshot()), expected);
    redo(&mut writer);
    assert_eq!(content(&writer.snapshot()), after);
}

#[test]
fn forget_follows_multi_document_entries() {
    // A forgotten entry that spans documents stays in effect in all of them, so older entries of those
    // documents (and redo entries beyond it) can no longer be undone (redone) and go too.
    let setup = |writer: &mut Writer, a: DocId, b: DocId| {
        let y = add(writer, b, "Y");
        labeled(
            writer,
            "Move Y",
            vec![Command::MoveComponents {
                ids: vec![y],
                to: a,
            }],
        );
        add(writer, b, "Z");
    };

    let (mut writer, a, b, _) = writer();
    let s0 = content(&writer.snapshot());
    setup(&mut writer, a, b);
    assert_eq!(writer.forget_undo(&BTreeSet::from([a])), 2);
    assert_eq!(undo(&mut writer).inverse.label, "Add Z");
    assert_nothing_to_undo(&mut writer);
    assert_ne!(content(&writer.snapshot()), s0);

    let (mut writer, a, b, _) = self::writer();
    let s0 = content(&writer.snapshot());
    setup(&mut writer, a, b);
    for _ in 0..3 {
        undo(&mut writer);
    }
    assert_eq!(content(&writer.snapshot()), s0);
    assert_eq!(writer.forget_undo(&BTreeSet::from([a])), 2);
    assert_eq!(redo(&mut writer).inverse.label, "Add Y");
    assert_nothing_to_redo(&mut writer);
}

// --- Coalescing input ---

#[test]
fn inputs_within_pause_merge() {
    let (mut writer, a, _, _) = writer();
    let s0 = content(&writer.snapshot());
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    let t0 = Instant::now();
    type_in(&mut writer, id, "Ab", "tab:1", t0);
    type_in(&mut writer, id, "Abc", "tab:1", ms(t0, 400));
    // Exactly the pause after the last input still merges.
    type_in(
        &mut writer,
        id,
        "Abcd",
        "tab:1",
        ms(t0, 400) + COALESCE_PAUSE,
    );
    // An input that claims to be earlier than the last one counts as no pause.
    type_in(&mut writer, id, "Abcde", "tab:1", ms(t0, 100));
    assert_eq!(COALESCE_PAUSE, Duration::from_secs(1));
    assert_eq!(
        writer.undo_state(),
        UndoState {
            undo: Some("Type Ab".into()),
            redo: None,
            undo_len: 1,
            redo_len: 0,
            depth: DEFAULT_UNDO_DEPTH,
            undo_external: None,
            redo_external: None,
        }
    );
    undo(&mut writer);
    assert_eq!(content(&writer.snapshot()), s0);
    assert_nothing_to_undo(&mut writer);
}

#[test]
fn pause_over_one_second_starts_new_step() {
    let (mut writer, a, _, _) = writer();
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    let t0 = Instant::now();
    type_in(&mut writer, id, "Ab", "tab:1", t0);
    let s1 = content(&writer.snapshot());
    type_in(
        &mut writer,
        id,
        "Abc",
        "tab:1",
        t0 + COALESCE_PAUSE + Duration::from_millis(1),
    );
    assert_eq!(lens(&writer), (2, 0));
    undo(&mut writer);
    assert_eq!(content(&writer.snapshot()), s1);
}

#[test]
fn other_key_starts_new_step() {
    let (mut writer, a, _, _) = writer();
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    let t0 = Instant::now();
    type_in(&mut writer, id, "Ab", "tab:1", t0);
    // Next line.
    type_in(&mut writer, id, "Abc", "tab:2", ms(t0, 100));
    assert_eq!(lens(&writer), (2, 0));
    // Back on the first line: the older entry is not open any more.
    type_in(&mut writer, id, "Abcd", "tab:1", ms(t0, 200));
    assert_eq!(lens(&writer), (3, 0));
}

#[test]
fn undo_redo_or_other_transaction_closes_group() {
    let t0 = Instant::now();

    // Another transaction.
    let (mut writer, a, b, _) = writer();
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    type_in(&mut writer, id, "Ab", "k", t0);
    set_prefix(&mut writer, b, 1);
    type_in(&mut writer, id, "Abc", "k", ms(t0, 100));
    assert_eq!(lens(&writer), (3, 0));

    // Undo: no merging with the entry below, though it has the same key.
    let (mut writer, a, _, _) = self::writer();
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    type_in(&mut writer, id, "Ab", "k", t0);
    type_in(&mut writer, id, "Abc", "other", ms(t0, 100));
    undo(&mut writer);
    type_in(&mut writer, id, "Abd", "k", ms(t0, 200));
    assert_eq!(lens(&writer), (2, 0));

    // Redo.
    let (mut writer, a, _, _) = self::writer();
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    type_in(&mut writer, id, "Ab", "k", t0);
    type_in(&mut writer, id, "Abc", "k", ms(t0, 1500));
    undo(&mut writer);
    redo(&mut writer);
    type_in(&mut writer, id, "Abcd", "k", ms(t0, 1600));
    assert_eq!(lens(&writer), (3, 0));

    // Forgetting, even if it removes nothing.
    let (mut writer, a, b, _) = self::writer();
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    type_in(&mut writer, id, "Ab", "k", t0);
    assert_eq!(writer.forget_undo(&BTreeSet::from([b])), 0);
    type_in(&mut writer, id, "Abc", "k", ms(t0, 100));
    assert_eq!(lens(&writer), (2, 0));

    // Neither an input without effect, the current ontology, loading nor a rejection close the group.
    let (mut writer, a, b, ro) = self::writer();
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    type_in(&mut writer, id, "Ab", "k", t0);
    type_in(&mut writer, id, "Ab", "k", ms(t0, 100));
    labeled(
        &mut writer,
        "Current",
        vec![Command::SetCurrentOntology { doc: Some(b) }],
    );
    writer.add_document(
        Utf8PathBuf::from("o3.ofn"),
        Editable::default(),
        ontology(3, &["E"]),
    );
    reject(
        &mut writer,
        vec![Command::AddComponent {
            doc: ro,
            component: declare_class("X"),
        }],
    );
    type_in(&mut writer, id, "Abc", "k", ms(t0, 200));
    assert_eq!(lens(&writer), (1, 0));
}

#[test]
fn merged_step_undoes_and_redoes_with_same_ids() {
    let (mut writer, a, b, _) = writer();
    let s0 = content(&writer.snapshot());
    let a_decl = key_of(&writer.snapshot(), a, &declare_class("A"));
    let t0 = Instant::now();
    let coalesce = |at| Coalesce {
        key: "k".to_owned(),
        at,
    };
    let inputs = [
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
        vec![Command::RemoveComponent { id: a_decl }],
        vec![Command::MoveComponents {
            ids: vec![key_of(&writer.snapshot(), a, &declare_class("B"))],
            to: b,
        }],
    ];
    for (n, commands) in inputs.into_iter().enumerate() {
        let tx = tx(&writer, commands);
        assert!(
            writer
                .apply_coalesced(tx, coalesce(ms(t0, 100 * n as u64)))
                .is_ok()
        );
    }
    let after = content(&writer.snapshot());
    assert_eq!(lens(&writer), (1, 0));
    undo(&mut writer);
    assert_eq!(content(&writer.snapshot()), s0);
    redo(&mut writer);
    assert_eq!(content(&writer.snapshot()), after);
    undo(&mut writer);
    assert_eq!(content(&writer.snapshot()), s0);
}

#[test]
fn net_zero_input_is_skipped_by_undo() {
    let (mut writer, a, _, _) = writer();
    let s0 = content(&writer.snapshot());
    set_prefix(&mut writer, a, 1);
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    let t0 = Instant::now();
    type_in(&mut writer, id, "Ab", "k", t0);
    type_in(&mut writer, id, "A", "k", ms(t0, 100));
    assert_eq!(lens(&writer), (2, 0));
    let revision = writer.revision();
    // The typed entry does nothing; undo drops it and undoes the prefix.
    assert_eq!(undo(&mut writer).inverse.label, "Prefix 1");
    assert_eq!(writer.revision(), Revision::from_raw(revision.raw() + 1));
    assert_eq!(content(&writer.snapshot()), s0);
    assert_eq!(lens(&writer), (0, 1));
}

#[test]
fn undo_stops_at_an_external_step_below_input_without_effect() {
    let (mut writer, a, _, _) = writer();
    set_prefix(&mut writer, a, 1);
    writer.record_external("Delete x.ttl".into(), 7, true);
    let id = key_of(&writer.snapshot(), a, &declare_class("A"));
    let t0 = Instant::now();
    type_in(&mut writer, id, "Ab", "k", t0);
    type_in(&mut writer, id, "A", "k", ms(t0, 100));
    assert_eq!(writer.reserve_external(Side::Undo), None);
    let prefixed = content(&writer.snapshot());
    // The typed entry goes; the step on files is left to its caller, the prefix stays.
    assert!(writer.undo().unwrap_or_else(|e| panic!("{e}")).is_none());
    assert_eq!(content(&writer.snapshot()), prefixed);
    assert_eq!(writer.reserve_external(Side::Undo).map(|(t, _)| t), Some(7));
    writer.finish_external(Side::Undo, 7, &"Delete x.ttl".into(), true);
    assert_eq!(undo(&mut writer).inverse.label, "Prefix 1");
    assert_eq!(lens(&writer), (0, 2));
}

// --- Property: undo and redo follow a reference model ---

/// One step of the property test.
#[derive(Clone, Debug)]
enum Op {
    /// A transaction, maybe based on an older revision.
    Apply(Vec<Spec>, Base),
    /// Input in the source view under key `usize`, `i64` milliseconds after the last input.
    Input(Vec<Spec>, usize, i64),
    Undo,
    Redo,
    Depth(usize),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (prop::collection::vec(spec(), 0..4), base()).prop_map(|(s, b)| Op::Apply(s, b)),
        4 => (
            prop::collection::vec(spec(), 1..3),
            0..2usize,
            prop_oneof![Just(-300i64), Just(0), Just(400), Just(1000), Just(1001), Just(3000)],
        )
            .prop_map(|(s, k, d)| Op::Input(s, k, d)),
        3 => Just(Op::Undo),
        2 => Just(Op::Redo),
        1 => prop_oneof![0..6usize, Just(DEFAULT_UNDO_DEPTH)].prop_map(Op::Depth),
    ]
}

/// What undo and redo must do: the model states before each undo step and after each redo step, and the open
/// group as (key, time of the last input).
struct Reference {
    past: Vec<Content>,
    future: Vec<Content>,
    open: Option<(String, Instant)>,
    depth: usize,
}

impl Reference {
    fn applied(&mut self, before: Content, coalesce: Option<Coalesce>) {
        self.future.clear();
        if self.depth == 0 {
            self.open = None;
            return;
        }
        if let (Some(c), Some((key, last))) = (&coalesce, &self.open)
            && c.key == *key
            && c.at.saturating_duration_since(*last) <= COALESCE_PAUSE
            && !self.past.is_empty()
        {
            self.open = Some((c.key.clone(), c.at));
            return;
        }
        push_bounded(&mut self.past, before, self.depth);
        self.open = coalesce.map(|c| (c.key, c.at));
    }

    /// Moves from `from` to `to` like undo (or redo, swapped): skips entries that would change nothing.
    fn step(
        from: &mut Vec<Content>,
        to: &mut Vec<Content>,
        now: Content,
        depth: usize,
    ) -> Option<Content> {
        while let Some(state) = from.pop() {
            if state != now {
                push_bounded(to, now, depth);
                return Some(state);
            }
        }
        None
    }

    fn set_depth(&mut self, depth: usize) {
        self.depth = depth;
        for stack in [&mut self.past, &mut self.future] {
            let excess = stack.len().saturating_sub(depth);
            stack.drain(..excess);
        }
        if self.past.is_empty() {
            self.open = None;
        }
    }
}

fn push_bounded(stack: &mut Vec<Content>, state: Content, depth: usize) {
    stack.push(state);
    if stack.len() > depth {
        stack.remove(0);
    }
}

/// Runs ops against a writer and the reference, checking every state on the way.
struct Harness {
    writer: Writer,
    reference: Reference,
    docs: [DocId; DOCS],
    seen: Vec<AxiomId>,
    t0: Instant,
    clock: u64,
}

impl Harness {
    fn new() -> Harness {
        let (writer, a, b, ro) = writer();
        Harness {
            writer,
            reference: Reference {
                past: Vec::new(),
                future: Vec::new(),
                open: None,
                depth: DEFAULT_UNDO_DEPTH,
            },
            docs: doc_slots(a, b, ro),
            seen: Vec::new(),
            t0: Instant::now(),
            clock: 10_000,
        }
    }

    fn run(&mut self, n: usize, op: &Op) -> Result<(), TestCaseError> {
        match op {
            Op::Apply(specs, base) => {
                let commands = resolve(&self.writer, &self.docs, &mut self.seen, specs);
                let tx = Transaction {
                    label: format!("op {n}").into(),
                    commands,
                    expected: expected(base, self.writer.revision()),
                };
                self.apply(tx, None);
            }
            Op::Input(specs, key, delta) => {
                self.clock = self.clock.saturating_add_signed(*delta);
                let coalesce = Coalesce {
                    key: format!("key {key}"),
                    at: self.t0 + Duration::from_millis(self.clock),
                };
                let commands = resolve(&self.writer, &self.docs, &mut self.seen, specs);
                let tx = Transaction {
                    label: format!("op {n}").into(),
                    commands,
                    expected: self.writer.revision(),
                };
                self.apply(tx, Some(coalesce));
            }
            Op::Undo => self.undo_redo(true)?,
            Op::Redo => self.undo_redo(false)?,
            Op::Depth(depth) => {
                self.writer.set_undo_depth(*depth);
                self.reference.set_depth(*depth);
            }
        }
        let state = self.writer.undo_state();
        prop_assert_eq!(
            (state.undo_len, state.redo_len),
            (self.reference.past.len(), self.reference.future.len()),
            "after op {}: {:?}",
            n,
            op
        );
        assert_consistent(&self.writer.snapshot());
        Ok(())
    }

    fn apply(&mut self, tx: Transaction, coalesce: Option<Coalesce>) {
        let before = model(&self.writer);
        let result = match &coalesce {
            Some(c) => self.writer.apply_coalesced(tx, c.clone()),
            None => self.writer.apply(tx),
        };
        // A rejection, a transaction without effect or one that only sets the current ontology is no step.
        if result.is_ok() && model(&self.writer) != before {
            self.reference.applied(before, coalesce);
        }
    }

    fn undo_redo(&mut self, undo: bool) -> Result<(), TestCaseError> {
        let now = model(&self.writer);
        let current = self.writer.snapshot().current_ontology();
        let reference = &mut self.reference;
        let (from, to) = if undo {
            (&mut reference.past, &mut reference.future)
        } else {
            (&mut reference.future, &mut reference.past)
        };
        let expected = Reference::step(from, to, now.clone(), reference.depth);
        reference.open = None;
        let result = if undo {
            self.writer.undo()
        } else {
            self.writer.redo()
        };
        match (result, expected) {
            (Ok(None), None) => prop_assert_eq!(&model(&self.writer), &now),
            (Ok(Some(applied)), Some(state)) => {
                prop_assert!(!applied.changed.is_empty());
                prop_assert_eq!(&model(&self.writer), &state);
            }
            (result, expected) => prop_assert!(
                false,
                "undo {}: got {:?}, expected a step: {}",
                undo,
                result,
                expected.is_some()
            ),
        }
        prop_assert_eq!(self.writer.snapshot().current_ontology(), current);
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn undo_redo_follows_reference(ops in prop::collection::vec(op(), 1..40)) {
        let mut harness = Harness::new();
        for (n, op) in ops.iter().enumerate() {
            harness.run(n, op)?;
        }
        // Undo everything, then redo everything: the reference checks each state on the way, ids included, so
        // this ends at the oldest and then the newest state the stack can reach.
        for op in [Op::Undo, Op::Redo] {
            let len = |h: &Harness| match op {
                Op::Undo => h.writer.undo_state().undo_len,
                _ => h.writer.undo_state().redo_len,
            };
            while len(&harness) > 0 {
                harness.run(ops.len(), &op)?;
            }
            harness.run(ops.len(), &op)?;
        }
        prop_assert_eq!(harness.writer.undo_state().redo_len, 0);
    }
}

#[test]
fn external_step_keeps_order() {
    // An external step sits between transactions; undo and redo leave it to its caller, who reserves it, does its work
    // and ends the reservation.
    let (mut writer, doc, _, _) = writer();
    add(&mut writer, doc, "First");
    writer.record_external("Delete x.ttl".into(), 7, true);
    add(&mut writer, doc, "Second");
    assert_eq!(writer.reserve_external(Side::Undo), None);
    assert_eq!(undo(&mut writer).inverse.label, "Add Second");
    assert_eq!(writer.undo_state().undo_external, Some(7));
    let revision = writer.snapshot().revision();
    assert!(
        writer.undo().unwrap_or_else(|e| panic!("{e}")).is_none(),
        "its work is the caller's"
    );
    let reserved = writer.reserve_external(Side::Undo);
    assert_eq!(reserved, Some((7, "Delete x.ttl".into())));
    assert_eq!(
        writer.reserve_external(Side::Undo),
        None,
        "reserved already"
    );
    writer.finish_external(Side::Undo, 7, &"Delete x.ttl".into(), true);
    assert_eq!(
        writer.snapshot().revision(),
        revision,
        "the model did not change"
    );
    assert_eq!(writer.undo_state().redo_external, Some(7));
    assert_eq!(undo(&mut writer).inverse.label, "Add First");
    assert_eq!(redo(&mut writer).inverse.label, "Add First");
    assert_eq!(writer.reserve_external(Side::Redo).map(|(t, _)| t), Some(7));
    writer.finish_external(Side::Redo, 7, &"Delete x.ttl".into(), true);
    assert_eq!(writer.undo_state().undo_external, Some(7));
    // Forgetting the document keeps the external step.
    writer.forget_undo(&BTreeSet::from([doc]));
    assert_eq!(writer.undo_state().undo_external, Some(7));
    assert!(writer.take_dropped_external().is_empty());
}

#[test]
fn a_reserved_external_step_is_placed_by_its_end() {
    let (mut writer, doc, _, _) = writer();
    writer.record_external("Delete a".into(), 1, true);
    // Undone while a new step came: it goes, for that step came after its work.
    writer.reserve_external(Side::Undo);
    add(&mut writer, doc, "New");
    writer.finish_external(Side::Undo, 1, &"Delete a".into(), true);
    assert_eq!(writer.undo_state().undo_len, 1);
    assert_eq!(writer.undo_state().redo_len, 0);
    assert_eq!(writer.take_dropped_external(), vec![1]);
    // Redone while a new step cleared the redo stack: kept as a step that can be undone, not dropped meanwhile.
    writer.record_external("Delete b".into(), 2, true);
    writer.reserve_external(Side::Undo);
    writer.finish_external(Side::Undo, 2, &"Delete b".into(), true);
    writer.reserve_external(Side::Redo);
    add(&mut writer, doc, "Newer");
    assert!(writer.take_dropped_external().is_empty());
    writer.finish_external(Side::Redo, 2, &"Delete b".into(), true);
    assert_eq!(writer.undo_state().undo_external, Some(2));
    assert!(writer.take_dropped_external().is_empty());
    // Failed: it stays; failed after it was dropped: it goes then.
    writer.reserve_external(Side::Undo);
    writer.finish_external(Side::Undo, 2, &"Delete b".into(), false);
    assert_eq!(writer.undo_state().undo_external, Some(2));
    writer.reserve_external(Side::Undo);
    writer.set_undo_depth(0);
    assert!(writer.take_dropped_external().is_empty());
    writer.finish_external(Side::Undo, 2, &"Delete b".into(), false);
    assert_eq!(writer.take_dropped_external(), vec![2]);
}

#[test]
fn dropped_external_steps_are_reported() {
    let (mut writer, doc, _, _) = writer();
    writer.set_undo_depth(1);
    writer.record_external("Delete a".into(), 1, true);
    writer.record_external("Delete b".into(), 2, true);
    assert_eq!(writer.take_dropped_external(), vec![1], "trimmed");
    writer.reserve_external(Side::Undo);
    writer.finish_external(Side::Undo, 2, &"Delete b".into(), true);
    add(&mut writer, doc, "New");
    assert_eq!(writer.take_dropped_external(), vec![2], "redo cleared");
    writer.set_undo_depth(0);
    writer.record_external("Delete c".into(), 3, true);
    assert_eq!(writer.take_dropped_external(), vec![3], "undo off");
    // Undo turned on after the step kept nothing: it is not recorded.
    writer.set_undo_depth(5);
    writer.record_external("Delete d".into(), 4, false);
    assert_eq!(writer.take_dropped_external(), vec![4]);
    assert_eq!(writer.undo_state().undo_len, 0);
}

#[test]
fn a_new_history_ends_a_reservation() {
    let (mut writer, _, _, _) = writer();
    writer.record_external("Delete a".into(), 1, true);
    writer.reserve_external(Side::Undo);
    writer.finish_external(Side::Undo, 1, &"Delete a".into(), true);
    assert!(writer.reserve_external(Side::Redo).is_some());
    // The project closes while the step is redone: the next project gets nothing of it.
    writer.new_history();
    assert!(writer.take_dropped_external().is_empty());
    writer.finish_external(Side::Redo, 1, &"Delete a".into(), true);
    assert_eq!(writer.take_dropped_external(), vec![1]);
    assert_eq!(writer.undo_state().undo_len, 0);
    // A new reservation is possible.
    writer.record_external("Delete b".into(), 2, true);
    assert!(writer.reserve_external(Side::Undo).is_some());
}

/// Applies `step`, then undoes it, redoes it and undoes it again: each time the state is what it was.
fn there_and_back(writer: &mut Writer, step: Command) {
    let before = content(&writer.snapshot());
    apply(writer, vec![step.clone()]);
    let after = content(&writer.snapshot());
    undo(writer);
    assert_eq!(content(&writer.snapshot()), before, "{step:?}");
    redo(writer);
    assert_eq!(content(&writer.snapshot()), after, "{step:?}");
    undo(writer);
}

#[test]
fn undo_restores_a_loaded_prefix_no_one_could_enter() {
    let text = format!(
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
         xmlns:owl=\"http://www.w3.org/2002/07/owl#\" xmlns:rel=\"onto#\">\n  \
         <owl:Ontology rdf:about=\"{EX}o\"/>\n</rdf:RDF>\n"
    );
    let mut writer = Writer::new();
    let doc = input::read_document(&mut writer, model::Format::RdfXml, &text);
    assert_eq!(
        content(&writer.snapshot()).docs[&doc]
            .prefixes
            .get("rel")
            .map(String::as_str),
        Some("onto#"),
        "the relative namespace is loaded as it is"
    );
    let set = |namespace: &str| Command::SetPrefix {
        doc,
        prefix: "rel".to_owned(),
        namespace: namespace.to_owned(),
    };
    let remove = Command::RemovePrefix {
        doc,
        prefix: "rel".to_owned(),
    };
    for step in [remove, set(&format!("{EX}rel#"))] {
        there_and_back(&mut writer, step);
        assert_eq!(input::text_of(&writer, doc), text);
    }
    // What is entered stays strict.
    assert!(matches!(
        reject(&mut writer, vec![set("other#")]),
        commands::Rejection::Invalid(_)
    ));
}
