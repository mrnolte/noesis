//! The one way to a new window. Under Windows, making a window needs the main thread to go on handling events; made
//! from a synchronous command or an event handler, which run on that thread, it waits for itself, and no window of the
//! app answers any more. So [`make`] is asynchronous: only an asynchronous command, or work of its own
//! ([`on_own_thread`]), can wait for it, and a test keeps every other way out of the app.

use std::future::Future;

use tauri::{AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};

/// A window to make, for [`make`].
pub(crate) type NewWindow<'a> = WebviewWindowBuilder<'a, Wry, AppHandle>;

/// The window `label` with `page`, hidden until its page is ready.
pub(crate) fn hidden<'a>(app: &'a AppHandle, label: &str, page: &str) -> NewWindow<'a> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title("Noesis")
        .visible(false);
    crate::profile::webview(app, builder)
}

/// [`hidden`] for a window with our title bar in place of the system's decorations.
pub(crate) fn titled<'a>(app: &'a AppHandle, label: &str, page: &str) -> NewWindow<'a> {
    let builder = hidden(app, label, page);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(false);
    builder
}

/// Makes the window. Asynchronous so that nothing on the main thread can wait for it.
pub(crate) async fn make(window: NewWindow<'_>) -> tauri::Result<WebviewWindow> {
    let started = std::time::Instant::now();
    let window = window.build()?;
    api::logging::info!(
        "window opened",
        window = crate::windows::WindowLabel(window.label()),
        took = started.elapsed()
    );
    Ok(window)
}

/// Does `work`, which makes windows, on a thread `name` of its own.
pub(crate) fn on_own_thread(
    name: &str,
    work: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || tauri::async_runtime::block_on(work))
        .map(drop)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn sources(dir: &Path, into: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                sources(&path, into);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                into.push(path);
            }
        }
    }

    /// What makes a window without [`super::make`], or waits for it on the thread it is called on.
    const OTHER_WAYS: [&str; 4] = [
        "WindowBuilder::",
        "WebviewBuilder::",
        ".build()",
        "block_on(",
    ];

    fn other_ways(text: &str) -> Vec<&'static str> {
        // Across lines, as the formatter breaks a chain.
        let text: String = text.split_whitespace().collect();
        OTHER_WAYS
            .into_iter()
            .filter(|way| text.contains(way))
            .collect()
    }

    #[test]
    fn no_synchronous_command_makes_a_window() {
        let mut files = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        assert!(files.len() > 10, "the sources of the app: {files:?}");
        for file in files {
            if file.file_name().is_some_and(|name| name == "newwindow.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&file).expect("source");
            let found = other_ways(&text);
            assert!(
                found.is_empty(),
                "{}: {found:?} may hang the app; make the window with `newwindow::make`",
                file.display()
            );
        }
        // The ways are found as they are written.
        let written = "let w = WebviewWindowBuilder::new(app, label, page)\n    .build();\n";
        assert_eq!(other_ways(written), ["WindowBuilder::", ".build()"]);
        assert_eq!(
            other_ways("tauri::async_runtime::block_on(make(w))"),
            ["block_on("]
        );
    }
}
