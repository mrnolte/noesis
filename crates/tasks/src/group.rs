//! A group of tasks that its caller leads: e.g. opening a project, with one child per file.

use std::fmt;
use std::sync::Arc;

use crate::event::TaskStatus;
use crate::handle::TaskHandle;
use crate::manager::{Closing, Inner};
use crate::task::{Priority, Task, TaskError, TaskId};
use crate::words::Words;

/// A group started with [`TaskManager::group`](crate::TaskManager::group). It has no thread of its own: the caller
/// reports its step and honours cancellation at [`checkpoint`](Self::checkpoint), and ends it with
/// [`finish`](Self::finish) or [`fail`](Self::fail). Dropping it unfinished, e.g. on an early return, ends it as
/// failed, or as cancelled if it was. A closed group ends with its last child.
pub struct TaskGroup {
    inner: Arc<Inner>,
    id: TaskId,
    open: bool,
}

impl fmt::Debug for TaskGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskGroup").field("id", &self.id).finish()
    }
}

impl TaskGroup {
    pub(crate) fn new(inner: Arc<Inner>, id: TaskId) -> TaskGroup {
        TaskGroup {
            inner,
            id,
            open: true,
        }
    }

    /// Id of the group.
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// Queues `task` as a child of the group; `weight` is its share of the group's progress, e.g. the size of the
    /// file it loads. The child takes the group's priority; in a cancelled group it is cancelled at once.
    pub fn submit<T: Task>(&self, task: T, weight: u64) -> TaskHandle<T::Output> {
        Inner::submit(&self.inner, task, Some((self.id, weight)), |_| {})
    }

    /// Like [`submit`](Self::submit), but calls `before` with the child's id before it can run or end.
    pub fn submit_with<T: Task>(
        &self,
        task: T,
        weight: u64,
        before: impl FnOnce(TaskId),
    ) -> TaskHandle<T::Output> {
        Inner::submit(&self.inner, task, Some((self.id, weight)), before)
    }

    /// Current status; `None` once the group has ended.
    pub fn status(&self) -> Option<TaskStatus> {
        self.inner.status(self.id)
    }

    /// Reports the caller's step, e.g. "Resolve imports"; the running children take precedence.
    pub fn step(&self, step: impl Into<Words>) {
        self.inner.step(self.id, step.into());
    }

    /// Where the caller may be cancelled: `Err(TaskError::Cancelled)` once the group is cancelled.
    pub fn checkpoint(&self) -> Result<(), TaskError> {
        self.inner.checkpoint(self.id)
    }

    /// Whether the group was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled(self.id)
    }

    /// Cancels the group and its children, like [`TaskHandle::cancel`].
    pub fn cancel(&self) -> bool {
        self.inner.cancel(self.id)
    }

    /// Changes the priority of the group and of its children.
    pub fn set_priority(&self, priority: Priority) -> bool {
        self.inner.set_priority(self.id, priority)
    }

    /// No more children: the group ends once its last child has ended, as done, or as cancelled if it was
    /// cancelled by then.
    pub fn finish(mut self) {
        self.close(Closing::Finished);
    }

    /// Like [`finish`](Self::finish), but the group ends as failed with `message`, cancelled or not.
    pub fn fail(mut self, message: impl Into<Words>) {
        self.close(Closing::Failed(message.into()));
    }

    fn close(&mut self, closing: Closing) {
        if std::mem::take(&mut self.open) {
            self.inner.close_group(self.id, closing);
        }
    }
}

impl Drop for TaskGroup {
    fn drop(&mut self) {
        self.close(Closing::Abandoned);
    }
}
