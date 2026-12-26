//! The task's view of itself while it runs.

use std::sync::Arc;

use crate::event::Progress;
use crate::handle::{Outcome, Slot};
use crate::manager::Inner;
use crate::task::{TaskError, TaskId};
use crate::words::Words;

/// Passed to [`Task::run`](crate::Task::run): report progress and partial results, and honour cancellation and
/// pauses at checkpoints.
pub struct TaskCtx<T> {
    pub(crate) inner: Arc<Inner>,
    pub(crate) id: TaskId,
    pub(crate) slot: Arc<Slot<T>>,
}

impl<T> TaskCtx<T> {
    /// Id of the running task.
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// Reports the fraction done, clamped to 0.0..=1.0; a value that is not a number makes progress
    /// indeterminate.
    pub fn progress(&self, fraction: f32) {
        let progress = if fraction.is_nan() {
            Progress::Indeterminate
        } else {
            Progress::Determinate(fraction.clamp(0.0, 1.0))
        };
        self.inner.progress(self.id, progress);
    }

    /// Reports that the task cannot tell how far it is.
    pub fn indeterminate(&self) {
        self.inner.progress(self.id, Progress::Indeterminate);
    }

    /// Reports the current step, e.g. "Load bfo-2020.owl".
    pub fn step(&self, step: impl Into<Words>) {
        self.inner.step(self.id, step.into());
    }

    /// Publishes a partial result; readers see it flagged as partial until the task ends.
    pub fn publish_partial(&self, value: T) {
        let slot = &self.slot;
        let replaced = self
            .inner
            .partial(self.id, || slot.set(Outcome::Partial(Arc::new(value))));
        drop(replaced);
    }

    /// Where the task may be cancelled or paused. Returns `Err(TaskError::Cancelled)` once the task is
    /// cancelled; blocks while the task must pause.
    pub fn checkpoint(&self) -> Result<(), TaskError> {
        self.inner.checkpoint(self.id)
    }

    /// Whether the task was cancelled, without pausing.
    pub fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled(self.id)
    }

    /// Records the final outcome and retires the task. `outcome` must be final.
    pub(crate) fn finish(&self, outcome: Outcome<T>) {
        let Some(end) = outcome.end() else {
            return;
        };
        let slot = &self.slot;
        let replaced = self.inner.finish(self.id, end, || slot.set(outcome));
        drop(replaced);
    }
}
