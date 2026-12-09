//! Property test: applying a transaction and then its inverse gives the starting
//! state; a rejected transaction changes nothing.

use commands::Transaction;
use proptest::prelude::*;

mod common;

use common::generate::*;
use common::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn apply_then_inverse_restores_state(
        transactions in prop::collection::vec(transaction(), 1..12)
    ) {
        let (mut writer, a, b, ro) = writer();
        let docs = doc_slots(a, b, ro);
        let mut seen = Vec::new();
        for (specs, base) in &transactions {
            let commands = resolve(&writer, &docs, &mut seen, specs);
            let start = writer.revision();
            let expected = expected(base, start);
            let before = content(&writer.snapshot());
            let tx = Transaction { label: "random".to_owned(), commands, expected };
            match writer.apply(tx.clone()) {
                Err(_) => {
                    // A rejected transaction changes nothing.
                    prop_assert_eq!(writer.revision(), start);
                    prop_assert_eq!(&content(&writer.snapshot()), &before);
                    prop_assert_eq!(&content(&writer.snapshots().latest()), &before);
                }
                Ok(applied) if applied.changed.is_empty() => {
                    prop_assert_eq!(applied.revision, start);
                    prop_assert_eq!(writer.revision(), start);
                    prop_assert_eq!(&content(&writer.snapshot()), &before);
                }
                Ok(applied) => {
                    prop_assert_eq!(applied.revision.raw(), start.raw() + 1);
                    prop_assert_eq!(writer.snapshots().latest().revision(), applied.revision);
                    let after = content(&writer.snapshot());
                    prop_assert_ne!(&after, &before);
                    for id in &applied.created {
                        prop_assert!(writer.snapshot().component(*id).is_some());
                    }
                    prop_assert_eq!(&applied.inverse.label, &tx.label);
                    // Undo restores the starting state ...
                    let undone = writer.apply(applied.inverse.clone());
                    prop_assert!(undone.is_ok(), "inverse rejected: {:?} for {:?}", undone, tx);
                    prop_assert_eq!(&content(&writer.snapshot()), &before, "undo of {:?}", tx);
                    assert_consistent(&writer.snapshot());
                    // ... and redo the state after, with the same ids.
                    let Ok(undone) = undone else { unreachable!() };
                    let redone = writer.apply(undone.inverse.clone());
                    prop_assert!(redone.is_ok(), "redo rejected: {:?} for {:?}", redone, tx);
                    prop_assert_eq!(&content(&writer.snapshot()), &after, "redo of {:?}", tx);
                }
            }
            assert_consistent(&writer.snapshot());
        }
    }
}
