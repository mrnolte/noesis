//! How the ends of tasks become results of the API.

use std::sync::{Arc, Mutex, PoisonError};

use tasks::{Outcome, TaskHandle};

use crate::ApiError;
use crate::message::msg;

/// The result of an ended task: cancelled and failed tasks are errors. The outcome of `wait()` is final, so a pending
/// or partial one is a failure of the task manager.
pub(crate) fn done<T>(outcome: Outcome<T>) -> Result<Arc<T>, ApiError> {
    match outcome {
        Outcome::Done(value) => Ok(value),
        Outcome::Cancelled => Err(ApiError::Cancelled),
        Outcome::Failed(words) if words.origin::<tasks::Panicked>().is_some() => {
            Err(ApiError::Panicked((&words).into()))
        }
        Outcome::Failed(words) => Err(ApiError::TaskFailed((&words).into())),
        Outcome::Pending | Outcome::Partial(_) => {
            Err(ApiError::TaskFailed(msg!("error-task-not-ended")))
        }
    }
}

/// Waits for the task of `handle` and takes what its work gave from `slot`, its error too; a task that ended before
/// its work ran (cancelled, stopped) gives the error of its end.
pub(crate) fn settled<T>(
    handle: &TaskHandle<()>,
    slot: &Mutex<Option<Result<T, ApiError>>>,
) -> Result<T, ApiError> {
    let outcome = handle.wait();
    match slot.lock().unwrap_or_else(PoisonError::into_inner).take() {
        Some(result) => result,
        None => done(outcome).and_then(|_| Err(ApiError::TaskFailed(msg!("error-task-no-result")))),
    }
}

/// Waits for `handle` and takes its result out of the slot it was handed over in; a second take is an error.
pub(crate) fn taken<T>(handle: &TaskHandle<Mutex<Option<T>>>) -> Result<T, ApiError> {
    done(handle.wait())?
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .ok_or_else(|| ApiError::TaskFailed(msg!("error-task-result-taken")))
}

#[cfg(test)]
mod tests {
    use tasks::{Task, TaskCtx, TaskError, TaskKind, TaskManager};

    use super::*;

    #[test]
    fn cancelled_and_failed_outcomes_map_to_api_errors() {
        assert_eq!(*done(Outcome::Done(Arc::new(3))).unwrap(), 3);
        assert!(matches!(
            done::<()>(Outcome::Cancelled),
            Err(ApiError::Cancelled)
        ));
        assert!(matches!(
            done::<()>(Outcome::Failed("broken".into())),
            Err(ApiError::TaskFailed(message)) if message.english() == "broken"
        ));
        assert!(matches!(
            done::<()>(Outcome::Pending),
            Err(ApiError::TaskFailed(_))
        ));
        assert!(matches!(
            done(Outcome::Partial(Arc::new(1))),
            Err(ApiError::TaskFailed(_))
        ));
    }

    struct Handing;

    impl Task for Handing {
        type Output = Mutex<Option<u32>>;

        fn title(&self) -> tasks::Words {
            "Hand over".into()
        }

        fn kind(&self) -> TaskKind {
            TaskKind::Load
        }

        fn run(self: Box<Self>, _: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
            Ok(Mutex::new(Some(7)))
        }
    }

    #[test]
    fn taken_result_is_taken_once() {
        let manager = TaskManager::new().unwrap();
        let handle = manager.submit(Handing);
        assert_eq!(taken(&handle).unwrap(), 7);
        assert!(matches!(taken(&handle), Err(ApiError::TaskFailed(_))));
    }
}
