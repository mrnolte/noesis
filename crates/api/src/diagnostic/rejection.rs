//! Rejected commands as response-only diagnostics, outside the findings cache.

use analysis::{HeaderPart, Target};
use commands::{ConflictCause, Rejection, Touch, ViolationKind};
use model::{DocId, Snapshot};
use syntax::Sources;

use super::{Diagnostic, QuickFix, QuickFixKind, Severity, locate::Locator, rules};
use crate::message::{Message, msg};

/// Where `t` is. A changed header does not say which field changed: it is the one the rejected `commands` set, the
/// ontology as a whole if they set both or none.
fn touch(t: &Touch, commands: &[Vec<Target>]) -> Target {
    match t {
        Touch::Component(id) => Target::Component { id: *id, iri: None },
        Touch::Header(doc) => {
            let mut fields = distinct(
                commands
                    .iter()
                    .flatten()
                    .filter(|target| matches!(target, Target::Header { doc: d, .. } if d == doc))
                    .cloned()
                    .collect(),
            );
            match fields.pop() {
                Some(field) if fields.is_empty() => field,
                _ => Target::Document(*doc),
            }
        }
        Touch::Prefix(doc, name) => Target::Prefix {
            doc: *doc,
            name: name.clone(),
        },
        Touch::Text(doc) => Target::Document(*doc),
    }
}

/// `items` without repetitions, in their order.
fn distinct<T: PartialEq>(items: Vec<T>) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(items.len());
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn violation(kind: &ViolationKind) -> Option<Target> {
    let component = |id| Some(Target::Component { id, iri: None });
    let document = |doc| Some(Target::Document(doc));
    match kind {
        ViolationKind::UnknownComponent(id)
        | ViolationKind::KeyInUse(id)
        | ViolationKind::KeyNotIssued(id)
        | ViolationKind::OntologyIdNotMovable(id)
        | ViolationKind::SameDocument(id) => component(*id),
        ViolationKind::Duplicate { existing } | ViolationKind::SeveralOntologyIds { existing } => {
            component(*existing)
        }
        ViolationKind::UnknownDocument(doc)
        | ViolationKind::NoSourceText(doc)
        | ViolationKind::NotWritable { doc, .. }
        | ViolationKind::InputNotSupported { doc, .. }
        | ViolationKind::MissingDeclarations { doc, .. }
        | ViolationKind::DeclarationStillUsed { doc, .. }
        | ViolationKind::InvalidTextEdits { doc, .. } => document(*doc),
        ViolationKind::UnknownPrefix { doc, prefix } => Some(Target::Prefix {
            doc: *doc,
            name: prefix.clone(),
        }),
        ViolationKind::Malformed(_)
        | ViolationKind::InvalidPrefixName(_)
        | ViolationKind::InvalidNamespace(_) => None,
    }
}

/// The rejection's locations and typed details; never inserted into the findings cache. `label` names what was refused,
/// where that has a name.
pub(crate) fn diagnostics(
    rejection: &Rejection,
    label: Option<&commands::Label>,
    snapshot: &Snapshot,
    sources: &Sources,
    commands: &[Vec<Target>],
) -> Vec<Diagnostic> {
    let locator = Locator { snapshot, sources };
    let fallback = || {
        snapshot
            .current_ontology()
            .or_else(|| snapshot.documents().next().map(|d| d.id()))
    };
    let make = |rule, targets: Vec<Target>, detail: Message| {
        let key = format!("{targets:?}|{}", detail.key());
        let mut locations = distinct(targets.iter().map(|t| locator.locate(t)).collect());
        if locations.is_empty() {
            if let Some(doc) = fallback() {
                locations.push(locator.locate(&Target::Document(doc)));
            } else {
                locations.push(super::Location::nowhere());
            }
        }
        let mut d = Diagnostic::new(
            rule,
            Severity::Error,
            locations[0].clone(),
            match rule {
                rules::COMMAND_READ_ONLY => msg!("problem-command-read-only"),
                rules::COMMAND_CONFLICT => match label {
                    Some(label) => msg!(
                        "problem-command-conflict",
                        command = message(label.into()),
                        why = message(detail.clone())
                    ),
                    None => msg!("problem-change-conflict", why = message(detail.clone())),
                },
                _ => msg!("problem-command-invalid"),
            },
            (rule != rules::COMMAND_CONFLICT).then_some(detail),
        );
        d.id = format!("{:016x}", analysis::FindingId::of(rule, &key).0);
        d.locations = locations;
        d.fixes.push(QuickFix::new(
            msg!("fix-go-to-command-target"),
            QuickFixKind::Navigate {
                location: d.locations[0].clone(),
            },
        ));
        d
    };
    let docs = |docs: Vec<DocId>| docs.into_iter().map(Target::Document).collect();
    // A rejection that does not say what conflicts is about what the commands meant to change.
    let asked = || commands.iter().flatten().cloned().collect::<Vec<_>>();
    let why = || crate::refusal::rejection(rejection, snapshot, commands);
    match rejection {
        Rejection::Invalid(violations) => violations
            .iter()
            .map(|v| {
                make(
                    rules::COMMAND_INVALID,
                    violation(&v.kind)
                        .map(|target| vec![target])
                        .unwrap_or_else(|| commands.get(v.command).cloned().unwrap_or_default()),
                    msg!(
                        "detail-command",
                        command = text(v.command.to_string()),
                        why = message(crate::refusal::violation(&v.kind))
                    ),
                )
            })
            .collect(),
        Rejection::ReadOnly(read_only) => vec![make(
            rules::COMMAND_READ_ONLY,
            docs(read_only.iter().map(|d| d.doc).collect()),
            why(),
        )],
        Rejection::Conflict { cause, .. } => vec![make(
            rules::COMMAND_CONFLICT,
            match cause {
                ConflictCause::Overlap(touches) => {
                    touches.iter().map(|t| touch(t, commands)).collect()
                }
                ConflictCause::HistoryExpired => asked(),
            },
            why(),
        )],
        Rejection::UnknownRevision { .. } => vec![make(rules::COMMAND_CONFLICT, asked(), why())],
        Rejection::SourcePending(doc) => {
            vec![make(rules::COMMAND_INVALID, docs(vec![*doc]), why())]
        }
    }
}

/// The locations of a command, retained before it is sent to the writer.
pub(crate) fn targets(command: &commands::Command) -> Vec<Target> {
    use commands::Command;
    match command {
        Command::AddComponent { doc, .. } | Command::ApplyTextEdits { doc, .. } => {
            vec![Target::Document(*doc)]
        }
        Command::SetOntologyIri { doc, .. } => vec![Target::Header {
            doc: *doc,
            part: HeaderPart::OntologyIri,
        }],
        Command::SetVersionIri { doc, .. } => vec![Target::Header {
            doc: *doc,
            part: HeaderPart::VersionIri,
        }],
        Command::SetPrefix { doc, prefix, .. } | Command::RemovePrefix { doc, prefix } => {
            vec![Target::Prefix {
                doc: *doc,
                name: prefix.clone(),
            }]
        }
        Command::RestoreComponent { id, .. }
        | Command::RemoveComponent { id }
        | Command::ReplaceComponent { id, .. }
        | Command::SetAxiomAnnotations { id, .. } => vec![Target::Component { id: *id, iri: None }],
        Command::MoveComponents { ids, to } | Command::CopyComponents { ids, to } => ids
            .iter()
            .map(|id| Target::Component { id: *id, iri: None })
            .chain([Target::Document(*to)])
            .collect(),
        Command::MoveInText { doc, item, .. } => match item {
            syntax::TextItem::Component(key) => vec![Target::Component {
                id: model::AxiomId {
                    doc: *doc,
                    key: *key,
                },
                iri: None,
            }],
            syntax::TextItem::Prefix(name) => vec![Target::Prefix {
                doc: *doc,
                name: name.clone(),
            }],
        },
        Command::SetCurrentOntology { doc } => {
            doc.iter().map(|doc| Target::Document(*doc)).collect()
        }
    }
}
