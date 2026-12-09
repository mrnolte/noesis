//! An ontology document of the workspace.

use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};

use crate::{
    ComponentStore, DocId, Editable, FileState, Format, ParsedOntology, Prefixes, ReadOnly,
};

/// One ontology file with its components.
///
/// The source text and its syntax tree are not part of the model (they belong to `syntax`).
/// Live mutations go through [`Change::document_mut`](crate::Change::document_mut); snapshot readers can
/// only change private copies. The writer enforces read-only policy, allowing reloads to update the store.
#[derive(Clone, Debug)]
pub struct Document {
    id: DocId,
    path: Arc<Utf8Path>,
    format: Format,
    editable: Editable,
    store: ComponentStore,
    prefixes: Prefixes,
    file: FileState,
    dirty: bool,
}

impl Document {
    /// A document holding the components of `parsed`, each under a new key, and its prefixes (empty for RDF
    /// formats, whose reader does not report them).
    pub fn from_parsed(
        id: DocId,
        path: Utf8PathBuf,
        editable: Editable,
        parsed: ParsedOntology,
    ) -> Document {
        let (store, duplicates) = ComponentStore::from_components(parsed.components);
        if !duplicates.is_empty() {
            // The loader returns a set; a duplicate would be dropped anyway.
            tracing::warn!(doc = %id, path = %path, count = duplicates.len(), "duplicate components while loading");
        }
        Document {
            id,
            path: path.into(),
            format: parsed.format,
            editable,
            store,
            prefixes: parsed.prefixes.into_iter().flatten().collect(),
            file: parsed.file,
            dirty: false,
        }
    }

    /// The document's id.
    pub fn id(&self) -> DocId {
        self.id
    }

    /// The file path.
    pub fn path(&self) -> &Utf8Path {
        &self.path
    }

    /// The file path, shared: copies hold no text of their own.
    pub fn shared_path(&self) -> &Arc<Utf8Path> {
        &self.path
    }

    /// Updates the path after a file rename, preserving the document's identity.
    pub fn set_path(&mut self, path: Utf8PathBuf) {
        self.path = path.into();
    }

    /// The format the file was read in.
    pub fn format(&self) -> Format {
        self.format
    }

    /// Whether the document may be changed.
    pub fn editable(&self) -> Editable {
        self.editable
    }

    /// Sets whether the document may be changed: its file moved to a place with another role.
    pub fn set_editable(&mut self, editable: Editable) {
        self.editable = editable;
    }

    /// `Ok` if the document may be changed, else the reasons.
    pub fn check_editable(&self) -> Result<(), ReadOnly> {
        self.editable.check(self.id)
    }

    /// The components.
    pub fn store(&self) -> &ComponentStore {
        &self.store
    }

    /// Mutable components; does not enforce read-only policy or update the dirty flag.
    pub fn store_mut(&mut self) -> &mut ComponentStore {
        &mut self.store
    }

    /// The prefix table.
    pub fn prefixes(&self) -> &Prefixes {
        &self.prefixes
    }

    /// Mutable prefixes; does not update the dirty flag.
    pub fn prefixes_mut(&mut self) -> &mut Prefixes {
        &mut self.prefixes
    }

    /// The state of the file as last read or written.
    pub fn file(&self) -> &FileState {
        &self.file
    }

    /// Records the file state after writing.
    pub fn set_file(&mut self, file: FileState) {
        self.file = file;
    }

    /// Whether content differs from the last read or saved version; maintained by the writer.
    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// Sets the dirty flag.
    pub fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;
    }

    /// Whether `other` has the same components under the same keys and the same prefixes.
    ///
    /// Quick for two versions of one document: the parts they share are not compared. Equal components under
    /// other keys count as a difference.
    pub fn same_content(&self, other: &Document) -> bool {
        self.store.same_components(&other.store) && self.prefixes == other.prefixes
    }
}
