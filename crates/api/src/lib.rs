//! Public, versioned core API used by the app, the CLI and plugins.
//!
//! The CLI uses [`Project`] to load, check, format and inspect ontologies, and [`diff()`] to compare files.
//!
//! The app uses [`Core`]: a dedicated writer thread, transactions and undo over a channel, snapshot-based
//! views and [`Event`]s. TypeScript bindings are generated from [`dto`] types.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

mod app_settings;
mod core;
mod diagnostic;
mod diff;
pub mod dto;
pub mod edit;
mod error;
mod event;
pub mod fileops;
pub mod files;
mod format;
mod imports;
mod keys;
pub mod language;
pub mod language_details;
pub mod literal;
mod mapping;
mod markdown;
pub mod message;
mod names;
mod new_entity;
pub mod paths;
mod project;
pub mod refactor;
pub mod reference;
mod refusal;
mod reload;
mod save;
mod settings_checks;
mod settings_dto;
mod settings_pages;
pub mod source;
mod stats;
mod task;
mod task_docs;
pub mod trash;
mod user_settings;
pub mod view;
mod violation;

/// Where the UI state of a project lives and how it is read and written: for the app, which has no other way
/// to `settings`.
pub mod workspace {
    pub use settings::SettingsError;
    pub use settings::workspace::{
        WORKSPACE_FILE, read_workspace, set_aside, workspace_path, write_workspace,
    };
}

/// The log of the programs: which lines it takes, how they look, and the sentences of their own.
pub use logging;

pub use app_settings::{
    ExternalDrop, LanguageChoice, RowOrder, Theme, UiSettingChange, UiSettingsDto, WideTables,
    unsaved_on_close,
};
pub use core::{
    AskedServers, Core, CoreOptions, CurrentOntology, Diagnostics, ProjectInfo, TaskList,
};
pub use diagnostic::settings::{RuleDto, RuleExampleDto, RuleGroupDto, rule_catalog};
pub use diagnostic::view::{
    ListedGroup, ListedGroupKey, ProblemFilter, ProblemFilterPart, ProblemGroup, ProblemGroupKey,
    ProblemGroups, ProblemMark, ProblemOrder, ProblemPage, ProblemPlace, ProblemSource,
    ProblemSpot, ProblemSummary, SeverityCounts, SourcePlace, StripeMark, TextProblem,
    TextProblems, ViewProblem, ViewProblemGroup, ViewProblems,
};
pub use diagnostic::{
    Anchor, ChangeRow, Diagnostic, InputKind, Location, QuickFix, QuickFixKind, QuickFixPreview,
    Severity, SuppressScope, SuppressionDto, position, rules,
};
pub use diff::{ChangedComponent, DiffReport, DiffVerdict, UnreadRegion, diff};
pub use error::{ApiError, Refused};
pub use event::{
    AxiomChanges, DiagnosticsChanged, EntityIndexReady, EntriesFollowed, Event, ExternallyChanged,
    FilesChanged, ImportsAsked, LanguageChanged, ModelChanged, MovedFile, NamesChanged,
    OrderChanged, PrefixRef, ProjectRenamed, ProvisionalColors, SettingsChanged,
};
pub use format::{FormatOutcome, FormatRequest};
#[cfg(any(test, feature = "test-hooks"))]
pub use mapping::{MappingFailure, MappingHold};
pub use message::{Arg, Language, Message, Segment, foreign};
pub use model::{AxiomId, DocId, Format, MissingDeclarations, ReadBack};
pub use names::{default_project_name, project_display_name};
pub use project::{CloseOptions, DocumentInfo, DocumentRecord, OpenOptions, Origin, Project};
pub use refusal::system_error;
pub use reload::{ReloadOptions, ReloadReport};
/// The absolute, normalized form of a path, as the core names project folders.
pub use resolver::absolute as absolute_path;
#[cfg(any(test, feature = "test-hooks"))]
pub use save::SaveHold;
pub use save::{
    AutoSave, BothValues, DiskChange, FileVersionDto, MergeLoss, MergeReport, MergedDocument,
    SaveErrorCode, SaveErrorDto, SaveReport, SaveRequest,
};
pub use settings::{Layer, USER_SETTINGS, UnsavedOnClose, options, user_settings_file};
pub use settings_dto::{
    NameLangDto, NameSourceDto, SettingAtDto, SettingChangeDto, SettingCheckDto, SettingChoiceDto,
    SettingEntryDto, SettingFaultDto, SettingLayer, SettingProblemDto, SettingSpecDto,
    SettingStateDto, SettingValueDto, SettingWarningDto, SettingsFileDto, SettingsStateDto,
    check_setting, settings_schema,
};
pub use settings_pages::{SettingsPageDto, SettingsSectionDto, settings_pages};
pub use stats::{Counts, DocumentStats, Stats};
pub use user_settings::UserSettings;
pub use view::{EntityView, LinkTarget, OntologyView};
