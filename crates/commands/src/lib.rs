//! Writer side of the model: commands, transactions, undo/redo and refactorings.
//!
//! [`Writer`] owns the [`model::Workspace`]. [`Transaction`]s of [`Command`]s apply atomically or return a
//! structured [`Rejection`]; successful changes return an inverse for undo.
//! [`ExternalChange`] handles disk changes, [`Snapshots`] serves readers, and [`save`] writes files.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

mod apply;
mod command;
mod external;
mod history;
mod input;
mod label;
pub mod merge;
mod rejection;
pub mod save;
mod transaction;
mod undo;
mod writer;

pub use apply::static_violations;
pub use command::Command;
pub use external::{
    AddedDocument, ExternalApplied, ExternalChange, ExternalRejection, MovedDocument, Reloaded,
    Unsaved,
};
pub use history::HISTORY;
pub use input::{InputError, PlannedInput, plan_input, plan_input_planned};
pub use label::Label;
pub use rejection::{Accept, ConflictCause, ReadBack, Rejection, Touch, Violation, ViolationKind};
pub use transaction::{Applied, ChangeSet, Transaction};
pub use undo::{COALESCE_PAUSE, Coalesce, DEFAULT_UNDO_DEPTH, Side, UndoState};
pub use writer::{ImportClosure, Snapshots, Writer};
