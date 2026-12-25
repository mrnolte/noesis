//! Settings: every option once in a schema ([`SCHEMA`], [`options`]), read in layers (default, user, project,
//! project local, document) into unchangeable [`Settings`], whose problems say where a file does not fit; changed
//! through one document core that keeps comments and the form of the file.
//!
//! Project settings live in the versioned `.noesis/settings.toml` and `.noesis/settings.local.toml`, user settings in
//! `<config>/noesis/settings.toml`; [`workspace`] stores UI state separately.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

mod change;
mod diagnostics;
mod document;
mod entries;
mod key;
mod language;
mod layers;
mod moved;
pub mod options;
mod project;
mod schema;
mod suppressions;
mod value;
pub mod workspace;
mod wrong;

pub use change::{Change, USER_SETTINGS, plan, plan_values, user_settings_file, write_planned};
pub use diagnostics::{
    DiagnosticSettings, RuleSetting, SEVERITIES, entries_with_file, names_files, with_project_rule,
};
pub use document::Planned;
pub use key::FileKey;
pub use language::{LanguageTarget, with_language_target, with_language_target_changed};
pub use layers::{At, Check, Checks, LayerFile, Problem, ProblemKind, ProjectLayers, Settings};
pub use moved::{FollowedEntries, with_file_moved};
pub use options::{
    Collision, ExternalDrop, IriDisplay, LabelCase, MissingDeclarations, NameCase,
    ReadsDifferently, SCHEMA, Separator, Theme, UnsavedOnClose, WideTables,
};
pub use project::{LOCAL_SETTINGS, PROJECT_SETTINGS, SettingsError, with_excluded_project_file};
pub use schema::{Applies, Kind, Layer, Levels, Setting, Spec};
pub use suppressions::{
    SUPPRESSIONS, Suppression, read_suppressions, with_suppression, without_suppressions,
};
pub use value::{Choice, SettingValue, TargetEntry, TargetSides, Value};
pub use wrong::{Form, Unfit, Wrong};
