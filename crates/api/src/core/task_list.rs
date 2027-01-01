//! The task list and waiting for the source texts.

use super::*;

impl Core {
    /// Waits until every source text of the project is mapped: for tests and measurements that need them all.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn wait_for_sources(&self) -> Result<(), ApiError> {
        self.inner.mapping.wait_all()
    }

    /// Keeps the source texts from being mapped while the hold lives: for tests that need the documents pending.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn hold_source_mapping(&self) -> MappingHold {
        self.inner.mapping.hold()
    }

    /// Lets every source text mapped while the guard lives fail as if it did not parse: for tests of what follows.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn fail_source_mapping(&self) -> MappingFailure {
        self.inner.mapping.fail()
    }

    /// The queued, running and paused tasks.
    pub fn tasks(&self) -> TaskList {
        TaskList {
            revision: self.inner.snapshots.latest().revision().into(),
            tasks: self
                .inner
                .tasks
                .tasks()
                .iter()
                .map(|status| self.inner.task_docs.status(status))
                .collect(),
        }
    }

    /// Cancels the task `id`.
    pub fn cancel_task(&self, id: TaskId) -> Result<(), ApiError> {
        if self.inner.tasks.cancel(id) {
            Ok(())
        } else {
            Err(ApiError::UnknownTask(id.get()))
        }
    }
}
