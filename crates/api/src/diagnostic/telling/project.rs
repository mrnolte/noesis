//! Ontology IRIs: missing, shared by several files, with a file extension.

use analysis::{Finding, FindingKind, ids};

use super::{Telling, entities, main_doc, reason};
use crate::diagnostic::InputKind;
use crate::diagnostic::fixes::{Action, Fix, FixContext, Fixes, Then};
use crate::message::{Arg, Message, msg};

/// The file `finding` is about. These problems stand together in the list, not under their files.
fn its_file(finding: &Finding, cx: &FixContext<'_>) -> Option<Arg> {
    let document = cx.snapshot.document(main_doc(finding)?)?;
    Some(Arg::file(document.path().to_owned()))
}

/// The fixes of two project files with one IRI: another one for this file, or a look at the other.
fn shared_iri(
    finding: &Finding,
    title: Message,
    prompt: Message,
    then: fn(model::DocId) -> Then,
    out: &mut Fixes,
) {
    let FindingKind::Entities { iris, .. } = &finding.kind else {
        return;
    };
    let (Some(doc), Some(iri)) = (main_doc(finding), iris.first()) else {
        return;
    };
    out.push((
        title,
        Action::Input {
            input: InputKind::Iri,
            initial: iri.to_string(),
            prompt,
            then: then(doc),
        },
    ));
    for other in &finding.related {
        out.push(Fix::about(
            other,
            msg!("fix-go-to-other-file"),
            Action::Navigate(other.clone()),
        ));
    }
}

pub(super) const TELLINGS: &[Telling] = &[
    Telling {
        rule: ids::PROJECT_DUPLICATE_ONTOLOGY_IRI,
        words: |finding, cx| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-duplicate-ontology-iri",
                    file = same(its_file(finding, cx)?),
                    iris = list(entities(iris))
                ),
                Some(msg!("detail-duplicate-iri")),
            ))
        },
        fixes: |finding, _, out| {
            shared_iri(
                finding,
                msg!("fix-change-ontology-iri"),
                msg!("prompt-ontology-iri"),
                Then::OntologyIri,
                out,
            );
        },
    },
    Telling {
        rule: ids::PROJECT_DUPLICATE_VERSION_IRI,
        words: |finding, cx| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-duplicate-version-iri",
                    file = same(its_file(finding, cx)?),
                    iris = list(entities(iris))
                ),
                Some(msg!("detail-duplicate-iri")),
            ))
        },
        fixes: |finding, _, out| {
            shared_iri(
                finding,
                msg!("fix-change-version-iri"),
                msg!("prompt-version-iri"),
                Then::VersionIri,
                out,
            );
        },
    },
    Telling {
        rule: ids::PROJECT_MISSING_ONTOLOGY_IRI,
        words: |finding, cx| {
            Some((
                msg!(
                    "problem-missing-ontology-iri",
                    file = same(its_file(finding, cx)?)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            let Some(doc) = main_doc(finding) else {
                return;
            };
            let initial = cx
                .snapshot
                .document(doc)
                .map(|d| {
                    let stem = d.path().file_stem().unwrap_or("ontology").to_owned();
                    match d.prefixes().get("") {
                        Some(ns) => ns.trim_end_matches(['#', '/']).to_owned(),
                        None => format!("http://example.org/{stem}"),
                    }
                })
                .unwrap_or_default();
            out.push((
                msg!("fix-set-ontology-iri"),
                Action::Input {
                    input: InputKind::Iri,
                    initial,
                    prompt: msg!("prompt-ontology-iri"),
                    then: Then::OntologyIri(doc),
                },
            ));
        },
    },
    Telling {
        rule: ids::MODELING_IRI_FILE_EXTENSION,
        words: |finding, _| Some((msg!("problem-iri-file-extension"), reason(finding))),
        fixes: |finding, cx, out| {
            let Some(doc) = main_doc(finding) else {
                return;
            };
            let initial = cx
                .snapshot
                .document(doc)
                .and_then(|d| {
                    d.store()
                        .ontology_ids()
                        .next()
                        .and_then(|(_, id)| id.iri.clone())
                })
                .map(|iri| {
                    let iri: &str = &iri;
                    match iri.rfind('.') {
                        Some(dot) if dot > iri.rfind('/').unwrap_or(0) => iri[..dot].to_owned(),
                        _ => iri.to_owned(),
                    }
                })
                .unwrap_or_default();
            out.push((
                msg!("fix-change-ontology-iri"),
                Action::Input {
                    input: InputKind::Iri,
                    initial,
                    prompt: msg!("prompt-ontology-iri"),
                    then: Then::OntologyIri(doc),
                },
            ));
        },
    },
];
