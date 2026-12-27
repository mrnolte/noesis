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
    gone: bool,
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
            // The loader gives each component once; a duplicate would be dropped anyway.
            logging::debug!(
                "duplicate components while loading",
                doc = id,
                file = path,
                count = duplicates.len()
            );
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
            gone: false,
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

    /// Updates the path after a file rename, preserving the document's identity. Another path is a file that is there.
    pub fn set_path(&mut self, path: Utf8PathBuf) {
        if *self.path != *path {
            self.gone = false;
        }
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

    /// Records the state of the file after reading or writing it: it is there.
    pub fn set_file(&mut self, file: FileState) {
        self.file = file;
        self.gone = false;
    }

    /// Whether the content differs from the last read or saved version; maintained by the writer.
    pub fn edited(&self) -> bool {
        self.dirty
    }

    /// Whether closing the document would lose content that a save could write: it is edited, or its file is gone. A
    /// read-only document without edits has nothing to save.
    pub fn dirty(&self) -> bool {
        self.dirty || (self.gone && self.editable.is_editable())
    }

    /// Whether another program deleted the file while the document stays open.
    pub fn gone(&self) -> bool {
        self.gone
    }

    /// Marks the file as gone, or as there again.
    pub fn set_gone(&mut self, gone: bool) {
        self.gone = gone;
    }

    /// Sets whether the document is [`edited`](Document::edited).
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
