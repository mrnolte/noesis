//! The log file of the app: a file per day in the app's log folder, the last
//! [`KEPT_FILES`] kept. Spans of the core end with their duration (`FmtSpan::CLOSE`); `NOESIS_LOG` overrides the
//! levels in the syntax of [`EnvFilter`]; panics and errors of the UI end up here too. Debug builds also write to
//! stderr.

use std::path::Path;

use api::logging::{self, ENV};
use serde::Deserialize;
use specta::Type;
use tauri::WebviewWindow;
mod daily;
use daily::Daily;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt as _;

/// The daily files kept, today's among them: by number, not age, so that after a long pause the log of
/// the last session is still there.
pub const KEPT_FILES: usize = 7;

/// The beginning of every log file name (`noesis.2026-11-06.log`).
pub const FILE_PREFIX: &str = "noesis";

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
) -> Result<impl tracing::Subscriber + Send + Sync + 'static, std::io::Error> {
    let file = Daily::open(dir)?;
    let stderr = std::io::stderr.with_filter(move |_| stderr);
    Ok(logging::subscriber(filter, file.and(stderr)))
}

/// Installs the subscriber for the whole process, writing to `dir`, and the panic hook. Without a log folder or if
/// it cannot be created, the app runs without a log file (debug builds still write to stderr).
pub fn init(dir: Option<&Path>) {
    let env = std::env::var(ENV).ok();
    let (filter, invalid) = logging::filter(env.as_deref());
    let stderr = cfg!(debug_assertions);
    let installed = match dir.map(|dir| subscriber(dir, filter, stderr)) {
        Some(Ok(subscriber)) => logging::install(subscriber),
        Some(Err(err)) => Err(err.to_string()),
        None => Err("no log folder".to_owned()),
    };
    if installed.is_err() {
        if stderr {
            let (filter, _) = logging::filter(env.as_deref());
            let _ = logging::install(logging::subscriber(filter, std::io::stderr));
        }
        logging::warn!("no log file");
    } else if let Some(dir) = dir {
        started(dir);
    }
    if invalid.is_some() {
        logging::warn!("invalid NOESIS_LOG; using the default levels");
    }
    install_panic_hook();
}

fn started(dir: &Path) {
    logging::info!(
        "log started",
        dir = dir,
        version = env!("CARGO_PKG_VERSION"),
        commit = env!("NOESIS_COMMIT")
    );
}

/// Logs every panic with its place and backtrace, then runs the previous hook (which prints to stderr).
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Not the text as it is: it may quote a value.
        let message = logging::panic_text(info.payload());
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

/// The part of a page that reported a fault.
#[derive(Clone, Copy, Debug, Deserialize, Type)]
#[allow(missing_docs)]
pub enum UiSource {
    Window,
    Rejection,
    Settings,
    AppInfo,
    ToolWindow,
    Action,
}

/// A closed set of error classes. JavaScript error names themselves are arbitrary text.
#[derive(Clone, Copy, Debug, Deserialize, Type)]
#[allow(missing_docs)]
pub enum UiFault {
    Error,
    TypeError,
    ReferenceError,
    SyntaxError,
    RangeError,
    Timeout,
    Unknown,
}

/// What the page can report without giving the log an exception, user input or a stack.
#[derive(Clone, Debug, Deserialize, Type)]
#[serde(tag = "type", deny_unknown_fields)]
#[allow(missing_docs)]
pub enum UiError {
    Fault {
        source: UiSource,
        kind: UiFault,
        line: u32,
        column: u32,
    },
    Gap {
        expected: u32,
        received: u32,
    },
    Warning {
        id: String,
    },
    Refused {
        id: String,
    },
}

/// Only keys actually defined in the shared catalog may appear in the log.
fn notice_id(id: &str) -> &'static str {
    static IDS: std::sync::LazyLock<std::collections::HashSet<&'static str>> =
        std::sync::LazyLock::new(|| {
            include_str!("../../locales/en/ui.ftl")
                .lines()
                .chain(include_str!("../../locales/en/core.ftl").lines())
                .filter_map(|line| line.split_once(" =").map(|(key, _)| key))
                .filter(|key| {
                    !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
                .collect()
        });
    IDS.get(id).copied().unwrap_or("unknown")
}

struct Position(u32, u32);
impl logging::LogValue for Position {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.0, self.1)
    }
}

impl logging::LogValue for UiFault {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl logging::LogValue for UiSource {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Records a page's own faults. The bridge already reports failures from the core.
pub fn ui_error(window: &str, error: &UiError) {
    let window = crate::windows::WindowLabel(window);
    match error {
        UiError::Fault {
            source,
            kind,
            line,
            column,
        } => {
            logging::error!(target: "ui", "page failed", window = window, source = source, kind = kind, position = Position(*line,*column))
        }
        UiError::Gap { expected, received } => {
            logging::warn!(target: "ui", "core events missed", window = window, expected = expected, received = received)
        }
        UiError::Warning { id } => {
            logging::warn!(target: "ui", "page warning", window = window, reason = notice_id(id))
        }
        UiError::Refused { id } => {
            logging::warn!(target: "ui", "action refused", window = window, reason = notice_id(id))
        }
    }
}

/// Records an event from this page.
#[tauri::command]
#[specta::specta]
pub fn log_ui_error(window: WebviewWindow, error: UiError) {
    ui_error(window.label(), &error);
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (filter, invalid) = logging::filter(Some("app=debug"));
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
        let (filter, _) = logging::filter(None);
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
        let (_, invalid) = logging::filter(Some("api=loud"));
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
        drop(Daily::open(dir.path()).unwrap_or_else(|e| panic!("{e}")));
        let first = names(dir.path());
        assert_eq!(
            first.len(),
            8,
            "six old, today's and another file: {first:?}"
        );
        drop(Daily::open(dir.path()).unwrap_or_else(|e| panic!("{e}")));
        assert_eq!(names(dir.path()), first);
        // One more day: the oldest goes, the other file stays.
        std::fs::write(dir.path().join("noesis.2000-01-07.log"), "old")
            .unwrap_or_else(|e| panic!("{e}"));
        drop(Daily::open(dir.path()).unwrap_or_else(|e| panic!("{e}")));
        let after = names(dir.path());
        assert_eq!(after.len(), 8, "{after:?}");
        assert!(
            !after.contains(&"noesis.2000-01-01.log".to_owned()),
            "{after:?}"
        );
        assert!(after.contains(&"other.txt".to_owned()), "{after:?}");
    }

    #[test]
    fn a_full_day_keeps_room_for_warnings_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            let sub = subscriber(dir.path(), logging::own_at(logging::Level::INFO), false).unwrap();
            let path = newest(dir.path()).unwrap();
            if path.metadata().unwrap().len() == 0 {
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(path)
                    .unwrap()
                    .set_len(19 * 1024 * 1024)
                    .unwrap();
            }
            tracing::subscriber::with_default(sub, || {
                tracing::info!("ordinary entry");
                tracing::warn!("important entry");
            });
        }
        let text = logged(dir.path());
        assert!(!text.contains("ordinary entry"));
        assert_eq!(text.matches("warnings and errors only").count(), 1);
        assert_eq!(text.matches("important entry").count(), 2);
    }

    #[test]
    fn only_known_message_keys_reach_the_log() {
        let text = crate::log_of(|| {
            started(Path::new("log"));
            ui_error(
                "main",
                &UiError::Refused {
                    id: "marker-secret".into(),
                },
            );
            ui_error(
                "main",
                &UiError::Warning {
                    id: "notify-still-opening".into(),
                },
            );
        });
        assert!(
            text.contains("log started") && text.contains("version=") && text.contains("commit=")
        );
        assert!(text.contains("reason=notify-still-opening"), "{text}");
        assert!(!text.contains("marker"));
        assert!(serde_json::from_str::<UiError>(r#"{"type":"Fault","source":"Window","kind":"Error","line":2,"column":3,"stack":"marker"}"#).is_err());
    }

    #[test]
    fn ui_error_reaches_log() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (filter, _) = logging::filter(None);
        let subscriber =
            self::subscriber(dir.path(), filter, false).unwrap_or_else(|e| panic!("{e}"));
        tracing::subscriber::with_default(subscriber, || {
            ui_error(
                "editor-main-3",
                &UiError::Fault {
                    source: UiSource::Window,
                    kind: UiFault::TypeError,
                    line: 12,
                    column: 5,
                },
            );
        });
        let text = logged(dir.path());
        assert!(text.contains("TypeError"));
        assert!(!text.contains("marker"), "{text}");
        assert!(text.contains("12:5"), "{text}");
        assert!(text.contains("editor-main-3"), "{text}");
        assert!(text.contains("ERROR"), "{text}");
    }
}
