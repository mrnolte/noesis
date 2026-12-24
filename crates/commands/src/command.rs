//! The command catalog.

use std::sync::Arc;

use std::ops::Range;

use model::{Annotations, AxiomId, Comp, DocId, Iri};
use syntax::{TextEdit, TextItem};

/// One change to the workspace. Commands are applied in [`Transaction`](crate::Transaction)s.
///
/// Not yet here: `CatalogEdit` (resolver).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Adds a component (axiom, annotation, import, declaration) to `doc` under a new id.
    AddComponent {
        /// The target document.
        doc: DocId,
        /// The component.
        component: Arc<Comp>,
    },
    /// Adds a component again under the id it had before it was removed: the inverse of `RemoveComponent`
    /// ("`AddComponent` with the old id" in the catalog), so undo keeps the id.
    RestoreComponent {
        /// The former id; it must have been issued and be free.
        id: AxiomId,
        /// The component.
        component: Arc<Comp>,
    },
    /// Removes a component.
    RemoveComponent {
        /// The component.
        id: AxiomId,
    },
    /// Replaces a component, which keeps its id.
    ReplaceComponent {
        /// The component.
        id: AxiomId,
        /// The new value.
        component: Arc<Comp>,
    },
    /// Sets the annotations of a component; the id stays.
    SetAxiomAnnotations {
        /// The component.
        id: AxiomId,
        /// The new annotations.
        annotations: Annotations,
    },
    /// Sets or clears the ontology IRI of a document.
    SetOntologyIri {
        /// The document.
        doc: DocId,
        /// The new ontology IRI.
        iri: Option<Iri>,
    },
    /// Sets or clears the version IRI of a document; a version IRI needs an ontology IRI.
    SetVersionIri {
        /// The document.
        doc: DocId,
        /// The new version IRI.
        iri: Option<Iri>,
    },
    /// Maps a prefix name to a namespace in a document's prefix table.
    SetPrefix {
        /// The document.
        doc: DocId,
        /// The prefix name; `""` is the default prefix.
        prefix: String,
        /// The namespace IRI.
        namespace: String,
    },
    /// Removes a prefix from a document's prefix table.
    RemovePrefix {
        /// The document.
        doc: DocId,
        /// The prefix name.
        prefix: String,
    },
    /// Moves components into another document; they get new ids there.
    MoveComponents {
        /// The components, moved in this order.
        ids: Vec<AxiomId>,
        /// The target document.
        to: DocId,
    },
    /// Copies components into another document, where they get ids of their own. An anonymous individual is one only
    /// within its document: what is copied is about another one there, under a label the target has not, and what one
    /// command copies about the same one is about the same one there.
    CopyComponents {
        /// The components, copied in this order.
        ids: Vec<AxiomId>,
        /// The target document.
        to: DocId,
    },
    /// Input in the source view: changes the source text of `doc`. The edits refer to the text as it is
    /// when the command applies, are sorted and do not overlap.
    ///
    /// The text of a document with this command in a transaction is not written from the model: it is the text
    /// these edits make, and the other commands of the transaction must change the model to what the text says
    /// ([`plan_input`](crate::plan_input) plans them). The inverse is the inverse edit.
    ApplyTextEdits {
        /// The document; it must have a source text.
        doc: DocId,
        /// The edits.
        edits: Vec<TextEdit>,
        /// The statements of the text after the edits that Horned-OWL rejects in context although they parse
        /// (Turtle), as byte ranges: they count as broken. The planner finds them; mostly empty.
        rejected: Vec<Range<usize>>,
    },
    /// Moves an ontology annotation, an import, a general class axiom or a prefix declaration in the source text of
    /// `doc`: its text goes right before the text of `before` (`None`: to the end of its group). Only the
    /// text changes, not the model; Turtle and RDF/XML only. The inverse is a `MoveInText` with the old successor.
    /// The writer applies it after the model commands of the transaction, on the text they wrote.
    MoveInText {
        /// The document; it must have a source text.
        doc: DocId,
        /// What moves.
        item: TextItem,
        /// The item of the same group it goes before; `None`: the end of the group.
        before: Option<TextItem>,
    },
    /// Sets the ontology new axioms go to. Not an undo step of its own.
    SetCurrentOntology {
        /// The document, or none.
        doc: Option<DocId>,
    },
}

impl Command {
    /// Whether the command is an undo step; only `SetCurrentOntology` is not.
    pub fn is_undoable(&self) -> bool {
        !matches!(self, Command::SetCurrentOntology { .. })
    }

    /// The documents the command changes.
    pub(crate) fn written_documents(&self) -> Vec<DocId> {
        match self {
            Command::AddComponent { doc, .. }
            | Command::SetOntologyIri { doc, .. }
            | Command::SetVersionIri { doc, .. }
            | Command::SetPrefix { doc, .. }
            | Command::RemovePrefix { doc, .. }
            | Command::ApplyTextEdits { doc, .. }
            | Command::MoveInText { doc, .. }
            | Command::CopyComponents { to: doc, .. } => vec![*doc],
            Command::RestoreComponent { id, .. }
            | Command::RemoveComponent { id }
            | Command::ReplaceComponent { id, .. }
            | Command::SetAxiomAnnotations { id, .. } => vec![id.doc],
            Command::MoveComponents { ids, to } => {
                let mut docs: Vec<DocId> = ids.iter().map(|id| id.doc).collect();
                docs.push(*to);
                docs.sort();
                docs.dedup();
                docs
            }
            Command::SetCurrentOntology { .. } => vec![],
        }
    }

    /// The documents the command refers to: those it changes and the one it makes current.
    pub(crate) fn documents(&self) -> Vec<DocId> {
        match self {
            Command::SetCurrentOntology { doc } => doc.iter().copied().collect(),
            _ => self.written_documents(),
        }
    }
}
