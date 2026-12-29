//! Annotations: labels, comments, languages, versions and licenses.

use analysis::{FindingKind, ids};
use commands::Command;
use model::facts::build;

use super::{Telling, components, main_doc, reason};
use crate::diagnostic::InputKind;
use crate::diagnostic::fixes::{Action, Then, add, label_of, remove, replace};
use crate::message::{kind_case, msg};

pub(super) const TELLINGS: &[Telling] = &[
    Telling {
        rule: ids::META_VERSION_MISMATCH,
        words: |finding, _| {
            let FindingKind::VersionMismatch { version, info, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-version-mismatch",
                    property = code("owl:versionInfo"),
                    info = text(info.clone()),
                    version = text(version.clone())
                ),
                None,
            ))
        },
        fixes: |finding, cx, out| {
            let FindingKind::VersionMismatch {
                version,
                span,
                info,
                annotation,
                version_iri,
            } = &finding.kind
            else {
                return;
            };
            if let Some(comp) = cx.comp(*annotation)
                && let Some(new) = build::with_text(comp, version)
            {
                out.push((
                    msg!("fix-set-version-info", version = text(version.clone())),
                    Action::Commands(vec![replace(*annotation, new)]),
                ));
            }
            if let Some(doc) = main_doc(finding)
                && let Some(before) = version_iri.get(..span.start)
                && let Some(after) = version_iri.get(span.end..)
            {
                // The span leaves out a leading `v`, so the info goes in without one.
                let info = info.trim_start_matches(['v', 'V']);
                let iri = format!("{before}{info}{after}");
                out.push((
                    msg!("fix-set-version-iri", iri = entity(iri.clone())),
                    Action::Commands(vec![Command::SetVersionIri {
                        doc,
                        iri: Some(model::iri(&iri)),
                    }]),
                ));
            }
        },
    },
    Telling {
        rule: ids::META_NO_LICENSE,
        words: |finding, _| Some((msg!("problem-no-license"), reason(finding))),
        fixes: |finding, _, out| {
            if let Some(doc) = main_doc(finding) {
                out.push((
                    msg!("fix-add-license"),
                    Action::Input {
                        input: InputKind::Iri,
                        initial: "https://creativecommons.org/licenses/by/4.0/".to_owned(),
                        prompt: msg!("prompt-license"),
                        then: Then::Annotation {
                            doc,
                            subject: None,
                            property: "http://purl.org/dc/terms/license",
                            lang: None,
                            iri: true,
                        },
                    },
                ));
            }
        },
    },
    Telling {
        rule: ids::LITERAL_NO_LANGUAGE,
        words: |finding, _| {
            let FindingKind::NoLanguage { property, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!("problem-no-language", property = entity(property)),
                Some(msg!("detail-no-language")),
            ))
        },
        fixes: |finding, cx, out| {
            let Some(id) = components(finding).first().copied() else {
                return;
            };
            let Some(comp) = cx.comp(id) else {
                return;
            };
            let FindingKind::NoLanguage { path, .. } = &finding.kind else {
                return;
            };
            for lang in cx.languages() {
                let command = if path.is_empty() {
                    build::with_language(comp, &lang).map(|new| replace(id, new))
                } else {
                    crate::edit::tag_nested(cx.snapshot, id, path, lang.clone())
                };
                if let Some(command) = command {
                    out.push((
                        msg!("fix-tag-as", language = text(lang)),
                        Action::Commands(vec![command]),
                    ));
                }
            }
        },
    },
    Telling {
        rule: ids::LABEL_MISSING_LANGUAGE,
        words: |finding, _| {
            let FindingKind::LabelMissingLanguage { iri, languages } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-label-missing-language",
                    entity = entity(iri),
                    languages = text(languages.join(", "))
                ),
                None,
            ))
        },
        fixes: |finding, _, out| {
            let (FindingKind::LabelMissingLanguage { iri, languages }, Some(doc)) =
                (&finding.kind, main_doc(finding))
            else {
                return;
            };
            for lang in languages {
                out.push((
                    msg!("fix-add-label-in", language = text(lang.clone())),
                    Action::Input {
                        input: InputKind::Text,
                        initial: label_of(iri),
                        prompt: msg!("prompt-label", language = text(lang.clone())),
                        then: Then::Annotation {
                            doc,
                            subject: Some(iri.clone()),
                            property: model::rdfs!("label"),
                            lang: Some(lang.clone()),
                            iri: false,
                        },
                    },
                ));
            }
        },
    },
    Telling {
        rule: ids::ANNOTATION_MISSING_LABEL,
        words: |finding, _| {
            let FindingKind::MissingAnnotation { iri, kind } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-missing-label",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            let (FindingKind::MissingAnnotation { iri, .. }, Some(doc)) =
                (&finding.kind, main_doc(finding))
            else {
                return;
            };
            let lang = cx.languages().into_iter().next().unwrap_or_default();
            let label = label_of(iri);
            out.push((
                msg!(
                    "fix-add-label",
                    label = text(label.clone()),
                    language = text(lang.clone())
                ),
                Action::Commands(vec![add(
                    doc,
                    model::annotation::assertion(
                        iri,
                        model::annotation::build(
                            model::rdfs!("label"),
                            &label,
                            &model::annotation::ValueType::Language(lang),
                        ),
                    ),
                )]),
            ));
        },
    },
    Telling {
        rule: ids::ANNOTATION_MISSING_COMMENT,
        words: |finding, _| {
            let FindingKind::MissingAnnotation { iri, kind } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-missing-comment",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            let (FindingKind::MissingAnnotation { iri, .. }, Some(doc)) =
                (&finding.kind, main_doc(finding))
            else {
                return;
            };
            out.push((
                msg!("fix-add-comment"),
                Action::Input {
                    input: InputKind::Text,
                    initial: String::new(),
                    prompt: msg!("prompt-comment"),
                    then: Then::Annotation {
                        doc,
                        subject: Some(iri.clone()),
                        property: model::rdfs!("comment"),
                        lang: cx.languages().into_iter().next(),
                        iri: false,
                    },
                },
            ));
        },
    },
    Telling {
        rule: ids::MODELING_MISUSED_ANNOTATION,
        words: |finding, _| {
            let FindingKind::MisusedAnnotation { iri, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!("problem-misused-annotation", entity = entity(iri)),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            let FindingKind::MisusedAnnotation { label, comment, .. } = &finding.kind else {
                return;
            };
            if let (Some(l), Some(c)) = (cx.comp(*label), cx.comp(*comment))
                && let Some((new_label, new_comment)) = build::swapped_values(l, c)
            {
                out.push((
                    msg!("fix-swap-label-and-comment"),
                    Action::Commands(vec![
                        replace(*label, new_label),
                        replace(*comment, new_comment),
                    ]),
                ));
            }
        },
    },
    Telling {
        rule: ids::PROJECT_FUNCTIONAL_ANNOTATION,
        words: |finding, _| {
            let FindingKind::AnnotationValues {
                subject,
                property,
                lang: Some(lang),
                values,
            } = &finding.kind
            else {
                return None;
            };
            let message = if lang.is_empty() {
                msg!(
                    "problem-values-without-language",
                    entity = entity(subject),
                    count = number(values.len()),
                    property = entity(property)
                )
            } else {
                msg!(
                    "problem-values-in-language",
                    entity = entity(subject),
                    count = number(values.len()),
                    language = text(lang.clone()),
                    property = entity(property)
                )
            };
            Some((message, Some(msg!("detail-functional-annotation"))))
        },
        fixes: |finding, cx, out| {
            let FindingKind::AnnotationValues { values, .. } = &finding.kind else {
                return;
            };
            // One value stays with every assertion of it; equal assertions in several documents are the other
            // rule's question.
            for (at, group) in values.iter().enumerate() {
                let Some(keep) = group.first() else {
                    continue;
                };
                // The value as the group has it: without surrounding space; none, no fix.
                let Some(value) =
                    cx.comp(*keep)
                        .and_then(|c| match model::facts::shape(&c.component) {
                            model::facts::Shape::AnnotationAssertion { value, .. }
                            | model::facts::Shape::OntologyAnnotation { value, .. } => {
                                value.text().map(|text| text.trim().to_owned())
                            }
                            _ => None,
                        })
                else {
                    continue;
                };
                out.push((
                    msg!("fix-keep-value", value = text(value)),
                    Action::Commands(
                        values
                            .iter()
                            .enumerate()
                            .filter(|(other, _)| *other != at)
                            .flat_map(|(_, group)| group.iter().map(|id| remove(*id)))
                            .collect(),
                    ),
                ));
            }
        },
    },
    Telling {
        rule: ids::PROJECT_DUPLICATE_ANNOTATION,
        words: |finding, _| {
            let FindingKind::AnnotationValues {
                subject, values, ..
            } = &finding.kind
            else {
                return None;
            };
            let docs: std::collections::BTreeSet<_> =
                values.iter().flatten().map(|id| id.doc).collect();
            Some((
                msg!(
                    "problem-duplicate-annotation",
                    entity = entity(subject),
                    count = number(docs.len())
                ),
                None,
            ))
        },
        fixes: |finding, cx, out| {
            let FindingKind::AnnotationValues { values, .. } = &finding.kind else {
                return;
            };
            // Removed from all documents but one.
            for id in values.iter().flatten().skip(1) {
                let file = crate::names::doc_label(cx.snapshot, id.doc);
                out.push((
                    msg!("fix-remove-duplicate-in", file = text(file)),
                    Action::Commands(vec![remove(*id)]),
                ));
            }
        },
    },
];
