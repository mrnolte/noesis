//! Transactions and their results.

use std::collections::BTreeSet;

use model::{AxiomId, DocId, Revision};

use crate::{Command, Touch};

/// Commands applied together: all or none. One undo step with a readable label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    /// What the transaction does, for the undo menu (e.g. "Rename `ToolWear` → `ToolCondition`").
    pub label: String,
    /// The commands, applied in order; each sees the effect of the ones before.
    pub commands: Vec<Command>,
    /// The revision the transaction was planned on.
    pub expected: Revision,
}

impl Transaction {
    /// The documents the transaction changes.
    pub fn documents(&self) -> BTreeSet<DocId> {
        self.commands
            .iter()
            .flat_map(Command::written_documents)
            .collect()
    }
}

/// An applied transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// The new revision; the previous one if the transaction had no effect.
    pub revision: Revision,
    /// The transaction that undoes this one: same label, based on `revision`. Applying it gives the state
    /// before; its own inverse redoes this one with the same ids. Empty if the transaction had no effect.
    pub inverse: Transaction,
    /// What changed, comparing the state before and after.
    pub changed: ChangeSet,
    /// The ids of the components added by `AddComponent` and `MoveComponents` that are there afterwards, in command
    /// order.
    pub created: Vec<AxiomId>,
    /// The token of an external step that undo or redo moved: its caller does the work, the model did
    /// not change. `None` for a transaction.
    pub external: Option<u64>,
}

/// The net changes of a transaction: values before and after differ. Changing something and back is no change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeSet {
    /// Components that exist now and did not before.
    pub added: BTreeSet<AxiomId>,
    /// Components that existed before and do not now.
    pub removed: BTreeSet<AxiomId>,
    /// Components with a new value.
    pub replaced: BTreeSet<AxiomId>,
    /// Documents whose ontology id (ontology IRI, version IRI) changed.
    pub headers: BTreeSet<DocId>,
    /// Prefixes that were set, changed or removed.
    pub prefixes: BTreeSet<(DocId, String)>,
    /// Whether the current ontology changed.
    pub current_ontology: bool,
    /// Documents added to the workspace (by loading, not by a transaction).
    pub documents_added: BTreeSet<DocId>,
    /// Documents removed from the workspace by closing a project or deleting files, not by a transaction.
    pub documents_removed: BTreeSet<DocId>,
    /// Documents whose files were renamed: a new path, the same content. Not a change of their
    /// content, so no part of [`documents`](ChangeSet::documents).
    pub moved: BTreeSet<DocId>,
    /// Documents whose source text changed: by input, which may leave the model as it was (a comment, a
    /// syntax error), or by writing a model change into the text.
    pub texts: BTreeSet<DocId>,
    /// Documents written to their files: new file state, and clean unless they changed meanwhile. Not a
    /// change of their content, so no part of [`documents`](ChangeSet::documents).
    pub saved: BTreeSet<DocId>,
    /// Documents whose undo steps went because their files changed outside the writer: the UI shows it.
    /// Not a change of the model.
    pub undo_forgotten: BTreeSet<DocId>,
}

impl ChangeSet {
    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        !self.changes_documents() && !self.current_ontology && self.saved.is_empty()
    }

    /// Whether documents changed, not only the current ontology.
    pub fn changes_documents(&self) -> bool {
        !(self.added.is_empty()
            && self.removed.is_empty()
            && self.replaced.is_empty()
            && self.headers.is_empty()
            && self.prefixes.is_empty()
            && self.documents_added.is_empty()
            && self.documents_removed.is_empty()
            && self.moved.is_empty()
            && self.texts.is_empty())
    }

    /// The documents with changed content.
    pub fn documents(&self) -> BTreeSet<DocId> {
        self.added
            .iter()
            .chain(&self.removed)
            .chain(&self.replaced)
            .map(|id| id.doc)
            .chain(self.headers.iter().copied())
            .chain(self.prefixes.iter().map(|(doc, _)| *doc))
            .chain(self.documents_added.iter().copied())
            .chain(self.documents_removed.iter().copied())
            .chain(self.texts.iter().copied())
            .collect()
    }

    /// Whether the change touched `touch`.
    pub(crate) fn touches(&self, touch: &Touch) -> bool {
        // A removed document takes everything in it along.
        if self.documents_removed.contains(&touch.doc()) {
            return true;
        }
        match touch {
            Touch::Component(id) => {
                self.added.contains(id) || self.removed.contains(id) || self.replaced.contains(id)
            }
            Touch::Header(doc) => self.headers.contains(doc),
            Touch::Prefix(doc, prefix) => self.prefixes.contains(&(*doc, prefix.clone())),
            Touch::Text(doc) => self.documents().contains(doc),
        }
    }
}
