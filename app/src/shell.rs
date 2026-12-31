//! The windows of the shell: the start window, the welcome window and the project
//! windows, the native open dialog, the recent projects and the user's settings the windows follow.
//!
//! Rules for the windows: the welcome window has no core and opens projects in new project windows; it
//! is hidden, not closed, while project windows are open. A project window that ends without its project closes;
//! the welcome window shows again after a cancelled or failed opening and after „Close Project“ in the last
//! project window. The app ends when no project window is left and the welcome window neither shows nor is on its way.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use api::dto::ErrorDto;
use camino::{Utf8Path, Utf8PathBuf};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_specta::Event;

use crate::bridge::{internal, refused};
use crate::newwindow;
use crate::splash::{Splash, TIMEOUT};
use crate::state::{RecentProject, UserState};
use crate::welcome::{Showing, Welcome};
use crate::windows::{MAIN, SPLASH, TOOL_PREFIX, WELCOME, WindowOrigin, Windows};

/// The state of the shell, shared by all windows.
pub struct Shell {
    /// The user-wide state: recent projects, the folder chosen last, the projects open at exit.
    pub user: Arc<UserState>,
    /// The user's settings, one handle for every core and window.
    pub settings: api::UserSettings,
    /// The servers of web imports asked since the app started, one list for every core.
    asked_servers: api::AskedServers,
    /// Tells the windows when what they follow of the user's settings changed, here or on disk.
    _ui: std::sync::Arc<dyn Fn() + Send + Sync>,
    /// Whether the start window may close.
    pub splash: Splash,
    /// The step the start is at, for the start window.
    step: Mutex<api::Message>,
    /// Whether the welcome window is to show.
    pub(crate) welcome: Welcome,
}

impl Shell {
    /// The shell of an app started at `started`, keeping its user-wide state in `folder`, with the user's settings
    /// `settings`; `app` hears when what its windows follow of them changes.
    pub fn new(
        app: &AppHandle,
        folder: Option<PathBuf>,
        started: Instant,
        settings: api::UserSettings,
    ) -> Shell {
        let user = UserState::new(folder);
        crate::state::move_preferences(&user, &settings);
        let told = Told(Mutex::new(settings.ui()));
        let ui = {
            let app = app.clone();
            let watched = settings.clone();
            settings.on_change(move || {
                told.tell(
                    || watched.ui(),
                    |ui| {
                        if let Err(err) = UiSettingsChangedEvent(ui).emit(&app) {
                            api::logging::warn!(
                                "cannot tell the windows about the user's settings",
                                why = crate::bridge::native_reason(&err)
                            );
                        }
                    },
                );
            })
        };
        Shell {
            asked_servers: api::AskedServers::default(),
            user: Arc::new(user),
            settings,
            _ui: ui,
            splash: Splash::new(started),
            step: Mutex::new(api::msg!("app-step-core")),
            welcome: Welcome::default(),
        }
    }
}

/// The recent projects changed (any window opened or forgot one); every window gets the new list.
#[derive(Clone, Debug, Serialize, Type, Event)]
#[serde(transparent)]
pub struct RecentChangedEvent(pub Vec<RecentProject>);

/// What the windows follow of the user's settings changed; every window gets it anew.
#[derive(Clone, Debug, Serialize, Type, Event)]
#[serde(transparent)]
pub struct UiSettingsChangedEvent(pub api::UiSettingsDto);

/// What the windows were told of the user's settings last.
struct Told(Mutex<api::UiSettingsDto>);

impl Told {
    /// Sends what `read` gives through `send` if it differs from what was told last; a change of other settings tells
    /// nothing. Reading and sending happen under one lock, so that changes heard at the same time reach the windows in
    /// the order they were read and the last one sent is the newest.
    fn tell(
        &self,
        read: impl FnOnce() -> api::UiSettingsDto,
        send: impl FnOnce(api::UiSettingsDto),
    ) {
        let mut told = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = read();
        if *told != now {
            *told = now.clone();
            send(now);
        }
    }
}

/// The welcome window shows again; it asks `welcome_error` why.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct WelcomeShownEvent;

/// What the start window shows.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct SplashEvent {
    /// The step the start is at.
    pub step: api::Message,
    /// Whether the start gave up: no window was ready after 10 s.
    pub failed: bool,
}

/// When the welcome window shows after a project window closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
pub enum WelcomeAfter {
    /// Always: „Close Project“, or the opening was cancelled or failed.
    Always,
    /// Never: cancelled in a window opened with „New Window“.
    Never,
}

/// How long the list of recent projects waits for their drives; what a drive says later follows as a change.
const LOOK_UP_WAIT: Duration = Duration::from_millis(300);

/// The words of an open dialog, in the language of the window that asks for it.
#[derive(Clone, Debug, Deserialize, Type)]
pub struct OpenDialogWords {
    /// Its title.
    pub title: String,
    /// The name of the filter for ontology files.
    pub ontologies: String,
    /// The name of the filter that shows every file.
    pub all_files: String,
    /// The button that takes what is selected.
    pub open: String,
    /// The button that closes the dialog.
    pub cancel: String,
    /// The button that takes the folder the dialog shows.
    pub select_folder: String,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// A core of a project window, made only by [`new_core`]: so that no window gets a core without the app's
/// configuration.
pub(crate) struct AppCore(api::Core);

impl AppCore {
    /// The core, for the window that it belongs to.
    pub(crate) fn core(&self) -> &api::Core {
        &self.0
    }

    /// A core without the app's configuration, for tests of the window list.
    #[cfg(test)]
    pub(crate) fn unconfigured() -> AppCore {
        AppCore(api::Core::new().unwrap_or_else(|e| panic!("{e}")))
    }
}

/// A core as the app runs it: what steps on files remove goes to the system's trash, and the user settings are those
/// of the profile.
pub(crate) fn new_core(app: &AppHandle) -> Result<AppCore, api::ApiError> {
    api::Core::with(api::CoreOptions {
        trash: api::trash::default_trash(),
        user_settings: app
            .try_state::<Shell>()
            .map(|shell| shell.settings.clone())
            .unwrap_or_default(),
        asked_servers: app
            .try_state::<Shell>()
            .map(|shell| shell.asked_servers.clone())
            .unwrap_or_default(),
    })
    .map(AppCore)
}

/// Opens the project in `path` in a new window; if a window shows or opens it already, that one comes to the front.
/// Returns the label of the window.
pub(crate) async fn open_window(
    app: &AppHandle,
    path: String,
    origin: WindowOrigin,
) -> Result<String, ErrorDto> {
    let windows = app.state::<Windows>();
    let elsewhere = |other: String| {
        crate::bridge::focus(app, &other);
        Ok(other)
    };
    // Asked first, as a core is not made for nothing.
    if let Some(other) = windows.showing(&crate::windows::target_of(&path), "") {
        return elsewhere(other);
    }
    let core = new_core(app).map_err(ErrorDto::from)?;
    let label = windows.next_label();
    if let Err(other) = windows.insert(&label, core, Some(path), origin) {
        return elsewhere(other);
    }
    build_project_window(app, &label).await?;
    Ok(label)
}

/// Opens the first project window, for the project in `path` of the command line.
async fn open_main(app: &AppHandle, path: String) -> Result<bool, ErrorDto> {
    let core = new_core(app).map_err(ErrorDto::from)?;
    app.state::<Windows>()
        .insert(MAIN, core, Some(path), WindowOrigin::CommandLine)
        .map_err(|other| internal(format!("{other} shows the project")))?;
    build_project_window(app, MAIN).await.map(|()| true)
}

/// Builds the project window `label`, which opens the project it was added for when its page is up: where the
/// project's window was last time, moved onto a monitor that is there. Without it, the window is forgotten.
async fn build_project_window(app: &AppHandle, label: &str) -> Result<(), ErrorDto> {
    let windows = app.state::<Windows>();
    let core = windows
        .core(label)
        .ok_or_else(|| internal(format!("the window {label} has no core")))?;
    let built = match crate::forward_events(app.clone(), label, &core) {
        Ok(()) => build_window_of(app, label, windows.startup(label)).await,
        Err(err) => Err(internal(err.to_string())),
    };
    if built.is_err() {
        crate::end_window(app, label);
    }
    built
}

async fn build_window_of(
    app: &AppHandle,
    label: &str,
    path: Option<String>,
) -> Result<(), ErrorDto> {
    let size = crate::profile::project_window_size(
        app,
        crate::profile::WindowSize {
            width: 1280.0,
            height: 800.0,
        },
    );
    let mut builder =
        newwindow::titled(app, label, "index.html").inner_size(size.width, size.height);
    // A fixed size for tests (`--window-size`) wins over the saved place.
    let fixed = app
        .try_state::<crate::profile::Launch>()
        .is_some_and(|launch| launch.window_size.is_some());
    let saved = path.as_deref().filter(|_| !fixed).and_then(|path| {
        app.state::<crate::workspace::Workspaces>()
            .peek(&crate::windows::target_of(path))
    });
    builder = crate::workspace::place(
        app,
        builder,
        saved.and_then(|s| s.main.geometry),
        crate::profile::WindowSize {
            width: 640.0,
            height: 400.0,
        },
    );
    newwindow::make(builder)
        .await
        .map(drop)
        .map_err(crate::bridge::native_for("build_window_of"))
}

/// Makes the start window: small, without decorations, centered, not in the task bar. Hidden until its page has
/// drawn its content (`splash_ready`), so it never shows empty.
async fn make_splash(app: &AppHandle) -> tauri::Result<()> {
    let window = newwindow::hidden(app, SPLASH, "splash.html")
        .inner_size(480.0, 300.0)
        .resizable(false)
        .decorations(false)
        .skip_taskbar(true)
        .center();
    newwindow::make(window).await.map(drop)
}

/// Shows the start window, unless the first window was ready before.
fn show_splash(app: &AppHandle) {
    if !app.state::<Shell>().splash.may_show() {
        return;
    }
    if let Some(splash) = app.get_webview_window(SPLASH)
        && let Err(err) = splash.show()
    {
        api::logging::debug!(
            "the start window is gone",
            why = crate::bridge::native_reason(&err)
        );
    }
}

/// The page of the start window has drawn its content: the window shows, unless the first window was ready before.
#[tauri::command]
#[specta::specta]
pub fn splash_ready(app: AppHandle) {
    show_splash(&app);
}

/// Shows the welcome window, making it if there is none yet (it then shows when its page is ready). From here on the
/// app goes on for it; an error leaves it as it was, without one.
async fn show_welcome(app: &AppHandle, error: Option<api::Message>) -> Result<(), ErrorDto> {
    let shell = app.state::<Shell>();
    match shell.welcome.show(error) {
        Showing::Coming => Ok(()),
        Showing::Show => {
            if let Some(window) = app.get_webview_window(WELCOME) {
                let shown = window
                    .show()
                    .and_then(|()| window.unminimize())
                    .and_then(|()| window.set_focus());
                if let Err(err) = shown {
                    api::logging::warn!(
                        "cannot show the welcome window",
                        why = crate::bridge::native_reason(&err)
                    );
                }
            }
            if let Err(err) = WelcomeShownEvent.emit_to(app, WELCOME) {
                api::logging::warn!(
                    "cannot tell the welcome window",
                    why = crate::bridge::native_reason(&err)
                );
            }
            Ok(())
        }
        Showing::Make => {
            let window = newwindow::titled(app, WELCOME, "welcome.html")
                .inner_size(800.0, 560.0)
                .min_inner_size(640.0, 420.0)
                .center();
            if let Err(err) = newwindow::make(window).await {
                shell.welcome.gone();
                // The project window it was to replace may have closed meanwhile. While the start window waits, that one
                // shows the error.
                if !shell.splash.may_show() {
                    exit_if_done(app);
                }
                return Err(crate::bridge::native_for("show_welcome")(err));
            }
            watch_welcome(app.clone());
            Ok(())
        }
    }
}

/// Shows the welcome window after [`TIMEOUT`] also if its page never got ready: the app goes on for it, and without it
/// the user would have no window to close. While the start window waits, that one shows the error.
fn watch_welcome(app: AppHandle) {
    let watched = std::thread::Builder::new()
        .name("welcome".to_owned())
        .spawn(move || {
            std::thread::sleep(TIMEOUT);
            let shell = app.state::<Shell>();
            if !shell.welcome.late() || shell.splash.may_show() {
                return;
            }
            api::logging::error!("the welcome window was not ready", after = TIMEOUT);
            if let Some(window) = app.get_webview_window(WELCOME)
                && let Err(err) = window.show()
            {
                api::logging::warn!(
                    "cannot show the welcome window",
                    why = crate::bridge::native_reason(&err)
                );
            }
        });
    if let Err(err) = watched {
        api::logging::warn!("cannot watch the welcome window", why = err);
    }
}

/// Hides the welcome window if the window `label`, whose page is ready, takes its place ([`Welcome::replaced`]).
fn replace_welcome(app: &AppHandle, label: &str) {
    let project = app.state::<Windows>().is_project_window(label);
    if app.state::<Shell>().welcome.replaced(project) {
        hide_window(app);
    }
}

/// Hides the welcome window: the user closed it, or the app ends. The app does not go on for it.
pub(crate) fn hide_welcome(app: &AppHandle) {
    app.state::<Shell>().welcome.hide();
    hide_window(app);
}

fn hide_window(app: &AppHandle) {
    if let Some(welcome) = app.get_webview_window(WELCOME)
        && let Err(err) = welcome.hide()
    {
        api::logging::warn!(
            "cannot hide the welcome window",
            why = crate::bridge::native_reason(&err)
        );
    }
}

/// Sets the step the start is at and tells the start window.
pub(crate) fn step(app: &AppHandle, step: api::Message) {
    let shell = app.state::<Shell>();
    *shell.step.lock().unwrap_or_else(PoisonError::into_inner) = step;
    if let Err(err) = splash_event(&shell).emit_to(app, SPLASH) {
        api::logging::debug!(
            "the start window is gone",
            why = crate::bridge::native_reason(&err)
        );
    }
}

/// Waits [`TIMEOUT`] on a thread of its own; if no window was ready by then, the start window shows its error.
pub(crate) fn watch_start(app: AppHandle) {
    let watched = std::thread::Builder::new()
        .name("splash".to_owned())
        .spawn(move || {
            std::thread::sleep(TIMEOUT);
            let shell = app.state::<Shell>();
            if !shell.splash.give_up(Instant::now()) {
                return;
            }
            let event = splash_event(&shell);
            api::logging::error!("no window was ready", after = TIMEOUT, step = event.step);
            if let Err(err) = event.emit_to(&app, SPLASH) {
                api::logging::warn!(
                    "cannot tell the start window",
                    why = crate::bridge::native_reason(&err)
                );
            }
            // Its page may never have drawn: the error shows all the same.
            show_splash(&app);
        });
    if let Err(err) = watched {
        api::logging::warn!("cannot watch the start", why = err);
    }
}

/// Keeps the projects of the project windows but `except` as the ones to open at the next start: after a project opened
/// or closed in a window and when a window closes, but not once the app ends ([`exiting`]).
pub(crate) fn record_open(app: &AppHandle, except: &str) {
    app.state::<Shell>()
        .user
        .set_open(|| app.state::<Windows>().projects(except));
}

/// The project window `label` is gone: unless the app ends with it („Exit“, or the last window without the
/// welcome window), its project is no longer one to open at the next start. One it was still opening counts as well.
pub(crate) fn project_window_closed(app: &AppHandle, label: &str) {
    let goes_on = app.state::<Windows>().len() > 1 || app.state::<Shell>().welcome.wanted();
    record_open(app, if goes_on { label } else { "" });
}

/// What the app starts with, after the start window.
pub(crate) enum StartWith {
    /// The project of the command line, else the projects open when the app ended last, each in a window of its own,
    /// else the welcome window.
    Projects(Option<String>),
    /// The welcome window.
    Welcome,
}

/// Opens the start window, then `with`. On a thread of its own: asking for the projects may wait for a drive, and the
/// start window draws meanwhile.
pub(crate) fn start(app: &AppHandle, with: StartWith) -> std::io::Result<()> {
    let app = app.clone();
    newwindow::on_own_thread("start", async move {
        if let Err(err) = make_splash(&app).await {
            api::logging::warn!(
                "cannot open the start window",
                why = crate::bridge::native_reason(&err)
            );
        }
        let opened = match with {
            StartWith::Projects(Some(path)) => open_main(&app, path).await,
            StartWith::Projects(None) => reopen(&app).await,
            StartWith::Welcome => Ok(false),
        };
        let error = match opened {
            Ok(true) => return,
            Ok(false) => None,
            Err(err) => Some(*err.message),
        };
        // Logged; the start window shows that nothing opened.
        let _ = show_welcome(&app, error).await;
    })
}

/// Opens the projects open when the app ended last; `false` if there is none, the error of the last one if none of
/// their windows opened.
async fn reopen(app: &AppHandle) -> Result<bool, ErrorDto> {
    let windows = app.state::<Windows>();
    let mut labels: Vec<String> = Vec::new();
    let mut failed = None;
    // Every project has its window before the first one can open: that keeps the list of open projects whole.
    for project in app.state::<Shell>().user.open_at_exit() {
        let label = if labels.is_empty() {
            MAIN.to_owned()
        } else {
            windows.next_label()
        };
        let core = match new_core(app) {
            Ok(core) => core,
            Err(err) => {
                failed = Some(ErrorDto::from(err));
                continue;
            }
        };
        let project = Some(project.into_string());
        if let Err(other) = windows.insert(&label, core, project, WindowOrigin::CommandLine) {
            api::logging::warn!(
                "a project was open twice",
                window = crate::windows::WindowLabel(&other)
            );
            continue;
        }
        labels.push(label);
    }
    let mut opened = false;
    for label in &labels {
        match build_project_window(app, label).await {
            Ok(()) => opened = true,
            Err(err) => failed = Some(err),
        }
    }
    match failed {
        Some(err) if !opened => Err(err),
        _ => Ok(opened),
    }
}

/// Ends the app if no project window is left and the welcome window neither shows nor is on its way.
pub(crate) fn exit_if_done(app: &AppHandle) {
    if app.state::<Windows>().is_empty() && !app.state::<Shell>().welcome.wanted() {
        app.exit(0);
    }
}

/// The page of this window is ready to draw: it shows, the start window closes, and a project window
/// takes the place of the welcome window. A tool window whose opening was given up meanwhile stays hidden until it is closed, and so
/// does the welcome window if it was hidden before it could show.
#[tauri::command]
#[specta::specta]
pub fn ready(
    app: AppHandle,
    window: WebviewWindow,
    shell: State<'_, Shell>,
    windows: State<'_, Windows>,
) {
    if window.label().starts_with(TOOL_PREFIX) && !windows.tool_ready(window.label()) {
        return;
    }
    windows.set_ready(window.label());
    if window.label() == WELCOME && !shell.welcome.ready() {
        return;
    }
    let shown = window.show().and_then(|()| window.set_focus());
    if let Err(err) = shown {
        api::logging::warn!(
            "cannot show the window",
            window = crate::windows::WindowLabel(window.label()),
            why = crate::bridge::native_reason(&err)
        );
    }
    if window.label() != WELCOME {
        replace_welcome(&app, window.label());
    }
    if shell.splash.ready()
        && let Some(splash) = app.get_webview_window(SPLASH)
        && let Err(err) = splash.destroy()
    {
        api::logging::warn!(
            "cannot close the start window",
            why = crate::bridge::native_reason(&err)
        );
    }
}

/// What the start window shows now (it may have missed events before its page was up).
#[tauri::command]
#[specta::specta]
pub fn splash_state(shell: State<'_, Shell>) -> SplashEvent {
    splash_event(&shell)
}

/// What the start window shows now: the step, and whether the start gave up.
fn splash_event(shell: &Shell) -> SplashEvent {
    SplashEvent {
        step: shell
            .step
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone(),
        failed: shell.splash.failed(),
    }
}

/// Why the welcome window shows again, once: a failed opening, or `None`.
#[tauri::command]
#[specta::specta]
pub fn welcome_error(shell: State<'_, Shell>) -> Option<api::Message> {
    shell.welcome.take_error()
}

/// Opens the web link `href` of an annotation value in the system's browser, on Ctrl/Cmd+click.
/// Only `http`, `https` and `mailto` links open: a literal is foreign content and must not start programs or files.
#[tauri::command]
#[specta::specta]
pub fn open_link(href: String) -> Result<(), ErrorDto> {
    if !api::view::is_web_link(&href) {
        return Err(refused(api::msg!("app-no-web-link", link = text(href))));
    }
    #[cfg(windows)]
    let mut command = {
        // Through the URL handler, not `cmd /c start`: no shell parses the link.
        let mut command = std::process::Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", &href]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(&href);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(&href);
        command
    };
    command
        .spawn()
        .map(drop)
        .map_err(|e| cannot_open(&href, &e))
}

/// Shows the file or folder `path` (absolute) in the file manager of the system, selected where the system can
/// („Reveal in Explorer“): Windows `explorer /select,`, macOS `open -R`, elsewhere the folder
/// with `xdg-open`. Without a new dependency.
#[tauri::command]
#[specta::specta]
pub async fn reveal_in_explorer(path: String) -> Result<(), ErrorDto> {
    // Asking for the path may wait for a drive.
    tauri::async_runtime::spawn_blocking(move || reveal(&path))
        .await
        .map_err(crate::bridge::native_for("reveal_in_explorer"))?
}

fn reveal(path: &str) -> Result<(), ErrorDto> {
    let path = revealable(path).map_err(refused)?;
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        // Explorer reads `/select,` and the quoted path as one argument; a path cannot hold a quote.
        let mut command = std::process::Command::new("explorer");
        command.raw_arg(format!("/select,\"{}\"", path.display()));
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg("-R").arg(&path);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let folder = if path.is_dir() {
            path.clone()
        } else {
            path.parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| path.clone())
        };
        let mut command = std::process::Command::new("xdg-open");
        command.arg(folder);
        command
    };
    command
        .spawn()
        .map(drop)
        .map_err(|e| cannot_open(&path.display().to_string(), &e))
}

/// The system could not open `what`, a link or a path.
fn cannot_open(what: &str, err: &std::io::Error) -> ErrorDto {
    refused(api::msg!(
        "app-cannot-open",
        what = text(what.to_owned()),
        why = message(api::system_error(err))
    ))
}

/// `path` if it is absolute and names a file or folder that is there.
fn revealable(path: &str) -> Result<PathBuf, api::Message> {
    let shown = path;
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(api::msg!(
            "app-path-not-absolute",
            path = text(shown.to_owned())
        ));
    }
    if path.to_string_lossy().contains('"') {
        return Err(api::msg!("app-no-path", path = text(shown.to_owned())));
    }
    if !path.exists() {
        return Err(api::msg!("app-path-gone", path = text(shown.to_owned())));
    }
    Ok(path)
}

/// The system the app runs on, as far as the windows name it (Ctrl or ⌘, Explorer or Finder).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    /// Windows.
    Windows,
    /// macOS.
    Macos,
    /// Linux and the other Unix systems.
    Linux,
}

impl Platform {
    /// The system named `os` as [`std::env::consts::OS`] names it.
    pub fn of(os: &str) -> Platform {
        match os {
            "windows" => Platform::Windows,
            "macos" => Platform::Macos,
            _ => Platform::Linux,
        }
    }
}

/// What the windows know of the app itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct AppInfo {
    /// The version, for the start and welcome windows and „About“.
    pub version: String,
    /// The system it runs on.
    pub platform: Platform,
    /// Whether it is a development build, which offers what only its developers need.
    pub developer: bool,
}

impl AppInfo {
    /// The app of version `version` as built.
    pub fn of(version: String) -> AppInfo {
        AppInfo {
            version,
            platform: Platform::of(std::env::consts::OS),
            developer: cfg!(debug_assertions),
        }
    }
}

/// The version of the app, its system and its build.
#[tauri::command]
#[specta::specta]
pub fn app_info(app: AppHandle) -> AppInfo {
    AppInfo::of(app.package_info().version.to_string())
}

/// The user's settings file, created empty if it is not there yet, to open as text.
#[tauri::command]
#[specta::specta]
pub fn user_settings_file(shell: State<'_, Shell>) -> Result<String, ErrorDto> {
    shell
        .settings
        .file()
        .map(Utf8PathBuf::into_string)
        .map_err(ErrorDto::from)
}

/// Shows the newest log file in the file manager of the system, or the log folder while it holds none.
#[tauri::command]
#[specta::specta]
pub fn reveal_log(app: AppHandle) -> Result<(), ErrorDto> {
    let folder = app
        .try_state::<crate::profile::Dirs>()
        .and_then(|dirs| dirs.log.clone());
    let place = log_place(folder).map_err(refused)?;
    reveal(&place.to_string_lossy())
}

/// What „Show Log“ shows of the log folder `folder`: its newest daily file, else the folder itself.
fn log_place(folder: Option<PathBuf>) -> Result<PathBuf, api::Message> {
    let folder = folder.ok_or_else(|| api::msg!("app-no-log"))?;
    Ok(crate::log::newest(&folder).unwrap_or(folder))
}

/// The recent projects, newest first. A drive that does not answer soon holds nothing up: what it says about its
/// projects follows as a `RecentChangedEvent`.
#[tauri::command]
#[specta::specta]
pub async fn recent_projects(app: AppHandle) -> Vec<RecentProject> {
    let listed = tauri::async_runtime::spawn_blocking(move || recent_now(&app)).await;
    listed.unwrap_or_else(|err| {
        api::logging::warn!(
            "cannot list the recent projects",
            why = crate::bridge::native_reason(&err)
        );
        Vec::new()
    })
}

/// The recent projects as their drives say within [`LOOK_UP_WAIT`]; every window hears what comes later.
fn recent_now(app: &AppHandle) -> Vec<RecentProject> {
    let user = &app.state::<Shell>().user;
    let late = app.clone();
    user.look_up_recent(LOOK_UP_WAIT, move || tell_recent(&late));
    user.list()
}

/// For each of `paths` whether it names the same place as `place`: which recent project a window shows.
#[tauri::command]
#[specta::specta]
pub async fn same_places(place: String, paths: Vec<String>) -> Vec<bool> {
    let compared = tauri::async_runtime::spawn_blocking(move || {
        let place = api::paths::Located::of(Utf8Path::new(&place));
        paths
            .iter()
            .map(|path| place.same_as(Utf8Path::new(path)))
            .collect::<Vec<bool>>()
    })
    .await;
    compared.unwrap_or_else(|err| {
        api::logging::warn!(
            "cannot compare the places",
            why = crate::bridge::native_reason(&err)
        );
        Vec::new()
    })
}

/// Puts `path` on top of the recent projects and tells every window, on a thread of its own: comparing it with the
/// other projects may wait for their drives.
pub(crate) fn remember(app: &AppHandle, path: &Utf8Path) {
    let (app, path, folder, opened) = (app.clone(), path.to_owned(), path.is_dir(), now_ms());
    let spawned = std::thread::Builder::new()
        .name("remember".to_owned())
        .spawn(move || {
            app.state::<Shell>().user.add(&path, folder, opened);
            recent_changed(&app);
        });
    if let Err(err) = spawned {
        api::logging::warn!("cannot keep the project among the recent ones", why = err);
    }
}

/// Tells every window the recent projects anew: an entry came, went or was renamed. Waits up to [`LOOK_UP_WAIT`].
pub(crate) fn recent_changed(app: &AppHandle) {
    recent_now(app);
    tell_recent(app);
}

/// Sends every window the recent projects as they are known.
fn tell_recent(app: &AppHandle) {
    if let Err(err) = RecentChangedEvent(app.state::<Shell>().user.list()).emit(app) {
        api::logging::warn!(
            "cannot tell the windows about the recent projects",
            why = crate::bridge::native_reason(&err)
        );
    }
}

/// Removes `path` from the recent projects (× in the list).
#[tauri::command]
#[specta::specta]
pub fn forget_recent(app: AppHandle, shell: State<'_, Shell>, path: String) {
    shell.user.forget(Utf8Path::new(&path));
    // The others are as they were: their drives are not asked.
    tell_recent(&app);
}

/// What the windows follow of the user's settings.
#[tauri::command]
#[specta::specta]
pub fn ui_settings(shell: State<'_, Shell>) -> api::UiSettingsDto {
    shell.settings.ui()
}

/// Changes one of the settings the windows follow; every window and core follows.
#[tauri::command]
#[specta::specta]
pub fn change_ui_setting(
    shell: State<'_, Shell>,
    change: api::UiSettingChange,
) -> Result<(), ErrorDto> {
    shell.settings.change_ui(change).map_err(ErrorDto::from)
}

/// What the open dialog may choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choose {
    /// One file: what a path of a file is asked for.
    File,
    /// A file or a folder: a project.
    FileOrFolder,
}

/// The open dialog for ontologies with `words`, starting in `folder`: ontology files first, all files second, and
/// folders only where `choose` lets them.
fn open_request(
    words: OpenDialogWords,
    folder: Option<PathBuf>,
    choose: Choose,
) -> file_dialog::Request {
    file_dialog::Request {
        title: words.title,
        buttons: file_dialog::Buttons {
            open: words.open,
            cancel: words.cancel,
            select_folder: words.select_folder,
        },
        folder,
        filters: vec![
            file_dialog::Filter {
                name: words.ontologies,
                extensions: api::Format::extensions().map(str::to_owned).collect(),
            },
            file_dialog::Filter {
                name: words.all_files,
                extensions: Vec::new(),
            },
        ],
        folders: choose == Choose::FileOrFolder,
    }
}

/// Where the open dialog of `window` starts: the folder chosen last, else the window's project folder, else home.
fn start_folder(
    app: &AppHandle,
    window: &WebviewWindow,
    shell: &Shell,
    windows: &Windows,
) -> Option<PathBuf> {
    let candidates = [
        shell.user.last_folder().map(Utf8PathBuf::into_std_path_buf),
        windows
            .folder(window.label())
            .map(Utf8PathBuf::into_std_path_buf),
        app.path().home_dir().ok(),
    ];
    file_dialog::start_folder(candidates.into_iter().flatten())
}

/// Shows the native open dialog modal to this window and returns the chosen file or
/// folder, or `None` if the user cancelled. Starts in the folder chosen last, else this window's project folder,
/// else home; keeps the folder chosen.
#[tauri::command]
#[specta::specta]
pub async fn choose_project(
    app: AppHandle,
    window: WebviewWindow,
    shell: State<'_, Shell>,
    windows: State<'_, Windows>,
    words: OpenDialogWords,
) -> Result<Option<String>, ErrorDto> {
    let start = start_folder(&app, &window, &shell, &windows);
    let request = open_request(words, start, Choose::FileOrFolder);
    let chosen = show_dialog(&app, &window, request).await?;
    let Some(chosen) = chosen else {
        return Ok(None);
    };
    let chosen = Utf8PathBuf::from_path_buf(chosen)
        .map_err(|p| internal(format!("not a UTF-8 path: {}", p.display())))?;
    let folder = if chosen.is_dir() {
        Some(chosen.as_path())
    } else {
        chosen.parent()
    };
    if let Some(folder) = folder {
        shell.user.set_last_folder(folder);
    }
    Ok(Some(chosen.into_string()))
}

/// Shows the native open dialog for one ontology file, for the quick fixes that ask for a path: no folder can be
/// chosen there. Starts in the folder chosen last, else this window's project folder, else home. `None` if the user
/// cancelled.
#[tauri::command]
#[specta::specta]
pub async fn choose_file(
    app: AppHandle,
    window: WebviewWindow,
    shell: State<'_, Shell>,
    windows: State<'_, Windows>,
    words: OpenDialogWords,
) -> Result<Option<String>, ErrorDto> {
    let start = start_folder(&app, &window, &shell, &windows);
    let request = open_request(words, start, Choose::File);
    let Some(chosen) = show_dialog(&app, &window, request).await? else {
        return Ok(None);
    };
    let chosen = Utf8PathBuf::from_path_buf(chosen)
        .map_err(|p| internal(format!("not a UTF-8 path: {}", p.display())))?;
    if let Some(folder) = chosen.parent() {
        shell.user.set_last_folder(folder);
    }
    Ok(Some(chosen.into_string()))
}

#[cfg(windows)]
async fn show_dialog(
    _app: &AppHandle,
    window: &WebviewWindow,
    request: file_dialog::Request,
) -> Result<Option<PathBuf>, ErrorDto> {
    let owner = window.hwnd().ok().map(|hwnd| hwnd.0 as isize);
    tauri::async_runtime::spawn_blocking(move || file_dialog::choose(owner, &request))
        .await
        .map_err(crate::bridge::native_for("show_dialog"))?
        .map_err(crate::bridge::dialog_error)
}

/// macOS and Linux: on the main thread, which the dialog blocks in a nested loop of its own; this command waits
/// for it off the main thread.
#[cfg(not(windows))]
async fn show_dialog(
    app: &AppHandle,
    window: &WebviewWindow,
    request: file_dialog::Request,
) -> Result<Option<PathBuf>, ErrorDto> {
    let (send, receive) = std::sync::mpsc::channel();
    let window = window.clone();
    app.run_on_main_thread(move || {
        #[cfg(target_os = "linux")]
        let chosen = window
            .gtk_window()
            .map_err(|e| file_dialog::Error::Native(e.to_string()))
            .and_then(|parent| file_dialog::choose(Some(&parent), &request));
        #[cfg(target_os = "macos")]
        let chosen = {
            let _ = &window;
            file_dialog::choose(&request)
        };
        if send.send(chosen).is_err() {
            api::logging::warn!("nobody waits for the open dialog");
        }
    })
    .map_err(crate::bridge::native_for("show_dialog"))?;
    tauri::async_runtime::spawn_blocking(move || receive.recv())
        .await
        .map_err(crate::bridge::native_for("show_dialog"))?
        .map_err(|e| internal(e.to_string()))?
        .map_err(crate::bridge::dialog_error)
}

/// Opens `path` from the welcome window in a new project window; the welcome window hides
/// when that window is ready. If a window shows the project already, that one comes to the front instead.
#[tauri::command]
#[specta::specta]
pub async fn open_from_welcome(
    app: AppHandle,
    windows: State<'_, Windows>,
    path: String,
) -> Result<(), ErrorDto> {
    let label = open_window(&app, path, WindowOrigin::Welcome).await?;
    // A new window hides the welcome window once its page is ready.
    if windows.is_ready(&label) {
        replace_welcome(&app, &label);
    }
    Ok(())
}

/// Closes this project window, whose project is closed or never opened, and shows the
/// welcome window as `welcome` says, with `error` if the opening failed. Without a welcome window to show, this one
/// stays and says so.
#[tauri::command]
#[specta::specta]
pub async fn close_project_window(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    welcome: WelcomeAfter,
    error: Option<api::Message>,
) -> Result<(), ErrorDto> {
    let others = windows
        .len()
        .saturating_sub(usize::from(windows.core(window.label()).is_some()));
    let show = match welcome {
        WelcomeAfter::Always => true,
        // Nothing else to show: the welcome window rather than an app without windows.
        WelcomeAfter::Never => others == 0,
    };
    if show {
        show_welcome(&app, error).await?;
    }
    window
        .destroy()
        .map_err(crate::bridge::native_for("close_project_window"))
}

/// „Exit“: closes every project window once every one agreed (each asks about its unsaved changes); the app ends
/// when the last one is gone.
#[tauri::command]
#[specta::specta]
pub fn exit(app: AppHandle) {
    crate::close::exit(&app);
}

/// The app ends with the project windows closing now: their projects are the ones to open at the next start, also
/// those still opening. Without a window yet, the projects of the last time stay.
pub(crate) fn exiting(app: &AppHandle) {
    let windows = app.state::<Windows>();
    app.state::<Shell>()
        .user
        .set_open_at_exit(|| (!windows.is_empty()).then(|| windows.projects("")));
}

#[cfg(test)]
mod tests {
    use super::{
        AppInfo, Choose, OpenDialogWords, Platform, Told, log_place, open_request, revealable,
    };
    use std::sync::Mutex;

    fn words() -> OpenDialogWords {
        OpenDialogWords {
            title: "Open".to_owned(),
            ontologies: "Ontologies".to_owned(),
            all_files: "All Files".to_owned(),
            open: "Open".to_owned(),
            cancel: "Cancel".to_owned(),
            select_folder: "Select Folder".to_owned(),
        }
    }

    #[test]
    fn only_the_project_dialog_offers_folders() {
        let file = open_request(words(), None, Choose::File);
        assert!(
            !file.folders,
            "a file was asked for, the dialog offers folders"
        );
        let project = open_request(words(), None, Choose::FileOrFolder);
        assert!(project.folders);
        // The same filters in both, all files last.
        assert_eq!(file.filters, project.filters);
        assert_eq!(file.panel_extensions(), None);
    }

    #[test]
    fn reveal_needs_an_existing_absolute_path() {
        let here = std::env::current_dir().expect("current folder");
        assert_eq!(revealable(&here.to_string_lossy()), Ok(here.clone()));
        assert!(revealable("relative/file.ttl").is_err());
        assert!(revealable(&here.join("no-such-file.ttl").to_string_lossy()).is_err());
    }

    #[test]
    fn reveal_log_shows_the_newest_file_or_the_folder() {
        let folder = tempfile::tempdir().expect("temp folder");
        let dir = folder.path().to_path_buf();
        assert_eq!(log_place(Some(dir.clone())), Ok(dir.clone()), "no file yet");
        std::fs::write(dir.join("noesis.2026-12-10.log"), "").expect("write");
        std::fs::write(dir.join("noesis.2026-12-11.log"), "").expect("write");
        assert_eq!(
            log_place(Some(dir.clone())),
            Ok(dir.join("noesis.2026-12-11.log"))
        );
        assert!(log_place(None).is_err(), "without a log folder");
    }

    #[test]
    fn app_info_names_platform_and_build() {
        let info = AppInfo::of("1.2.3".to_owned());
        assert_eq!(info.version, "1.2.3");
        assert_eq!(info.developer, cfg!(debug_assertions));
        let expected = if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::Macos
        } else {
            Platform::Linux
        };
        assert_eq!(info.platform, expected);
        assert_eq!(Platform::of("freebsd"), Platform::Linux);
        assert_eq!(
            serde_json::to_value(&info).expect("json")["platform"],
            serde_json::json!(match expected {
                Platform::Windows => "windows",
                Platform::Macos => "macos",
                Platform::Linux => "linux",
            })
        );
    }

    #[test]
    fn ui_settings_are_told_once_per_change() {
        let folder = tempfile::tempdir().expect("temp folder");
        let file = camino::Utf8PathBuf::from_path_buf(folder.path().join("settings.toml"))
            .expect("UTF-8 path");
        let settings = api::UserSettings::at(file);
        let told = Told(Mutex::new(settings.ui()));
        let sent = Mutex::new(Vec::new());
        let tell = || told.tell(|| settings.ui(), |ui| sent.lock().expect("sent").push(ui));
        tell();
        assert!(sent.lock().expect("sent").is_empty(), "nothing changed");
        settings
            .set_value("write.read_back", Some(api::SettingValueDto::Bool(false)))
            .expect("set");
        tell();
        assert!(
            sent.lock().expect("sent").is_empty(),
            "no setting the windows follow"
        );
        settings
            .set_value("popups.tooltip", Some(api::SettingValueDto::Int(100)))
            .expect("set");
        tell();
        tell();
        let sent = sent.into_inner().expect("sent");
        assert_eq!(sent.len(), 1, "told once");
        assert_eq!(sent[0].tooltip_ms, 100);
    }

    #[test]
    fn the_last_ui_settings_told_are_the_newest() {
        let folder = tempfile::tempdir().expect("temp folder");
        let file = camino::Utf8PathBuf::from_path_buf(folder.path().join("settings.toml"))
            .expect("UTF-8 path");
        let first = api::UserSettings::at(file).ui();
        let older = api::UiSettingsDto {
            tooltip_ms: 1,
            ..first.clone()
        };
        let newer = api::UiSettingsDto {
            tooltip_ms: 2,
            ..first.clone()
        };
        let told = Told(Mutex::new(first));
        let sent = Mutex::new(Vec::new());
        let (read, heard) = std::sync::mpsc::channel();
        // Two changes heard at the same time: the older one is read first and is slow to come back.
        std::thread::scope(|scope| {
            scope.spawn(|| {
                told.tell(
                    || {
                        read.send(()).expect("read");
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        older.clone()
                    },
                    |ui| sent.lock().expect("sent").push(ui),
                );
            });
            heard.recv().expect("heard");
            told.tell(|| newer.clone(), |ui| sent.lock().expect("sent").push(ui));
        });
        assert_eq!(sent.into_inner().expect("sent"), vec![older, newer]);
    }
}
