//! Catalogs, import resolution, online cache, file watching and reloading.
//!
//! [`open`] resolves import closures through XML catalogs, project files and a shared web [`Cache`].
//! [`reload`] handles disk changes. Typed [`Problem`]s become diagnostics in `api`.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

mod cache;
mod catalogs;
mod lock;
mod path;
mod problem;
mod project;
mod reload;
mod spelling;
pub mod watch;
mod web;

pub use cache::{Bytes, Cache, CacheEntry, Confirmation, Response};
pub use catalogs::CatalogFile;
pub use path::{
    CATALOG_FILE, FileKind, SKIPPED_FOLDERS, absolute, file_iri, file_kind, file_path, is_catalog,
    is_listed, is_project_path, project_files,
};
pub use problem::{Attempt, LoadFailure, Obtained, Problem, ProblemKind, WebSource};
pub use project::{
    Doing, Import, LoadedDocument, OpenError, Origin, Project, ProjectOptions, Resolution,
    editable, open,
};
pub use reload::{Known, Moved, Previous, Reload, reload};
pub use spelling::{also_concerned, covers};
pub use web::{DEFAULT_MAX_AGE, DEFAULT_TIMEOUT, Web, WebOptions};
