//! The writer: transactions, inverses, rebase and validation.

use std::sync::Arc;
use std::sync::mpsc;
use std::thread;

use commands::{
    ChangeSet, Command, ConflictCause, Rejection, Touch, Transaction, Violation, ViolationKind,
    Writer,
};
use horned_owl::model::Build;
use model::wellformed::Malformed;
use model::{
    AxiomId, AxiomKey, Comp, Component, DocId, OntologyId, ReadOnly, ReadOnlyReason, Revision,
};

mod common;

use common::*;

fn violation(command: usize, kind: ViolationKind) -> Rejection {
    Rejection::Invalid(vec![Violation { command, kind }])
}

fn ontology_id(iri: Option<&str>, viri: Option<&str>) -> Arc<Comp> {
    let b = Build::new_arc();
    Arc::new(
        Component::from(OntologyId {
            iri: iri.map(|i| b.iri(format!("{EX}{i}"))),
            viri: viri.map(|i| b.iri(format!("{EX}{i}"))),
        })
        .into(),
    )
}

fn header(writer: &Writer, doc: DocId) -> Vec<(AxiomKey, OntologyId)> {
    let snapshot = writer.snapshot();
    match snapshot.document(doc) {
        Some(document) => document
            .store()
            .ontology_ids()
            .map(|(key, id)| (key, id.clone()))
            .collect(),
        None => panic!("no {doc}"),
    }
}

// --- Atomic transactions ---

#[test]
fn transaction_is_atomic() {
    let (mut writer, a, b, _) = writer();
    let before = writer.snapshot();
    let a_decl = key_of(&before, a, &declare_class("A"));
    let rejection = reject(
        &mut writer,
        vec![
            Command::AddComponent {
                doc: a,
                component: sub_class_of("A", "B"),
            },
            Command::RemoveComponent { id: a_decl },
            // C is declared in `b`, not in `a`.
            Command::AddComponent {
                doc: b,
                component: declare_class("C"),
            },
        ],
    );
    assert_eq!(
        rejection,
        violation(
            2,
            ViolationKind::Duplicate {
                existing: key_of(&before, b, &declare_class("C"))
            }
        )
    );
    assert_eq!(writer.revision(), before.revision());
    assert_eq!(content(&writer.snapshot()), content(&before));
    assert_eq!(content(&writer.snapshots().latest()), content(&before));
    assert_consistent(&writer.snapshot());
}

#[test]
fn later_commands_see_earlier_ones() {
    let (mut writer, a, _, _) = writer();
    let before = writer.snapshot();
    let a_decl = key_of(&before, a, &declare_class("A"));
    // Remove and restore the same id, replace it, then add the old value anew: each step needs the one before.
    let applied = apply(
        &mut writer,
        vec![
            Command::RemoveComponent { id: a_decl },
            Command::RestoreComponent {
                id: a_decl,
                component: declare_class("A"),
            },
            Command::ReplaceComponent {
                id: a_decl,
                component: sub_class_of("A", "B"),
            },
            Command::AddComponent {
                doc: a,
                component: declare_class("A"),
            },
        ],
    );
    assert_eq!(applied.created.len(), 1);
    assert_eq!(applied.changed.replaced, [a_decl].into());
    let after = writer.snapshot();
    assert_eq!(after.component(a_decl), Some(&*sub_class_of("A", "B")));
    assert_eq!(
        after.component(applied.created[0]),
        Some(&*declare_class("A"))
    );
    // Removing an id that a later command needs fails at that command.
    let rejection = reject(
        &mut writer,
        vec![
            Command::RemoveComponent {
                id: applied.created[0],
            },
            Command::RemoveComponent {
                id: applied.created[0],
            },
        ],
    );
    assert_eq!(
        rejection,
        violation(1, ViolationKind::UnknownComponent(applied.created[0]))
    );
}

#[test]
fn ineffective_transaction_creates_no_revision() {
    let (mut writer, a, _, _) = writer();
    let before = writer.snapshot();
    let a_decl = key_of(&before, a, &declare_class("A"));
    let cases = vec![
        vec![],
        vec![Command::ReplaceComponent {
            id: a_decl,
            component: declare_class("A"),
        }],
        // There and back within one transaction.
        vec![
            Command::ReplaceComponent {
                id: a_decl,
                component: sub_class_of("A", "B"),
            },
            Command::ReplaceComponent {
                id: a_decl,
                component: declare_class("A"),
            },
        ],
        vec![Command::SetPrefix {
            doc: a,
            prefix: String::new(),
            namespace: EX.to_owned(),
        }],
        vec![Command::SetCurrentOntology { doc: None }],
    ];
    for commands in cases {
        let applied = apply(&mut writer, commands.clone());
        assert_eq!(applied.revision, before.revision(), "{commands:?}");
        assert!(applied.changed.is_empty(), "{commands:?}");
        assert!(applied.created.is_empty(), "{commands:?}");
        assert_eq!(writer.revision(), before.revision(), "{commands:?}");
        assert_eq!(content(&writer.snapshot()), content(&before));
    }
}

#[test]
fn change_set_names_net_changes() {
    let (mut writer, a, b, _) = writer();
    let before = writer.snapshot();
    let a_decl = key_of(&before, a, &declare_class("A"));
    let b_decl = key_of(&before, a, &declare_class("B"));
    let c_decl = key_of(&before, b, &declare_class("C"));
    let applied = apply(
        &mut writer,
        vec![
            Command::AddComponent {
                doc: a,
                component: sub_class_of("A", "B"),
            },
            Command::ReplaceComponent {
                id: a_decl,
                component: sub_class_of("B", "A"),
            },
            Command::RemoveComponent { id: c_decl },
            Command::SetPrefix {
                doc: b,
                prefix: "x".to_owned(),
                namespace: format!("{EX}x#"),
            },
            Command::SetOntologyIri {
                doc: a,
                iri: Some(iri("renamed")),
            },
            Command::SetCurrentOntology { doc: Some(b) },
            // Changed and changed back: no net change.
            Command::ReplaceComponent {
                id: b_decl,
                component: sub_class_of("C", "C"),
            },
            Command::ReplaceComponent {
                id: b_decl,
                component: declare_class("B"),
            },
        ],
    );
    let header_key = header(&writer, a)[0].0;
    assert_eq!(applied.changed.added, [applied.created[0]].into());
    assert_eq!(
        applied.changed.replaced,
        [
            a_decl,
            AxiomId {
                doc: a,
                key: header_key
            }
        ]
        .into()
    );
    assert_eq!(applied.changed.removed, [c_decl].into());
    assert_eq!(applied.changed.headers, [a].into());
    assert_eq!(applied.changed.prefixes, [(b, "x".to_owned())].into());
    assert!(applied.changed.current_ontology);
    assert_eq!(applied.changed.documents(), [a, b].into());
    assert!(!applied.changed.replaced.contains(&b_decl));
}

// --- Labels ---

#[test]
fn inverse_carries_label() {
    let (mut writer, a, _, _) = writer();
    let tx = Transaction {
        label: "Add `A` SubClassOf `B`".to_owned(),
        commands: vec![Command::AddComponent {
            doc: a,
            component: sub_class_of("A", "B"),
        }],
        expected: writer.revision(),
    };
    let applied = match writer.apply(tx) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    };
    assert_eq!(applied.inverse.label, "Add `A` SubClassOf `B`");
    assert_eq!(applied.inverse.expected, applied.revision);
    assert_eq!(
        applied.inverse.commands,
        vec![Command::RemoveComponent {
            id: applied.created[0]
        }]
    );
}

#[test]
fn inverse_reverses_command_order() {
    let (mut writer, a, _, _) = writer();
    let before = writer.snapshot();
    let a_decl = key_of(&before, a, &declare_class("A"));
    let applied = apply(
        &mut writer,
        vec![
            Command::ReplaceComponent {
                id: a_decl,
                component: sub_class_of("A", "B"),
            },
            Command::ReplaceComponent {
                id: a_decl,
                component: sub_class_of("A", "C"),
            },
        ],
    );
    assert_eq!(
        applied.inverse.commands,
        vec![
            Command::ReplaceComponent {
                id: a_decl,
                component: sub_class_of("A", "B"),
            },
            Command::ReplaceComponent {
                id: a_decl,
                component: declare_class("A"),
            },
        ]
    );
    let undone = writer.apply(applied.inverse.clone());
    assert!(undone.is_ok(), "{undone:?}");
    assert_eq!(content(&writer.snapshot()), content(&before));
}

// --- Expected revision and rebase ---

#[test]
fn conflict_when_same_component_changed() {
    let (mut writer, a, _, _) = writer();
    let base = writer.revision();
    let a_decl = key_of(&writer.snapshot(), a, &declare_class("A"));
    apply(
        &mut writer,
        vec![Command::ReplaceComponent {
            id: a_decl,
            component: sub_class_of("A", "B"),
        }],
    );
    let stale = Transaction {
        label: "stale".to_owned(),
        commands: vec![Command::RemoveComponent { id: a_decl }],
        expected: base,
    };
    assert_eq!(
        writer.apply(stale),
        Err(Rejection::Conflict {
            expected: base,
            current: writer.revision(),
            cause: ConflictCause::Overlap(vec![Touch::Component(a_decl)]),
        })
    );
}

#[test]
fn conflict_on_header_and_prefix() {
    let (mut writer, a, _, _) = writer();
    let base = writer.revision();
    apply(
        &mut writer,
        vec![
            Command::SetVersionIri {
                doc: a,
                iri: Some(iri("o0/2")),
            },
            Command::SetPrefix {
                doc: a,
                prefix: "x".to_owned(),
                namespace: format!("{EX}x#"),
            },
        ],
    );
    let current = writer.revision();
    let stale = |commands| Transaction {
        label: "stale".to_owned(),
        commands,
        expected: base,
    };
    let header_id = AxiomId {
        doc: a,
        key: header(&writer, a)[0].0,
    };
    assert_eq!(
        writer.apply(stale(vec![Command::SetOntologyIri {
            doc: a,
            iri: Some(iri("other")),
        }])),
        Err(Rejection::Conflict {
            expected: base,
            current,
            cause: ConflictCause::Overlap(vec![Touch::Header(a)]),
        })
    );
    // The header component itself counts as changed too.
    assert_eq!(
        writer.apply(stale(vec![Command::RemoveComponent { id: header_id }])),
        Err(Rejection::Conflict {
            expected: base,
            current,
            cause: ConflictCause::Overlap(vec![Touch::Component(header_id)]),
        })
    );
    assert_eq!(
        writer.apply(stale(vec![Command::RemovePrefix {
            doc: a,
            prefix: "x".to_owned(),
        }])),
        Err(Rejection::Conflict {
            expected: base,
            current,
            cause: ConflictCause::Overlap(vec![Touch::Prefix(a, "x".to_owned())]),
        })
    );
    // Another prefix is no conflict.
    let rebased = writer.apply(stale(vec![Command::SetPrefix {
        doc: a,
        prefix: "y".to_owned(),
        namespace: format!("{EX}y#"),
    }]));
    assert!(rebased.is_ok(), "{rebased:?}");
}

#[test]
fn rebase_when_other_components_changed() {
    let (mut writer, a, b, _) = writer();
    let base = writer.revision();
    let snapshot = writer.snapshot();
    let a_decl = key_of(&snapshot, a, &declare_class("A"));
    let c_decl = key_of(&snapshot, b, &declare_class("C"));
    apply(
        &mut writer,
        vec![Command::ReplaceComponent {
            id: a_decl,
            component: sub_class_of("A", "B"),
        }],
    );
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: sub_class_of("B", "A"),
        }],
    );
    let rebased = Transaction {
        label: "rebased".to_owned(),
        commands: vec![Command::RemoveComponent { id: c_decl }],
        expected: base,
    };
    let applied = match writer.apply(rebased) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    };
    assert_eq!(applied.revision.raw(), base.raw() + 3);
    let after = writer.snapshot();
    assert_eq!(after.component(c_decl), None);
    assert_eq!(after.component(a_decl), Some(&*sub_class_of("A", "B")));
}

#[test]
fn conflict_when_expected_is_older_than_log() {
    let (mut writer, a, _, _) = writer();
    let base = writer.revision();
    let a_decl = key_of(&writer.snapshot(), a, &declare_class("A"));
    for n in 0..commands::HISTORY + 1 {
        apply(
            &mut writer,
            vec![Command::AddComponent {
                doc: a,
                component: sub_class_of(&format!("X{n}"), "A"),
            }],
        );
    }
    let stale = Transaction {
        label: "stale".to_owned(),
        commands: vec![Command::RemoveComponent { id: a_decl }],
        expected: base,
    };
    assert_eq!(
        writer.apply(stale),
        Err(Rejection::Conflict {
            expected: base,
            current: writer.revision(),
            cause: ConflictCause::HistoryExpired,
        })
    );
    // The oldest revision still in the log rebases.
    let oldest = Revision::from_raw(writer.revision().raw() - commands::HISTORY as u64);
    let rebased = writer.apply(Transaction {
        label: "rebased".to_owned(),
        commands: vec![Command::RemoveComponent { id: a_decl }],
        expected: oldest,
    });
    assert!(rebased.is_ok(), "{rebased:?}");
}

#[test]
fn revision_from_future_is_rejected() {
    let (mut writer, a, _, _) = writer();
    let current = writer.revision();
    let future = Revision::from_raw(current.raw() + 1);
    assert_eq!(
        writer.apply(Transaction {
            label: "future".to_owned(),
            commands: vec![Command::AddComponent {
                doc: a,
                component: sub_class_of("A", "B"),
            }],
            expected: future,
        }),
        Err(Rejection::UnknownRevision {
            expected: future,
            current
        })
    );
}

// --- Validation ---

#[test]
fn read_only_target_is_rejected_with_reasons() {
    let (mut writer, a, _, ro) = writer();
    let snapshot = writer.snapshot();
    let d_decl = key_of(&snapshot, ro, &declare_class("D"));
    let a_decl = key_of(&snapshot, a, &declare_class("A"));
    let read_only = Rejection::ReadOnly(vec![ReadOnly {
        doc: ro,
        reasons: vec![
            ReadOnlyReason::OutsideProject,
            ReadOnlyReason::WriteProtected,
        ],
    }]);
    let cases = vec![
        Command::AddComponent {
            doc: ro,
            component: sub_class_of("A", "B"),
        },
        Command::RestoreComponent {
            id: AxiomId {
                doc: ro,
                key: AxiomKey::from_raw(0),
            },
            component: sub_class_of("A", "B"),
        },
        Command::RemoveComponent { id: d_decl },
        Command::ReplaceComponent {
            id: d_decl,
            component: sub_class_of("A", "B"),
        },
        Command::SetAxiomAnnotations {
            id: d_decl,
            annotations: annotations(&["x"]),
        },
        Command::SetOntologyIri {
            doc: ro,
            iri: Some(iri("x")),
        },
        Command::SetVersionIri {
            doc: ro,
            iri: Some(iri("x/1")),
        },
        Command::SetPrefix {
            doc: ro,
            prefix: "x".to_owned(),
            namespace: format!("{EX}x#"),
        },
        Command::RemovePrefix {
            doc: ro,
            prefix: String::new(),
        },
        Command::MoveComponents {
            ids: vec![d_decl],
            to: a,
        },
        Command::MoveComponents {
            ids: vec![a_decl],
            to: ro,
        },
    ];
    for command in cases {
        assert_eq!(
            reject(&mut writer, vec![command.clone()]),
            read_only,
            "{command:?}"
        );
    }
    assert_eq!(content(&writer.snapshot()), content(&snapshot));
    // The current ontology may be read-only: it does not change the document.
    let applied = apply(
        &mut writer,
        vec![Command::SetCurrentOntology { doc: Some(ro) }],
    );
    assert!(applied.changed.current_ontology);
}

#[test]
fn read_only_lists_every_document_once() {
    let mut writer = Writer::new();
    let ro1 = writer.add_document(
        "r1.ofn".into(),
        [ReadOnlyReason::LockedBySetting].into_iter().collect(),
        ontology(1, &["A"]),
    );
    let ro2 = writer.add_document(
        "r2.ofn".into(),
        [ReadOnlyReason::WriteProtected].into_iter().collect(),
        ontology(2, &["B"]),
    );
    let rejection = reject(
        &mut writer,
        vec![
            Command::AddComponent {
                doc: ro2,
                component: sub_class_of("A", "B"),
            },
            Command::AddComponent {
                doc: ro1,
                component: sub_class_of("A", "B"),
            },
            Command::AddComponent {
                doc: ro2,
                component: sub_class_of("B", "A"),
            },
        ],
    );
    assert_eq!(
        rejection,
        Rejection::ReadOnly(vec![
            ReadOnly {
                doc: ro1,
                reasons: vec![ReadOnlyReason::LockedBySetting],
            },
            ReadOnly {
                doc: ro2,
                reasons: vec![ReadOnlyReason::WriteProtected],
            },
        ])
    );
}

#[test]
fn malformed_component_is_rejected() {
    let (mut writer, a, _, _) = writer();
    let snapshot = writer.snapshot();
    let a_decl = key_of(&snapshot, a, &declare_class("A"));
    let too_few = ViolationKind::Malformed(Malformed::TooFewOperands {
        construct: "EquivalentClasses",
        min: 2,
        found: 1,
    });
    let rejection = reject(
        &mut writer,
        vec![
            Command::AddComponent {
                doc: a,
                component: malformed(),
            },
            Command::AddComponent {
                doc: a,
                component: sub_class_of("A", "B"),
            },
            Command::ReplaceComponent {
                id: a_decl,
                component: malformed(),
            },
            Command::SetOntologyIri {
                doc: a,
                iri: Some(Build::new_arc().iri("relative")),
            },
        ],
    );
    assert_eq!(
        rejection,
        Rejection::Invalid(vec![
            Violation {
                command: 0,
                kind: too_few.clone(),
            },
            Violation {
                command: 2,
                kind: too_few,
            },
            Violation {
                command: 3,
                kind: ViolationKind::Malformed(Malformed::NotAbsoluteIri(
                    Build::new_arc().iri("relative")
                )),
            },
        ])
    );
    let bad_annotation = Build::new_arc().iri("rel");
    let mut annotation = comment("x");
    annotation.ap = Build::new_arc().annotation_property("rel");
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::SetAxiomAnnotations {
                id: a_decl,
                annotations: [annotation].into(),
            }]
        ),
        violation(
            0,
            ViolationKind::Malformed(Malformed::NotAbsoluteIri(bad_annotation))
        )
    );
    assert_eq!(content(&writer.snapshot()), content(&snapshot));
}

#[test]
fn existing_malformation_does_not_block_editing() {
    // A loaded file may hold malformed components; undo and annotating them must still work.
    // Horned's parsers refuse this one, but other readers may not; the writer must cope either way.
    let mut writer = Writer::new();
    let mut parsed = parse(&format!("Ontology(<{EX}m>)"));
    parsed.components.push(malformed());
    let doc = writer.add_document("m.ofn".into(), Default::default(), parsed);
    let id = key_of(&writer.snapshot(), doc, &malformed());
    let annotated = apply(
        &mut writer,
        vec![Command::SetAxiomAnnotations {
            id,
            annotations: annotations(&["note"]),
        }],
    );
    assert!(writer.apply(annotated.inverse).is_ok());
    let removed = apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let restored = writer.apply(removed.inverse);
    assert!(restored.is_ok(), "{restored:?}");
    assert_eq!(writer.snapshot().component(id), Some(&*malformed()));
}

#[test]
fn inverse_brings_back_existing_malformation() {
    // Replacing a malformed component, its annotations or header with valid ones must stay undoable: the
    // inverse brings the old value back under the same id although it would fail the checks now.
    let b = Build::new_arc();
    let mut bad_note = comment("bad");
    bad_note.ap = b.annotation_property("rel");
    let annotated = Comp {
        component: declare_class("Z").component.clone(),
        ann: [bad_note].into(),
    };
    let bad_header: Comp = Component::from(OntologyId {
        iri: Some(b.iri("relative")),
        viri: None,
    })
    .into();
    for comp in [&*malformed(), &annotated, &bad_header] {
        assert!(!model::wellformed::check(comp).is_empty(), "{comp:?}");
    }
    let mut parsed = parse("Ontology()");
    parsed
        .components
        .retain(|c| !matches!(c.component, Component::OntologyID(_)));
    parsed.components.extend([
        malformed(),
        Arc::new(annotated.clone()),
        Arc::new(bad_header.clone()),
    ]);
    let mut writer = Writer::new();
    let doc = writer.add_document("m.ofn".into(), Default::default(), parsed);
    let snapshot = writer.snapshot();
    let before = content(&snapshot);
    let changes = [
        Command::ReplaceComponent {
            id: key_of(&snapshot, doc, &malformed()),
            component: declare_class("X"),
        },
        Command::SetAxiomAnnotations {
            id: key_of(&snapshot, doc, &annotated),
            annotations: annotations(&["good"]),
        },
        Command::SetOntologyIri {
            doc,
            iri: Some(iri("m")),
        },
    ];
    let apply_ok = |writer: &mut Writer, tx: Transaction| match writer.apply(tx) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    };
    for command in changes {
        let applied = apply(&mut writer, vec![command]);
        let after = content(&writer.snapshot());
        let undone = apply_ok(&mut writer, applied.inverse);
        assert_eq!(content(&writer.snapshot()), before);
        let redone = apply_ok(&mut writer, undone.inverse);
        assert_eq!(content(&writer.snapshot()), after);
        apply_ok(&mut writer, redone.inverse);
        assert_eq!(content(&writer.snapshot()), before);
    }
}

#[test]
fn unknown_document_and_component_are_rejected() {
    let (mut writer, a, b, _) = writer();
    let nowhere = DocId::from_raw(99);
    let missing = AxiomId {
        doc: a,
        key: AxiomKey::from_raw(9999),
    };
    let rejection = reject(
        &mut writer,
        vec![
            Command::AddComponent {
                doc: nowhere,
                component: sub_class_of("A", "B"),
            },
            Command::SetCurrentOntology { doc: Some(nowhere) },
            Command::MoveComponents {
                ids: vec![missing],
                to: nowhere,
            },
        ],
    );
    assert_eq!(
        rejection,
        Rejection::Invalid(vec![
            Violation {
                command: 0,
                kind: ViolationKind::UnknownDocument(nowhere),
            },
            Violation {
                command: 1,
                kind: ViolationKind::UnknownDocument(nowhere),
            },
            Violation {
                command: 2,
                kind: ViolationKind::UnknownDocument(nowhere),
            },
        ])
    );
    for command in [
        Command::RemoveComponent { id: missing },
        Command::ReplaceComponent {
            id: missing,
            component: sub_class_of("A", "B"),
        },
        Command::SetAxiomAnnotations {
            id: missing,
            annotations: annotations(&[]),
        },
        Command::MoveComponents {
            ids: vec![missing],
            to: b,
        },
    ] {
        assert_eq!(
            reject(&mut writer, vec![command.clone()]),
            violation(0, ViolationKind::UnknownComponent(missing)),
            "{command:?}"
        );
    }
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::RemovePrefix {
                doc: a,
                prefix: "nope".to_owned(),
            }]
        ),
        violation(
            0,
            ViolationKind::UnknownPrefix {
                doc: a,
                prefix: "nope".to_owned()
            }
        )
    );
}

#[test]
fn restore_needs_a_free_issued_key() {
    let (mut writer, a, _, _) = writer();
    let a_decl = key_of(&writer.snapshot(), a, &declare_class("A"));
    let unissued = AxiomId {
        doc: a,
        key: AxiomKey::from_raw(9999),
    };
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::RestoreComponent {
                id: a_decl,
                component: sub_class_of("A", "B"),
            }]
        ),
        violation(0, ViolationKind::KeyInUse(a_decl))
    );
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::RestoreComponent {
                id: unissued,
                component: sub_class_of("A", "B"),
            }]
        ),
        violation(0, ViolationKind::KeyNotIssued(unissued))
    );
}

#[test]
fn duplicate_is_rejected() {
    let (mut writer, a, b, _) = writer();
    let snapshot = writer.snapshot();
    let a_decl = key_of(&snapshot, a, &declare_class("A"));
    let b_decl = key_of(&snapshot, a, &declare_class("B"));
    let c_decl = key_of(&snapshot, b, &declare_class("C"));
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::AddComponent {
                doc: a,
                component: declare_class("A"),
            }]
        ),
        violation(0, ViolationKind::Duplicate { existing: a_decl })
    );
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::ReplaceComponent {
                id: a_decl,
                component: declare_class("B"),
            }]
        ),
        violation(0, ViolationKind::Duplicate { existing: b_decl })
    );
    // Moving into a document that holds an equal component is not resolved silently.
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: b,
            component: declare_class("A"),
        }],
    );
    let in_b = key_of(&writer.snapshot(), b, &declare_class("A"));
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::MoveComponents {
                ids: vec![c_decl, a_decl],
                to: b,
            }]
        ),
        violation(0, ViolationKind::SameDocument(c_decl))
    );
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::MoveComponents {
                ids: vec![a_decl],
                to: b,
            }]
        ),
        violation(0, ViolationKind::Duplicate { existing: in_b })
    );
}

#[test]
fn header_commands() {
    let (mut writer, a, _, _) = writer();
    let before = writer.snapshot();
    let [(key, _)] = header(&writer, a)[..] else {
        panic!("one header expected");
    };
    let set = apply(
        &mut writer,
        vec![
            Command::SetVersionIri {
                doc: a,
                iri: Some(iri("o0/1")),
            },
            Command::SetOntologyIri {
                doc: a,
                iri: Some(iri("p")),
            },
        ],
    );
    assert_eq!(
        writer.snapshot().component(AxiomId { doc: a, key }),
        Some(&*ontology_id(Some("p"), Some("o0/1")))
    );
    // A version IRI needs an ontology IRI.
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::SetOntologyIri { doc: a, iri: None }]
        ),
        violation(
            0,
            ViolationKind::Malformed(Malformed::VersionWithoutOntologyIri)
        )
    );
    assert!(writer.apply(set.inverse).is_ok());
    assert_eq!(content(&writer.snapshot()), content(&before));
}

#[test]
fn header_is_created_when_missing() {
    let mut writer = Writer::new();
    let doc = writer.add_document("anon.ofn".into(), Default::default(), parse("Ontology()"));
    let before = writer.snapshot();
    let existing = header(&writer, doc);
    let applied = apply(
        &mut writer,
        vec![Command::SetOntologyIri {
            doc,
            iri: Some(iri("named")),
        }],
    );
    let after = header(&writer, doc);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].1.iri, Some(iri("named")));
    assert!(writer.apply(applied.inverse).is_ok());
    assert_eq!(header(&writer, doc), existing);
    assert_eq!(content(&writer.snapshot()), content(&before));
}

#[test]
fn several_ontology_ids_are_rejected() {
    let (mut writer, a, b, _) = writer();
    let snapshot = writer.snapshot();
    let header_b = header(&writer, b)[0].0;
    let a_decl = key_of(&snapshot, a, &declare_class("A"));
    let existing = AxiomId {
        doc: a,
        key: header(&writer, a)[0].0,
    };
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::AddComponent {
                doc: a,
                component: ontology_id(Some("second"), None),
            }]
        ),
        violation(0, ViolationKind::SeveralOntologyIds { existing })
    );
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::ReplaceComponent {
                id: a_decl,
                component: ontology_id(Some("second"), None),
            }]
        ),
        violation(0, ViolationKind::SeveralOntologyIds { existing })
    );
    let header_b = AxiomId {
        doc: b,
        key: header_b,
    };
    assert_eq!(
        reject(
            &mut writer,
            vec![Command::MoveComponents {
                ids: vec![header_b],
                to: a,
            }]
        ),
        violation(0, ViolationKind::OntologyIdNotMovable(header_b))
    );
    // Without a header a new one may be added; undoing the earlier removal would then give two.
    let removed = apply(&mut writer, vec![Command::RemoveComponent { id: existing }]);
    assert!(header(&writer, a).is_empty());
    let added = apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: ontology_id(Some("one"), None),
        }],
    );
    assert_eq!(header(&writer, a).len(), 1);
    assert_eq!(
        writer.apply(Transaction {
            expected: writer.revision(),
            ..removed.inverse
        }),
        Err(violation(
            0,
            ViolationKind::SeveralOntologyIds {
                existing: added.created[0]
            }
        ))
    );
}

#[test]
fn invalid_prefix_is_rejected() {
    let (mut writer, a, _, _) = writer();
    assert_eq!(
        reject(
            &mut writer,
            vec![
                Command::SetPrefix {
                    doc: a,
                    prefix: "2x".to_owned(),
                    namespace: format!("{EX}x#"),
                },
                Command::SetPrefix {
                    doc: a,
                    prefix: "x".to_owned(),
                    namespace: "relative/".to_owned(),
                },
            ]
        ),
        Rejection::Invalid(vec![
            Violation {
                command: 0,
                kind: ViolationKind::InvalidPrefixName("2x".to_owned()),
            },
            Violation {
                command: 1,
                kind: ViolationKind::InvalidNamespace("relative/".to_owned()),
            },
        ])
    );
}

#[test]
fn prefix_commands_and_inverses() {
    let (mut writer, a, _, _) = writer();
    let before = writer.snapshot();
    let applied = apply(
        &mut writer,
        vec![
            Command::SetPrefix {
                doc: a,
                prefix: "x".to_owned(),
                namespace: format!("{EX}x#"),
            },
            Command::SetPrefix {
                doc: a,
                prefix: String::new(),
                namespace: format!("{EX}new#"),
            },
        ],
    );
    let snapshot = writer.snapshot();
    let prefixes = match snapshot.document(a) {
        Some(doc) => doc.prefixes().clone(),
        None => panic!("no document"),
    };
    assert_eq!(prefixes.get("x"), Some(format!("{EX}x#").as_str()));
    assert_eq!(prefixes.get(""), Some(format!("{EX}new#").as_str()));
    assert_eq!(
        applied.inverse.commands,
        vec![
            Command::SetPrefix {
                doc: a,
                prefix: String::new(),
                namespace: EX.to_owned(),
            },
            Command::RemovePrefix {
                doc: a,
                prefix: "x".to_owned(),
            },
        ]
    );
    assert!(writer.apply(applied.inverse).is_ok());
    assert_eq!(content(&writer.snapshot()), content(&before));
}

// --- Ids survive undo ---

#[test]
fn undo_of_remove_restores_old_id() {
    let (mut writer, a, _, _) = writer();
    let before = writer.snapshot();
    let a_decl = key_of(&before, a, &declare_class("A"));
    let removed = apply(&mut writer, vec![Command::RemoveComponent { id: a_decl }]);
    assert_eq!(
        removed.inverse.commands,
        vec![Command::RestoreComponent {
            id: a_decl,
            component: declare_class("A"),
        }]
    );
    let restored = match writer.apply(removed.inverse) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    };
    assert_eq!(
        writer.snapshot().component(a_decl),
        Some(&*declare_class("A"))
    );
    assert_eq!(content(&writer.snapshot()), content(&before));
    // Redo removes the same id again, and undoing that brings it back once more.
    let redone = match writer.apply(restored.inverse) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    };
    assert_eq!(redone.changed.removed, [a_decl].into());
}

#[test]
fn redo_of_add_keeps_new_id() {
    let (mut writer, a, _, _) = writer();
    let added = apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: sub_class_of("A", "B"),
        }],
    );
    let id = added.created[0];
    let undone = match writer.apply(added.inverse) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    };
    assert!(writer.apply(undone.inverse).is_ok());
    assert_eq!(
        writer.snapshot().component(id),
        Some(&*sub_class_of("A", "B"))
    );
}

#[test]
fn move_and_back_restores_old_ids() {
    let (mut writer, a, b, _) = writer();
    let before = writer.snapshot();
    let a_decl = key_of(&before, a, &declare_class("A"));
    let b_decl = key_of(&before, a, &declare_class("B"));
    let moved = apply(
        &mut writer,
        vec![Command::MoveComponents {
            ids: vec![a_decl, b_decl],
            to: b,
        }],
    );
    assert_eq!(moved.created.len(), 2);
    assert!(moved.created.iter().all(|id| id.doc == b));
    let after = writer.snapshot();
    assert_eq!(after.component(a_decl), None);
    assert_eq!(
        after.component(moved.created[0]),
        Some(&*declare_class("A"))
    );
    assert_eq!(
        after.component(moved.created[1]),
        Some(&*declare_class("B"))
    );
    let back = match writer.apply(moved.inverse) {
        Ok(applied) => applied,
        Err(rejection) => panic!("{rejection}"),
    };
    assert_eq!(content(&writer.snapshot()), content(&before));
    // Redo moves them to the same ids in `b` as before.
    assert!(writer.apply(back.inverse).is_ok());
    assert_eq!(content(&writer.snapshot()), content(&after));
}

#[test]
fn set_axiom_annotations_keeps_id() {
    let (mut writer, a, _, _) = writer();
    let added = apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: sub_class_of("A", "B"),
        }],
    );
    let id = added.created[0];
    let annotated = apply(
        &mut writer,
        vec![Command::SetAxiomAnnotations {
            id,
            annotations: annotations(&["why", "how"]),
        }],
    );
    assert_eq!(annotated.changed.replaced, [id].into());
    let snapshot = writer.snapshot();
    let comp = snapshot.component(id);
    assert_eq!(
        comp.map(|c| c.ann.clone()),
        Some(annotations(&["why", "how"]))
    );
    assert_eq!(
        comp.map(|c| c.component.clone()),
        Some(sub_class_of("A", "B").component.clone())
    );
    assert_eq!(
        annotated.inverse.commands,
        vec![Command::SetAxiomAnnotations {
            id,
            annotations: annotations(&[]),
        }]
    );
}

// --- Current ontology ---

#[test]
fn current_ontology_is_part_of_snapshot() {
    let (mut writer, a, b, _) = writer();
    assert_eq!(writer.snapshot().current_ontology(), None);
    let first = writer.snapshot();
    let set = apply(
        &mut writer,
        vec![Command::SetCurrentOntology { doc: Some(a) }],
    );
    assert_eq!(writer.snapshot().current_ontology(), Some(a));
    assert_eq!(first.current_ontology(), None, "old snapshot unchanged");
    assert!(set.changed.current_ontology);
    assert_eq!(
        set.inverse.commands,
        vec![Command::SetCurrentOntology { doc: None }]
    );
    assert!(!Command::SetCurrentOntology { doc: Some(b) }.is_undoable());
    assert!(
        Command::RemovePrefix {
            doc: b,
            prefix: String::new()
        }
        .is_undoable()
    );
}

// --- Snapshots for readers ---

#[test]
fn writer_publishes_snapshot_to_readers() {
    let (mut writer, a, _, _) = writer();
    let snapshots = writer.snapshots();
    let (held_tx, held_rx) = mpsc::channel();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let reader = {
        let snapshots = snapshots.clone();
        thread::spawn(move || {
            let held = snapshots.latest();
            let copy = content(&held);
            let _ = held_tx.send(held.revision());
            let _ = go_rx.recv();
            let latest = snapshots.latest();
            (content(&held) == copy, held.revision(), latest.revision())
        })
    };
    let Ok(held_revision) = held_rx.recv() else {
        panic!("reader gone");
    };
    let applied = apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: sub_class_of("A", "B"),
        }],
    );
    let _ = go_tx.send(());
    let Ok((unchanged, held, latest)) = reader.join() else {
        panic!("reader panicked");
    };
    assert!(unchanged);
    assert_eq!(held, held_revision);
    assert_eq!(latest, applied.revision);
    assert_eq!(snapshots.latest().revision(), writer.revision());
}

#[test]
fn handles_are_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<commands::Snapshots>();
    assert_send_sync::<Writer>();
    assert_send_sync::<Transaction>();
    assert_send_sync::<Rejection>();
    let _ = ChangeSet::default();
}
