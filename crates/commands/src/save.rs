//! Saving documents to their files.
//!
//! In three steps, so that the writer never waits for the disk: [`prepare`] builds the bytes from a snapshot,
//! [`write()`] puts them into the file (a task in `api`), [`Writer::mark_saved`] records the new file state.
//! [`save_now`] does all three at once, for the command line and tests.

use std::io;
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use model::{
    ContentHash, DocId, Document, Encoding, FileState, Format, ParsedOntology, ReadOnly, Revision,
    SerializeError, Snapshot,
};
use syntax::{NotWritable, Sources, WriteError};

use crate::Writer;

/// Confirmations for saving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveOptions {
    /// The user agreed that a document without format-preserving output is rewritten canonically. The
    /// UI asks once per document; remembering the answer is up to API and UI.
    pub allow_rewrite: bool,
    /// The version of the file the user agreed to overwrite („Keep Mine“), besides the one last read or written.
    /// A file that changed again is not overwritten.
    pub overwrite: Option<FileVersion>,
    /// Whether a document written anew is read back before it is saved (`write.read_back`).
    pub read_back: model::ReadBack,
}

/// What a file holds, as far as replacing it goes: its content, or that there is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileVersion {
    /// The file holds the bytes with this hash.
    Content(ContentHash),
    /// There is no file.
    Missing,
}

impl FileVersion {
    /// The version of a file holding `content` (`None`: no file).
    pub fn of(content: Option<&[u8]>) -> FileVersion {
        content.map_or(FileVersion::Missing, |bytes| {
            FileVersion::Content(ContentHash::of(bytes))
        })
    }

    /// The version of the file `path` now. Only a file that is not there is [`Missing`](FileVersion::Missing); one
    /// that cannot be read is an error, never taken for gone.
    pub fn read(path: &Utf8Path) -> io::Result<FileVersion> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(FileVersion::Content(ContentHash::of(&bytes))),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(FileVersion::Missing),
            Err(err) => Err(err),
        }
    }
}

/// What a write may replace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replaces {
    /// The file only in one of these versions: as last read or written, or as the user agreed to overwrite it.
    OneOf(Vec<FileVersion>),
    /// Whatever the file holds, or none: the user named it as the target of a new file.
    Anything,
}

/// The bytes of a document, ready to be written to its file.
#[derive(Clone, Debug)]
pub struct SaveJob {
    /// The document.
    pub doc: DocId,
    /// The revision the bytes come from.
    pub revision: Revision,
    /// The file.
    pub path: Utf8PathBuf,
    /// The new content of the file.
    pub bytes: Vec<u8>,
    /// The hash of the file as last read or written; a file with another hash was changed by someone else.
    pub expected: ContentHash,
    /// Whether the bytes are a canonical rewrite rather than the document's source text.
    pub rewrite: bool,
    /// The document at `revision`: what the file holds once written.
    pub(crate) version: Arc<Document>,
    /// The source text the bytes are, if they are one.
    pub(crate) text: Option<SavedText>,
}

/// A source text as a file holds it.
#[derive(Clone, Debug)]
pub(crate) struct SavedText {
    /// Tells whether a source text is this one again.
    pub(crate) fingerprint: syntax::Fingerprint,
    /// The text; it shares with the source texts what did not change since.
    pub(crate) text: syntax::Text,
}

impl SavedText {
    pub(crate) fn of(source: &syntax::SourceText) -> SavedText {
        SavedText {
            fingerprint: source.fingerprint(),
            text: source.text().clone(),
        }
    }
}

/// What became of the record that a job was written ([`Writer::mark_saved`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveRecord {
    /// The document knows its file as written.
    Recorded,
    /// The document has a newer file than the one written: nothing changed.
    Superseded,
    /// The document is no longer in the workspace.
    Removed,
}

/// Why a document was not saved.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The workspace holds no such document.
    #[error("{0} does not exist")]
    UnknownDocument(DocId),
    /// The document is read-only.
    #[error(transparent)]
    ReadOnly(#[from] ReadOnly),
    /// Saving rewrites the file canonically, which the user has not agreed to yet.
    #[error("saving {doc} rewrites its {format} file in a new layout; this needs a confirmation")]
    RewriteNeedsConfirmation {
        /// The document.
        doc: DocId,
        /// Its format.
        format: Format,
    },
    /// The file is in an encoding Noesis does not write; it does not convert it silently.
    #[error("{doc} is stored as {encoding}; Noesis only saves UTF-8 and US-ASCII")]
    UnsupportedEncoding {
        /// The document.
        doc: DocId,
        /// The file's encoding.
        encoding: Encoding,
    },
    /// The bytes to write hold a character the encoding their own declaration names cannot hold (ASCII); a reader
    /// that follows the declaration would refuse the file. Nothing was written.
    #[error(
        "{path} declares {encoding}, which cannot hold \"{character}\"; declare UTF-8 or leave the character out"
    )]
    NotInEncoding {
        /// The file.
        path: Utf8PathBuf,
        /// The encoding the bytes declare.
        encoding: Encoding,
        /// The first character it cannot hold.
        character: char,
    },
    /// Horned-OWL could not write the document, or what was written does not read back to it.
    #[error(transparent)]
    Serialize(#[from] SerializeError),
    /// The format needs declarations the document and its imports do not have.
    #[error(transparent)]
    MissingDeclarations(WriteError),
    /// The syntax layer could not write the document anew.
    #[error(transparent)]
    NotWritable(NotWritable),
    /// The file changed since it was last read or written: the user decides in the conflict dialog.
    #[error("{path} was changed by another program")]
    ExternallyChanged {
        /// The file.
        path: Utf8PathBuf,
        /// The hash of what it holds now.
        found: ContentHash,
    },
    /// The file vanished since it was last read or written.
    #[error("{path} was deleted or moved by another program")]
    ExternallyDeleted {
        /// The file.
        path: Utf8PathBuf,
    },
    /// Reading or writing the file failed; the file is as it was.
    #[error("cannot save {path}: {source}")]
    Io {
        /// The file.
        path: Utf8PathBuf,
        /// The error.
        source: io::Error,
    },
}

impl SaveError {
    /// What the file holds, where the file was not in a version the save may replace: the version a confirmation to
    /// overwrite is for.
    pub fn disk(&self) -> Option<FileVersion> {
        match self {
            SaveError::ExternallyChanged { found, .. } => Some(FileVersion::Content(*found)),
            SaveError::ExternallyDeleted { .. } => Some(FileVersion::Missing),
            _ => None,
        }
    }
}

/// The bytes to save `doc` with, built from `snapshot` and `sources` of the same revision; `None` if the document
/// has no unsaved changes, so its file is never rewritten.
///
/// With a source text, the bytes are the text, which keeps byte order mark and line ends itself. Without one, the
/// document is written anew ([`syntax::write_whole`]) with the byte order mark and line end of its file and read
/// back with the declarations of `imports`, its import closure; that needs [`SaveOptions::allow_rewrite`].
pub fn prepare(
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    options: &SaveOptions,
    imports: &[&ParsedOntology],
) -> Result<Option<SaveJob>, SaveError> {
    let document = snapshot
        .document(doc)
        .ok_or(SaveError::UnknownDocument(doc))?;
    document.check_editable()?;
    if !document.dirty() {
        return Ok(None);
    }
    let file = document.file();
    if !file.encoding.is_supported() {
        return Err(SaveError::UnsupportedEncoding {
            doc,
            encoding: file.encoding.clone(),
        });
    }
    let (bytes, rewrite) = match sources.get(doc) {
        Some(source) => (source.text().to_string().into_bytes(), false),
        None => {
            if !options.allow_rewrite {
                return Err(SaveError::RewriteNeedsConfirmation {
                    doc,
                    format: document.format(),
                });
            }
            let written = syntax::write_whole(
                document,
                document.format(),
                file.bom,
                file.line_end,
                imports,
                model::MissingDeclarations::Reject,
                options.read_back,
            )?;
            (written.into_bytes(), true)
        }
    };
    Ok(Some(SaveJob {
        doc,
        revision: snapshot.revision(),
        path: document.path().to_owned(),
        bytes,
        expected: file.hash,
        rewrite,
        version: Arc::clone(document),
        text: sources.get(doc).map(|source| SavedText::of(source)),
    }))
}

impl From<WriteError> for SaveError {
    fn from(error: WriteError) -> SaveError {
        match error {
            WriteError::Serialize(error) => SaveError::Serialize(error),
            WriteError::NotWritable(error) => SaveError::NotWritable(error),
            error @ WriteError::MissingDeclarations { .. } => SaveError::MissingDeclarations(error),
        }
    }
}

/// Writes `job` to its file atomically and returns the file's new state.
///
/// The file must still be the one last read or written, or the version the user agreed to overwrite
/// ([`SaveOptions::overwrite`]). A file that already holds the bytes is left alone. Otherwise the
/// bytes go to a temporary file in the same folder, which is flushed to disk and renamed onto the file; a symbolic
/// link is written through to its target. On any error the file is as it was and no temporary file is left.
///
/// If the save may create a missing file, its folder is made too: it may have gone with the file.
pub fn write(job: &SaveJob, options: &SaveOptions) -> Result<FileState, SaveError> {
    let mut versions = vec![FileVersion::Content(job.expected)];
    versions.extend(options.overwrite);
    if options.overwrite == Some(FileVersion::Missing)
        && let Some(folder) = job.path.parent()
    {
        std::fs::create_dir_all(folder).map_err(|source| SaveError::Io {
            path: job.path.clone(),
            source,
        })?;
    }
    let file = write_bytes(&job.path, &job.bytes, &Replaces::OneOf(versions))?;
    logging::debug!(
        "document written",
        file = job.path,
        bytes = job.bytes.len(),
        rewrite = job.rewrite
    );
    Ok(file)
}

/// Writes `bytes` to the file `path` atomically, as [`write()`] does for a document: for files written apart from
/// saving a document, e.g. by `noesis format`. A file in a version `replaces` does not allow is refused; checked
/// before the bytes are written and again right before the file is replaced. A file that holds the bytes already
/// passes. Bytes their own declaration cannot hold are refused before anything is written
/// ([`Encoding::check_declared`]).
pub fn write_bytes(
    path: &Utf8Path,
    bytes: &[u8],
    replaces: &Replaces,
) -> Result<FileState, SaveError> {
    Encoding::check_declared(bytes).map_err(|outside| SaveError::NotInEncoding {
        path: path.to_owned(),
        encoding: outside.encoding,
        character: outside.character,
    })?;
    let io_error = |source| SaveError::Io {
        path: path.to_owned(),
        source,
    };
    atomic_file::write_checked(path, bytes, &atomic_file::Policy::PROJECT_FILE, |current| {
        match replaces {
            Replaces::OneOf(versions)
                if current != Some(bytes) && !versions.contains(&FileVersion::of(current)) =>
            {
                Err(match current {
                    Some(current) => SaveError::ExternallyChanged {
                        path: path.to_owned(),
                        found: ContentHash::of(current),
                    },
                    None => SaveError::ExternallyDeleted {
                        path: path.to_owned(),
                    },
                })
            }
            _ => Ok(()),
        }
    })
    .map_err(|err| match err {
        atomic_file::Error::Refused(err) => err,
        atomic_file::Error::Io(source) => io_error(source),
    })?;
    Ok(FileState::of(bytes))
}

/// Saves `doc` now: [`prepare`], [`write()`] and [`Writer::mark_saved`] in one go. Returns the new file state, or
/// `None` if the document had no unsaved changes.
pub fn save_now(
    writer: &mut Writer,
    doc: DocId,
    options: &SaveOptions,
    imports: &[&ParsedOntology],
) -> Result<Option<FileState>, SaveError> {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let Some(job) = prepare(&snapshot, &sources, doc, options, imports)? else {
        return Ok(None);
    };
    let file = write(&job, options)?;
    writer.mark_saved(&job, file.clone());
    Ok(Some(file))
}

/// The documents of `snapshot` with unsaved changes, ordered by id (auto-save).
pub fn dirty_documents(snapshot: &Snapshot) -> Vec<DocId> {
    snapshot
        .documents()
        .filter(|doc| doc.dirty())
        .map(|doc| doc.id())
        .collect()
}
