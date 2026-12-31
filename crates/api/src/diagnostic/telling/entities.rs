//! Entities: declarations, deprecation, punning and namespaces.

use analysis::{FindingKind, Target, ids, names};
use model::{EntityKind, Iri};

use super::{Telling, components, entities, main_doc, reason};
use crate::diagnostic::fixes::{Action, Fix, add, remove};
use crate::message::{Arg, kind_case, msg};

pub(super) const TELLINGS: &[Telling] = &[
    Telling {
        rule: ids::OWL_UNDECLARED_ENTITY,
        words: |finding, _| {
            let FindingKind::Undeclared {
                iri, kind, similar, ..
            } = &finding.kind
            else {
                return None;
            };
            let detail = if similar.is_empty() {
                msg!("detail-undeclared", kind = case(kind_case(*kind)))
            } else {
                msg!(
                    "detail-undeclared-similar",
                    kind = case(kind_case(*kind)),
                    similar = list(entities(similar))
                )
            };
            Some((
                msg!("problem-undeclared", entity = entity(iri)),
                Some(detail),
            ))
        },
        fixes: |finding, cx, out| {
            let FindingKind::Undeclared {
                iri,
                kind,
                similar,
                doc,
            } = &finding.kind
            else {
                return;
            };
            out.push((
                msg!(
                    "fix-declare-as",
                    kind = case(kind_case(*kind)),
                    file = text(crate::names::doc_label(cx.snapshot, *doc))
                ),
                Action::Commands(vec![add(*doc, model::hierarchy::declaration(*kind, iri))]),
            ));
            for candidate in similar {
                out.push(Fix::about(
                    candidate,
                    msg!("fix-replace-with", entity = entity(candidate)),
                    Action::Commands(cx.replace_iri(&components(finding), iri, candidate)),
                ));
            }
            for alternative in [
                EntityKind::Class,
                EntityKind::ObjectProperty,
                EntityKind::DataProperty,
                EntityKind::AnnotationProperty,
                EntityKind::NamedIndividual,
                EntityKind::Datatype,
            ] {
                if alternative != *kind {
                    out.push(Fix::about(
                        &alternative,
                        msg!(
                            "fix-declare-as-instead",
                            kind = case(kind_case(alternative))
                        ),
                        Action::Commands(vec![add(
                            *doc,
                            model::hierarchy::declaration(alternative, iri),
                        )]),
                    ));
                }
            }
        },
    },
    Telling {
        rule: ids::OWL_DEPRECATED_USAGE,
        words: |finding, _| {
            let FindingKind::Deprecated { iri, replacement } = &finding.kind else {
                return None;
            };
            let message = match replacement {
                Some(replacement) => msg!(
                    "problem-deprecated-replaced",
                    entity = entity(iri),
                    replacement = entity(replacement)
                ),
                None => msg!("problem-deprecated", entity = entity(iri)),
            };
            Some((message, None))
        },
        fixes: |finding, cx, out| {
            let FindingKind::Deprecated { iri, replacement } = &finding.kind else {
                return;
            };
            let Some(replacement) = replacement else {
                if let Some(Target::Component { id, .. }) = finding.targets.first() {
                    out.push((
                        msg!("fix-remove-axiom"),
                        Action::Commands(vec![remove(*id)]),
                    ));
                }
                return;
            };
            let comps = components(finding);
            let everywhere = Action::Commands(cx.replace_iri(&comps, iri, replacement));
            if comps.len() > 1 {
                out.push((
                    msg!("fix-replace-with-here", entity = entity(replacement)),
                    Action::Commands(cx.replace_iri(&comps[..1], iri, replacement)),
                ));
                out.push((
                    msg!(
                        "fix-replace-with-everywhere",
                        entity = entity(replacement),
                        count = number(comps.len())
                    ),
                    everywhere,
                ));
            } else {
                out.push((
                    msg!("fix-replace-with", entity = entity(replacement)),
                    everywhere,
                ));
            }
        },
    },
    Telling {
        rule: ids::OWL_PUNNING,
        words: |finding, _| {
            let FindingKind::Punning { iri, kinds } = &finding.kind else {
                return None;
            };
            let kinds = kinds
                .iter()
                .map(|(kind, _)| Arg::message(msg!("kind-lower", kind = case(kind_case(*kind)))));
            Some((
                msg!("problem-punning", entity = entity(iri), kinds = list(kinds)),
                None,
            ))
        },
        fixes: |finding, _, out| {
            let FindingKind::Punning { kinds, .. } = &finding.kind else {
                return;
            };
            for (kind, id) in kinds {
                out.push(Fix::about(
                    id,
                    msg!("fix-remove-declaration", kind = case(kind_case(*kind))),
                    Action::Commands(vec![remove(*id)]),
                ));
            }
        },
    },
    Telling {
        rule: ids::MODELING_NAMESPACE_HIJACKING,
        words: |finding, cx| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            let owner = finding
                .related
                .first()
                .and_then(|target| match target {
                    Target::Document(doc) => cx.snapshot.document(*doc),
                    _ => None,
                })
                .and_then(|document| {
                    let (_, id) = document.store().ontology_ids().next()?;
                    id.iri.clone()
                });
            let message = match owner {
                Some(owner) => msg!(
                    "problem-namespace-hijacking",
                    entities = list(entities(iris)),
                    ontology = ontology(owner.to_string())
                ),
                None => msg!(
                    "problem-namespace-hijacking-unnamed",
                    entities = list(entities(iris))
                ),
            };
            Some((message, reason(finding)))
        },
        fixes: |finding, cx, out| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return;
            };
            let (Some(iri), Some(Target::Document(owner))) =
                (iris.first(), finding.related.first())
            else {
                return;
            };
            if let (Some(doc), Some(document)) = (main_doc(finding), cx.snapshot.document(*owner)) {
                let name = names::local_name(iri);
                let mut candidates: Vec<(usize, Iri)> = document
                    .store()
                    .declared_iris()
                    .filter_map(|(_, c)| {
                        names::similar(name, names::local_name(c)).map(|s| (s, c.clone()))
                    })
                    .collect();
                candidates.sort();
                candidates.dedup_by(|a, b| a.1 == b.1);
                for (_, candidate) in candidates.into_iter().take(3) {
                    out.push(Fix::about(
                        &candidate,
                        msg!("fix-replace-with", entity = entity(&candidate)),
                        Action::Commands(cx.replace_iri(&cx.mentioning(doc, iri), iri, &candidate)),
                    ));
                }
            }
            out.push((
                msg!("fix-go-to-imported-ontology"),
                Action::Navigate(Target::Document(*owner)),
            ));
        },
    },
];
