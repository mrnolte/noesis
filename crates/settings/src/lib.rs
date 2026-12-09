//! Settings schema, layers and validation.
//!
//! Project settings live in the versioned `.noesis/settings.toml`, user settings in `<config>/noesis/settings.toml`;
//! [`workspace`] stores UI state separately.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

mod diagnostics;
mod document;
mod key;
mod language;
mod load;
mod moved;
mod project;
mod suppressions;
mod windows;
pub mod workspace;
mod write;

pub use diagnostics::{
    DEFAULT_EXCLUDE, DiagnosticSettings, RuleSetting, project_diagnostics, with_project_group,
    with_project_rule,
};
pub use key::FileKey;
pub use language::{LanguageTarget, read_language_targets, with_language_target};
pub use load::{map_read_only_on_demand, set_user_map_read_only_on_demand};
pub use moved::{FollowedEntries, with_file_moved};
pub use project::{
    NewEntitySettings, PROJECT_SETTINGS, RenderingSettings, SettingsError, project_excluded_files,
    project_languages, project_name, project_new_entities, project_rendering, set_project_name,
    with_excluded_project_file,
};
pub use suppressions::{
    SUPPRESSIONS, Suppression, read_suppressions, with_suppression, without_suppression,
};
pub use windows::{UnsavedOnClose, unsaved_on_close};
pub use write::{
    MissingDeclarationsSetting, missing_declarations, read_back, set_user_missing_declarations,
    set_user_read_back, user_settings_file,
};
