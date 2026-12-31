//! Transfer objects for the types of other crates: ids, transactions, rejections, undo state
//! and tasks, with `serde` and `specta`, so TypeScript types are generated from them. `model`, `commands` and
//! `tasks` know neither.
//!
//! Integers go to TypeScript as `number`: counters reach 2^53 practically never, and revisions stay
//! numerically comparable. Paths are strings. The TypeScript types have the names of the Rust types; the
//! `Dto` suffix marks a mirror of another crate's type on both sides.

use std::time::{SystemTime, UNIX_EPOCH};

use commands::{
    Applied, Command, ConflictCause, Rejection, Touch, Transaction, UndoState, ViolationKind,
};
use model::{AxiomId, AxiomKey, DocId, ReadOnly, ReadOnlyReason, Revision};
use serde::{Deserialize, Serialize, Serializer};
use specta::Type;
use tasks::{Priority, Progress, TaskEnd, TaskEvent, TaskId, TaskKind, TaskState, TaskStatus};

use crate::edit::Renamed;
use crate::error::ApiError;
use crate::message::{Message, msg};

/// A document of the session ([`DocId`]).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(transparent)]
pub struct DocIdDto(pub u32);

impl From<DocId> for DocIdDto {
    fn from(doc: DocId) -> DocIdDto {
        DocIdDto(doc.raw())
    }
}

impl From<DocIdDto> for DocId {
    fn from(doc: DocIdDto) -> DocId {
        DocId::from_raw(doc.0)
    }
}

/// A component of the workspace ([`AxiomId`]).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
pub struct AxiomIdDto {
    /// The document.
    pub doc: DocIdDto,
    /// The key in that document.
    pub key: u64,
}

impl From<AxiomId> for AxiomIdDto {
    fn from(id: AxiomId) -> AxiomIdDto {
        AxiomIdDto {
            doc: id.doc.into(),
            key: id.key.raw(),
        }
    }
}

impl From<AxiomIdDto> for AxiomId {
    fn from(id: AxiomIdDto) -> AxiomId {
        AxiomId {
            doc: id.doc.into(),
            key: AxiomKey::from_raw(id.key),
        }
    }
}

/// A revision of the workspace ([`Revision`]); newer ones are greater.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(transparent)]
pub struct RevisionDto(pub u64);

impl From<Revision> for RevisionDto {
    fn from(revision: Revision) -> RevisionDto {
        RevisionDto(revision.raw())
    }
}

impl From<RevisionDto> for Revision {
    fn from(revision: RevisionDto) -> Revision {
        Revision::from_raw(revision.0)
    }
}

/// A task ([`TaskId`]).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(transparent)]
pub struct TaskIdDto(pub u64);

impl From<TaskId> for TaskIdDto {
    fn from(id: TaskId) -> TaskIdDto {
        TaskIdDto(id.get())
    }
}

impl From<TaskIdDto> for TaskId {
    fn from(id: TaskIdDto) -> TaskId {
        TaskId::from_raw(id.0)
    }
}

/// A transaction from the UI ([`Transaction`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TransactionDto {
    /// What it does, for the undo menu.
    pub label: Message,
    /// The commands, applied in order.
    pub commands: Vec<CommandDto>,
    /// The revision the UI planned it on.
    pub expected: RevisionDto,
}

impl From<TransactionDto> for Transaction {
    fn from(tx: TransactionDto) -> Transaction {
        Transaction {
            label: tx.label.into(),
            commands: tx.commands.into_iter().map(Command::from).collect(),
            expected: tx.expected.into(),
        }
    }
}

/// Commands without axiom content, sent directly by the UI. Field edits use the edit API, which builds the
/// axioms in the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum CommandDto {
    /// Removes a component.
    RemoveComponent {
        /// The component.
        id: AxiomIdDto,
    },
    /// Moves components into another document.
    MoveComponents {
        /// The components.
        ids: Vec<AxiomIdDto>,
        /// The target document.
        to: DocIdDto,
    },
    /// Sets or clears the ontology IRI.
    SetOntologyIri {
        /// The document.
        doc: DocIdDto,
        /// The IRI.
        iri: Option<String>,
    },
    /// Sets or clears the version IRI.
    SetVersionIri {
        /// The document.
        doc: DocIdDto,
        /// The IRI.
        iri: Option<String>,
    },
    /// Maps a prefix to a namespace.
    SetPrefix {
        /// The document.
        doc: DocIdDto,
        /// The prefix name; `""` is the default prefix.
        prefix: String,
        /// The namespace IRI.
        namespace: String,
    },
    /// Removes a prefix.
    RemovePrefix {
        /// The document.
        doc: DocIdDto,
        /// The prefix name.
        prefix: String,
    },
    /// Sets the ontology new axioms go to.
    SetCurrentOntology {
        /// The document, or none.
        doc: Option<DocIdDto>,
    },
}

impl From<CommandDto> for Command {
    fn from(command: CommandDto) -> Command {
        match command {
            CommandDto::RemoveComponent { id } => Command::RemoveComponent { id: id.into() },
            CommandDto::MoveComponents { ids, to } => Command::MoveComponents {
                ids: ids.into_iter().map(AxiomId::from).collect(),
                to: to.into(),
            },
            CommandDto::SetOntologyIri { doc, iri } => Command::SetOntologyIri {
                doc: doc.into(),
                iri: iri.as_deref().map(model::iri),
            },
            CommandDto::SetVersionIri { doc, iri } => Command::SetVersionIri {
                doc: doc.into(),
                iri: iri.as_deref().map(model::iri),
            },
            CommandDto::SetPrefix {
                doc,
                prefix,
                namespace,
            } => Command::SetPrefix {
                doc: doc.into(),
                prefix,
                namespace,
            },
            CommandDto::RemovePrefix { doc, prefix } => Command::RemovePrefix {
                doc: doc.into(),
                prefix,
            },
            CommandDto::SetCurrentOntology { doc } => Command::SetCurrentOntology {
                doc: doc.map(DocId::from),
            },
        }
    }
}

/// An applied transaction ([`Applied`]); the details of the change come with the `ModelChanged` event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct AppliedDto {
    /// The revision after it; the current one if it had no effect.
    pub revision: RevisionDto,
    /// Its label; `None` if there was nothing to do.
    pub label: Option<Message>,
    /// Whether it changed anything; one without effect sends no event.
    pub effect: bool,
    /// The documents with changed content.
    pub changed_docs: Vec<DocIdDto>,
    /// The ids of the components it added, in command order.
    pub created: Vec<AxiomIdDto>,
    /// Of the edit of a field, and of undoing or redoing one: what has another mark or name now. What is typed on is
    /// for it, and its row stays the same one.
    pub renamed: Vec<Renamed>,
}

impl AppliedDto {
    /// An answer without effect at `revision`: nothing to apply, nothing changed, no event.
    pub fn none(revision: Revision) -> AppliedDto {
        AppliedDto {
            revision: revision.into(),
            label: None,
            effect: false,
            changed_docs: Vec::new(),
            created: Vec::new(),
            renamed: Vec::new(),
        }
    }

    /// The transfer object of `applied`.
    pub fn of(applied: &Applied) -> AppliedDto {
        AppliedDto {
            revision: applied.revision.into(),
            label: Some((&applied.inverse.label).into()),
            effect: !applied.changed.is_empty(),
            changed_docs: applied
                .changed
                .documents()
                .into_iter()
                .map(DocIdDto::from)
                .collect(),
            created: applied
                .created
                .iter()
                .copied()
                .map(AxiomIdDto::from)
                .collect(),
            renamed: Vec::new(),
        }
    }
}

/// Why the writer refused a transaction ([`Rejection`]). The workspace is unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum RejectionDto {
    /// Read-only documents.
    ReadOnly {
        /// Each document with its reasons.
        documents: Vec<ReadOnlyDto>,
    },
    /// Changes since the expected revision collide.
    Conflict {
        /// The revision the transaction was planned on.
        expected: RevisionDto,
        /// The latest revision.
        current: RevisionDto,
        /// What collides.
        cause: ConflictCauseDto,
    },
    /// The expected revision does not exist yet.
    UnknownRevision {
        /// The revision the transaction names.
        expected: RevisionDto,
        /// The latest revision.
        current: RevisionDto,
    },
    /// The source text of the document is still being mapped after loading.
    SourcePending {
        /// The document.
        doc: DocIdDto,
    },
    /// Invalid commands.
    Invalid {
        /// The violations.
        violations: Vec<ViolationDto>,
    },
}

impl From<&Rejection> for RejectionDto {
    fn from(rejection: &Rejection) -> RejectionDto {
        match rejection {
            Rejection::ReadOnly(documents) => RejectionDto::ReadOnly {
                documents: documents.iter().map(ReadOnlyDto::from).collect(),
            },
            Rejection::Conflict {
                expected,
                current,
                cause,
            } => RejectionDto::Conflict {
                expected: (*expected).into(),
                current: (*current).into(),
                cause: cause.into(),
            },
            Rejection::UnknownRevision { expected, current } => RejectionDto::UnknownRevision {
                expected: (*expected).into(),
                current: (*current).into(),
            },
            Rejection::SourcePending(doc) => RejectionDto::SourcePending { doc: (*doc).into() },
            Rejection::Invalid(violations) => RejectionDto::Invalid {
                violations: violations
                    .iter()
                    .map(|violation| ViolationDto {
                        command: violation.command,
                        kind: (&violation.kind).into(),
                        message: crate::refusal::violation(&violation.kind),
                    })
                    .collect(),
            },
        }
    }
}

/// A read-only document and why ([`ReadOnly`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ReadOnlyDto {
    /// The document.
    pub doc: DocIdDto,
    /// All reasons.
    pub reasons: Vec<ReadOnlyReasonDto>,
}

impl From<&ReadOnly> for ReadOnlyDto {
    fn from(read_only: &ReadOnly) -> ReadOnlyDto {
        ReadOnlyDto {
            doc: read_only.doc.into(),
            reasons: read_only.reasons.iter().copied().map(Into::into).collect(),
        }
    }
}

/// Why a document is read-only ([`ReadOnlyReason`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum ReadOnlyReasonDto {
    /// An imported ontology outside the project.
    OutsideProject,
    /// The file is write-protected.
    WriteProtected,
    /// A setting locks the document.
    LockedBySetting,
}

impl From<ReadOnlyReason> for ReadOnlyReasonDto {
    fn from(reason: ReadOnlyReason) -> ReadOnlyReasonDto {
        match reason {
            ReadOnlyReason::OutsideProject => ReadOnlyReasonDto::OutsideProject,
            ReadOnlyReason::WriteProtected => ReadOnlyReasonDto::WriteProtected,
            ReadOnlyReason::LockedBySetting => ReadOnlyReasonDto::LockedBySetting,
        }
    }
}

/// What collides ([`ConflictCause`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum ConflictCauseDto {
    /// These parts changed meanwhile.
    Overlap {
        /// The parts.
        touches: Vec<TouchDto>,
    },
    /// The expected revision is older than the history the writer keeps.
    HistoryExpired,
}

impl From<&ConflictCause> for ConflictCauseDto {
    fn from(cause: &ConflictCause) -> ConflictCauseDto {
        match cause {
            ConflictCause::Overlap(touches) => ConflictCauseDto::Overlap {
                touches: touches.iter().map(TouchDto::from).collect(),
            },
            ConflictCause::HistoryExpired => ConflictCauseDto::HistoryExpired,
        }
    }
}

/// A part of the workspace ([`Touch`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum TouchDto {
    /// A component.
    Component {
        /// The component.
        id: AxiomIdDto,
    },
    /// The ontology IRI and version IRI of a document.
    Header {
        /// The document.
        doc: DocIdDto,
    },
    /// One prefix of a document.
    Prefix {
        /// The document.
        doc: DocIdDto,
        /// The prefix name.
        prefix: String,
    },
    /// The source text of a document.
    Text {
        /// The document.
        doc: DocIdDto,
    },
}

impl From<&Touch> for TouchDto {
    fn from(touch: &Touch) -> TouchDto {
        match touch {
            Touch::Component(id) => TouchDto::Component { id: (*id).into() },
            Touch::Header(doc) => TouchDto::Header { doc: (*doc).into() },
            Touch::Prefix(doc, prefix) => TouchDto::Prefix {
                doc: (*doc).into(),
                prefix: prefix.clone(),
            },
            Touch::Text(doc) => TouchDto::Text { doc: (*doc).into() },
        }
    }
}

/// One invalid command ([`commands::Violation`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ViolationDto {
    /// The index of the command in the transaction.
    pub command: usize,
    /// What is wrong.
    pub kind: ViolationKindDto,
    /// What is wrong, in one sentence.
    pub message: Message,
}

/// What is wrong with a command ([`ViolationKind`]); response-only diagnostics can add locations and rule ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum ViolationKindDto {
    /// No such document.
    UnknownDocument {
        /// The document.
        doc: DocIdDto,
    },
    /// No such component.
    UnknownComponent {
        /// The component.
        id: AxiomIdDto,
    },
    /// The id holds a component already.
    KeyInUse {
        /// The id.
        id: AxiomIdDto,
    },
    /// The id was never issued.
    KeyNotIssued {
        /// The id.
        id: AxiomIdDto,
    },
    /// An equal component exists.
    Duplicate {
        /// The equal component.
        existing: AxiomIdDto,
    },
    /// An OWL 2 structural rule is violated.
    Malformed {
        /// Which and how.
        reason: Message,
    },
    /// The document would get a second ontology id.
    SeveralOntologyIds {
        /// The ontology id it has.
        existing: AxiomIdDto,
    },
    /// An ontology id cannot be moved.
    OntologyIdNotMovable {
        /// The ontology id.
        id: AxiomIdDto,
    },
    /// The component is in the target document already.
    SameDocument {
        /// The component.
        id: AxiomIdDto,
    },
    /// Not a valid prefix name.
    InvalidPrefixName {
        /// The name.
        prefix: String,
    },
    /// Not an absolute IRI.
    InvalidNamespace {
        /// The namespace.
        namespace: String,
    },
    /// The change cannot be written into the source text.
    NotWritable {
        /// The document.
        doc: DocIdDto,
        /// Why.
        reason: Message,
    },
    /// The document has no source text.
    NoSourceText {
        /// The document.
        doc: DocIdDto,
    },
    /// Input in this source text is not supported (RDF/XML).
    InputNotSupported {
        /// The document.
        doc: DocIdDto,
        /// The language of its source text.
        language: String,
    },
    /// The text edits do not fit.
    InvalidTextEdits {
        /// The document.
        doc: DocIdDto,
        /// Why.
        reason: Message,
    },
    /// The document declares no such prefix.
    UnknownPrefix {
        /// The document.
        doc: DocIdDto,
        /// The prefix name.
        prefix: String,
    },
    /// The format of the document needs declarations of these entities to keep the change.
    MissingDeclarations {
        /// The document.
        doc: DocIdDto,
        /// The IRIs of the entities, sorted.
        iris: Vec<String>,
    },
    /// The change removes declarations the document still needs in its format.
    DeclarationStillUsed {
        /// The document that needs them.
        doc: DocIdDto,
        /// The IRIs of the entities, sorted.
        iris: Vec<String>,
    },
}

impl From<&ViolationKind> for ViolationKindDto {
    fn from(kind: &ViolationKind) -> ViolationKindDto {
        use ViolationKindDto as D;
        match kind {
            ViolationKind::UnknownDocument(doc) => D::UnknownDocument { doc: (*doc).into() },
            ViolationKind::UnknownComponent(id) => D::UnknownComponent { id: (*id).into() },
            ViolationKind::KeyInUse(id) => D::KeyInUse { id: (*id).into() },
            ViolationKind::KeyNotIssued(id) => D::KeyNotIssued { id: (*id).into() },
            ViolationKind::Duplicate { existing } => D::Duplicate {
                existing: (*existing).into(),
            },
            ViolationKind::Malformed(malformed) => D::Malformed {
                reason: crate::refusal::malformed(malformed),
            },
            ViolationKind::SeveralOntologyIds { existing } => D::SeveralOntologyIds {
                existing: (*existing).into(),
            },
            ViolationKind::OntologyIdNotMovable(id) => D::OntologyIdNotMovable { id: (*id).into() },
            ViolationKind::SameDocument(id) => D::SameDocument { id: (*id).into() },
            ViolationKind::InvalidPrefixName(prefix) => D::InvalidPrefixName {
                prefix: prefix.clone(),
            },
            ViolationKind::InvalidNamespace(namespace) => D::InvalidNamespace {
                namespace: namespace.clone(),
            },
            ViolationKind::NotWritable { doc, reason } => D::NotWritable {
                doc: (*doc).into(),
                reason: crate::refusal::not_writable(reason),
            },
            ViolationKind::NoSourceText(doc) => D::NoSourceText { doc: (*doc).into() },
            ViolationKind::InputNotSupported { doc, language } => D::InputNotSupported {
                doc: (*doc).into(),
                language: language.to_string(),
            },
            ViolationKind::InvalidTextEdits { doc, reason } => D::InvalidTextEdits {
                doc: (*doc).into(),
                reason: crate::refusal::edits(reason),
            },
            ViolationKind::UnknownPrefix { doc, prefix } => D::UnknownPrefix {
                doc: (*doc).into(),
                prefix: prefix.clone(),
            },
            ViolationKind::MissingDeclarations { doc, entities, .. } => D::MissingDeclarations {
                doc: (*doc).into(),
                iris: entities.iter().map(|(_, iri)| iri.to_string()).collect(),
            },
            ViolationKind::DeclarationStillUsed { doc, entities, .. } => D::DeclarationStillUsed {
                doc: (*doc).into(),
                iris: entities.iter().map(|(_, iri)| iri.to_string()).collect(),
            },
        }
    }
}

/// What the undo menu shows ([`UndoState`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct UndoStateDto {
    /// The revision it describes.
    pub revision: RevisionDto,
    /// The label of the next undo step.
    pub undo: Option<Message>,
    /// The label of the next redo step.
    pub redo: Option<Message>,
    /// Steps on the undo stack.
    pub undo_len: usize,
    /// Steps on the redo stack.
    pub redo_len: usize,
}

impl UndoStateDto {
    /// The transfer object of `state` at `revision`.
    pub fn of(state: UndoState, revision: Revision) -> UndoStateDto {
        UndoStateDto {
            revision: revision.into(),
            undo: state.undo.as_ref().map(Message::from),
            redo: state.redo.as_ref().map(Message::from),
            undo_len: state.undo_len,
            redo_len: state.redo_len,
        }
    }
}

/// What the user sees of a task ([`TaskStatus`]).
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct TaskStatusDto {
    /// The task.
    pub id: TaskIdDto,
    /// The group it belongs to, e.g. „Open go“ for „Load go-base.owl“; the status bar shows only tasks without
    /// one.
    pub parent: Option<TaskIdDto>,
    /// Its title, e.g. „Load bfo-core.owl“.
    pub title: Message,
    /// Its kind.
    pub kind: TaskKindDto,
    /// Its priority.
    pub priority: PriorityDto,
    /// Whether it can be cancelled.
    pub cancellable: bool,
    /// Queued, running or paused.
    pub state: TaskStateDto,
    /// The fraction done, from 0 to 1; `None` if the task cannot tell.
    pub progress: Option<f32>,
    /// The current step.
    pub step: Option<Message>,
    /// The estimated remaining time in milliseconds.
    pub eta_ms: Option<u64>,
    /// The documents it works on; a view that reads one of them shows its progress. Empty: it concerns no
    /// view.
    pub docs: Vec<DocIdDto>,
    /// For the fetching of a web import the address it is fetched at, as
    /// [`Core::refresh_import`](crate::Core::refresh_import) takes it: wherever the import shows, it says so.
    pub fetches: Option<String>,
}

impl From<&TaskStatus> for TaskStatusDto {
    fn from(status: &TaskStatus) -> TaskStatusDto {
        let title: Message = (&status.title).into();
        TaskStatusDto {
            id: status.id.into(),
            parent: status.parent.map(Into::into),
            fetches: crate::core::fetched_address(&title).map(str::to_owned),
            title,
            kind: status.kind.into(),
            priority: status.priority.into(),
            cancellable: status.cancellable,
            state: status.state.into(),
            progress: match status.progress {
                Progress::Indeterminate => None,
                Progress::Determinate(fraction) => Some(fraction),
            },
            step: status.step.as_ref().map(|step| match status.children {
                Some(children) => msg!(
                    "task-step-of",
                    step = message(step.into()),
                    ended = number(children.ended),
                    count = number(children.count)
                ),
                None => step.into(),
            }),
            eta_ms: status
                .eta
                .map(|eta| u64::try_from(eta.as_millis()).unwrap_or(u64::MAX)),
            docs: Vec::new(),
        }
    }
}

/// The kind of a task ([`TaskKind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum TaskKindDto {
    /// Open a project.
    Load,
    /// Reload files.
    Reload,
    /// Save documents.
    Save,
    /// Indexes.
    Index,
    /// Reasoning.
    Reasoning,
    /// Plan a refactoring.
    Refactoring,
    /// Git and network.
    Network,
}

impl From<TaskKind> for TaskKindDto {
    fn from(kind: TaskKind) -> TaskKindDto {
        match kind {
            TaskKind::Load => TaskKindDto::Load,
            TaskKind::Reload => TaskKindDto::Reload,
            TaskKind::Save => TaskKindDto::Save,
            TaskKind::Index => TaskKindDto::Index,
            TaskKind::Reasoning => TaskKindDto::Reasoning,
            TaskKind::Refactoring => TaskKindDto::Refactoring,
            TaskKind::Network => TaskKindDto::Network,
        }
    }
}

/// The priority of a task ([`Priority`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum PriorityDto {
    /// Pauses while the user works.
    Low,
    /// Normal.
    Medium,
    /// The user waits for it.
    High,
}

impl From<Priority> for PriorityDto {
    fn from(priority: Priority) -> PriorityDto {
        match priority {
            Priority::Low => PriorityDto::Low,
            Priority::Medium => PriorityDto::Medium,
            Priority::High => PriorityDto::High,
        }
    }
}

/// Where a task is in its life ([`TaskState`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum TaskStateDto {
    /// Waiting for a thread.
    Queued,
    /// Running.
    Running,
    /// Paused while the user works.
    Paused,
}

impl From<TaskState> for TaskStateDto {
    fn from(state: TaskState) -> TaskStateDto {
        match state {
            TaskState::Queued => TaskStateDto::Queued,
            TaskState::Running => TaskStateDto::Running,
            TaskState::Paused => TaskStateDto::Paused,
        }
    }
}

/// What happened to a task ([`TaskEvent`]).
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "type")]
pub enum TaskEventDto {
    /// Submitted.
    Queued {
        /// Its status.
        status: TaskStatusDto,
    },
    /// Started, paused, resumed, progressed or changed.
    Changed {
        /// Its status.
        status: TaskStatusDto,
    },
    /// Published a partial result.
    Partial {
        /// The task.
        id: TaskIdDto,
    },
    /// Ended.
    Finished {
        /// The task.
        id: TaskIdDto,
        /// How.
        end: TaskEndDto,
    },
}

impl From<&TaskEvent> for TaskEventDto {
    fn from(event: &TaskEvent) -> TaskEventDto {
        match event {
            TaskEvent::Queued(status) => TaskEventDto::Queued {
                status: status.into(),
            },
            TaskEvent::Changed(status) => TaskEventDto::Changed {
                status: status.into(),
            },
            TaskEvent::Partial(id) => TaskEventDto::Partial { id: (*id).into() },
            TaskEvent::Finished { id, end } => TaskEventDto::Finished {
                id: (*id).into(),
                end: end.into(),
            },
        }
    }
}

/// How a task ended ([`TaskEnd`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum TaskEndDto {
    /// With a result.
    Done,
    /// Cancelled.
    Cancelled,
    /// Failed.
    Failed {
        /// Why.
        message: Message,
    },
}

impl From<&TaskEnd> for TaskEndDto {
    fn from(end: &TaskEnd) -> TaskEndDto {
        match end {
            TaskEnd::Done => TaskEndDto::Done,
            TaskEnd::Cancelled => TaskEndDto::Cancelled,
            TaskEnd::Failed(message) => TaskEndDto::Failed {
                message: message.into(),
            },
        }
    }
}

/// An [`ApiError`] as the UI gets it: a code to branch on, the message, and the rejection if the writer refused a
/// transaction. `ApiError` holds I/O errors and other crates' errors that do not cross the bridge themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ErrorDto {
    /// Diagnostics of a rejected command, only in this response.
    pub diagnostics: Vec<crate::diagnostic::Diagnostic>,
    /// What kind of error.
    pub code: ErrorCode,
    /// What went wrong, in one sentence.
    pub message: Box<Message>,
    /// Why the writer refused, for [`ErrorCode::Rejected`].
    pub rejection: Option<Box<RejectionDto>>,
    /// What is wrong with the field, for [`ErrorCode::Field`].
    pub field: Option<Box<crate::edit::FieldError>>,
    /// The documents with unsaved changes, for [`ErrorCode::UnsavedChanges`].
    pub unsaved: Option<Box<[DocIdDto]>>,
    /// The file it is about, absolute, where one is known: the UI offers to show or open it.
    pub path: Option<Box<str>>,
    /// The declarations a change waits for, for [`ErrorCode::MissingDeclarations`].
    pub declarations: Option<Box<MissingDeclarationsDto>>,
    /// What the file holds now, where a write found it in another version than expected: the version an
    /// overwrite the user agrees to is for.
    pub disk: Option<Box<crate::save::FileVersionDto>>,
}

/// Declarations the format of a document needs to keep a change, which the user may add.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct MissingDeclarationsDto {
    /// The IRIs of the entities.
    pub iris: Vec<String>,
    /// The change waiting for the decision; `add_declarations` applies it with the declarations.
    pub token: Option<u64>,
}

/// The kind of an [`ApiError`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum ErrorCode {
    /// The project could not be opened.
    Open,
    /// The background threads could not start or have stopped, or a source text could not be prepared.
    Internal,
    /// The task was cancelled.
    Cancelled,
    /// No project is open.
    NoProject,
    /// A project is open already.
    AlreadyOpen,
    /// Closing would lose unsaved changes.
    UnsavedChanges,
    /// The document or file is not loaded.
    NotLoaded,
    /// No loaded document mentions the entity.
    UnknownEntity,
    /// No such task, or it cannot be cancelled.
    UnknownTask,
    /// The writer refused the transaction.
    Rejected,
    /// The document has a syntax error.
    SyntaxError,
    /// The document cannot be written in the format.
    NotWritable,
    /// The file is not UTF-8.
    UnsupportedEncoding,
    /// The document is read-only.
    ReadOnly,
    /// A file could not be read or written.
    Io,
    /// The text of a field does not read.
    Field,
    /// The source text cannot be edited.
    SourceReadOnly,
    /// A path leaves the project folder.
    OutsideProject,
    /// A project opened as a single file has no settings of its own.
    NoProjectSettings,
    /// The file is not there.
    NotFound,
    /// The file is not UTF-8 text.
    NotUtf8,
    /// The file is binary.
    Binary,
    /// The file is too large for the text tab.
    TooLarge,
    /// The file changed on disk since it was read.
    Conflict,
    /// What a change means is no longer what its preview said: the UI shows the preview again.
    PreviewChanged,
    /// A step on files failed and some paths could not be put back.
    RollbackFailed,
    /// The request is blocked or impossible; the message says why.
    Invalid,
    /// The format needs declarations the document lacks: the UI asks whether to add them.
    MissingDeclarations,
}

impl From<&ApiError> for ErrorDto {
    /// The error leaves the core here, so it is told to the log here, once.
    fn from(error: &ApiError) -> ErrorDto {
        error.told(None);
        let code = match error {
            ApiError::Open(_) => ErrorCode::Open,
            ApiError::Tasks(_)
            | ApiError::Stopped
            | ApiError::SourceMapping { .. }
            | ApiError::Reload(_)
            | ApiError::TaskFailed(_)
            | ApiError::Panicked(_) => ErrorCode::Internal,
            ApiError::Cancelled => ErrorCode::Cancelled,
            ApiError::NoProject => ErrorCode::NoProject,
            ApiError::AlreadyOpen => ErrorCode::AlreadyOpen,
            ApiError::UnsavedChanges { .. } => ErrorCode::UnsavedChanges,
            ApiError::NotLoaded(_) | ApiError::UnknownDocument(_) => ErrorCode::NotLoaded,
            ApiError::UnknownEntity(_) => ErrorCode::UnknownEntity,
            ApiError::UnknownTask(_) => ErrorCode::UnknownTask,
            ApiError::Rejected(_) => ErrorCode::Rejected,
            ApiError::SyntaxError { .. } => ErrorCode::SyntaxError,
            ApiError::NotWritable { .. } => ErrorCode::NotWritable,
            ApiError::UnsupportedEncoding { .. } => ErrorCode::UnsupportedEncoding,
            ApiError::ReadOnly(_) => ErrorCode::ReadOnly,
            ApiError::Io { .. } | ApiError::Save(_) | ApiError::Settings(_) => ErrorCode::Io,
            ApiError::NoProjectSettings => ErrorCode::NoProjectSettings,
            ApiError::Field(_) => ErrorCode::Field,
            ApiError::SourceReadOnly(_) => ErrorCode::SourceReadOnly,
            ApiError::OutsideProject(_) => ErrorCode::OutsideProject,
            ApiError::NotFound(_) => ErrorCode::NotFound,
            ApiError::NotUtf8(_) => ErrorCode::NotUtf8,
            ApiError::Binary(_) => ErrorCode::Binary,
            ApiError::TooLarge { .. } => ErrorCode::TooLarge,
            ApiError::Conflict(_) | ApiError::ChangedOnDisk { .. } | ApiError::OutputExists(_) => {
                ErrorCode::Conflict
            }
            ApiError::PreviewChanged => ErrorCode::PreviewChanged,
            ApiError::RollbackFailed { .. } => ErrorCode::RollbackFailed,
            ApiError::Invalid(_) => ErrorCode::Invalid,
            ApiError::MissingDeclarations { .. } => ErrorCode::MissingDeclarations,
        };
        ErrorDto {
            diagnostics: match error {
                ApiError::Rejected(refused) => refused.diagnostics().to_vec(),
                _ => Vec::new(),
            },
            code,
            message: Box::new(error.message()),
            rejection: match error {
                ApiError::Rejected(refused) => Some(Box::new(refused.rejection().into())),
                _ => None,
            },
            field: match error {
                ApiError::Field(field) => Some(Box::new(field.clone())),
                _ => None,
            },
            unsaved: match error {
                ApiError::UnsavedChanges { docs } => {
                    Some(docs.iter().copied().map(DocIdDto::from).collect())
                }
                _ => None,
            },
            path: match error {
                ApiError::NotLoaded(path)
                | ApiError::SyntaxError { path, .. }
                | ApiError::NotWritable { path, .. }
                | ApiError::UnsupportedEncoding { path, .. }
                | ApiError::ReadOnly(path)
                | ApiError::Io { path, .. }
                | ApiError::NotFound(path)
                | ApiError::NotUtf8(path)
                | ApiError::Binary(path)
                | ApiError::TooLarge { path, .. }
                | ApiError::Conflict(path)
                | ApiError::OutputExists(path)
                | ApiError::ChangedOnDisk { path, .. } => Some(path.as_str().into()),
                ApiError::RollbackFailed { left, .. } => {
                    left.first().map(|path| path.as_str().into())
                }
                _ => None,
            },
            declarations: match error {
                ApiError::MissingDeclarations { iris, token, .. } => {
                    Some(Box::new(MissingDeclarationsDto {
                        iris: iris.clone(),
                        token: *token,
                    }))
                }
                _ => None,
            },
            disk: match error {
                ApiError::ChangedOnDisk { disk, .. } => Some(Box::new((*disk).into())),
                _ => None,
            },
        }
    }
}

impl From<ApiError> for ErrorDto {
    /// Like the conversion of `&ApiError`, with the diagnostics moved instead of copied.
    fn from(mut error: ApiError) -> ErrorDto {
        let diagnostics = match &mut error {
            ApiError::Rejected(refused) => refused.take_diagnostics(),
            _ => Vec::new(),
        };
        ErrorDto {
            diagnostics,
            ..ErrorDto::from(&error)
        }
    }
}

/// Serializes a [`DocId`] like [`DocIdDto`].
pub(crate) fn doc_id<S: Serializer>(doc: &DocId, serializer: S) -> Result<S::Ok, S::Error> {
    DocIdDto::from(*doc).serialize(serializer)
}

/// Serializes an optional [`DocId`] like [`DocIdDto`].
pub(crate) fn opt_doc_id<S: Serializer>(
    doc: &Option<DocId>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    doc.map(DocIdDto::from).serialize(serializer)
}

/// Serializes an optional [`AxiomId`] like [`AxiomIdDto`].
pub(crate) fn opt_axiom_id<S: Serializer>(
    id: &Option<AxiomId>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    id.map(AxiomIdDto::from).serialize(serializer)
}

/// Serializes a time as milliseconds since the Unix epoch.
pub(crate) fn millis<S: Serializer>(time: &SystemTime, serializer: S) -> Result<S::Ok, S::Error> {
    let millis = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    millis.serialize(serializer)
}

/// Serializes a shared path like a path.
pub(crate) fn shared_path<S: Serializer>(
    path: &std::sync::Arc<camino::Utf8Path>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    path.as_str().serialize(serializer)
}

/// A text that copies share instead of allocating it again: a fixed text, or a string held once (an IRI of the
/// model, a literal of a finding). A string in JSON and TypeScript; compared, ordered and hashed as its text.
#[derive(Clone)]
pub struct SharedStr(Shared);

#[derive(Clone)]
enum Shared {
    Fixed(&'static str),
    Held(std::sync::Arc<str>),
}

impl SharedStr {
    /// The text.
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Shared::Fixed(text) => text,
            Shared::Held(text) => text,
        }
    }
}

impl std::ops::Deref for SharedStr {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for SharedStr {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::borrow::Borrow<str> for SharedStr {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl From<&'static str> for SharedStr {
    fn from(text: &'static str) -> SharedStr {
        SharedStr(Shared::Fixed(text))
    }
}

impl From<String> for SharedStr {
    fn from(text: String) -> SharedStr {
        SharedStr(Shared::Held(text.into()))
    }
}

impl From<std::sync::Arc<str>> for SharedStr {
    fn from(text: std::sync::Arc<str>) -> SharedStr {
        SharedStr(Shared::Held(text))
    }
}

impl From<&std::sync::Arc<str>> for SharedStr {
    fn from(text: &std::sync::Arc<str>) -> SharedStr {
        SharedStr(Shared::Held(text.clone()))
    }
}

impl From<&model::Iri> for SharedStr {
    fn from(iri: &model::Iri) -> SharedStr {
        SharedStr(Shared::Held(iri.underlying()))
    }
}

impl From<model::Iri> for SharedStr {
    fn from(iri: model::Iri) -> SharedStr {
        SharedStr::from(&iri)
    }
}

impl PartialEq for SharedStr {
    fn eq(&self, other: &SharedStr) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for SharedStr {}

impl PartialEq<str> for SharedStr {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for SharedStr {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialOrd for SharedStr {
    fn partial_cmp(&self, other: &SharedStr) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SharedStr {
    fn cmp(&self, other: &SharedStr) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl std::hash::Hash for SharedStr {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl std::fmt::Debug for SharedStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl std::fmt::Display for SharedStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for SharedStr {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SharedStr {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<SharedStr, D::Error> {
        String::deserialize(deserializer).map(SharedStr::from)
    }
}

impl Type for SharedStr {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        String::definition(types)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_text_serializes_as_a_string() {
        let iri = model::iri("http://e/a");
        let texts = [
            SharedStr::from("http://e/a"),
            SharedStr::from("http://e/a".to_owned()),
            SharedStr::from(&iri),
        ];
        for text in &texts {
            assert_eq!(
                serde_json::to_string(text).unwrap_or_default(),
                "\"http://e/a\""
            );
            assert_eq!(text, &texts[0]);
        }
        let back: SharedStr = serde_json::from_str("\"x\"").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(back, "x");
        // Copies of a model IRI hold no text of their own.
        let SharedStr(Shared::Held(held)) = SharedStr::from(&iri) else {
            panic!("held");
        };
        assert!(std::sync::Arc::ptr_eq(&held, &iri.underlying()));
        let mut types = specta::Types::default();
        assert_eq!(
            SharedStr::definition(&mut types),
            String::definition(&mut types)
        );
    }
}
