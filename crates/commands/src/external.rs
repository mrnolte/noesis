//! Changes of documents outside the writer: files changed, added, deleted or renamed on disk,
//! read again on a snapshot and applied by the writer in one revision without an undo step.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use camino::Utf8PathBuf;
use model::{DocDiff, DocId, Document, Editable, FileState, ParsedOntology};

use crate::ChangeSet;

/// What changed on disk, as one revision ([`Writer::apply_external`](crate::Writer::apply_external)). A Git
/// operation or a bundle of file events is one such change.
#[derive(Debug, Default)]
pub struct ExternalChange {
    /// Documents whose files were read again.
    pub reloaded: Vec<Reloaded>,
    /// New documents: new project files, newly imported ontologies.
    pub added: Vec<AddedDocument>,
    /// Documents whose files are gone or that nothing imports any more.
    pub removed: BTreeSet<DocId>,
    /// Documents whose files were renamed: same content, so id and undo steps stay.
    pub moved: Vec<MovedDocument>,
    /// What happens to a reloaded or removed document with unsaved changes.
    pub unsaved: Unsaved,
    /// Documents that stay although their file is gone (`true`), or whose file is there again (`false`).
    pub gone: BTreeMap<DocId, bool>,
}

/// What happens to a reloaded or removed document with unsaved changes when the external change is applied:
/// decided by the writer, so that no change made after planning can be lost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unsaved {
    /// It stays as it is ([`ExternalApplied::kept`]).
    #[default]
    Keep,
    /// It takes the file: the user chose to discard the unsaved changes.
    Discard,
}

/// A document whose file was read again: the diff of its new components against the version read on.
#[derive(Debug)]
pub struct Reloaded {
    /// The document.
    pub doc: DocId,
    /// The version the diff was computed on; the change is refused if the document has another version now:
    /// any change of its components, prefixes, file state, dirty flag or source text makes one.
    pub version: Arc<Document>,
    /// The new components against `version`.
    pub diff: DocDiff,
    /// The new prefix table.
    pub prefixes: Vec<(String, String)>,
    /// The state of the file as read.
    pub file: FileState,
    /// Whether a source text of the new file is being mapped: the document is pending until it arrives
    /// ([`Writer::attach_source`](crate::Writer::attach_source)); otherwise it has no source text afterwards.
    pub pending: bool,
}

impl Reloaded {
    /// The document `version` read again as `parsed`: its new components matched with the stored ones by structure,
    /// then by logical equality (the first two stages of the diff). Takes time on a large document:
    /// call it on a task, not on the writer. For RDF formats `parsed.prefixes` should hold the prefixes of
    /// the syntax tree; without any the document has none.
    pub fn new(version: Arc<Document>, parsed: ParsedOntology, pending: bool) -> Reloaded {
        let diff = model::diff(version.store(), parsed.components);
        Reloaded {
            doc: version.id(),
            version,
            diff,
            prefixes: parsed.prefixes.unwrap_or_default(),
            file: parsed.file,
            pending,
        }
    }
}

/// A document of an [`ExternalChange`] whose file was renamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedDocument {
    /// The document.
    pub doc: DocId,
    /// Its file now.
    pub path: Utf8PathBuf,
    /// Whether it may be changed at its new place.
    pub editable: Editable,
}

/// A new document of an [`ExternalChange`].
#[derive(Debug)]
pub struct AddedDocument {
    /// The file.
    pub path: Utf8PathBuf,
    /// Whether it may be changed.
    pub editable: Editable,
    /// Its components; for RDF formats with the prefixes of the syntax tree.
    pub parsed: ParsedOntology,
    /// Whether its source text is being mapped, as for [`Writer::add_document_pending`](crate::Writer::add_document_pending).
    pub pending: bool,
    /// The document it takes the place of: the same file read in another format. Both happen or neither: kept with
    /// unsaved changes ([`Unsaved::Keep`]), the old document stays and this one is not added.
    pub replaces: Option<DocId>,
}

/// What an applied [`ExternalChange`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalApplied {
    /// The changes; empty, and no revision, if every file was as the writer knew it.
    pub changed: ChangeSet,
    /// The ids of the added documents, in the order of [`ExternalChange::added`]; `None` for one not added because the
    /// document it replaces was kept.
    pub added: Vec<Option<DocId>>,
    /// Reloaded or removed documents left as they are because they have unsaved changes ([`Unsaved::Keep`]).
    pub kept: BTreeSet<DocId>,
}

/// Why an [`ExternalChange`] was refused. Nothing changed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExternalRejection {
    /// The document changed since it was read again, or is gone: read it again on the latest snapshot.
    #[error("{0} changed since its file was read again")]
    Stale(DocId),
}
