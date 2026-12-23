//! Immutable views of the workspace for readers.

use std::fmt;
use std::sync::Arc;

use imbl::OrdMap;

use crate::{AxiomId, Comp, DocId, Document, Revision};

/// Immutable workspace revision, cheaply cloned and shared across reader threads.
#[derive(Clone, Default)]
pub struct Snapshot {
    revision: Revision,
    docs: OrdMap<DocId, Arc<Document>>,
    current: Option<DocId>,
}

impl Snapshot {
    pub(crate) fn new(
        revision: Revision,
        docs: OrdMap<DocId, Arc<Document>>,
        current: Option<DocId>,
    ) -> Snapshot {
        Snapshot {
            revision,
            docs,
            current,
        }
    }

    pub(crate) fn docs(&self) -> &OrdMap<DocId, Arc<Document>> {
        &self.docs
    }

    /// The revision this snapshot shows.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// The document `id`, if the workspace held it at this revision.
    pub fn document(&self, id: DocId) -> Option<&Arc<Document>> {
        self.docs.get(&id)
    }

    /// Whether `other` shows the same versions of the same documents, as far as a comparison without looking into
    /// them tells: `false` may be wrong. Two previews of one change may have one revision but different documents.
    pub fn same_documents(&self, other: &Snapshot) -> bool {
        self.docs.ptr_eq(&other.docs)
    }

    /// All documents, ordered by id.
    pub fn documents(&self) -> impl Iterator<Item = &Arc<Document>> {
        self.docs.values()
    }

    /// The current ontology: where new axioms go unless another document is chosen.
    pub fn current_ontology(&self) -> Option<DocId> {
        self.current
    }

    /// The component `id`.
    pub fn component(&self, id: AxiomId) -> Option<&Comp> {
        self.docs.get(&id.doc)?.store().get(id.key)
    }
}

impl fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Snapshot")
            .field("revision", &self.revision)
            .field("documents", &self.docs.len())
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}
