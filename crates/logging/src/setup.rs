//! The subscriber of the programs: which levels reach the log, and how a line looks.

use tracing::{Level, Metadata, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::format::FmtSpan;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

/// The environment variable that overrides the levels of the app, e.g. `NOESIS_LOG=debug` or
/// `NOESIS_LOG=warn,api=trace`.
pub const ENV: &str = "NOESIS_LOG";

/// The targets of Noesis' own crates and of the errors of the UI. Others never get beyond `warn`: what they log at
/// lower levels is not in our hands and may hold content.
pub const OWN_TARGETS: &[&str] = &[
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
    "logging",
    "noesis",
];

/// Noesis' own crates from `level` on, others from `warn` on, or from `error` on if that is `level`.
fn directives(level: Level) -> String {
    let others = level.min(Level::WARN);
    let mut directives = others.to_string();
    for target in OWN_TARGETS {
        directives.push_str(&format!(",{target}={level}"));
    }
    directives
}

/// The levels without `NOESIS_LOG`: `info` for Noesis, `warn` for the rest.
pub fn default_directives() -> String {
    directives(Level::INFO)
}

/// The filter for `level` on the command line.
pub fn own_at(level: Level) -> EnvFilter {
    EnvFilter::new(directives(level))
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

/// Whether the log takes what `metadata` describes, whatever the filter says.
fn ours_or_a_warning(metadata: &Metadata<'_>) -> bool {
    let krate = metadata.target().split("::").next().unwrap_or_default();
    *metadata.level() <= Level::WARN || OWN_TARGETS.contains(&krate)
}

/// The subscriber writing the lines `filter` lets through to `writer`; stages end with a line that tells their time.
pub fn subscriber<W>(filter: EnvFilter, writer: W) -> impl Subscriber + Send + Sync + 'static
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    let lines = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_span_events(FmtSpan::CLOSE)
        .with_thread_names(true)
        .with_writer(writer);
    tracing_subscriber::registry()
        .with(filter)
        .with(filter_fn(ours_or_a_warning))
        .with(lines)
}

/// Installs `subscriber` for the whole process; fails if there is one already.
pub fn install(subscriber: impl Subscriber + Send + Sync + 'static) -> Result<(), String> {
    subscriber.try_init().map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use testkit::LogText;

    /// Every library crate the programs link logs under its own target: the crates of the workspace except the test
    /// helpers. The crate `cli` builds the program `noesis`.
    #[test]
    fn own_targets_are_the_crates_the_programs_link() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut expected: Vec<String> = std::fs::read_dir(crates)
            .unwrap_or_else(|e| panic!("{e}"))
            .map(|entry| entry.unwrap_or_else(|e| panic!("{e}")).path())
            .filter(|dir| dir.join("Cargo.toml").is_file())
            .filter_map(|dir| dir.file_name().map(|name| name.to_os_string()))
            .map(|name| name.to_string_lossy().replace('-', "_"))
            .filter(|name| name != "testkit")
            .map(|name| {
                if name == "cli" {
                    "noesis".to_owned()
                } else {
                    name
                }
            })
            .chain(["app".to_owned(), "ui".to_owned()])
            .collect();
        expected.sort();
        let mut own: Vec<String> = OWN_TARGETS.iter().map(|t| (*t).to_owned()).collect();
        own.sort();
        assert_eq!(own, expected);
    }

    #[test]
    fn a_foreign_crate_gets_no_further_than_a_warning() {
        for directives in ["trace", "warn,hyper=trace"] {
            let log = LogText::default();
            let subscriber = subscriber(EnvFilter::new(directives), log.clone());
            tracing::subscriber::with_default(subscriber, || {
                tracing::debug!(target: "hyper::body", "a foreign detail");
                drop(tracing::info_span!(target: "hyper", "a foreign stage"));
                tracing::warn!(target: "hyper", "a foreign warning");
            });
            let text = log.text();
            assert!(!text.contains("detail"), "{text}");
            assert!(!text.contains("stage"), "{text}");
            assert!(text.contains("a foreign warning"), "{text}");
        }
    }

    #[test]
    fn a_level_holds_for_our_crates() {
        let log = LogText::default();
        let own = subscriber(own_at(Level::TRACE), log.clone());
        tracing::subscriber::with_default(own, || crate::trace!("one of ours"));
        assert!(log.text().contains("one of ours"), "{}", log.text());

        let log = LogText::default();
        let only_errors = subscriber(own_at(Level::ERROR), log.clone());
        tracing::subscriber::with_default(only_errors, || {
            crate::warn!("one of ours");
            tracing::warn!(target: "hyper", "one of theirs");
            crate::error!("a fault");
        });
        let text = log.text();
        assert!(!text.contains("one of"), "{text}");
        assert!(text.contains("a fault"), "{text}");
    }

    #[test]
    fn a_sentence_and_its_values_stand_as_they_are() {
        let log = LogText::default();
        tracing::subscriber::with_default(subscriber(own_at(Level::DEBUG), log.clone()), || {
            let _stage = crate::span!("stage", doc = 3_u32).entered();
            crate::info!(
                "a {brace} stays",
                file = std::path::Path::new("a.ttl"),
                took = None::<u8>
            );
        });
        let text = log.text();
        assert!(
            text.contains("logging::setup::tests: a {brace} stays file=a.ttl took=none"),
            "{text}"
        );
        assert!(text.contains("stage{doc=3}"), "{text}");
        assert!(text.contains("close"), "{text}");
    }
}
