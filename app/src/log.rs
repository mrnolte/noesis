//! The log file of the app: a file per day in the app's log folder, the last
//! [`KEPT_FILES`] kept. Spans of the core end with their duration (`FmtSpan::CLOSE`); `NOESIS_LOG` overrides the
//! levels in the syntax of [`EnvFilter`]; panics and errors of the UI end up here too. Debug builds also write to
//! stderr.

use std::path::Path;

use serde::Deserialize;
use specta::Type;
use tauri::WebviewWindow;
use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::FmtSpan;
use tracing_subscriber::fmt::writer::MakeWriterExt as _;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

/// The environment variable that overrides the levels, e.g. `NOESIS_LOG=debug` or `NOESIS_LOG=warn,api=trace`.
pub const ENV: &str = "NOESIS_LOG";

/// The daily files kept at the start, today's among them: by number, not age, so that after a long pause the log of
/// the last session is still there.
pub const KEPT_FILES: usize = 7;

/// The beginning of every log file name (`noesis.2026-11-06.log`).
pub const FILE_PREFIX: &str = "noesis";

/// The targets of Noesis' own crates (and the errors of the UI), logged from `info` on; others from `warn` on.
const OWN_TARGETS: &[&str] = &[
    "app",
    "ui",
    "api",
    "model",
    "syntax",
    "commands",
    "tasks",
    "resolver",
    "analysis",
    "settings",
    "atomic_file",
    "file_dialog",
];

/// The levels without `NOESIS_LOG`: `info` for Noesis, `warn` for the rest.
pub fn default_directives() -> String {
    let mut directives = String::from("warn");
    for target in OWN_TARGETS {
        directives.push(',');
        directives.push_str(target);
        directives.push_str("=info");
    }
    directives
}

/// The filter for the value `env` of `NOESIS_LOG`: the default without it; an invalid value gives the default and
/// its error, which is logged once the subscriber is there.
pub fn filter(env: Option<&str>) -> (EnvFilter, Option<String>) {
    let default = || EnvFilter::new(default_directives());
    match env.map(str::trim).filter(|value| !value.is_empty()) {
        None => (default(), None),
        Some(value) => match EnvFilter::try_new(value) {
            Ok(filter) => (filter, None),
            Err(err) => (default(), Some(format!("{ENV}={value}: {err}"))),
        },
    }
}

/// The daily files in `dir`, today's opened; of the others, the [`KEPT_FILES`] newest stay with it. Only here, at the
/// start: a session over several days keeps its days until the next start.
pub fn appender(dir: &Path) -> Result<RollingFileAppender, InitError> {
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(FILE_PREFIX)
        .filename_suffix("log")
        .build(dir)?;
    prune(dir);
    Ok(appender)
}

/// The names of the daily files in `dir` (`noesis.<date>.log`), newest first: they sort by day.
fn daily(dir: &Path) -> Vec<String> {
    /// `yyyy-mm-dd`.
    fn is_day(text: &str) -> bool {
        let bytes = text.as_bytes();
        bytes.len() == 10
            && bytes.iter().enumerate().all(|(i, b)| match i {
                4 | 7 => *b == b'-',
                _ => b.is_ascii_digit(),
            })
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut daily: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| {
            name.strip_prefix(FILE_PREFIX)
                .and_then(|rest| rest.strip_prefix('.'))
                .and_then(|rest| rest.strip_suffix(".log"))
                .is_some_and(is_day)
        })
        .collect();
    daily.sort_unstable_by(|a, b| b.cmp(a));
    daily
}

/// The newest daily file in `dir`; `None` while there is none.
pub fn newest(dir: &Path) -> Option<std::path::PathBuf> {
    daily(dir).first().map(|name| dir.join(name))
}

/// Removes the daily files in `dir` but the [`KEPT_FILES`] newest.
fn prune(dir: &Path) {
    for name in daily(dir).into_iter().skip(KEPT_FILES) {
        if let Err(err) = std::fs::remove_file(dir.join(&name)) {
            // Before the subscriber is there: stderr, as the log of a debug build.
            eprintln!("cannot remove the old log file {name}: {err}");
        }
    }
}

/// The subscriber writing to the daily files in `dir` with `filter`, and to stderr if `stderr`. The file writer
/// writes synchronously: nothing waits in a buffer when the app ends or panics.
pub fn subscriber(
    dir: &Path,
    filter: EnvFilter,
    stderr: bool,
) -> Result<impl tracing::Subscriber + Send + Sync + 'static, InitError> {
    let file = appender(dir)?;
    let stderr = std::io::stderr.with_filter(move |_| stderr);
    let layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_span_events(FmtSpan::CLOSE)
        .with_thread_names(true)
        .with_writer(file.and(stderr));
    Ok(tracing_subscriber::registry().with(filter).with(layer))
}

/// Installs the subscriber for the whole process, writing to `dir`, and the panic hook. Without a log folder or if
/// it cannot be created, the app runs without a log file (debug builds still write to stderr).
pub fn init(dir: Option<&Path>) {
    let env = std::env::var(ENV).ok();
    let (filter, invalid) = self::filter(env.as_deref());
    let stderr = cfg!(debug_assertions);
    let installed = match dir.map(|dir| subscriber(dir, filter, stderr)) {
        Some(Ok(subscriber)) => subscriber.try_init().map_err(|e| e.to_string()),
        Some(Err(err)) => Err(err.to_string()),
        None => Err("no log folder".to_owned()),
    };
    if let Err(err) = installed {
        if stderr {
            let (filter, _) = self::filter(env.as_deref());
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_span_events(FmtSpan::CLOSE)
                .with_writer(std::io::stderr)
                .try_init();
        }
        tracing::warn!(%err, "no log file");
    } else if let Some(dir) = dir {
        tracing::info!(dir = %dir.display(), version = env!("CARGO_PKG_VERSION"), "log started");
    }
    if let Some(invalid) = invalid {
        tracing::warn!("invalid {invalid}; using the default levels");
    }
    install_panic_hook();
}

/// Logs every panic with its place and backtrace, then runs the previous hook (which prints to stderr).
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".to_owned());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        let thread = std::thread::current();
        let backtrace = std::backtrace::Backtrace::force_capture();
        tracing::error!(
            target: "app::panic",
            thread = thread.name().unwrap_or("(unnamed)"),
            %location,
            %backtrace,
            "panic: {message}"
        );
        previous(info);
    }));
}

/// An error the UI did not handle (`window.onerror`, `unhandledrejection`).
#[derive(Clone, Debug, Deserialize, Type)]
pub struct UiError {
    /// The message of the error.
    pub message: String,
    /// Where it happened: the script with line and column, or `unhandledrejection`.
    pub source: Option<String>,
    /// The stack of the error, if it had one.
    pub stack: Option<String>,
}

/// Logs the error `error` of the UI of window `window`.
pub fn ui_error(window: &str, error: &UiError) {
    tracing::error!(
        target: "ui",
        window,
        source = error.source.as_deref().unwrap_or(""),
        stack = error.stack.as_deref().unwrap_or(""),
        "{}",
        error.message
    );
}

/// Writes an error the UI did not handle to the log.
#[tauri::command]
#[specta::specta]
pub fn log_ui_error(window: WebviewWindow, error: UiError) {
    ui_error(window.label(), &error);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every library crate the app links logs under its own target: the crates of the workspace except the CLI and
    /// the test helpers, which the app does not link.
    #[test]
    fn own_targets_are_the_crates_the_app_links() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates");
        let mut expected: Vec<String> = std::fs::read_dir(crates)
            .unwrap_or_else(|e| panic!("{e}"))
            .map(|entry| entry.unwrap_or_else(|e| panic!("{e}")).path())
            .filter(|dir| dir.join("Cargo.toml").is_file())
            .filter_map(|dir| dir.file_name().map(|name| name.to_os_string()))
            .map(|name| name.to_string_lossy().replace('-', "_"))
            .filter(|name| name != "cli" && name != "testkit")
            .chain(["app".to_owned(), "ui".to_owned()])
            .collect();
        expected.sort();
        let mut own: Vec<String> = OWN_TARGETS.iter().map(|t| (*t).to_owned()).collect();
        own.sort();
        assert_eq!(own, expected);
    }

    /// The text of all log files in `dir`.
    fn logged(dir: &Path) -> String {
        let mut text = String::new();
        for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{e}")) {
            let path = entry.unwrap_or_else(|e| panic!("{e}")).path();
            text.push_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}")));
        }
        text
    }

    #[test]
    fn newest_log_file_is_the_latest_day() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(newest(dir.path()), None, "no file: the folder shows");
        for name in [
            "noesis.2026-12-09.log",
            "noesis.2026-12-11.log",
            "noesis.2026-12-10.log",
            "noesis.2026-12-12.txt",
            "other.2026-12-13.log",
        ] {
            std::fs::write(dir.path().join(name), "").unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(
            newest(dir.path()),
            Some(dir.path().join("noesis.2026-12-11.log"))
        );
    }

    #[test]
    fn log_filter_reads_env() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (filter, invalid) = filter(Some("app=debug"));
        assert!(invalid.is_none());
        let subscriber =
            self::subscriber(dir.path(), filter, false).unwrap_or_else(|e| panic!("{e}"));
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(target: "app", "marker debug shown");
            tracing::info!(target: "api", "marker api hidden");
        });
        let text = logged(dir.path());
        assert!(text.contains("marker debug shown"), "{text}");
        assert!(!text.contains("marker api hidden"), "{text}");

        // Without the variable: `info` for Noesis, `warn` for others.
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (filter, _) = self::filter(None);
        let subscriber =
            self::subscriber(dir.path(), filter, false).unwrap_or_else(|e| panic!("{e}"));
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(target: "app", "marker debug hidden");
            tracing::info!(target: "api::core", "marker api shown");
            tracing::info!(target: "tao", "marker foreign hidden");
            tracing::warn!(target: "tao", "marker foreign warning");
        });
        let text = logged(dir.path());
        assert!(!text.contains("marker debug hidden"), "{text}");
        assert!(text.contains("marker api shown"), "{text}");
        assert!(!text.contains("marker foreign hidden"), "{text}");
        assert!(text.contains("marker foreign warning"), "{text}");

        // An invalid value: the default, and the reason.
        let (_, invalid) = self::filter(Some("api=loud"));
        assert!(invalid.is_some_and(|reason| reason.contains("NOESIS_LOG=api=loud")));
    }

    /// The names of the files in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{e}"))
            .map(|e| {
                e.unwrap_or_else(|e| panic!("{e}"))
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn seven_newest_logs_stay_also_after_a_restart_the_same_day() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        for day in 1..=6 {
            std::fs::write(
                dir.path().join(format!("noesis.2000-01-{day:02}.log")),
                "old",
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }
        std::fs::write(dir.path().join("other.txt"), "").unwrap_or_else(|e| panic!("{e}"));
        drop(appender(dir.path()).unwrap_or_else(|e| panic!("{e}")));
        let first = names(dir.path());
        assert_eq!(
            first.len(),
            8,
            "six old, today's and another file: {first:?}"
        );
        drop(appender(dir.path()).unwrap_or_else(|e| panic!("{e}")));
        assert_eq!(names(dir.path()), first);
        // One more day: the oldest goes, the other file stays.
        std::fs::write(dir.path().join("noesis.2000-01-07.log"), "old")
            .unwrap_or_else(|e| panic!("{e}"));
        drop(appender(dir.path()).unwrap_or_else(|e| panic!("{e}")));
        let after = names(dir.path());
        assert_eq!(after.len(), 8, "{after:?}");
        assert!(
            !after.contains(&"noesis.2000-01-01.log".to_owned()),
            "{after:?}"
        );
        assert!(after.contains(&"other.txt".to_owned()), "{after:?}");
    }

    #[test]
    fn ui_error_reaches_log() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (filter, _) = filter(None);
        let subscriber =
            self::subscriber(dir.path(), filter, false).unwrap_or_else(|e| panic!("{e}"));
        tracing::subscriber::with_default(subscriber, || {
            ui_error(
                "editor-3",
                &UiError {
                    message: "marker x is undefined".to_owned(),
                    source: Some("EditorPage.svelte:12:5".to_owned()),
                    stack: Some("at view (EditorPage.svelte:12:5)".to_owned()),
                },
            );
        });
        let text = logged(dir.path());
        assert!(text.contains("marker x is undefined"), "{text}");
        assert!(text.contains("EditorPage.svelte:12:5"), "{text}");
        assert!(text.contains("editor-3"), "{text}");
        assert!(text.contains("ERROR"), "{text}");
    }
}
