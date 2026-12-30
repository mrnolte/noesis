//! Annotations: labels, comments, languages, versions and licenses.

use analysis::{FindingKind, ids, names};
use commands::Command;
use model::facts::{Shape, build, shape};
use model::{Annotations, AxiomId, Comp, annotation};

use super::{Telling, components, main_doc, reason};
use crate::diagnostic::InputKind;
use crate::diagnostic::fixes::{Action, FixContext, Then, add, label_of, remove, replace};
use crate::message::{kind_case, msg};

/// Labels up to this many characters are names. In a large ontology with many descriptions among its labels, the longest
/// name has 39 characters and the shortest description 43.
const LONGEST_NAME: usize = 40;

/// How much of a value the title of a fix shows, in characters.
const LONGEST_TITLE: usize = 60;

/// The beginning of `value` on one line, for the title of a fix.
fn excerpt(value: &str) -> String {
    let line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((end, _)) = line.char_indices().nth(LONGEST_TITLE) else {
        return line;
    };
    let cut = match line[..end].rfind(' ') {
        // The character after may be the space that ends a word.
        _ if line[end..].starts_with(' ') => end,
        Some(space) => space,
        None => end,
    };
    format!("{}…", &line[..cut])
}

/// The text of the annotation `comp` without surrounding space; `None` for another value.
fn value_text(comp: &Comp) -> Option<String> {
    match shape(&comp.component) {
        Shape::AnnotationAssertion { value, .. } | Shape::OntologyAnnotation { value, .. } => {
            value.text().map(|text| text.trim().to_owned())
        }
        _ => None,
    }
}

/// Whether the label `text` rather describes than names, beside a label of `shortest` characters.
fn describes(text: &str, shortest: usize) -> bool {
    let length = text.chars().count();
    (length > LONGEST_NAME || text.contains(['\n', '\r'])) && length >= 2 * shortest
}

/// Makes the labels `labels` comments, each in its document with its text, language and annotations. A comment that
/// says the same there already gets the annotations of both.
fn as_comments(cx: &FixContext<'_>, labels: &[AxiomId]) -> Option<Vec<Command>> {
    let mut out = Vec::new();
    let mut joined: Vec<(AxiomId, Annotations)> = Vec::new();
    for id in labels {
        let label = cx.comp(*id)?;
        let comment = build::with_property(label, model::rdfs!("comment"))?;
        // The settings may count comments as labels.
        if comment == *label {
            return None;
        }
        let Some((there, own)) = same_statement(cx, *id, &comment) else {
            out.push(replace(*id, comment));
            continue;
        };
        let added = annotation::row_annotations(&comment).iter().cloned();
        match joined.iter_mut().find(|(of, _)| *of == there) {
            Some((_, all)) => all.extend(added),
            None => joined.push((there, own.iter().cloned().chain(added).collect())),
        }
        out.push(remove(*id));
    }
    for (id, all) in joined {
        let comp = cx.comp(id)?;
        if all != *annotation::row_annotations(comp) {
            out.push(replace(
                id,
                annotation::with_row_annotations(comp, all.clone())
                    .unwrap_or_else(|| annotation::annotated(comp.component.clone(), all)),
            ));
        }
    }
    Some(out)
}

/// The component of the document of `beside` that states what `comp` does, with its annotations.
fn same_statement<'a>(
    cx: &FixContext<'a>,
    beside: AxiomId,
    comp: &Comp,
) -> Option<(AxiomId, &'a Annotations)> {
    let store = cx.snapshot.document(beside.doc)?.store();
    let bare = annotation::without_row_annotations(&comp.component);
    let of_subject = annotation::assertion_subject(&comp.component).map(|iri| model::iri(&iri));
    let keys: Vec<_> = match &of_subject {
        Some(iri) => store.by_iri(iri).collect(),
        None => store.by_kind(model::Kinded::kind(comp)).collect(),
    };
    keys.into_iter()
        .filter_map(|key| Some((key, store.get(key)?)))
        .find(|(_, other)| annotation::without_row_annotations(&other.component) == bare)
        .map(|(key, other)| {
            let id = AxiomId {
                doc: beside.doc,
                key,
            };
            (id, annotation::row_annotations(other))
        })
}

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
            let FindingKind::AnnotationValues {
                subject, values, ..
            } = &finding.kind
            else {
                return;
            };
            // The values as the groups have them: without surrounding space; none, no fix.
            let texts: Vec<(usize, String)> = values
                .iter()
                .enumerate()
                .filter_map(|(at, group)| Some((at, value_text(cx.comp(*group.first()?)?)?)))
                .collect();
            // The one label that spells the name of the subject is most likely the one to keep.
            let name = names::normalize_label(names::local_name(subject));
            let mut spelled = texts
                .iter()
                .filter(|(_, text)| !name.is_empty() && names::normalize_label(text) == name)
                .map(|(at, _)| *at);
            let named = spelled.next().filter(|_| spelled.next().is_none());
            // A description among the labels loses nothing as a comment, so that comes before removing any.
            for (at, text) in &texts {
                let shortest = texts
                    .iter()
                    .filter(|(other, _)| other != at)
                    .map(|(_, text)| text.chars().count())
                    .min();
                if named != Some(*at)
                    && shortest.is_some_and(|shortest| describes(text, shortest))
                    && let Some(commands) = as_comments(cx, &values[*at])
                {
                    out.push((
                        msg!("fix-make-comment", value = text(excerpt(text))),
                        Action::Commands(commands),
                    ));
                }
            }
            // One value stays with every assertion of it; equal assertions in several documents are the other
            // rule's question.
            let mut keeps: Vec<&(usize, String)> = texts.iter().collect();
            keeps.sort_by_key(|(at, _)| named != Some(*at));
            for (at, value) in keeps {
                out.push((
                    msg!("fix-keep-value", value = text(excerpt(value))),
                    Action::Commands(
                        values
                            .iter()
                            .enumerate()
                            .filter(|(other, _)| other != at)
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
