//! Annotations: labels, comments, languages, versions and licenses.

use analysis::{FindingKind, ids, names};
use commands::Command;
use model::facts::{Shape, build, shape};
use model::{AxiomId, Comp, Component, DocId, annotation};

use super::{Telling, components, main_doc, reason};
use crate::diagnostic::InputKind;
use crate::diagnostic::fixes::{Action, Fix, FixContext, Then, add, label_of, remove, replace};
use crate::message::{kind_case, msg};

/// Labels up to this many characters are names. In a large ontology with many descriptions among its labels, the longest
/// name has 39 characters and the shortest description 43.
const LONGEST_NAME: usize = 40;

/// How much of a value the title of a fix shows, in characters.
const LONGEST_TITLE: usize = 60;

/// How much of the beginning of a value, and of the text where it differs from another, a title shows with both.
const LONGEST_PART: usize = 30;

/// `value` on one line.
fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first `most` characters of `line` up to the end of a word, with an ellipsis where that leaves something out.
fn beginning(line: &str, most: usize) -> String {
    let Some((end, _)) = line.char_indices().nth(most) else {
        return line.to_owned();
    };
    let cut = match line[..end].rfind(' ') {
        // The character after may be the space that ends a word.
        _ if line[end..].starts_with(' ') => end,
        Some(space) => space,
        None => end,
    };
    format!("{}…", &line[..cut])
}

/// What the titles of fixes show of `values`, for each: its beginning on one line, and where a longer one begins as
/// another, also the text from where the two differ.
fn excerpts<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let lines: Vec<String> = values.map(one_line).collect();
    let short: Vec<String> = lines
        .iter()
        .map(|line| beginning(line, LONGEST_TITLE))
        .collect();
    let alike = |line: &str, other: &str| -> usize {
        line.char_indices()
            .zip(other.chars())
            .find(|((_, a), b)| a != b)
            .map_or(line.len().min(other.len()), |((at, _), _)| at)
    };
    lines
        .iter()
        .zip(&short)
        .map(|(line, title)| {
            let differs = lines
                .iter()
                .zip(&short)
                .filter(|(other, begins)| *other != line && *begins == title)
                .map(|(other, _)| alike(line, other))
                .max();
            let Some(differs) = differs else {
                return title.clone();
            };
            // From the word where they differ, unless it is a very long one.
            let word = if line[differs..].starts_with(' ') {
                differs + 1
            } else {
                line[..differs].rfind(' ').map_or(0, |space| space + 1)
            };
            let near = line[..differs]
                .char_indices()
                .rev()
                .nth(LONGEST_PART / 2)
                .map_or(0, |(at, _)| at);
            format!(
                "{} {}",
                beginning(line, LONGEST_PART),
                beginning(&line[word.max(near)..], LONGEST_PART)
            )
        })
        .collect()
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

/// How a label that may be a description reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    /// Long, but it may be a long name.
    Long,
    /// It ends as a sentence or has paragraphs.
    Described,
}

/// How the label `text` reads if it may be a description, beside other labels of which the shortest name has
/// `shortest` characters; without that, only what reads as a description may be one.
fn describes(text: &str, shortest: Option<usize>) -> Option<Reads> {
    let paragraphs = text
        .lines()
        .skip_while(|line| line.trim().is_empty())
        .any(|line| line.trim().is_empty());
    let length = one_line(text).chars().count();
    if !paragraphs && length <= LONGEST_NAME || shortest.is_some_and(|name| length < 2 * name) {
        return None;
    }
    let sentence = text
        .trim_end_matches(|c: char| c.is_whitespace() || "\"'”’“»«)]".contains(c))
        .ends_with(['.', '!', '?', '…', '。']);
    match shortest {
        _ if paragraphs || sentence => Some(Reads::Described),
        Some(_) => Some(Reads::Long),
        None => None,
    }
}

/// A comment as a fix leaves it.
struct Said {
    id: AxiomId,
    comp: Comp,
    /// What it states without its annotations.
    bare: Component,
    /// Whether the document has it otherwise.
    changed: bool,
}

/// Makes the labels `labels` comments, each in its document with its text, language and annotations. A comment that
/// says the same there is one with it only if the annotations of one are among those of the other: which of them
/// belong together stays as it was.
fn as_comments(cx: &FixContext<'_>, labels: &[AxiomId]) -> Option<Vec<Command>> {
    let mut out = Vec::new();
    let mut said: Vec<Said> = Vec::new();
    for id in labels {
        let label = cx.comp(*id)?;
        let comment = build::with_property(label, model::rdfs!("comment"))?;
        // The settings may count comments as labels.
        if comment == *label {
            return None;
        }
        let bare = annotation::without_row_annotations(&comment.component);
        for (there, comp) in same_statements(cx, id.doc, &comment, &bare) {
            if said.iter().all(|other| other.id != there) {
                said.push(Said {
                    id: there,
                    comp: comp.clone(),
                    bare: bare.clone(),
                    changed: false,
                });
            }
        }
        let own = annotation::row_annotations(&comment);
        let mut same: Vec<&mut Said> = said
            .iter_mut()
            .filter(|other| other.id.doc == id.doc && other.bare == bare)
            .collect();
        if same
            .iter()
            .any(|other| own.is_subset(annotation::row_annotations(&other.comp)))
        {
            out.push(remove(*id));
        } else if let Some(less) = same
            .iter_mut()
            .find(|other| annotation::row_annotations(&other.comp).is_subset(own))
        {
            less.comp = comment;
            less.changed = true;
            out.push(remove(*id));
        } else {
            said.push(Said {
                id: *id,
                comp: comment,
                bare,
                changed: true,
            });
        }
    }
    out.extend(
        said.into_iter()
            .filter(|comment| comment.changed)
            .map(|comment| replace(comment.id, comment.comp)),
    );
    Some(out)
}

/// The components of `doc` that state what `comp` does, `bare` without its annotations.
fn same_statements<'a>(
    cx: &FixContext<'a>,
    doc: DocId,
    comp: &Comp,
    bare: &Component,
) -> Vec<(AxiomId, &'a Comp)> {
    let Some(document) = cx.snapshot.document(doc) else {
        return Vec::new();
    };
    let store = document.store();
    let keys: Vec<_> = match bare {
        // Its annotations are part of what it states.
        Component::OntologyAnnotation(_) => store.by_kind(model::Kinded::kind(comp)).collect(),
        _ => store.logically_equal(bare).collect(),
    };
    keys.into_iter()
        .filter_map(|key| Some((AxiomId { doc, key }, store.get(key)?)))
        .filter(|(_, other)| annotation::without_row_annotations(&other.component) == *bare)
        .collect()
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
                subject,
                lang: Some(lang),
                values,
                ..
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
            let shown = excerpts(texts.iter().map(|(_, text)| text.as_str()));
            let shown: Vec<(usize, &str, String)> = texts
                .iter()
                .zip(shown)
                .map(|((at, text), shown)| (*at, text.as_str(), shown))
                .collect();
            // Labels without a language may be of several, and an abbreviation says nothing of how long a name is.
            let shortest = |at: usize| {
                texts
                    .iter()
                    .filter(|(other, text)| {
                        *other != at && !lang.is_empty() && !model::names::is_acronym(text)
                    })
                    .map(|(_, text)| one_line(text).chars().count())
                    .min()
            };
            let mut comments = Vec::new();
            for (at, value, title) in &shown {
                if named != Some(*at)
                    && let Some(reads) = describes(value, shortest(*at))
                    && let Some(commands) = as_comments(cx, &values[*at])
                {
                    let fix = Fix::about(
                        values[*at][0],
                        msg!("fix-make-comment", value = text(title.clone())),
                        Action::Commands(commands),
                    );
                    comments.push((reads, fix));
                }
            }
            let (described, long): (Vec<_>, Vec<_>) = comments
                .into_iter()
                .partition(|(reads, _)| *reads == Reads::Described);
            // A description loses nothing as a comment, so that comes before removing any.
            for (_, fix) in described {
                out.push(fix);
            }
            // One value stays with every assertion of it; equal assertions in several documents are the other
            // rule's question.
            let mut keeps: Vec<_> = shown.iter().collect();
            keeps.sort_by_key(|(at, ..)| named != Some(*at));
            for (at, _, title) in keeps {
                out.push(Fix::about(
                    values[*at][0],
                    msg!("fix-keep-value", value = text(title.clone())),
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
            for (_, fix) in long {
                out.push(fix);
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
