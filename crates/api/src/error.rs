//! Structured errors of the API.

use std::io;

use camino::{Utf8Path, Utf8PathBuf};
use model::{DocId, Format};

use crate::message::{Arg, Message, msg};

/// Why an API call failed.
#[derive(Debug)]
pub enum ApiError {
    /// The project could not be opened.
    Open(resolver::OpenError),
    /// The task manager could not start its threads.
    Tasks(io::Error),
    /// The background threads of the core have stopped.
    Stopped,
    /// The task was cancelled; opening a project leaves none open then.
    Cancelled,
    /// The source text of the document could not be mapped after loading; commands on it cannot be applied.
    SourceMapping {
        /// The document.
        doc: DocId,
        /// Why.
        message: Message,
    },
    /// Reloading changed files failed.
    Reload(Message),
    /// A task of the core failed (saving, merging).
    TaskFailed(Message),
    /// A task of the core panicked; the panic is in the log.
    Panicked(Message),
    /// No project is open in the core.
    NoProject,
    /// The project was opened as a single file: it has no settings of its own (name, rules, suppressions, targets,
    /// excluded files).
    NoProjectSettings,
    /// The project settings (`.noesis/settings.toml`) cannot be read or written.
    Settings(settings::SettingsError),
    /// The core has a project open already, or one is opening; another one opens with `OpenOptions::replace`.
    AlreadyOpen,
    /// Closing would lose changes that are not saved; `discard_unsaved` closes all the same.
    UnsavedChanges {
        /// The documents with unsaved changes.
        docs: Vec<DocId>,
    },
    /// The document is not in the workspace.
    UnknownDocument(DocId),
    /// No loaded document mentions the entity.
    UnknownEntity(String),
    /// No such task, or it cannot be cancelled.
    UnknownTask(u64),
    /// The writer refused the transaction.
    Rejected(Box<Refused>),
    /// The file is not a loaded document.
    NotLoaded(Utf8PathBuf),
    /// The document has a syntax error; formatting would drop the broken block.
    SyntaxError {
        /// The file.
        path: Utf8PathBuf,
        /// The line of the first broken block.
        line: usize,
    },
    /// The document cannot be written in the format.
    NotWritable {
        /// The file.
        path: Utf8PathBuf,
        /// The target format.
        format: Format,
        /// Why.
        reason: Message,
    },
    /// The file is not UTF-8; Noesis does not convert it.
    UnsupportedEncoding {
        /// The file.
        path: Utf8PathBuf,
        /// The encoding.
        encoding: String,
    },
    /// The document is read-only.
    ReadOnly(Utf8PathBuf),
    /// A path could not be used.
    Io {
        /// The path.
        path: Utf8PathBuf,
        /// The error.
        source: io::Error,
    },
    /// Writing the file failed.
    Save(commands::save::SaveError),
    /// The text of a field does not read, or the field cannot take it.
    Field(crate::edit::FieldError),
    /// The source text cannot be edited (RDF/XML, no source text).
    SourceReadOnly(Message),
    /// A path leaves the project folder.
    OutsideProject(String),
    /// The file is not there.
    NotFound(Utf8PathBuf),
    /// The file is not UTF-8 text; the text tab does not open it.
    NotUtf8(Utf8PathBuf),
    /// The file is binary: it has NUL bytes.
    Binary(Utf8PathBuf),
    /// The file is too large for the text tab.
    TooLarge {
        /// The file.
        path: Utf8PathBuf,
        /// Its size in bytes.
        size: u64,
    },
    /// A step on files failed and could not be put back completely: the paths in `left` are not as before.
    RollbackFailed {
        /// Why the step failed.
        cause: Box<ApiError>,
        /// The paths that are not as before the step.
        left: Vec<Utf8PathBuf>,
    },
    /// A step on files found the path not as it left it, or something in the way; nothing was changed. Writes of a
    /// file in a version the user saw fail with [`ChangedOnDisk`](ApiError::ChangedOnDisk), which says what the file
    /// holds.
    Conflict(Utf8PathBuf),
    /// The file whose name was derived for the output is there already and holds something else; only one the user
    /// names is replaced.
    OutputExists(Utf8PathBuf),
    /// What a change means is no longer what its preview said; nothing changed, the user looks again.
    PreviewChanged,
    /// The file is not in the version a write expected, but in `disk`; it was not written.
    ChangedOnDisk {
        /// The file.
        path: Utf8PathBuf,
        /// What it holds now.
        disk: commands::save::FileVersion,
    },
    /// The format needs declarations of entities that neither the document nor its imports declare. With a
    /// `token`, the change waits for [`Core::add_declarations`](crate::Core::add_declarations).
    MissingDeclarations {
        /// The format.
        format: Format,
        /// The IRIs of the entities.
        iris: Vec<String>,
        /// The change waiting for the user's decision, if any.
        token: Option<u64>,
    },
    /// A request blocked by its preview checks, or an impossible request; the message says why.
    Invalid(Message),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.message().fmt(f)
    }
}

impl std::error::Error for ApiError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ApiError::Open(err) => Some(err),
            ApiError::Settings(err) => Some(err),
            ApiError::Save(err) => Some(err),
            ApiError::Tasks(source) | ApiError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<resolver::OpenError> for ApiError {
    fn from(err: resolver::OpenError) -> ApiError {
        ApiError::Open(err)
    }
}

impl From<settings::SettingsError> for ApiError {
    fn from(err: settings::SettingsError) -> ApiError {
        ApiError::Settings(err)
    }
}

impl From<commands::save::SaveError> for ApiError {
    fn from(err: commands::save::SaveError) -> ApiError {
        ApiError::Save(err)
    }
}

impl ApiError {
    /// What went wrong, for the user.
    pub fn message(&self) -> Message {
        match self {
            ApiError::Open(err) => crate::refusal::open(err),
            ApiError::Tasks(err) => msg!("error-tasks", why = text(err.to_string())),
            ApiError::Stopped => msg!("error-stopped"),
            ApiError::Cancelled => msg!("error-cancelled"),
            ApiError::SourceMapping { doc, message } => msg!(
                "error-source-mapping",
                doc = text(doc.to_string()),
                why = message(message.clone())
            ),
            ApiError::Reload(message) => msg!("error-reload", why = message(message.clone())),
            ApiError::TaskFailed(message)
            | ApiError::Panicked(message)
            | ApiError::SourceReadOnly(message)
            | ApiError::Invalid(message) => message.clone(),
            ApiError::NoProject => msg!("error-no-project"),
            ApiError::NoProjectSettings => msg!("error-no-project-settings"),
            ApiError::Settings(err) => {
                msg!(
                    "error-settings",
                    why = message(crate::refusal::settings(err))
                )
            }
            ApiError::AlreadyOpen => msg!("error-already-open"),
            ApiError::UnsavedChanges { docs } => {
                msg!("error-unsaved-changes", count = number(docs.len()))
            }
            ApiError::UnknownDocument(doc) => {
                msg!("error-not-loaded", file = text(doc.to_string()))
            }
            ApiError::UnknownEntity(iri) => msg!("error-unknown-entity", iri = text(iri.clone())),
            ApiError::UnknownTask(id) => msg!("error-unknown-task", id = text(id.to_string())),
            ApiError::Rejected(refused) => refused.message.clone(),
            ApiError::NotLoaded(path) => msg!("error-not-loaded", file = file(path.clone())),
            ApiError::SyntaxError { path, line } => msg!(
                "error-syntax",
                file = file(path.clone()),
                line = text(line.to_string())
            ),
            ApiError::NotWritable {
                path,
                format,
                reason,
            } => msg!(
                "error-not-writable",
                file = file(path.clone()),
                format = text(format.to_string()),
                why = message(reason.clone())
            ),
            ApiError::UnsupportedEncoding { path, encoding } => msg!(
                "error-encoding",
                file = file(path.clone()),
                encoding = text(encoding.clone())
            ),
            ApiError::ReadOnly(path) => msg!("error-read-only", file = file(path.clone())),
            ApiError::Io { path, source } => crate::refusal::io(path, source),
            ApiError::Save(err) => crate::refusal::save(err),
            ApiError::Field(err) => err.message.clone(),
            ApiError::OutsideProject(path) => {
                msg!("error-outside-project", file = text(path.clone()))
            }
            ApiError::NotFound(path) => msg!("error-not-found", file = file(path.clone())),
            ApiError::NotUtf8(path) => msg!("error-not-utf8", file = file(path.clone())),
            ApiError::Binary(path) => msg!("error-binary", file = file(path.clone())),
            ApiError::TooLarge { path, size } => msg!(
                "error-too-large",
                file = file(path.clone()),
                size = text(size.to_string())
            ),
            ApiError::RollbackFailed { cause, left } => msg!(
                "error-rollback",
                why = message(cause.message()),
                files = list(left.iter().map(|path| Arg::file(path.clone())))
            ),
            ApiError::Conflict(path) | ApiError::ChangedOnDisk { path, .. } => {
                msg!("error-changed-on-disk", file = file(path.clone()))
            }
            ApiError::OutputExists(path) => msg!("error-exists", file = file(path.clone())),
            ApiError::PreviewChanged => msg!("error-preview-changed"),
            ApiError::MissingDeclarations { format, iris, .. } => msg!(
                "error-missing-declarations",
                format = text(format.to_string()),
                iris = text(iris.join(", "))
            ),
        }
    }
}

/// A refusal of the writer with its places in the texts as they were when it was refused: diagnostics only of this
/// response, never of the check. Made only with its diagnostics, so that no refusal reaches the UI without them.
#[derive(Debug)]
pub struct Refused {
    rejection: commands::Rejection,
    /// Why, without naming the change: windows say it after words of their own about it.
    message: Message,
    diagnostics: Vec<crate::diagnostic::Diagnostic>,
}

impl Refused {
    /// Locates and words `rejection` in `snapshot` and `sources`; `label` is that of the transaction, if one was sent,
    /// and `targets` are the targets of each of its commands, where a violation does not name its own place.
    pub(crate) fn new(
        rejection: commands::Rejection,
        label: Option<&commands::Label>,
        snapshot: &model::Snapshot,
        sources: &syntax::Sources,
        targets: &[Vec<analysis::Target>],
    ) -> Refused {
        let diagnostics = crate::diagnostic::rejection::diagnostics(
            &rejection, label, snapshot, sources, targets,
        );
        Refused {
            message: crate::refusal::rejection(&rejection, snapshot, targets),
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

/// How the log takes an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Weight {
    /// Unexpected: `error`.
    Fault,
    /// Noesis refuses what the user wanted: `warn`.
    Refusal,
    /// A question to the user, a wish of theirs, or an answer to a view that is out of date: `debug`.
    Course,
}

impl ApiError {
    fn weight(&self) -> Weight {
        use commands::save::SaveError as S;
        match self {
            ApiError::Open(resolver::OpenError::Cancelled)
            | ApiError::Cancelled
            | ApiError::NoProject
            | ApiError::AlreadyOpen
            | ApiError::UnsavedChanges { .. }
            | ApiError::UnknownDocument(_)
            | ApiError::UnknownEntity(_)
            | ApiError::UnknownTask(_)
            | ApiError::PreviewChanged
            | ApiError::MissingDeclarations { .. }
            | ApiError::Save(
                S::UnknownDocument(_)
                | S::RewriteNeedsConfirmation { .. }
                | S::MissingDeclarations(_),
            ) => Weight::Course,
            ApiError::Open(_)
            | ApiError::Tasks(_)
            | ApiError::Stopped
            | ApiError::SourceMapping { .. }
            | ApiError::Reload(_)
            | ApiError::TaskFailed(_)
            | ApiError::Settings(settings::SettingsError::Io { .. })
            | ApiError::Io { .. }
            | ApiError::Save(S::Io { .. } | S::Serialize(_))
            | ApiError::RollbackFailed { .. } => Weight::Fault,
            // The panic itself is the fault, in the log already.
            ApiError::Panicked(_)
            | ApiError::NoProjectSettings
            | ApiError::Settings(_)
            | ApiError::Rejected(_)
            | ApiError::NotLoaded(_)
            | ApiError::SyntaxError { .. }
            | ApiError::NotWritable { .. }
            | ApiError::UnsupportedEncoding { .. }
            | ApiError::ReadOnly(_)
            | ApiError::Save(_)
            | ApiError::Field(_)
            | ApiError::SourceReadOnly(_)
            | ApiError::OutsideProject(_)
            | ApiError::NotFound(_)
            | ApiError::NotUtf8(_)
            | ApiError::Binary(_)
            | ApiError::TooLarge { .. }
            | ApiError::Conflict(_)
            | ApiError::OutputExists(_)
            | ApiError::ChangedOnDisk { .. }
            | ApiError::Invalid(_) => Weight::Refusal,
        }
    }

    /// Tells the log this error where it ends: as it leaves the core, or in the report about `file`. Whoever passes it
    /// on does not.
    pub(crate) fn told(&self, file: Option<&Utf8Path>) {
        match (self.weight(), file) {
            (Weight::Fault, None) => {
                logging::error!(target: "api::report", "failed", why = self);
            }
            (Weight::Refusal, None) => {
                logging::warn!(target: "api::report", "refused", why = self);
            }
            (Weight::Course, None) => {
                logging::debug!(target: "api::report", "not done", why = self);
            }
            (Weight::Fault, Some(file)) => {
                logging::error!(target: "api::report", "file not written", file = file, why = self);
            }
            (Weight::Refusal, Some(file)) => {
                logging::warn!(target: "api::report", "file refused", file = file, why = self);
            }
            (Weight::Course, Some(file)) => {
                logging::debug!(target: "api::report", "file left as it is", file = file, why = self);
            }
        }
    }

    /// What the system said, if it is the cause: the message words only its usual reasons.
    fn system(&self) -> Option<&io::Error> {
        match self {
            ApiError::Open(resolver::OpenError::Io { source, .. })
            | ApiError::Tasks(source)
            | ApiError::Io { source, .. }
            | ApiError::Settings(settings::SettingsError::Io { source, .. })
            | ApiError::Save(commands::save::SaveError::Io { source, .. }) => Some(source),
            ApiError::RollbackFailed { cause, .. } => cause.system(),
            _ => None,
        }
    }
}

impl logging::LogValue for ApiError {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.message().log(f)?;
        // The message leaves the revisions out.
        if let ApiError::Rejected(refused) = self
            && let rejection @ (commands::Rejection::Conflict { .. }
            | commands::Rejection::UnknownRevision { .. }) = refused.rejection()
        {
            f.write_str(" (")?;
            rejection.log(f)?;
            f.write_str(")")?;
        }
        if let Some(system) = self.system() {
            f.write_str(" (")?;
            system.log(f)?;
            f.write_str(")")?;
        }
        Ok(())
    }
}
