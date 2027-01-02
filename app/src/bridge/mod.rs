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
    DocumentView, EntityKindDto, EntityKinds, EntityMatches, EntityNames, EntityPage, EntityPatch,
    EntityPath, EntityScope, ImportPathsView, LinkTarget, NamespaceView, OntologyPatch,
    ReferenceView, ValueTypeDto,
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
            crate::tools::set_tool_goal,
            crate::tools::take_tool_goal,
            crate::tools::select_in_project_window,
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
            problems::text_problems,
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
            views::language_axioms_now,
            views::view_entity_patch,
            views::view_ontology_patch,
            views::view_rows,
            views::view_reference,
            views::follow_link,
            views::view_document,
            views::view_namespace,
            views::view_import_paths,
            edit::edit_field,
            edit::change_value_types,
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
            problems::problem_page,
            problems::problem_groups,
            problems::problem_spot,
            source::source_problem_marks,
            source::source_place,
            source::source_next_problem,
            problems::view_problems,
            problems::view_problem_group,
            files::file_target,
            files::paths_below,
            files::entries_with_file,
            problems::rule_catalog,
            problems::set_diagnostic_rule,
            problems::preview_quick_fix,
            problems::apply_quick_fix,
            views::entity_kinds,
            views::entity_children,
            views::entity_filter,
            views::entity_path,
            views::entity_names,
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
            files::markdown_file,
            files::cancel_markdown,
            files::markdown_link,
            files::markdown_image,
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
            crate::tools::ToolGoalEvent,
            crate::tools::SelectInListEvent,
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

/// The native operation may quote an argument or file content. Only name its failure.
pub(crate) fn native_reason(error: &tauri::Error) -> &'static str {
    match error {
        tauri::Error::Runtime(_) => "runtime",
        tauri::Error::Json(_) => "JSON",
        tauri::Error::Io(_) => "I/O",
        tauri::Error::JoinError(_) => "task ended",
        tauri::Error::WindowNotFound => "window gone",
        tauri::Error::WebviewNotFound => "webview gone",
        tauri::Error::WindowLabelAlreadyExists(_) => "window exists",
        tauri::Error::WebviewLabelAlreadyExists(_) => "webview exists",
        _ => "native operation failed",
    }
}

/// An error inside the app, in the words of the system or of the code: nothing a user can act on.
#[track_caller]
pub(crate) fn internal(message: String) -> ErrorDto {
    failed("internal", message)
}

/// A native failure may include the value it was asked to handle. Keep that in the response.
fn native(error: tauri::Error) -> ErrorDto {
    if matches!(&error, tauri::Error::JoinError(join) if join.is_panic()) {
        // The panic hook already reported the worker's failure.
        return reported(api::foreign(error.to_string()));
    }
    api::logging::error!("native operation failed", why = native_reason(&error));
    reported(api::foreign(error.to_string()))
}

pub(crate) fn native_for(command: &'static str) -> impl FnOnce(tauri::Error) -> ErrorDto {
    move |error| api::logging::with_command(command, || native(error))
}

pub(crate) fn dialog_error(error: file_dialog::Error) -> ErrorDto {
    let why = match &error {
        file_dialog::Error::Native(_) => "native file dialog",
        file_dialog::Error::NotMainThread => "file dialog off main thread",
    };
    failed(why, error.to_string())
}

#[track_caller]
fn failed(why: &'static str, message: String) -> ErrorDto {
    let at = std::panic::Location::caller();
    api::logging::error!(
        "bridge failed",
        why = why,
        source = Path::new(at.file()),
        line = at.line()
    );
    reported(api::foreign(message))
}

/// What the app itself, not the core, tells the user instead of doing it.
pub(crate) fn refused(message: api::Message) -> ErrorDto {
    api::logging::warn!("bridge refused", why = message);
    reported(message)
}

fn reported(message: api::Message) -> ErrorDto {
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

/// Scope both the work and the conversion that reports its failure to the worker thread.
fn run_command<T>(
    name: &'static str,
    label: &str,
    work: impl FnOnce() -> Result<T, ApiError>,
) -> Result<T, ErrorDto> {
    let _span = api::logging::span!(
        "bridge",
        name = name,
        window = crate::windows::WindowLabel(label)
    )
    .entered();
    api::logging::with_command(name, || work().map_err(ErrorDto::from))
}

/// Runs `work` on a blocking thread with the core of `window`.
async fn blocking<T: Send + 'static>(
    name: &'static str,
    windows: &State<'_, Windows>,
    window: &WebviewWindow,
    work: impl FnOnce(&Core) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ErrorDto> {
    let label = window.label().to_owned();
    let core = windows.core(&label).ok_or_else(|| {
        api::logging::with_command(name, || internal(format!("the window {label} has no core")))
    })?;
    match tauri::async_runtime::spawn_blocking(move || run_command(name, &label, || work(&core)))
        .await
    {
        Ok(result) => result,
        Err(err) => Err(api::logging::with_command(name, || native(err))),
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
    .map_err(native_for("answer_until"))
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
            api::logging::warn!(
                "cannot bring the window to the front",
                why = crate::bridge::native_reason(&err),
                window = crate::windows::WindowLabel(label)
            );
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
        api::logging::debug!(
            "cannot name the window",
            why = crate::bridge::native_reason(&err)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blocking_command_is_on_its_error_only() {
        let text = crate::log_of(|| {
            let _ = run_command("save", "main", || Err::<(), _>(ApiError::Stopped));
            let _ = ErrorDto::from(ApiError::Stopped);
        });
        let mut errors = text.lines().filter(|line| line.contains("ERROR"));
        assert!(
            errors
                .next()
                .is_some_and(|line| line.contains("command=\"save\"")),
            "{text}"
        );
        assert!(
            errors.next().is_some_and(|line| !line.contains("command=")),
            "{text}"
        );
        assert!(errors.next().is_none(), "{text}");
    }

    #[test]
    fn bridge_errors_and_refusals_are_reported_once_without_foreign_text() {
        let text = crate::log_of(|| {
            let _ = dialog_error(file_dialog::Error::Native("marked dialog error".into()));
            let _ = refused(api::foreign("marked input"));
        });
        assert_eq!(text.matches("ERROR").count(), 1, "{text}");
        assert_eq!(text.matches("WARN").count(), 1, "{text}");
        assert!(text.contains("native file dialog"), "{text}");
        assert!(!text.contains("marked"), "{text}");
    }
}
