//! The changeable state of the workspace.

use std::fmt;
use std::sync::Arc;

use camino::Utf8PathBuf;
use imbl::OrdMap;

use crate::{DocId, Document, Editable, ParsedOntology, Revision, Snapshot};

/// The writer's mutable workspace. Readers receive immutable [`Snapshot`]s; mutations require a [`Change`].
#[derive(Default)]
pub struct Workspace {
    snapshot: Snapshot,
    next_doc: u32,
}

impl Workspace {
    /// An empty workspace at revision 0.
    pub fn new() -> Workspace {
        Workspace::default()
    }

    /// A workspace that goes on from `snapshot` on its own: for trying out changes. Documents added to it may get ids
    /// the workspace of the snapshot gave to others.
    pub fn from_snapshot(snapshot: Snapshot) -> Workspace {
        let next_doc = snapshot
            .documents()
            .map(|document| document.id().raw() + 1)
            .max()
            .unwrap_or_default();
        Workspace { snapshot, next_doc }
    }

    /// The latest revision.
    pub fn revision(&self) -> Revision {
        self.snapshot.revision()
    }

    /// A view of the latest revision.
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.clone()
    }

    /// Starts a change on a working copy of the latest revision. It takes effect on
    /// [`commit`](Change::commit); dropping it discards everything.
    pub fn change(&mut self) -> Change<'_> {
        Change {
            docs: self.snapshot.docs().clone(),
            current: self.snapshot.current_ontology(),
            next_doc: self.next_doc,
            ws: self,
        }
    }
}

impl fmt::Debug for Workspace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Workspace")
            .field("revision", &self.revision())
            .field("documents", &self.snapshot.docs().len())
            .finish_non_exhaustive()
    }
}

/// A private working copy of the workspace, sharing unchanged data.
///
/// [`commit`](Change::commit) publishes the next revision. Dropping discards it, allowing unpublished IDs
/// to be issued again.
pub struct Change<'a> {
    ws: &'a mut Workspace,
    docs: OrdMap<DocId, Arc<Document>>,
    current: Option<DocId>,
    next_doc: u32,
}

impl Change<'_> {
    /// The document `id` with the changes made so far.
    pub fn document(&self, id: DocId) -> Option<&Document> {
        self.docs.get(&id).map(|doc| &**doc)
    }

    /// All documents with the changes made so far, ordered by id.
    pub fn documents(&self) -> impl Iterator<Item = &Document> {
        self.docs.values().map(|doc| &**doc)
    }

    /// Mutable document, copied on write if a snapshot shares it.
    pub fn document_mut(&mut self, id: DocId) -> Option<&mut Document> {
        self.docs.get_mut(&id).map(Arc::make_mut)
    }

    /// Gives the document `id` a version of its own in this change without changing it: whoever holds the version
    /// of a snapshot sees it as changed. For what belongs to the document outside the model, such as its source
    /// text. `false` if there is no such document.
    pub fn touch(&mut self, id: DocId) -> bool {
        self.document_mut(id).is_some()
    }

    /// Adds a document holding the components of `parsed` under a new id, which is never issued again.
    pub fn add_document(
        &mut self,
        path: Utf8PathBuf,
        editable: Editable,
        parsed: ParsedOntology,
    ) -> DocId {
        let id = DocId::from_raw(self.next_doc);
        self.next_doc += 1;
        let doc = Document::from_parsed(id, path, editable, parsed);
        self.docs.insert(id, Arc::new(doc));
        id
    }

    /// Removes the document `id` and returns it. If it was the current ontology, there is none afterwards.
    pub fn remove_document(&mut self, id: DocId) -> Option<Arc<Document>> {
        if self.current == Some(id) {
            self.current = None;
        }
        self.docs.remove(&id)
    }

    /// The current ontology with the changes made so far.
    pub fn current_ontology(&self) -> Option<DocId> {
        self.current
    }

    /// Sets the current ontology. The writer checks that the document exists.
    pub fn set_current_ontology(&mut self, doc: Option<DocId>) {
        self.current = doc;
    }

    /// The working copy as [`commit`](Change::commit) would publish it now. Later changes do not show in it.
    pub fn preview(&self) -> Snapshot {
        Snapshot::new(self.ws.revision().next(), self.docs.clone(), self.current)
    }

    /// Publishes the working copy as a new revision, even if nothing changed.
    pub fn commit(self) -> Snapshot {
        let snapshot = Snapshot::new(self.ws.revision().next(), self.docs, self.current);
        tracing::debug!(revision = %snapshot.revision(), "workspace committed");
        self.ws.snapshot = snapshot.clone();
        self.ws.next_doc = self.next_doc;
        snapshot
    }
}

impl fmt::Debug for Change<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Change")
            .field("base", &self.ws.revision())
            .field("documents", &self.docs.len())
            .finish_non_exhaustive()
    }
}
