//! The submitter's view of a task: its outcome, status and controls.

use std::fmt;
use std::sync::{Arc, Condvar, Mutex};

use crate::event::{TaskEnd, TaskStatus};
use crate::manager::{Inner, lock};
use crate::task::{Priority, TaskId};
use crate::words::Words;

/// Result of a task as far as it is known.
pub enum Outcome<T> {
    /// No result yet.
    Pending,
    /// A partial result; the task is still running.
    Partial(Arc<T>),
    /// The final result.
    Done(Arc<T>),
    /// The task was cancelled.
    Cancelled,
    /// The task failed or panicked, with a message.
    Failed(Words),
}

impl<T> Outcome<T> {
    /// Whether the task has ended.
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            Outcome::Done(_) | Outcome::Cancelled | Outcome::Failed(_)
        )
    }

    /// How the task ended, if it has.
    pub fn end(&self) -> Option<TaskEnd> {
        match self {
            Outcome::Pending | Outcome::Partial(_) => None,
            Outcome::Done(_) => Some(TaskEnd::Done),
            Outcome::Cancelled => Some(TaskEnd::Cancelled),
            Outcome::Failed(message) => Some(TaskEnd::Failed(message.clone())),
        }
    }
}

impl<T> Clone for Outcome<T> {
    fn clone(&self) -> Self {
        match self {
            Outcome::Pending => Outcome::Pending,
            Outcome::Partial(value) => Outcome::Partial(Arc::clone(value)),
            Outcome::Done(value) => Outcome::Done(Arc::clone(value)),
            Outcome::Cancelled => Outcome::Cancelled,
            Outcome::Failed(message) => Outcome::Failed(message.clone()),
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for Outcome<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::Pending => f.write_str("Pending"),
            Outcome::Partial(value) => f.debug_tuple("Partial").field(value).finish(),
            Outcome::Done(value) => f.debug_tuple("Done").field(value).finish(),
            Outcome::Cancelled => f.write_str("Cancelled"),
            Outcome::Failed(message) => f.debug_tuple("Failed").field(message).finish(),
        }
    }
}

/// Where a task's outcome lives, shared by its handle and its context.
pub(crate) struct Slot<T> {
    outcome: Mutex<Outcome<T>>,
    finished: Condvar,
}

impl<T> Slot<T> {
    pub(crate) fn new() -> Self {
        Self {
            outcome: Mutex::new(Outcome::Pending),
            finished: Condvar::new(),
        }
    }

    pub(crate) fn get(&self) -> Outcome<T> {
        lock(&self.outcome).clone()
    }

    /// Replaces a pending or partial outcome; a final one stays. Returns the outcome replaced, or `outcome` if it was
    /// refused, for the caller to free once it holds no lock: a result's destructor may take long or reach back.
    #[must_use = "drop it outside every lock"]
    pub(crate) fn set(&self, outcome: Outcome<T>) -> Outcome<T> {
        let mut current = lock(&self.outcome);
        if current.is_final() {
            return outcome;
        }
        let finished = outcome.is_final();
        let replaced = std::mem::replace(&mut *current, outcome);
        if finished {
            self.finished.notify_all();
        }
        replaced
    }

    pub(crate) fn wait(&self) -> Outcome<T> {
        let mut current = lock(&self.outcome);
        while !current.is_final() {
            current = self
                .finished
                .wait(current)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        current.clone()
    }
}

/// Handle to a submitted task. Cheap to clone; stays valid after the task ended.
pub struct TaskHandle<T> {
    pub(crate) inner: Arc<Inner>,
    pub(crate) id: TaskId,
    pub(crate) slot: Arc<Slot<T>>,
}

impl<T> Clone for TaskHandle<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            id: self.id,
            slot: Arc::clone(&self.slot),
        }
    }
}

impl<T> fmt::Debug for TaskHandle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskHandle").field("id", &self.id).finish()
    }
}

impl<T> TaskHandle<T> {
    /// Id of the task.
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// Current status; `None` once the task has ended.
    pub fn status(&self) -> Option<TaskStatus> {
        self.inner.status(self.id)
    }

    /// Outcome so far; never blocks.
    pub fn outcome(&self) -> Outcome<T> {
        self.slot.get()
    }

    /// Blocks until the task has ended and returns its outcome. For the CLI and tests; never call it on the
    /// writer thread.
    pub fn wait(&self) -> Outcome<T> {
        self.slot.wait()
    }

    /// Cancels the task: a queued one at once, a running one at its next checkpoint. Returns `false` if the
    /// task is not cancellable, already cancelled or has ended.
    pub fn cancel(&self) -> bool {
        self.inner.cancel(self.id)
    }

    /// Changes the priority; the queue follows at once, a paused task resumes if it is no longer low. Returns
    /// `false` if the task has ended.
    pub fn set_priority(&self, priority: Priority) -> bool {
        self.inner.set_priority(self.id, priority)
    }
}
