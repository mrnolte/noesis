//! Which documents a task works on: a view whose documents a task names shows
//! its progress. The task manager knows nothing of documents; whoever submits a task names them here.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use model::DocId;
use tasks::{TaskEvent, TaskId, TaskStatus};

use crate::dto::{TaskEventDto, TaskStatusDto};

/// Task-to-document associations, removed when the task's finished event is forwarded.
#[derive(Default)]
pub(crate) struct TaskDocs {
    docs: Mutex<HashMap<TaskId, Vec<DocId>>>,
}

impl TaskDocs {
    fn lock(&self) -> MutexGuard<'_, HashMap<TaskId, Vec<DocId>>> {
        self.docs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Task `id` works on `docs`. Events sent before carry no documents; the next one does.
    pub(crate) fn set(&self, id: TaskId, docs: Vec<DocId>) {
        self.lock().insert(id, docs);
    }

    /// Whether no task has documents.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// The transfer object of `status`, with its documents.
    pub(crate) fn status(&self, status: &TaskStatus) -> TaskStatusDto {
        let mut dto = TaskStatusDto::from(status);
        if let Some(docs) = self.lock().get(&status.id) {
            dto.docs = docs.iter().map(|&doc| doc.into()).collect();
        }
        dto
    }

    /// The transfer object of `event`, with the documents of its task; a finished task's are forgotten.
    pub(crate) fn event(&self, event: &TaskEvent) -> TaskEventDto {
        match event {
            TaskEvent::Queued(status) => TaskEventDto::Queued {
                status: self.status(status),
            },
            TaskEvent::Changed(status) => TaskEventDto::Changed {
                status: self.status(status),
            },
            TaskEvent::Finished { id, .. } => {
                self.lock().remove(id);
                event.into()
            }
            TaskEvent::Partial(_) => event.into(),
        }
    }
}
