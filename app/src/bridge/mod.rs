//! The Tauri commands and events of the app: thin wrappers around [`Core`], typed for TypeScript by `tauri-specta`.
//! Commands that use a window's core run through [`blocking`]; shell and small synchronous
//! commands run directly. API and native failures cross the bridge as [`ErrorDto`].

mod edit;
mod files;
mod problems;
mod project;
mod source;
mod tasks;
mod views;

use std::path::{Path, PathBuf};

use api::dto::{
    AppliedDto, AxiomIdDto, DocIdDto, ErrorCode, ErrorDto, RevisionDto, TaskIdDto, TransactionDto,
    UndoStateDto,
};
use api::edit::{FieldEditDto, TextItemDto, ValueTypes};
use api::fileops::{DeleteFilesPreview, NewFileApplied, NewFileDto, NewFilePreview};
use api::files::{
    AddSource, AddedFile, ExternalFiles, FileList, FileMatches, FilePath, FileText, InspectedPaths,
};
use api::refactor::{
    DeletePreview, MovePreview, NewEntityApplied, NewEntityDto, NewEntityPreview, ReparentDto,
};
use api::source::{
    EditorId, EntitySourceView, InputDto, InputResult, OpenedSource, SourceDecorations,
};
use api::view::{
    DocumentView, EntityKindDto, EntityKinds, EntityMatches, EntityPage, EntityPatch, EntityPath,
    EntityScope, ImportPathsView, LinkTarget, NamespaceView, OntologyPatch, ReferenceView,
};
use api::{
    ApiError, CloseOptions, Core, Diagnostic, Diagnostics, EntityView, MergeReport, OntologyView,
    OpenOptions, ProjectInfo, ReloadOptions, SaveReport, SaveRequest,
};
use camino::Utf8PathBuf;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_specta::{Builder, collect_commands, collect_events};

use crate::shell;
use crate::state::Kept;
use crate::windows::{MAIN, WindowOrigin, Windows};
use crate::workspace::Workspaces;

/// How the app was started (command line): the project, and the data view benchmark run if any.
pub struct Startup {
    /// The project folder or file.
    pub path: Option<String>,
    /// `--data-view-bench <report.json>`: run the data view benchmark, write the report there and quit.
    pub data_view_bench: Option<String>,
    /// `--screenshot`: play the screenshot sequence with the project and quit.
    pub screenshot: bool,
}

/// What the app keeps between starts.
pub struct Session {
    /// The kept current ontologies.
    pub kept: Kept,
}

/// How the window was started, for the UI.
#[derive(Clone, Debug, Serialize, Type)]
pub struct StartupInfo {
    /// The project folder or file to open: from the command line, the welcome window or „New Window“.
    pub path: Option<String>,
    /// Whether to run the data view benchmark right away (`--data-view-bench`).
    pub data_view_bench: bool,
    /// How the window came to be (where cancelling returns to).
    pub origin: Option<WindowOrigin>,
}

/// What a measurement reports about the system.
#[derive(Clone, Debug, Serialize, Type)]
pub struct SystemInfo {
    /// The operating system and the processor architecture.
    pub os: String,
    /// The version of the WebView (WebView2, WebKitGTK, WKWebView), if it can be read.
    pub webview: Option<String>,
    /// Under Linux: the session type and the display (`XDG_SESSION_TYPE`, `WAYLAND_DISPLAY`, `DISPLAY`) and
    /// `WEBKIT_DISABLE_COMPOSITING_MODE` if set (a known workaround that changes what is measured).
    pub session: Option<String>,
}

/// The commands and events of the app, for the invoke handler and for the TypeScript bindings. Integers go to
/// TypeScript as `number`.
pub fn builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            startup,
            shell::ready,
            shell::splash_state,
            shell::splash_ready,
            shell::welcome_error,
            shell::app_info,
            shell::user_settings_file,
            shell::reveal_log,
            shell::open_link,
            shell::reveal_in_explorer,
            shell::recent_projects,
            shell::same_places,
            shell::forget_recent,
            shell::ui_settings,
            shell::change_ui_setting,
            shell::choose_project,
            shell::choose_file,
            shell::open_from_welcome,
            shell::close_project_window,
            shell::exit,
            crate::log::log_ui_error,
            crate::tools::open_tool_window,
            crate::tools::close_tool_window,
            crate::tools::tool_startup,
            crate::tools::open_from_tool,
            crate::tools::select_from_tool,
            crate::tools::change_tool,
            crate::tools::set_active_target,
            crate::editors::open_editor_window,
            crate::editors::editor_startup,
            crate::editors::window_at,
            crate::editors::drag_over,
            crate::editors::drop_tab,
            crate::editors::claim_tab_drop,
            crate::editors::answer_tab_drop,
            crate::editors::set_shown_documents,
            crate::editors::document_shown_elsewhere,
            crate::screenshot::screenshot_project,
            crate::screenshot::screenshot_step,
            project::open_project,
            project::close_project,
            project::open_in_new_window,
            project::project_info,
            project::shows_project,
            problems::problem_group_of,
            project::undo_followed,
            project::rename_project,
            project::settings_schema,
            project::settings_pages,
            project::check_setting,
            project::settings_state,
            project::change_settings,
            project::save,
            project::save_all,
            project::keep_mine,
            project::merge_external,
            project::reload_documents,
            project::refresh_import,
            project::focus_lost,
            crate::close::request_close,
            crate::close::answer_close,
            crate::close::answer_settle,
            edit::execute,
            edit::add_declarations,
            edit::accept_read_back,
            edit::discard_declarations,
            edit::undo,
            edit::redo,
            edit::undo_state,
            views::view_entity,
            views::view_ontology,
            views::ontology_language,
            views::set_language_targets,
            views::read_language_target,
            views::language_details,
            views::language_page,
            views::view_entity_patch,
            views::view_ontology_patch,
            views::view_rows,
            views::view_reference,
            views::follow_link,
            views::view_document,
            views::view_namespace,
            views::view_import_paths,
            edit::edit_field,
            edit::copy_to_current,
            edit::preview_new_entity,
            edit::new_entity,
            edit::preview_move,
            edit::move_axioms,
            edit::preview_delete_entities,
            edit::delete_entities,
            edit::declare_entity,
            edit::make_local_copy,
            edit::reparent,
            files::new_file_formats,
            files::preview_new_file,
            files::new_file,
            files::preview_delete_files,
            files::delete_files,
            edit::move_in_text,
            views::value_types,
            source::open_source,
            source::close_source,
            source::source_decorations,
            source::input_text,
            source::view_entity_source,
            problems::check,
            problems::diagnostics_by_id,
            problems::set_open_views,
            problems::retry_check,
            problems::problem_summary,
            problems::suppress_diagnostic,
            problems::suppressions,
            problems::unsuppress,
            problems::problem_page,
            source::source_problem_marks,
            source::source_next_problem,
            problems::view_problems,
            problems::view_problem_group,
            files::file_target,
            files::paths_below,
            problems::diagnostic_rules,
            problems::set_diagnostic_rule,
            problems::set_diagnostic_group,
            problems::preview_quick_fix,
            problems::apply_quick_fix,
            views::entity_kinds,
            views::entity_children,
            views::entity_filter,
            views::entity_path,
            views::axiom_keys,
            views::find_axioms,
            crate::workspace::workspace_state,
            crate::workspace::set_workspace_part,
            crate::workspace::restore_windows,
            files::project_files,
            files::project_file_path,
            files::project_files_filter,
            files::project_external,
            files::inspect_paths,
            files::read_file,
            files::write_file,
            files::add_conflicts,
            files::add_files,
            files::set_unsaved_text,
            project::unsaved_documents,
            tasks::stream_state,
            tasks::cancel_task,
            system_info,
            finish_data_view_bench,
        ])
        .typ::<api::Message>()
        .events(collect_events![
            crate::stream::CoreEvent,
            crate::close::CloseRequestedEvent,
            crate::close::SettleRequestedEvent,
            shell::RecentChangedEvent,
            shell::UiSettingsChangedEvent,
            shell::WelcomeShownEvent,
            shell::SplashEvent,
            crate::tools::ToolOpenEvent,
            crate::tools::ToolSelectEvent,
            crate::tools::ToolChangeEvent,
            crate::tools::ActiveTargetEvent,
            crate::editors::TabDragEvent,
            crate::editors::TabDropEvent,
            crate::workspace::WorkspaceNoticeEvent
        ])
        .dangerously_cast_bigints_to_number()
        .disable_serde_phases()
}

/// Where the bindings live: `ui/src/lib/api/bindings.ts`.
pub fn bindings_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/lib/api/bindings.ts")
}

/// Writes the TypeScript bindings to `path`.
pub fn export_bindings(path: &Path) -> Result<(), String> {
    builder()
        .export(
            specta_typescript::Typescript::default().header(
                "// Generated by `just bindings` from the Rust types (crates/api, app/src/bridge/mod.rs). Do not edit.",
            ),
            path,
        )
        .map_err(|e| e.to_string())
}

/// An error inside the app, in the words of the system or of the code: nothing a user can act on.
pub(crate) fn internal(message: String) -> ErrorDto {
    refused(api::foreign(message))
}

/// What the app itself, not the core, tells the user instead of doing it.
pub(crate) fn refused(message: api::Message) -> ErrorDto {
    let message = Box::new(message);
    ErrorDto {
        diagnostics: Vec::new(),
        code: ErrorCode::Internal,
        message,
        rejection: None,
        field: None,
        unsaved: None,
        path: None,
        declarations: None,
        disk: None,
    }
}

/// Runs `work` on a blocking thread with the core of `window`.
async fn blocking<T: Send + 'static>(
    windows: &State<'_, Windows>,
    window: &WebviewWindow,
    work: impl FnOnce(&Core) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ErrorDto> {
    let core = windows
        .core(window.label())
        .ok_or_else(|| internal(format!("the window {} has no core", window.label())))?;
    match tauri::async_runtime::spawn_blocking(move || work(&core).map_err(ErrorDto::from)).await {
        Ok(result) => result,
        Err(err) => Err(internal(err.to_string())),
    }
}

/// How the window was started: the project for the path field (command line, „New Window“), and whether to run
/// the data view benchmark (main window only).
#[tauri::command]
#[specta::specta]
pub fn startup(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    startup: State<'_, Startup>,
) -> StartupInfo {
    StartupInfo {
        path: windows.startup(window.label()),
        data_view_bench: window.label() == MAIN && startup.data_view_bench.is_some(),
        origin: windows.origin(window.label()),
    }
}

/// The answer of another window to this command, `None` without one until `expires` or if nobody can give it any more.
pub(crate) async fn answer_until<T: Send + 'static>(
    expires: std::time::Instant,
    reply: std::sync::mpsc::Receiver<T>,
) -> Result<Option<T>, ErrorDto> {
    tauri::async_runtime::spawn_blocking(move || {
        reply
            .recv_timeout(expires.saturating_duration_since(std::time::Instant::now()))
            .ok()
    })
    .await
    .map_err(|err| internal(err.to_string()))
}

/// Brings the window `label` to the front.
pub(crate) fn focus(app: &AppHandle, label: &str) {
    if app.state::<Windows>().is_starting(label) {
        return;
    }
    if let Some(window) = app.get_webview_window(label) {
        let shown = window
            .unminimize()
            .and_then(|()| window.show())
            .and_then(|()| window.set_focus());
        if let Err(err) = shown {
            tracing::warn!(%err, label, "cannot bring the window to the front");
        }
    }
}

/// The system for the report of the data view benchmark.
#[tauri::command]
#[specta::specta]
pub fn system_info() -> SystemInfo {
    let session = cfg!(target_os = "linux").then(|| {
        [
            "XDG_SESSION_TYPE",
            "WAYLAND_DISPLAY",
            "DISPLAY",
            "WEBKIT_DISABLE_COMPOSITING_MODE",
        ]
        .iter()
        .filter_map(|name| {
            std::env::var(name)
                .ok()
                .map(|value| format!("{name}={value}"))
        })
        .collect::<Vec<_>>()
        .join(" ")
    });
    SystemInfo {
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        webview: tauri::webview_version().ok(),
        session,
    }
}

/// Ends a run of the data view benchmark started with `--data-view-bench`: writes the report and quits the app.
#[tauri::command]
#[specta::specta]
pub fn finish_data_view_bench(
    app: tauri::AppHandle,
    startup: State<'_, Startup>,
    report: String,
) -> Result<(), ErrorDto> {
    let Some(path) = &startup.data_view_bench else {
        return Ok(());
    };
    std::fs::write(path, report).map_err(|source| api::ApiError::Io {
        path: path.as_str().into(),
        source,
    })?;
    app.exit(0);
    Ok(())
}

/// Titles the project window `window` after its project's display name.
pub(crate) fn name_window(window: &WebviewWindow, name: &str) {
    if let Err(err) = window.set_title(&format!("{name} – Noesis")) {
        tracing::debug!(%err, "cannot name the window");
    }
}
