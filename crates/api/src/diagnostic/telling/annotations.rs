//! Annotations: labels, comments, languages, versions and licenses.

use analysis::names::{Beside, Reads, describes, one_line};
use analysis::{FindingKind, ids, names};
use commands::Command;
use model::facts::{Shape, Value, build, shape};
use model::{AxiomId, Comp, Component, DocId, Iri, annotation};

use super::{Telling, components, main_doc, reason};
use crate::diagnostic::InputKind;
use crate::diagnostic::fixes::{
    Action, Fix, FixContext, Then, add, label_in_words, label_without_escapes, remove, replace,
    same_statements,
};
use crate::message::{Arg, kind_case, msg};

/// How much of a value the title of a fix shows, in characters.
pub(crate) const LONGEST_TITLE: usize = 60;

/// How much of the beginning of a value, and of the text where it differs from another, a title shows with both.
const LONGEST_PART: usize = 30;

/// The first `most` characters of `line` up to the end of a word, with an ellipsis where that leaves something out.
pub(crate) fn beginning(line: &str, most: usize) -> String {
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

/// `value` on one line with its space shown, except for single spaces.
fn with_shown_space(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars().peekable();
    let mut in_space = false;
    while let Some(c) = chars.next() {
        let next = chars.peek().is_some_and(|c| c.is_whitespace());
        match c {
            ' ' if !in_space && !next => out.push(' '),
            ' ' => out.push('␣'),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => out.push('↵'),
            '\t' => out.push('⇥'),
            c if c.is_whitespace() => out.push_str(&format!("‹U+{:04X}›", u32::from(c))),
            c => out.push(c),
        }
        in_space = c.is_whitespace();
    }
    out
}

/// What the titles of fixes show of `values`, for each: its beginning on one line, where only space tells it from
/// another with that space, and where a longer one begins as another, also the text from where the two differ.
fn excerpts(values: &[&str]) -> Vec<String> {
    let lines: Vec<String> = values.iter().map(|value| one_line(value)).collect();
    let lines: Vec<String> = values
        .iter()
        .zip(&lines)
        .map(|(value, line)| {
            let alike = values
                .iter()
                .zip(&lines)
                .any(|(other, its)| its == line && other != value);
            if alike {
                with_shown_space(value)
            } else {
                line.clone()
            }
        })
        .collect();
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

/// The text of the annotation `comp` without surrounding space, with its datatype; `None` for another value.
fn value_text(comp: &Comp) -> Option<(String, Option<Iri>)> {
    match shape(&comp.component) {
        Shape::AnnotationAssertion {
            value: Value::Literal { text, datatype, .. },
            ..
        }
        | Shape::OntologyAnnotation {
            value: Value::Literal { text, datatype, .. },
            ..
        } => Some((text.trim().to_owned(), datatype)),
        _ => None,
    }
}

/// The language of the annotation `comp`, as its tag is written.
fn value_language(comp: &Comp) -> Option<String> {
    match shape(&comp.component) {
        Shape::AnnotationAssertion { value, .. } => value.lang().map(str::to_owned),
        _ => None,
    }
}

/// What makes the label `label`, which describes `iri`, a comment and the name of `iri` its label: the text with its
/// annotations goes to the comment, the new label has its property and its language or datatype. Of the comments `empty`
/// of its document go those without annotations. With the words of that label; `None` if the name has none, or if
/// comments count as labels.
fn name_instead(
    cx: &FixContext<'_>,
    iri: &Iri,
    label: AxiomId,
    language: Option<&str>,
    empty: &[AxiomId],
) -> Option<(String, Vec<Command>)> {
    if (cx.state.names.properties()).contains(&model::rdfs!("comment")) {
        return None;
    }
    let words = label_in_words(iri, language)?;
    let named = build::with_text(cx.comp(label)?, &words)?;
    let mut commands = as_comments(cx, &[label])?;
    commands.push(add(
        label.doc,
        annotation::without_row_annotations(&named.component),
    ));
    let bare =
        |id: &&AxiomId| (cx.comp(**id)).is_some_and(|c| annotation::row_annotations(c).is_empty());
    commands.extend(empty.iter().filter(bare).map(|id| remove(*id)));
    Some((words, commands))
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
    // The labels that become one with a comment, by its place in `said`.
    let mut joined: Vec<(AxiomId, usize)> = Vec::new();
    let mut said: Vec<Said> = Vec::new();
    for id in labels {
        let label = cx.comp(*id)?;
        let comment = build::with_property(label, model::rdfs!("comment"))?;
        // The settings may count comments as labels.
        if comment == *label {
            return None;
        }
        let bare = annotation::without_row_annotations(&comment.component);
        for (there, comp) in same_statements(cx.snapshot, id.doc, &bare) {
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
        let find = |fits: &dyn Fn(&model::Annotations) -> bool| {
            said.iter().position(|other| {
                other.id.doc == id.doc
                    && other.bare == bare
                    && fits(annotation::row_annotations(&other.comp))
            })
        };
        if let Some(at) = find(&|theirs| own.is_subset(theirs)) {
            joined.push((*id, at));
        } else if let Some(at) = find(&|theirs| theirs.is_subset(own)) {
            said[at].comp = comment;
            said[at].changed = true;
            joined.push((*id, at));
        } else {
            said.push(Said {
                id: *id,
                comp: comment,
                bare,
                changed: true,
            });
        }
    }
    let joined: Vec<Command> = joined
        .into_iter()
        .map(|(id, at)| replace(id, said[at].comp.clone()))
        .collect();
    let changed = said
        .into_iter()
        .filter(|comment| comment.changed)
        .map(|comment| replace(comment.id, comment.comp));
    Some(changed.chain(joined).collect())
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
                    out.push(Fix::about(
                        &lang.clone(),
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
                out.push(Fix::about(
                    lang,
                    msg!("fix-add-label-in", language = text(lang.clone())),
                    Action::Input {
                        input: InputKind::Text,
                        initial: label_without_escapes(iri, Some(lang)).unwrap_or_default(),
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
            let Some(label) = label_without_escapes(iri, Some(&lang)) else {
                return;
            };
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
        words: |finding, cx| {
            let message = match &finding.kind {
                FindingKind::MisusedAnnotation { iri, .. } => {
                    msg!("problem-misused-annotation", entity = entity(iri))
                }
                // The entity may be shown by this very label.
                FindingKind::DescribingLabel { label, .. } => {
                    let (value, _) = value_text(cx.comp(*label)?)?;
                    msg!(
                        "problem-describing-label",
                        label = text(beginning(&one_line(&value), LONGEST_TITLE))
                    )
                }
                _ => return None,
            };
            Some((message, reason(finding)))
        },
        fixes: |finding, cx, out| {
            if let FindingKind::DescribingLabel { iri, label, empty } = &finding.kind
                && let Some(comp) = cx.comp(*label)
                && let Some((value, _)) = value_text(comp)
                && let language = value_language(comp)
                && let Some((name, commands)) =
                    name_instead(cx, iri, *label, language.as_deref(), empty)
            {
                let value = beginning(&one_line(&value), LONGEST_PART);
                out.push((
                    msg!(
                        "fix-make-comment-and-label",
                        value = same(Arg::message(msg!("value-quoted", value = text(value)))),
                        label = text(name),
                        language = case(language.unwrap_or_else(|| "untagged".to_owned()))
                    ),
                    Action::Commands(commands),
                ));
            }
            let FindingKind::MisusedAnnotation { label, comment, .. } = &finding.kind else {
                return;
            };
            if let (Some(l), Some(c)) = (cx.comp(*label), cx.comp(*comment))
                && let (Some((said, _)), Some((explained, _))) = (value_text(l), value_text(c))
                && names::exchangeable(&said, &explained)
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
            let (texts, types): (Vec<(usize, String)>, Vec<Option<Iri>>) = values
                .iter()
                .enumerate()
                .filter_map(|(at, group)| {
                    let (text, datatype) = value_text(cx.comp(*group.first()?)?)?;
                    Some(((at, text), datatype))
                })
                .unzip();
            // The one label that spells the name of the subject is most likely the one to keep.
            let name = names::normalize_label(&names::readable_name(subject));
            let mut spelled = texts
                .iter()
                .filter(|(_, text)| !name.is_empty() && names::normalize_label(text) == name)
                .map(|(at, _)| *at);
            let named = spelled.next().filter(|_| spelled.next().is_none());
            let lines = excerpts(
                &texts
                    .iter()
                    .map(|(_, text)| text.as_str())
                    .collect::<Vec<_>>(),
            );
            // The value in a title, with its datatype where only that tells it from another.
            let titled = |line: &String, datatype: &Option<Iri>| {
                let alike = lines.iter().filter(|other| *other == line).count() > 1;
                match datatype {
                    Some(datatype) if alike => Arg::message(msg!(
                        "value-of-type",
                        value = text(line.clone()),
                        type = entity(datatype.to_string())
                    )),
                    _ => Arg::message(msg!("value-quoted", value = text(line.clone()))),
                }
            };
            let shown: Vec<(usize, &str, Arg)> = texts
                .iter()
                .zip(&types)
                .zip(&lines)
                .map(|(((at, text), datatype), line)| {
                    let title = titled(line, datatype);
                    (*at, text.as_str(), title)
                })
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
                    && let Some(reads) = describes(
                        value,
                        Beside::Labels {
                            shortest: shortest(*at),
                        },
                    )
                    && let Some(commands) = as_comments(cx, &values[*at])
                {
                    let fix = Fix::about(
                        &values[*at][0],
                        msg!("fix-make-comment", value = same(title.clone())),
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
                    &values[*at][0],
                    msg!(
                        "fix-keep-value",
                        language = case(if lang.is_empty() {
                            "untagged".to_owned()
                        } else {
                            lang.clone()
                        }),
                        value = same(title.clone())
                    ),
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
            // It stays in the first document and goes from another, there with every copy.
            let mut docs: Vec<(DocId, Vec<AxiomId>)> = Vec::new();
            for id in values.iter().flatten() {
                match docs.iter_mut().find(|(doc, _)| *doc == id.doc) {
                    Some((_, copies)) => copies.push(*id),
                    None => docs.push((id.doc, vec![*id])),
                }
            }
            for (doc, copies) in docs.into_iter().skip(1) {
                out.push(Fix::about(
                    &doc,
                    msg!("fix-remove-duplicate-in", file = text(cx.file(doc))),
                    Action::Commands(copies.into_iter().map(remove).collect()),
                ));
            }
        },
    },
];
