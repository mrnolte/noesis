//! Rejected commands as response-only diagnostics, outside the findings cache.

use analysis::{HeaderPart, Target};
use commands::{ConflictCause, Rejection, Touch, ViolationKind};
use model::{DocId, Snapshot};
use syntax::Sources;

use super::{Diagnostic, QuickFix, QuickFixKind, RichText, Severity, locate::Locator, rules};

fn touch(t: &Touch) -> Target {
    match t {
        Touch::Component(id) => Target::Component { id: *id, iri: None },
        Touch::Header(doc) => Target::Header {
            doc: *doc,
            part: HeaderPart::OntologyIri,
        },
        Touch::Prefix(doc, name) => Target::Prefix {
            doc: *doc,
            name: name.clone(),
        },
        Touch::Text(doc) => Target::Document(*doc),
    }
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

/// The rejection's locations and typed details; never inserted into the findings cache.
pub(crate) fn diagnostics(
    rejection: &Rejection,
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
    let make = |rule, targets: Vec<Target>, detail: String| {
        let key = format!("{targets:?}|{detail}");
        let mut locations: Vec<_> = targets.iter().map(|t| locator.locate(t)).collect();
        if locations.is_empty() {
            if let Some(doc) = fallback() {
                locations.push(locator.locate(&Target::Document(doc)));
            } else {
                locations.push(super::Location::nowhere());
            }
        }
        locations.dedup();
        let mut d = Diagnostic::new(
            rule,
            Severity::Error,
            locations[0].clone(),
            RichText::new().text(match rule {
                rules::COMMAND_READ_ONLY => "The command changes read-only documents",
                rules::COMMAND_CONFLICT => "The command conflicts with newer changes",
                _ => "The command was rejected",
            }),
            RichText::new().code(detail),
        );
        d.id = format!("{:016x}", analysis::FindingId::of(rule, &key).0);
        d.locations = locations;
        d.fixes.push(QuickFix {
            title: RichText::new().text("Go to Command Target"),
            kind: QuickFixKind::Navigate {
                location: d.locations[0].clone(),
            },
        });
        d
    };
    let docs = |docs: Vec<DocId>| docs.into_iter().map(Target::Document).collect();
    match rejection {
        Rejection::Invalid(violations) => violations
            .iter()
            .map(|v| {
                make(
                    rules::COMMAND_INVALID,
                    violation(&v.kind)
                        .map(|target| vec![target])
                        .unwrap_or_else(|| commands.get(v.command).cloned().unwrap_or_default()),
                    format!("Command {}: {:?}: {}", v.command, v.kind, v.kind),
                )
            })
            .collect(),
        Rejection::ReadOnly(read_only) => vec![make(
            rules::COMMAND_READ_ONLY,
            docs(read_only.iter().map(|d| d.doc).collect()),
            rejection.to_string(),
        )],
        Rejection::Conflict { cause, .. } => vec![make(
            rules::COMMAND_CONFLICT,
            match cause {
                ConflictCause::Overlap(touches) => touches.iter().map(touch).collect(),
                ConflictCause::HistoryExpired => Vec::new(),
            },
            cause.to_string(),
        )],
        Rejection::UnknownRevision { .. } => vec![make(
            rules::COMMAND_CONFLICT,
            Vec::new(),
            rejection.to_string(),
        )],
        Rejection::SourcePending(doc) => vec![make(
            rules::COMMAND_INVALID,
            docs(vec![*doc]),
            rejection.to_string(),
        )],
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
        Command::MoveComponents { ids, to } => ids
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
