//! Imports and prefixes.

use analysis::{FindingKind, Target, ids};
use commands::Command;

use super::{Telling, main_doc};
use crate::diagnostic::fixes::{Action, Fix, Fixes, remove};
use crate::message::msg;

fn remove_import(finding: &analysis::Finding, out: &mut Fixes) {
    if let FindingKind::UnusedImport { component, .. } = &finding.kind {
        out.push((
            msg!("fix-remove-import"),
            Action::Commands(vec![remove(*component)]),
        ));
    }
}

/// Removes the prefix `name` of `doc`.
fn remove_prefix(doc: model::DocId, name: &str) -> Action {
    Action::Commands(vec![Command::RemovePrefix {
        doc,
        prefix: name.to_owned(),
    }])
}

pub(super) const TELLINGS: &[Telling] = &[
    Telling {
        rule: ids::PROJECT_IMPORT_CYCLE,
        words: |finding, _| {
            let FindingKind::UnusedImport { import, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!("problem-import-cycle", import = ontology(import.clone())),
                Some(msg!("detail-import-cycle")),
            ))
        },
        fixes: |finding, _, out| remove_import(finding, out),
    },
    Telling {
        rule: ids::IMPORT_UNUSED,
        words: |finding, _| {
            let FindingKind::UnusedImport { import, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!("problem-import-unused", import = ontology(import.clone())),
                Some(msg!("detail-import-unused")),
            ))
        },
        fixes: |finding, _, out| remove_import(finding, out),
    },
    Telling {
        rule: ids::PREFIX_UNUSED,
        words: |finding, _| {
            let FindingKind::UnusedPrefix {
                name, namespace, ..
            } = &finding.kind
            else {
                return None;
            };
            Some((
                msg!("problem-prefix-unused", prefix = code(format!("{name}:"))),
                Some(msg!(
                    "detail-prefix-unused",
                    namespace = code(namespace.clone())
                )),
            ))
        },
        fixes: |finding, _, out| {
            let (FindingKind::UnusedPrefix { name, unused, .. }, Some(doc)) =
                (&finding.kind, main_doc(finding))
            else {
                return;
            };
            out.push((
                msg!("fix-remove-prefix", prefix = code(format!("{name}:"))),
                remove_prefix(doc, name),
            ));
            if unused.len() > 1 {
                out.push((
                    msg!("fix-remove-unused-prefixes", count = number(unused.len())),
                    Action::Commands(
                        unused
                            .iter()
                            .map(|prefix| Command::RemovePrefix {
                                doc,
                                prefix: prefix.clone(),
                            })
                            .collect(),
                    ),
                ));
            }
        },
    },
    Telling {
        rule: ids::PREFIX_DUPLICATE_NAMESPACE,
        words: |finding, _| {
            let FindingKind::DuplicateNamespace {
                name,
                other,
                namespace,
            } = &finding.kind
            else {
                return None;
            };
            Some((
                msg!(
                    "problem-duplicate-namespace",
                    prefix = code(format!("{name}:")),
                    other = code(format!("{other}:"))
                ),
                Some(msg!(
                    "detail-namespace",
                    namespace = code(namespace.clone())
                )),
            ))
        },
        fixes: |finding, _, out| {
            let (FindingKind::DuplicateNamespace { name, other, .. }, Some(doc)) =
                (&finding.kind, main_doc(finding))
            else {
                return;
            };
            for (kept, gone) in [(other, name), (name, other)] {
                out.push(Fix::about(
                    kept,
                    msg!("fix-merge-prefix", prefix = code(format!("{kept}:"))),
                    remove_prefix(doc, gone),
                ));
            }
        },
    },
    Telling {
        rule: ids::PREFIX_FROM_UNRESOLVED_IMPORT,
        words: |finding, _| {
            let FindingKind::PrefixOfUnresolvedImport { name, import, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-prefix-of-unresolved-import",
                    prefix = code(format!("{name}:")),
                    import = ontology(import.clone())
                ),
                None,
            ))
        },
        fixes: |finding, _, out| {
            let (
                FindingKind::PrefixOfUnresolvedImport {
                    name,
                    import,
                    unused,
                    ..
                },
                Some(doc),
            ) = (&finding.kind, main_doc(finding))
            else {
                return;
            };
            out.push((
                msg!("fix-go-to-import"),
                Action::Navigate(Target::Import {
                    doc,
                    iri: import.clone(),
                }),
            ));
            if *unused {
                out.push((
                    msg!("fix-remove-prefix", prefix = code(format!("{name}:"))),
                    remove_prefix(doc, name),
                ));
            }
        },
    },
];
