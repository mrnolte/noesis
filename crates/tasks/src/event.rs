//! What the manager reports about tasks: their status and the events subscribers receive.

use std::time::Duration;

use crate::task::{Priority, TaskId, TaskKind};
use crate::words::Words;

/// Progress of a task.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    /// The task cannot tell how far it is.
    Indeterminate,
    /// Fraction done, from 0.0 to 1.0.
    Determinate(f32),
}

/// Where a task is in its life.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TaskState {
    /// Waiting for a thread of its pool.
    Queued,
    /// Running.
    Running,
    /// Paused at a checkpoint while the user works.
    Paused,
}

/// Everything the user sees of a task.
#[derive(Clone, PartialEq, Debug)]
pub struct TaskStatus {
    /// Id of the task.
    pub id: TaskId,
    /// The group the task belongs to ([`TaskManager::group`](crate::TaskManager::group)); the status bar shows
    /// only tasks without one.
    pub parent: Option<TaskId>,
    /// Title, e.g. "Classify acme-mfg".
    pub title: Words,
    /// Kind of the task.
    pub kind: TaskKind,
    /// Current priority.
    pub priority: Priority,
    /// Whether the task may be cancelled.
    pub cancellable: bool,
    /// Queued, running or paused.
    pub state: TaskState,
    /// Progress as last reported.
    pub progress: Progress,
    /// Current step, e.g. "Load bfo-2020.owl".
    pub step: Option<Words>,
    /// For a group whose step names one of its several children: how many of them there are.
    pub children: Option<Children>,
    /// Estimated remaining time: linear from the active time so far, once the task has done at least 5 % and run
    /// for at least 1 s. Pauses do not count.
    pub eta: Option<Duration>,
}

/// How far a group is with its children.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Children {
    /// How many ended.
    pub ended: usize,
    /// How many there are so far.
    pub count: usize,
}

/// How a task ended.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TaskEnd {
    /// With a result.
    Done,
    /// Cancelled before it had a result.
    Cancelled,
    /// Failed or panicked, with a message.
    Failed(Words),
}

/// What subscribers of the manager receive. Every task sends `Queued` first and `Finished` last.
#[derive(Clone, PartialEq, Debug)]
pub enum TaskEvent {
    /// A task was submitted.
    Queued(TaskStatus),
    /// A task started, paused, resumed, changed priority or step, or progressed. Progress alone is reported at
    /// most once per [`PROGRESS_INTERVAL`](crate::PROGRESS_INTERVAL); everything else at once.
    Changed(TaskStatus),
    /// A task published a partial result; its handle has it.
    Partial(TaskId),
    /// A task ended; its handle has the outcome.
    Finished {
        /// The task.
        id: TaskId,
        /// How it ended.
        end: TaskEnd,
    },
}

impl logging::LogValue for TaskEnd {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TaskEnd::Done => f.write_str("done"),
            TaskEnd::Cancelled => f.write_str("cancelled"),
            TaskEnd::Failed(why) => {
                f.write_str("failed: ")?;
                why.log(f)
            }
        }
    }
}
