//! Desktop shell of the IDE: Tauri 2 windows, each around an [`api::Core`] of its own.
//! The Tauri commands in [`bridge`] are thin wrappers; `tauri-specta` generates `ui/src/lib/api/bindings.ts` from them
//! and from the events, so the UI is typed against the Rust types.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

pub mod bridge;
pub mod close;
pub mod editors;
pub mod log;
mod newwindow;
pub mod profile;
pub mod screenshot;
pub mod shell;
pub mod splash;
pub mod state;
pub mod stream;
pub mod tools;
#[cfg(target_os = "macos")]
mod trash;
pub mod welcome;
pub mod windows;
pub mod workspace;

use std::time::Instant;

use tauri::Manager;
use tauri_specta::Event as _;

use crate::bridge::{Session, Startup};
use crate::close::Closing;
use crate::profile::{Dirs, Launch, WindowSize};
use crate::shell::{Shell, StartWith};
use crate::state::Kept;
use crate::stream::{CoreEvent, CoreEventKind, Streams};
use crate::windows::{EDITOR_PREFIX, SPLASH, TOOL_PREFIX, WELCOME, Windows};
use crate::workspace::Workspaces;

/// The command line: an optional project folder or file, `--data-view-bench <report.json>` for the data view
/// benchmark, `--screenshot` for the screenshot sequence ([`screenshot`]), and for tests `--profile=<dir>`,
/// `--window-size=<w>x<h>` and `--project=<path>` ([`profile`]). The tests' options carry their value after `=`: the
/// WebDriver of WebView2 (`msedgedriver`) puts `--` before every argument that lacks it, so a value of its own would
/// not arrive.
pub fn startup(args: impl IntoIterator<Item = String>) -> (Startup, Launch) {
    let mut path = None;
    let mut data_view_bench = None;
    let mut screenshot = false;
    let mut launch = Launch::default();
    // A path relative to a folder whose name is not UTF-8 stays relative: a lossy absolute one would name another folder.
    let absolute =
        |arg: String| camino::absolute_utf8(&arg).map_or(arg, camino::Utf8PathBuf::into_string);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--data-view-bench" {
            data_view_bench = args.next();
        } else if arg == "--screenshot" {
            screenshot = true;
        } else if let Some(dir) = arg.strip_prefix("--profile=") {
            launch.profile = Some(absolute(dir.to_owned()).into());
        } else if let Some(size) = arg.strip_prefix("--window-size=") {
            launch.window_size = WindowSize::parse(size);
        } else if let Some(project) = arg.strip_prefix("--project=") {
            path = Some(absolute(project.to_owned()));
        } else if path.is_none() {
            path = Some(absolute(arg));
        }
    }
    (
        Startup {
            path,
            data_view_bench,
            screenshot,
        },
        launch,
    )
}

/// Runs the app until it ends. `args` are the command-line arguments after the program
/// name (see [`startup`]). The start window shows first; then a project window `main` for a project on the
/// command line, else the welcome window.
pub fn run(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let started = Instant::now();
    let (startup, launch) = startup(args);
    // The screenshot sequence starts with the welcome window; that one opens the project.
    let path = startup.path.clone().filter(|_| !startup.screenshot);
    // The screenshot sequence shows its project alone: the projects open at the last exit stay closed.
    let screenshot = startup.screenshot;
    let builder = bridge::builder();
    tauri::Builder::default()
        .manage(Windows::default())
        .manage(Closing::default())
        .manage(Streams::default())
        .manage(startup)
        .invoke_handler(builder.invoke_handler())
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } if window.label() == WELCOME => {
                // Hidden, not closed: it shows again without a new WebView.
                api.prevent_close();
                shell::hide_welcome(window.app_handle());
                shell::exit_if_done(window.app_handle());
            }
            // The start window has nothing to ask: closing it is its „Close“.
            tauri::WindowEvent::CloseRequested { api, .. } if window.label() == SPLASH => {
                api.prevent_close();
                close::exit(window.app_handle());
            }
            // A tool window in its own window has nothing to save: × docks it again.
            tauri::WindowEvent::CloseRequested { .. }
                if window.label().starts_with(TOOL_PREFIX) => {}
            // A project window or an editor window closes once every window that goes with it agreed.
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                close::window(window.app_handle(), window.label());
            }
            // Where the windows are, for the next session.
            tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                workspace::moved(window);
            }
            tauri::WindowEvent::Destroyed => {
                let app = window.app_handle();
                let windows = app.state::<Windows>();
                let label = window.label();
                api::logging::info!("window closed", window = crate::windows::WindowLabel(label));
                // A project window writes its UI state while its editor and tool windows are still there; an editor
                // window closed by the user is not opened again.
                if windows.core(label).is_some() && windows.owner(label) == label {
                    shell::project_window_closed(app, label);
                    workspace::finish(app, label);
                } else if label.starts_with(EDITOR_PREFIX) {
                    let owner = windows.owner(label);
                    app.state::<Workspaces>().editor_closed(&owner, label);
                    workspace::save_soon(app, &owner);
                }
                window
                    .app_handle()
                    .state::<Windows>()
                    .set_unsaved_texts(window.label(), Vec::new());
                // Its source editors end with it; an editor window's are on its project window's core.
                if let Some(core) = windows.core(label) {
                    core.close_sources_of(label);
                }
                if label == WELCOME {
                    app.state::<Shell>().welcome.gone();
                }
                close::gone(window.app_handle(), window.label());
                tools::closed(window.app_handle(), window.label());
                editors::closed(window.app_handle(), window.label());
                end_window(window.app_handle(), window.label());
                if window.label() != SPLASH {
                    shell::exit_if_done(window.app_handle());
                }
            }
            _ => {}
        })
        .setup(move |app| {
            // First, so that everything after it is in the log.
            let dirs = Dirs::of(app.handle(), &launch);
            log::init(dirs.log.as_deref());
            builder.mount_events(app);
            #[cfg(target_os = "macos")]
            api::trash::install(std::sync::Arc::new(trash::MacTrash));
            let data = dirs.data.clone();
            let user_settings = dirs.user_settings();
            app.manage(dirs);
            app.manage(launch.clone());
            app.manage(Session {
                kept: Kept::new(data.clone()),
            });
            app.manage(Workspaces::new(
                data.clone()
                    .and_then(|d| camino::Utf8PathBuf::from_path_buf(d).ok()),
            ));
            app.manage(Shell::new(app.handle(), data, started, user_settings));
            let handle = app.handle();
            let with = if screenshot {
                StartWith::Welcome
            } else {
                StartWith::Projects(path)
            };
            shell::start(handle, with)?;
            shell::watch_start(handle.clone());
            shell::step(handle, api::msg!("app-step-interface"));
            Ok(())
        })
        .run(tauri::generate_context!())
        .map_err(|e| e.to_string())
}

/// Ends the core of the closed window `label`, on a thread of its own: its tasks may take a
/// while to stop, and the UI thread does not wait for them.
pub(crate) fn end_window(handle: &tauri::AppHandle, label: &str) {
    let Some(core) = handle.state::<Windows>().remove(label) else {
        return;
    };
    let ended = std::thread::Builder::new()
        .name(format!("end-{label}"))
        .spawn(move || drop(core));
    if let Err(err) = ended {
        api::logging::warn!(
            "cannot end the core on a thread of its own",
            why = err,
            window = crate::windows::WindowLabel(label)
        );
    }
}

/// Forwards the events of `core` to the window `label` and the shared ones to its tool and editor windows, each as the
/// next event of that window's stream ([`Streams`]), on a thread of its own; a change of the current ontology is
/// written to the UI state of the project soon. The thread holds no core: it ends with the core.
pub(crate) fn forward_events(
    handle: tauri::AppHandle,
    label: &str,
    core: &api::Core,
) -> std::io::Result<()> {
    let events = core.subscribe();
    let label = label.to_owned();
    std::thread::Builder::new()
        .name(format!("ui-events-{label}"))
        .spawn(move || {
            for event in events {
                let event = CoreEventKind::from(event);
                match &event {
                    CoreEventKind::ModelChanged(changed)
                        if changed.current_ontology && changed.documents_removed.is_empty() =>
                    {
                        workspace::save_soon(&handle, &label);
                    }
                    CoreEventKind::ProjectRenamed(renamed) => {
                        // The window's title and the names in the recent projects follow.
                        if let Some(window) = handle.get_webview_window(&label) {
                            bridge::name_window(&window, &renamed.name);
                        }
                        shell::recent_changed(&handle);
                    }
                    _ => {}
                }
                let windows = handle.state::<Windows>();
                let others = if event.shared() {
                    let mut others = windows.tools_of(&label);
                    others.extend(windows.editors_of(&label));
                    others
                } else {
                    Vec::new()
                };
                for target in others.iter().chain(std::iter::once(&label)) {
                    send(&handle, target, event.clone());
                }
            }
        })
        .map(|_| ())
}

/// Sends `event` to the window `label` as the next event of its stream.
fn send(handle: &tauri::AppHandle, label: &str, event: CoreEventKind) {
    let seq = handle.state::<Streams>().next(label);
    api::logging::debug!(
        "core event",
        window = crate::windows::WindowLabel(label),
        seq = seq,
        kind = event.name()
    );
    if let Err(err) = (CoreEvent { seq, event }).emit_to(handle, label) {
        api::logging::warn!(
            "cannot send an event to the window",
            why = crate::bridge::native_reason(&err),
            window = crate::windows::WindowLabel(label),
            seq = seq
        );
    }
}

#[cfg(test)]
pub(crate) fn log_of(work: impl FnOnce()) -> String {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (filter, _) = api::logging::filter(None);
    let subscriber = log::subscriber(dir.path(), filter, false).unwrap_or_else(|e| panic!("{e}"));
    tracing::subscriber::with_default(subscriber, work);
    let file = log::newest(dir.path()).unwrap_or_else(|| panic!("no log file"));
    std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|&a| a.to_owned()).collect()
    }

    #[test]
    fn profile_and_window_size_are_no_project() {
        let (startup, launch) = startup(args(&[
            "--profile=/tmp/p",
            "--window-size=1280x800",
            "--project=/tmp/project",
        ]));
        assert!(
            startup
                .path
                .as_deref()
                .is_some_and(|p| p.ends_with("project")),
            "{:?}",
            startup.path
        );
        assert!(
            launch.profile.as_deref().is_some_and(|p| p.ends_with("p")),
            "{:?}",
            launch.profile
        );
        assert_eq!(
            launch.window_size,
            Some(WindowSize {
                width: 1280.0,
                height: 800.0
            })
        );
    }

    #[test]
    fn without_options_no_profile() {
        let (startup, launch) = startup(args(&["/tmp/project"]));
        assert!(startup.path.is_some());
        assert_eq!(launch, Launch::default());
    }
}
