//! The `noesis` command-line tool: check, format, diff and count ontology projects.
//!
//! Exit codes: 0 all good; 1 `check` found errors, `diff` found differences, `format --check` would change the
//! file; 2 wrong usage or a failure (the project does not open, a file cannot be written).

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use api::logging;
use api::paths::shown;
use api::{
    ApiError, Counts, Diagnostic, DiffReport, DiffVerdict, Format, FormatOutcome, FormatRequest,
    Location, Message, MissingDeclarations, OpenOptions, Project, ReadBack, Segment, Severity,
};
use camino::{Utf8Path, Utf8PathBuf};
use clap::{Args, Parser, Subcommand, ValueEnum};

/// Faster than the system allocator when documents load in parallel.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Headless tools for OWL 2 ontology projects.
#[derive(Parser)]
#[command(name = "noesis", version)]
struct Cli {
    /// Read the user settings from `DIR/settings.toml` instead of the user's own, as the app does with the same
    /// option.
    #[arg(long, global = true, value_name = "DIR")]
    profile: Option<PathBuf>,
    /// What to tell on stderr about the work: warnings and errors by default, `info` for each file, `debug` and
    /// `trace` with times and decisions. Never what the files hold.
    #[arg(long, global = true, value_name = "LEVEL", value_enum, default_value_t)]
    log: Log,
    #[command(subcommand)]
    command: Command,
}

/// The levels of the log.
#[derive(Clone, Copy, Debug, Default, ValueEnum)]
enum Log {
    Error,
    #[default]
    Warn,
    Info,
    Debug,
    Trace,
}

impl From<Log> for logging::Level {
    fn from(level: Log) -> logging::Level {
        match level {
            Log::Error => logging::Level::ERROR,
            Log::Warn => logging::Level::WARN,
            Log::Info => logging::Level::INFO,
            Log::Debug => logging::Level::DEBUG,
            Log::Trace => logging::Level::TRACE,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Reports syntax errors, files that do not load, unresolved imports and catalog problems.
    Check {
        /// A project folder or one ontology file.
        path: Utf8PathBuf,
        #[command(flatten)]
        open: Open,
    },
    /// Writes a document anew in Noesis' style, or in another format.
    Format {
        /// The ontology file.
        file: Utf8PathBuf,
        /// The target format: ttl, nt (N-Triples), omn, ofn, owx, owl (RDF/XML) or obo.
        #[arg(long, value_parser = parse_format)]
        to: Option<Format>,
        /// The file to write, replaced if it exists; default: the file itself, with `--to` the file with the
        /// target's extension, which is not replaced if it exists with another content.
        #[arg(short, long)]
        output: Option<Utf8PathBuf>,
        /// Only tell whether the file would change.
        #[arg(long)]
        check: bool,
        /// Add the declarations the target format needs to keep every axiom (default: the setting
        /// `write.missing_declarations`).
        #[arg(long)]
        add_declarations: bool,
        /// Write without reading the new text back first (default: the setting `write.read_back`). A component the
        /// format cannot hold, or text that does not read, then goes unnoticed.
        #[arg(long)]
        no_read_back: bool,
        #[command(flatten)]
        open: Open,
    },
    /// Compares two versions of an ontology structurally.
    ///
    /// Exit code 0: the same components; 1: different ones; 2: not comparable, also if only part of a file reads.
    Diff {
        /// The old version.
        old: Utf8PathBuf,
        /// The new version.
        new: Utf8PathBuf,
        #[command(flatten)]
        open: Open,
    },
    /// Counts components, axioms and entities of the documents and the import closure.
    Stats {
        /// A project folder or one ontology file.
        path: Utf8PathBuf,
        #[command(flatten)]
        open: Open,
    },
}

/// How imports are resolved.
#[derive(Args)]
struct Open {
    /// No network access; web imports come from the cache only. Without it, the setting `cache.offline` decides.
    #[arg(long)]
    offline: bool,
    /// The cache folder for web imports (default: the setting `cache.folder`, else the per-user cache).
    #[arg(long, value_name = "DIR")]
    cache: Option<PathBuf>,
    /// Timeout of one web request in seconds (default: the setting `cache.timeout`).
    #[arg(long, value_name = "SECONDS")]
    timeout: Option<u64>,
}

impl Open {
    fn options(&self) -> Result<OpenOptions, String> {
        let cache = match &self.cache {
            Some(dir) => Some(
                Utf8PathBuf::from_path_buf(dir.clone())
                    .map_err(|p| format!("the cache path {} is not UTF-8", p.display()))?,
            ),
            None => None,
        };
        Ok(OpenOptions {
            offline: self.offline,
            cache,
            timeout: self.timeout.map(Duration::from_secs),
            current: None,
            ..OpenOptions::default()
        })
    }
}

fn parse_format(name: &str) -> Result<Format, String> {
    Format::from_name(name).ok_or_else(|| {
        let names: Vec<&str> = Format::names().collect();
        format!("unknown format `{name}`; use {}", names.join(", "))
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let log = logging::subscriber(logging::own_at(cli.log.into()), std::io::stderr);
    if let Err(message) = logging::install(log) {
        eprintln!("error: no log: {message}");
    }
    match user_settings(cli.profile).and_then(|user| run(cli.command, &user)) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}

/// Runs `command`; every command opens its projects under the user settings `user`.
fn run(command: Command, user: &api::UserSettings) -> Result<ExitCode, String> {
    match command {
        Command::Check { path, open } => {
            let project =
                Project::open_with(&path, &open.options()?, user).map_err(|e| e.to_string())?;
            let diagnostics = project.check();
            print!("{}", render_check(project.root(), &diagnostics));
            let errors = diagnostics.iter().any(|d| d.severity == Severity::Error);
            Ok(if errors {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            })
        }
        Command::Format {
            file,
            to,
            output,
            check,
            add_declarations,
            no_read_back,
            open,
        } => {
            let project =
                Project::open_with(&file, &open.options()?, user).map_err(|e| e.to_string())?;
            let missing_declarations = if add_declarations {
                MissingDeclarations::Add
            } else {
                project.missing_declarations()
            };
            let read_back = if no_read_back {
                ReadBack::Skip
            } else {
                project.read_back_setting()
            };
            let request = FormatRequest {
                to,
                output,
                check,
                missing_declarations,
                read_back,
            };
            let outcome = project.format(&file, &request).map_err(|e| match e {
                ApiError::MissingDeclarations { .. } => {
                    format!("{e}; add them with --add-declarations")
                }
                ApiError::OutputExists(_) => format!("{e}; name it with -o to replace it"),
                e => e.to_string(),
            })?;
            let root = project.root();
            Ok(match outcome {
                FormatOutcome::Unchanged(path) => {
                    println!("{}: unchanged", shown(root, &path));
                    ExitCode::SUCCESS
                }
                FormatOutcome::WouldChange(path) => {
                    println!("{}: would change", shown(root, &path));
                    ExitCode::from(1)
                }
                FormatOutcome::Written(path) => {
                    println!("{}: written", shown(root, &path));
                    ExitCode::SUCCESS
                }
            })
        }
        Command::Diff { old, new, open } => {
            let report =
                api::diff(&old, &new, &open.options()?, user).map_err(|e| e.to_string())?;
            print!("{}", render_diff(&report));
            for unread in &report.unread {
                eprintln!(
                    "error: {}:{}: syntax error; the comparison is incomplete",
                    unread.path, unread.line
                );
            }
            Ok(match report.verdict() {
                DiffVerdict::Equal => ExitCode::SUCCESS,
                DiffVerdict::Different => ExitCode::from(1),
                DiffVerdict::Incomplete => ExitCode::from(2),
            })
        }
        Command::Stats { path, open } => {
            let project =
                Project::open_with(&path, &open.options()?, user).map_err(|e| e.to_string())?;
            print!("{}", render_stats(&project));
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn render_check(root: &Utf8Path, diagnostics: &[Diagnostic]) -> String {
    let file = |p: &Utf8Path| shown(root, p);
    let mut out = String::new();
    let mut current: Option<&Utf8Path> = None;
    let place = |l: &Location| match (l.line, l.column) {
        (Some(line), Some(column)) => format!("{line}:{column}"),
        (Some(line), None) => line.to_string(),
        _ => "-".to_owned(),
    };
    for d in diagnostics {
        let Some(main) = d.location() else {
            continue;
        };
        if current != Some(&*main.file) {
            current = Some(&main.file);
            out.push_str(&file(&main.file));
            out.push('\n');
        }
        out.push_str(&format!(
            "  {:<7} {:<11} {:<30} {}\n",
            place(main),
            d.severity.name(),
            d.rule,
            api::message::plain(&d.message.english_segments(), file)
        ));
        for line in d.detail.iter().flat_map(|d| {
            detail(d, file)
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        }) {
            out.push_str(&format!("{:<52}{}\n", "", line.trim_end()));
        }
        // Additional locations share the main file name unless they name another file.
        for other in d.locations.iter().skip(1) {
            let at = if other.file == main.file {
                place(other)
            } else {
                format!("{} {}", file(&other.file), place(other))
            };
            out.push_str(&format!("{:<52}also at {at}\n", ""));
        }
    }
    let count = |s: Severity| diagnostics.iter().filter(|d| d.severity == s).count();
    out.push_str(&format!(
        "{}, {}, {}, {}\n",
        plural(count(Severity::Error), "error"),
        plural(count(Severity::Warning), "warning"),
        plural(count(Severity::WeakWarning), "weak warning"),
        plural(count(Severity::Info), "info")
    ));
    out
}

/// A detail as plain text; a code block (a reader's drawing of the place) without backticks.
fn detail(detail: &Message, file: impl Fn(&Utf8Path) -> String) -> String {
    detail
        .english_segments()
        .into_iter()
        .map(|segment| match segment {
            Segment::Code(code) if code.contains('\n') => code.to_string(),
            other => api::message::plain(&[other], &file),
        })
        .collect()
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

fn render_counts(out: &mut String, counts: &Counts) {
    out.push_str(&format!(
        "  components      {}\n  logical axioms  {}\n",
        counts.components, counts.logical_axioms
    ));
    if !counts.entities.is_empty() {
        out.push_str("  entities\n");
        for (kind, n) in &counts.entities {
            out.push_str(&format!("    {kind:<32}{n:>8}\n"));
        }
    }
    if !counts.by_kind.is_empty() {
        out.push_str("  components by kind\n");
        for (kind, n) in &counts.by_kind {
            out.push_str(&format!("    {kind:<32}{n:>8}\n"));
        }
    }
}

fn render_stats(project: &Project) -> String {
    let stats = project.stats();
    let mut out = String::new();
    for doc in &stats.documents {
        out.push_str(&format!(
            "{} ({})\n",
            shown(project.root(), &doc.path),
            doc.format
        ));
        if let Some(iri) = &doc.ontology {
            out.push_str(&format!("  ontology        <{iri}>\n"));
        }
        if let Some(iri) = &doc.version {
            out.push_str(&format!("  version         <{iri}>\n"));
        }
        out.push_str(&format!(
            "  imports         {}\n  prefixes        {}\n",
            doc.imports, doc.prefixes
        ));
        render_counts(&mut out, &doc.counts);
    }
    if let Some(closure) = &stats.closure {
        out.push_str(&format!(
            "closure ({} documents)\n",
            project.documents().len()
        ));
        render_counts(&mut out, closure);
    }
    out
}

fn render_diff(report: &DiffReport) -> String {
    let mut out = format!("--- {}\n+++ {}\n", report.old, report.new);
    for removed in &report.removed {
        out.push_str(&format!("- {removed}\n"));
    }
    for added in &report.added {
        out.push_str(&format!("+ {added}\n"));
    }
    for changed in &report.changed {
        out.push_str(&format!(
            "~ {}\n  → {} ({})\n",
            changed.old, changed.new, changed.stage
        ));
    }
    out.push_str(&format!(
        "{} unchanged, {} removed, {} added, {} changed\n",
        report.unchanged,
        report.removed.len(),
        report.added.len(),
        report.changed.len()
    ));
    out
}

/// The user settings of `profile` (`--profile`), else the user's own; they go under the settings of the project a
/// command opens.
fn user_settings(profile: Option<PathBuf>) -> Result<api::UserSettings, String> {
    let file = match profile {
        Some(dir) => Some(
            Utf8PathBuf::from_path_buf(dir.join(api::USER_SETTINGS))
                .map_err(|p| format!("the profile path {} is not UTF-8", p.display()))?,
        ),
        None => api::user_settings_file(),
    };
    Ok(file.map(api::UserSettings::at).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_leaves_offline_cache_and_timeout_to_the_settings() {
        let cli =
            Cli::try_parse_from(["noesis", "check", "o.ttl"]).unwrap_or_else(|e| panic!("{e}"));
        let Command::Check { open, .. } = cli.command else {
            panic!("check parses as check")
        };
        let options = open.options().unwrap_or_else(|e| panic!("{e}"));
        assert!(!options.offline);
        assert_eq!(options.cache, None);
        assert_eq!(options.timeout, None);
    }

    #[test]
    fn a_profile_takes_the_place_of_the_users_settings_file() {
        let cli = Cli::try_parse_from(["noesis", "stats", "o.ttl", "--profile", "p"])
            .unwrap_or_else(|e| panic!("{e}"));
        let user = user_settings(cli.profile).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            user.path(),
            Some(Utf8Path::new("p").join("settings.toml").as_path())
        );
    }

    #[test]
    fn unknown_format_lists_the_names_the_cli_takes() {
        let error = parse_format("xml").err().unwrap_or_default();
        for name in [
            "ttl",
            "nt",
            "owl",
            "omn",
            "ofn",
            "owx",
            "obo",
            "turtle",
            "n-triples",
        ] {
            assert!(error.contains(name), "{name} in {error}");
        }
        assert_eq!(parse_format("N-Triples"), Ok(Format::NTriples));
    }
}
