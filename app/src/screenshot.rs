//! `--screenshot <project>`: the app plays a fixed sequence —
//! the welcome window, then the project window with open trees, the main menu, a tool window menu, a tool window in a
//! window of its own and the light theme — and prints a line `NOESIS-SCREENSHOT <step>` before each picture. The
//! script of the workflow (`ci/shell-screenshots.sh`) takes the picture with the tool of the system; then the app
//! ends.

use std::io::Write;

use tauri::State;

use crate::bridge::Startup;

/// The line before each picture, followed by the name of the step.
pub const MARK: &str = "NOESIS-SCREENSHOT";

/// The project to show if the app plays the screenshot sequence; `None` otherwise.
#[tauri::command]
#[specta::specta]
pub fn screenshot_project(startup: State<'_, Startup>) -> Option<String> {
    startup.screenshot.then(|| startup.path.clone()).flatten()
}

/// Tells the script that the step `name` shows: the picture can be taken.
#[tauri::command]
#[specta::specta]
pub fn screenshot_step(name: String) {
    let mut out = std::io::stdout().lock();
    if let Err(err) = writeln!(out, "{MARK} {name}").and_then(|()| out.flush()) {
        api::logging::warn!("cannot announce the screenshot", why = err);
    }
}
