//! What a task is: the [`Task`] trait, its kind, priority, pool and errors.

use std::fmt;

use crate::context::TaskCtx;
use crate::words::Words;

/// Background work run by the [`TaskManager`](crate::TaskManager).
///
/// `run` gets a [`TaskCtx`] to report progress and partial results and should call
/// [`TaskCtx::checkpoint`] regularly: that is where it is cancelled or paused.
pub trait Task: Send + 'static {
    /// The result of the task; for a task that changes the model, the plan it computed.
    type Output: Send + Sync + 'static;

    /// Title shown to the user, e.g. "Classify acme-mfg".
    fn title(&self) -> Words;

    /// Kind of the task; gives its default priority, cancellability and pool.
    fn kind(&self) -> TaskKind;

    /// Whether the task may be cancelled. Defaults to what its kind says; a reload of a large import closure,
    /// for example, overrides it with `true`.
    fn cancellable(&self) -> bool {
        self.kind().cancellable()
    }

    /// Does the work. Return [`TaskError::Cancelled`] when a checkpoint says so.
    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError>;
}

/// Identifies a task within its manager; ids grow in submission order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct TaskId(pub(crate) u64);

impl TaskId {
    /// The number behind the id.
    pub fn get(self) -> u64 {
        self.0
    }

    /// The id with the number `raw`, for ids coming back from the API. A number the manager never issued names
    /// no task.
    pub fn from_raw(raw: u64) -> TaskId {
        TaskId(raw)
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "task {}", self.0)
    }
}

/// Priority of a task; the queue runs higher priorities first. Ordered `Low < Medium < High`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Priority {
    /// Runs when nothing else waits; pauses while the user works.
    Low,
    /// Normal background work.
    Medium,
    /// Work the user waits for.
    High,
}

/// Thread pool a task runs on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Pool {
    /// Computation on snapshots; as many tasks at once as cores except the writer's.
    Compute,
    /// Loading, saving, Git and network.
    Io,
}

impl Pool {
    /// Both pools, in index order.
    pub(crate) const ALL: [Pool; 2] = [Pool::Compute, Pool::Io];

    /// Position in per-pool arrays.
    pub(crate) fn index(self) -> usize {
        match self {
            Pool::Compute => 0,
            Pool::Io => 1,
        }
    }
}

/// Kind of a task.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TaskKind {
    /// Open a project, resolve the import closure, fetch online ontologies.
    Load,
    /// Changed file, changed import, Git checkout.
    Reload,
    /// Write documents to their files, auto-save.
    Save,
    /// Symbol, full-text, usage and external indexes.
    Index,
    /// Consistency, classification, realisation, explanations, DL query.
    Reasoning,
    /// Compute a refactoring plan; applying it is the writer's atomic transaction.
    Refactoring,
    /// Git and network: fetch, pull, push, updates, plugin downloads.
    Network,
}

impl TaskKind {
    /// Default priority. Loading is high while the user waits; lower it with
    /// [`TaskHandle::set_priority`](crate::TaskHandle::set_priority) once they no longer do.
    pub fn priority(self) -> Priority {
        match self {
            TaskKind::Load | TaskKind::Reload | TaskKind::Save | TaskKind::Refactoring => {
                Priority::High
            }
            TaskKind::Reasoning | TaskKind::Network => Priority::Medium,
            TaskKind::Index => Priority::Low,
        }
    }

    /// Default cancellability. A reload is short and not cancellable, nor is saving, whose writes end atomically;
    /// a refactoring task only plans, which may be cancelled.
    pub fn cancellable(self) -> bool {
        !matches!(self, TaskKind::Reload | TaskKind::Save)
    }

    /// Pool the task runs on.
    pub fn pool(self) -> Pool {
        match self {
            TaskKind::Load | TaskKind::Reload | TaskKind::Save | TaskKind::Network => Pool::Io,
            TaskKind::Index | TaskKind::Reasoning | TaskKind::Refactoring => Pool::Compute,
        }
    }
}

/// Why a task ended without a result.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum TaskError {
    /// The task was cancelled; returned by [`TaskCtx::checkpoint`].
    #[error("task cancelled")]
    Cancelled,
    /// The task failed with this message.
    #[error("task failed: {0}")]
    Failed(Words),
}

impl logging::LogValue for TaskKind {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            TaskKind::Load => "load",
            TaskKind::Reload => "reload",
            TaskKind::Save => "save",
            TaskKind::Index => "index",
            TaskKind::Reasoning => "reasoning",
            TaskKind::Refactoring => "refactoring",
            TaskKind::Network => "network",
        })
    }
}

impl logging::LogValue for TaskId {
    fn log(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
