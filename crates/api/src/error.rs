//! Structured errors of the API.

use std::io;

use camino::Utf8PathBuf;
use model::{DocId, Format};

/// Why an API call failed.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// The project could not be opened.
    #[error(transparent)]
    Open(#[from] resolver::OpenError),
    /// The task manager could not start its threads.
    #[error("cannot start the task manager: {0}")]
    Tasks(io::Error),
    /// The background threads of the core have stopped.
    #[error("the core has stopped")]
    Stopped,
    /// The task was cancelled; opening a project leaves none open then.
    #[error("cancelled")]
    Cancelled,
    /// The source text of the document could not be mapped after loading; commands on it cannot be applied.
    #[error("the source text of {doc} could not be prepared: {message}")]
    SourceMapping {
        /// The document.
        doc: DocId,
        /// Why.
        message: String,
    },
    /// Reloading changed files failed.
    #[error("reloading failed: {0}")]
    Reload(String),
    /// A task of the core failed (saving, merging).
    #[error("{0}")]
    TaskFailed(String),
    /// No project is open in the core.
    #[error("no project is open")]
    NoProject,
    /// The project was opened as a single file: it has no settings of its own (name, rules, suppressions, targets,
    /// excluded files).
    #[error("a project opened as a single file has no project settings")]
    NoProjectSettings,
    /// The project settings (`.noesis/settings.toml`) cannot be read or written.
    #[error("project settings: {0}")]
    Settings(#[from] settings::SettingsError),
    /// The core has a project open already, or one is opening; another one opens with `OpenOptions::replace`.
    #[error("a project is open already")]
    AlreadyOpen,
    /// Closing would lose changes that are not saved; `discard_unsaved` closes all the same.
    #[error("{} documents have unsaved changes", docs.len())]
    UnsavedChanges {
        /// The documents with unsaved changes.
        docs: Vec<DocId>,
    },
    /// The document is not in the workspace.
    #[error("{0} is not loaded")]
    UnknownDocument(DocId),
    /// No loaded document mentions the entity.
    #[error("no loaded document mentions <{0}>")]
    UnknownEntity(String),
    /// No such task, or it cannot be cancelled.
    #[error("task {0} does not exist or cannot be cancelled")]
    UnknownTask(u64),
    /// The writer refused the transaction.
    #[error("{}", .0.rejection())]
    Rejected(Box<Refused>),
    /// The file is not a loaded document.
    #[error("{0} is not loaded")]
    NotLoaded(Utf8PathBuf),
    /// The document has a syntax error; formatting would drop the broken block.
    #[error("{path} has a syntax error in line {line}; fix it first")]
    SyntaxError {
        /// The file.
        path: Utf8PathBuf,
        /// The line of the first broken block.
        line: usize,
    },
    /// The document cannot be written in the format.
    #[error("{path} cannot be written as {format}: {reason}")]
    NotWritable {
        /// The file.
        path: Utf8PathBuf,
        /// The target format.
        format: Format,
        /// Why.
        reason: String,
    },
    /// The file is not UTF-8; Noesis does not convert it.
    #[error("{path} is stored as {encoding}; Noesis only writes UTF-8 and US-ASCII")]
    UnsupportedEncoding {
        /// The file.
        path: Utf8PathBuf,
        /// The encoding.
        encoding: String,
    },
    /// The document is read-only.
    #[error("{0} is read-only")]
    ReadOnly(Utf8PathBuf),
    /// A path could not be used.
    #[error("{path}: {source}")]
    Io {
        /// The path.
        path: Utf8PathBuf,
        /// The error.
        source: io::Error,
    },
    /// Writing the file failed.
    #[error(transparent)]
    Save(#[from] commands::save::SaveError),
    /// The text of a field does not read, or the field cannot take it.
    #[error(transparent)]
    Field(crate::edit::FieldError),
    /// The source text cannot be edited (RDF/XML, no source text).
    #[error("{0}")]
    SourceReadOnly(String),
    /// A path leaves the project folder.
    #[error("{0} is not inside the project folder")]
    OutsideProject(String),
    /// The file is not there.
    #[error("{0} does not exist")]
    NotFound(Utf8PathBuf),
    /// The file is not UTF-8 text; the text tab does not open it.
    #[error("{0} is not UTF-8 text")]
    NotUtf8(Utf8PathBuf),
    /// The file is binary: it has NUL bytes.
    #[error("{0} is a binary file")]
    Binary(Utf8PathBuf),
    /// The file is too large for the text tab.
    #[error("{path} has {size} bytes, more than the text tab opens")]
    TooLarge {
        /// The file.
        path: Utf8PathBuf,
        /// Its size in bytes.
        size: u64,
    },
    /// A step on files failed and could not be put back completely: the paths in `left` are not as before.
    #[error("{cause}; not put back: {}", left.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", "))]
    RollbackFailed {
        /// Why the step failed.
        cause: Box<ApiError>,
        /// The paths that are not as before the step.
        left: Vec<Utf8PathBuf>,
    },
    /// A step on files found the path not as it left it, or something in the way; nothing was changed. Writes of a
    /// file in a version the user saw fail with [`ChangedOnDisk`](ApiError::ChangedOnDisk), which says what the file
    /// holds.
    #[error("{0} changed on disk")]
    Conflict(Utf8PathBuf),
    /// The file whose name was derived for the output is there already and holds something else; only one the user
    /// names is replaced.
    #[error("{0} exists already")]
    OutputExists(Utf8PathBuf),
    /// What a change means is no longer what its preview said; nothing changed, the user looks again.
    #[error("Changed since the preview; look again")]
    PreviewChanged,
    /// The file is not in the version a write expected, but in `disk`; it was not written.
    #[error("{path} changed on disk")]
    ChangedOnDisk {
        /// The file.
        path: Utf8PathBuf,
        /// What it holds now.
        disk: commands::save::FileVersion,
    },
    /// The format needs declarations of entities that neither the document nor its imports declare. With a
    /// `token`, the change waits for [`Core::add_declarations`](crate::Core::add_declarations).
    #[error("{format} needs declarations of {}", iris.join(", "))]
    MissingDeclarations {
        /// The format.
        format: Format,
        /// The IRIs of the entities.
        iris: Vec<String>,
        /// The change waiting for the user's decision, if any.
        token: Option<u64>,
    },
    /// A request blocked by its preview checks, or an impossible request; the message says why.
    #[error("{0}")]
    Invalid(String),
}

/// A refusal of the writer with its places in the texts as they were when it was refused: diagnostics only of this
/// response, never of the check. Made only with its diagnostics, so that no refusal reaches the UI without them.
#[derive(Debug)]
pub struct Refused {
    rejection: commands::Rejection,
    diagnostics: Vec<crate::diagnostic::Diagnostic>,
}

impl Refused {
    /// Locates `rejection` in `snapshot` and `sources`; `targets` are the targets of each command of the
    /// transaction, where a violation does not name its own place.
    pub(crate) fn new(
        rejection: commands::Rejection,
        snapshot: &model::Snapshot,
        sources: &syntax::Sources,
        targets: &[Vec<analysis::Target>],
    ) -> Refused {
        let diagnostics =
            crate::diagnostic::rejection::diagnostics(&rejection, snapshot, sources, targets);
        Refused {
            rejection,
            diagnostics,
        }
    }

    /// Why the writer refused.
    pub fn rejection(&self) -> &commands::Rejection {
        &self.rejection
    }

    /// Where, as diagnostics.
    pub fn diagnostics(&self) -> &[crate::diagnostic::Diagnostic] {
        &self.diagnostics
    }

    /// Offers `fix` first at the first diagnostic: what the user may decide about the refused change. `false` if
    /// there is no diagnostic to offer it at.
    pub(crate) fn offer(&mut self, fix: crate::diagnostic::QuickFix) -> bool {
        let Some(first) = self.diagnostics.first_mut() else {
            return false;
        };
        first.fixes.insert(0, fix);
        true
    }

    /// The diagnostics, leaving none.
    pub(crate) fn take_diagnostics(&mut self) -> Vec<crate::diagnostic::Diagnostic> {
        std::mem::take(&mut self.diagnostics)
    }
}
