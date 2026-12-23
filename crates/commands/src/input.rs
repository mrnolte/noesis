//! Planning input in the source view: a text edit becomes a transaction with the model changes it makes.

use model::prefixes::{name_fits, namespace_fits};
use model::{AxiomId, DocId, ParsedOntology, Revision, Snapshot};
use std::sync::Arc;

use syntax::{InputPlan, ReparseError, SourceText, Sources, TextEdit};

use crate::{Command, Transaction};

/// Why an input could not be planned.
#[derive(Debug, thiserror::Error)]
pub enum InputError {
    /// The source texts are not those of the model snapshot.
    #[error("the source texts are at {sources}, the model at {model}")]
    Revisions {
        /// The revision of the model snapshot.
        model: Revision,
        /// The revision of the source texts.
        sources: Revision,
    },
    /// The snapshot has no such document.
    #[error("no document {0}")]
    UnknownDocument(DocId),
    /// The document has no source text.
    #[error("{0} has no source text")]
    NoSourceText(DocId),
    /// The edits do not fit the text, are out of order or overlap.
    #[error("invalid text edits: {0}")]
    InvalidTextEdits(String),
    /// The changed text could not be read.
    #[error(transparent)]
    Reparse(#[from] ReparseError),
}

/// Plans the input `edits` in the source text of `doc`: reads the changed text again and returns the
/// transaction that applies the edits together with the model changes they make, `ApplyTextEdits` first.
///
/// Components keep their ids where the diff matches them; components of a block the edit leaves broken stay in the
/// model; changed prefix declarations change the prefix table. `sources` must be the source
/// texts of `snapshot` ([`Snapshots::latest_with_sources`](crate::Snapshots::latest_with_sources)); `imports` are
/// the loaded ontologies of the document's import closure, as for loading. The transaction expects the revision
/// of `snapshot`: if the document changed since, the writer rejects it as a conflict, and the input has
/// to be planned again on the latest texts.
///
/// Input in an RDF/XML source text is not supported yet: `InputError::Reparse(ReparseError::Unsupported(..))`.
///
/// The work grows with the touched statements or blocks: run it off the writer thread, and send the result with
/// [`Writer::apply_coalesced`](crate::Writer::apply_coalesced), or plan with [`plan_input_planned`] and send
/// it with [`Writer::apply_planned`](crate::Writer::apply_planned), which spares the writer working the input out
/// again.
pub fn plan_input(
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    edits: Vec<TextEdit>,
    imports: &[&ParsedOntology],
    label: impl Into<String>,
) -> Result<Transaction, InputError> {
    plan_input_planned(snapshot, sources, doc, edits, imports, label).map(|p| p.transaction)
}

/// A planned input: the transaction, and what planning found out, which the writer reuses as long as the text is
/// the one planned on.
#[derive(Debug)]
pub struct PlannedInput {
    /// The transaction.
    pub transaction: Transaction,
    pub(crate) hint: Option<InputHint>,
}

/// What planning found out, and on which source text.
#[derive(Debug)]
pub(crate) struct InputHint {
    pub(crate) doc: DocId,
    pub(crate) base: Arc<SourceText>,
    pub(crate) plan: InputPlan,
}

/// Like [`plan_input`], with what the writer can reuse.
pub fn plan_input_planned(
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    edits: Vec<TextEdit>,
    imports: &[&ParsedOntology],
    label: impl Into<String>,
) -> Result<PlannedInput, InputError> {
    if sources.revision() != snapshot.revision() {
        return Err(InputError::Revisions {
            model: snapshot.revision(),
            sources: sources.revision(),
        });
    }
    let document = snapshot
        .document(doc)
        .ok_or(InputError::UnknownDocument(doc))?;
    let source = sources.get(doc).ok_or(InputError::NoSourceText(doc))?;
    let edit = TextEdit::combine(source.text(), &edits).map_err(InputError::InvalidTextEdits)?;
    let (reparsed, plan) = syntax::reparse(source, document, &edit, imports)?;
    let hint = InputHint {
        doc,
        base: Arc::clone(source),
        plan,
    };

    let mut commands = vec![Command::ApplyTextEdits {
        doc,
        edits,
        rejected: reparsed.rejected,
    }];
    let format = document.format();
    for change in reparsed.prefixes {
        // A name undo could not declare again stays as it is.
        let namespace = change.new.as_ref().or(change.old.as_ref());
        if !namespace.is_some_and(|namespace| name_fits(format, &change.name, namespace)) {
            continue;
        }
        match change.new {
            Some(namespace) if namespace_fits(format, &change.name, &namespace) => {
                commands.push(Command::SetPrefix {
                    doc,
                    prefix: change.name,
                    namespace,
                });
            }
            // A namespace the format does not allow stays out of the table.
            Some(_) => {}
            None => commands.push(Command::RemovePrefix {
                doc,
                prefix: change.name,
            }),
        }
    }
    let diff = reparsed.diff;
    // Removals first: a changed or added component may equal one that goes.
    commands.extend(
        diff.removed
            .into_iter()
            .map(|(key, _)| Command::RemoveComponent {
                id: AxiomId { doc, key },
            }),
    );
    commands.extend(
        diff.changed
            .into_iter()
            .map(|changed| Command::ReplaceComponent {
                id: AxiomId {
                    doc,
                    key: changed.key,
                },
                component: changed.new,
            }),
    );
    commands.extend(
        diff.added
            .into_iter()
            .map(|component| Command::AddComponent { doc, component }),
    );
    Ok(PlannedInput {
        transaction: Transaction {
            label: label.into(),
            commands,
            expected: snapshot.revision(),
        },
        hint: Some(hint),
    })
}
