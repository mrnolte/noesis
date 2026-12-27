//! Task manager for background work: priorities, progress reporting and cancellation.
//!
//! [`TaskManager`] schedules tasks by priority on separate compute and I/O pools. Submission never blocks.
//! Cancellation and pausing are cooperative at [`TaskCtx::checkpoint`].
//!
//! Tasks return plans for model changes; their submitters pass those plans to the writer as transactions.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

mod clock;
mod context;
mod event;
mod group;
mod handle;
mod manager;
pub mod pause;
mod task;
mod words;

pub use clock::{Clock, ManualClock, SystemClock};
pub use context::TaskCtx;
pub use event::{Children, Progress, TaskEnd, TaskEvent, TaskState, TaskStatus};
pub use group::TaskGroup;
pub use handle::{Outcome, TaskHandle};
pub use manager::{Config, DEFAULT_IDLE, DEFAULT_IO_THREADS, PROGRESS_INTERVAL, TaskManager};
pub use task::{Pool, Priority, Task, TaskError, TaskId, TaskKind};
pub use words::{Panicked, Words};
