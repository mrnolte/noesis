//! Test helpers shared by all crates: the corpus manifest and paths, generated benchmark data and the regression
//! check of the nightly run. Dev-dependency only.
//!
//! The corpus lives in `corpus/` (see `corpus/README.md`); `corpus/manifest.tsv` lists every file. Third-party
//! files are not committed but fetched by `just fetch` (group `small`) or `just fetch-all` (group `large`).
//! The helpers panic with a clear message instead of returning errors, since they only run inside tests.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

pub mod bench;
pub mod compare;
pub mod data_view_bench;
pub mod http;
pub mod large_project;
mod log_text;
pub mod stages;

pub use log_text::LogText;

use std::fmt;
use std::path::{Path, PathBuf};

/// The corpus directory (`<repository>/corpus`).
pub fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

/// `ok` corpus files that Horned-OWL cannot read, with the name of their reproduction. Each one has a minimal
/// reproduction in `../horned-owl-repros/`. Tests that load the corpus skip them, and
/// fail as soon as one of them loads, so an upstream fix is noticed and the entry removed.
pub const KNOWN_HORNED_GAPS: &[(&str, &str)] = &[];

/// The reproduction name if `entry` is in [`KNOWN_HORNED_GAPS`].
pub fn known_horned_gap(entry: &Entry) -> Option<&'static str> {
    KNOWN_HORNED_GAPS
        .iter()
        .find(|(path, _)| *path == entry.path)
        .map(|(_, repro)| *repro)
}

/// What reading a corpus file should give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// The file is valid.
    Ok,
    /// The file is deliberately broken.
    ParseError,
}

/// Which fetch run provides a corpus file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// `just fetch`; used by CI.
    Small,
    /// `just fetch-all`; nightly runs.
    Large,
}

impl Group {
    /// The command that provides the files of this group.
    pub fn fetch_command(self) -> &'static str {
        match self {
            Group::Small => "just fetch",
            Group::Large => "just fetch-all",
        }
    }
}

/// One row of `corpus/manifest.tsv`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Path relative to the corpus directory, with `/` separators.
    pub path: String,
    /// Format name as in the manifest: `rdfxml`, `turtle`, `manchester`, `functional`, `owlxml`, `catalog`
    /// or `text`.
    pub format: String,
    /// Whether the file is valid or deliberately broken.
    pub expect: Expect,
    /// `local` (committed), `copy:<path>` or the download URL.
    pub source: String,
    /// The fetch group.
    pub group: Group,
}

impl Entry {
    /// Absolute path of the file.
    pub fn file(&self) -> PathBuf {
        corpus_dir().join(&self.path)
    }

    /// The file extension, if any.
    pub fn extension(&self) -> Option<&str> {
        let name = self.path.rsplit('/').next()?;
        name.rsplit_once('.').map(|(_, ext)| ext)
    }

    /// Whether the file is an ontology (not a catalog or a text file).
    pub fn is_ontology(&self) -> bool {
        !matches!(self.format.as_str(), "catalog" | "text")
    }

    /// Whether the file is committed rather than fetched or copied.
    pub fn is_local(&self) -> bool {
        self.source == "local"
    }

    /// Whether the file is a byte-for-byte copy of another entry, there for a project that imports it: a test that
    /// checks files one by one learns nothing new from it.
    pub fn is_copy(&self) -> bool {
        self.source.starts_with("copy:")
    }

    /// Reads the file.
    ///
    /// # Panics
    ///
    /// If the file is missing (with a hint to run the fetch command of its group) or cannot be read.
    pub fn read(&self) -> Vec<u8> {
        let file = self.file();
        match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && !self.is_local() => panic!(
                "corpus file `{}` is missing: run `{}` first",
                self.path,
                self.group.fetch_command()
            ),
            Err(err) => panic!("cannot read corpus file `{}`: {err}", file.display()),
        }
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.path)
    }
}

/// All rows of `corpus/manifest.tsv`, in file order.
///
/// # Panics
///
/// If the manifest cannot be read or a row is malformed.
pub fn manifest() -> Vec<Entry> {
    let file = corpus_dir().join("manifest.tsv");
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(err) => panic!("cannot read `{}`: {err}", file.display()),
    };
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .skip(1) // header
        .map(parse_row)
        .collect()
}

/// The entries of `group` that are ontologies, in manifest order.
pub fn ontologies(group: Group) -> Vec<Entry> {
    manifest()
        .into_iter()
        .filter(|entry| entry.group == group && entry.is_ontology())
        .collect()
}

/// The entry for `path` (relative to the corpus directory).
///
/// # Panics
///
/// If the manifest has no such entry.
pub fn entry(path: &str) -> Entry {
    match manifest().into_iter().find(|entry| entry.path == path) {
        Some(entry) => entry,
        None => panic!("`{path}` is not in corpus/manifest.tsv"),
    }
}

/// Panics with a hint to fetch the corpus if any file of `entries` is missing.
pub fn require_present(entries: &[Entry]) {
    let missing: Vec<&Entry> = entries.iter().filter(|e| !e.file().is_file()).collect();
    if let Some(first) = missing.first() {
        let names: Vec<&str> = missing.iter().map(|e| e.path.as_str()).collect();
        panic!(
            "{} corpus file(s) missing, run `{}` first: {}",
            missing.len(),
            first.group.fetch_command(),
            names.join(", ")
        );
    }
}

/// Whether every file of `entries` is present. If not, prints which are missing and the command that fetches
/// them, and returns `false`: benchmarks skip inputs that are not fetched instead of failing.
pub fn present(entries: &[Entry]) -> bool {
    let missing: Vec<&Entry> = entries.iter().filter(|e| !e.file().is_file()).collect();
    if let Some(first) = missing.first() {
        let names: Vec<&str> = missing.iter().map(|e| e.path.as_str()).collect();
        eprintln!(
            "skipped, run `{}` first: {}",
            first.group.fetch_command(),
            names.join(", ")
        );
    }
    missing.is_empty()
}

fn parse_row(line: &str) -> Entry {
    let columns: Vec<&str> = line.split('\t').collect();
    let [path, format, expect, source, _sha256, _license, group] = columns[..] else {
        panic!("malformed row in corpus/manifest.tsv (expected 7 columns): {line}");
    };
    let expect = match expect {
        "ok" => Expect::Ok,
        "parse-error" => Expect::ParseError,
        other => panic!("unknown `expect` value `{other}` in corpus/manifest.tsv: {line}"),
    };
    let group = match group {
        "small" => Group::Small,
        "large" => Group::Large,
        other => panic!("unknown `group` value `{other}` in corpus/manifest.tsv: {line}"),
    };
    Entry {
        path: path.to_owned(),
        format: format.to_owned(),
        expect,
        source: source.to_owned(),
        group,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_has_rows_of_both_groups() {
        let entries = manifest();
        assert!(entries.iter().any(|e| e.group == Group::Small));
        assert!(entries.iter().any(|e| e.group == Group::Large));
        assert!(entries.iter().any(|e| e.expect == Expect::ParseError));
    }

    /// Files of `dir` (relative to the corpus, `/`-separated), without the fetched files, the files that describe
    /// the corpus itself and the project state that the app writes into `.noesis/`.
    fn corpus_files(dir: &Path, found: &mut Vec<String>) {
        let root = corpus_dir();
        for entry in std::fs::read_dir(dir).expect("corpus directory reads") {
            let path = entry.expect("corpus entry").path();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            let relative = path
                .strip_prefix(&root)
                .expect("inside the corpus")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if relative != "fetched" && name.as_deref() != Some(".noesis") {
                    corpus_files(&path, found);
                }
            } else if !["README.md", "manifest.tsv", "fetch.sh"].contains(&relative.as_str())
                // A download or copy that `fetch.sh` has not finished yet.
                && !relative.ends_with(".part")
            {
                found.push(relative);
            }
        }
    }

    #[test]
    fn manifest_lists_every_corpus_file() {
        let listed: Vec<String> = manifest().into_iter().map(|e| e.path).collect();
        let mut files = Vec::new();
        corpus_files(&corpus_dir(), &mut files);
        let mut missing: Vec<String> = files
            .into_iter()
            .filter(|file| !listed.contains(file))
            .collect();
        missing.sort();
        assert!(
            missing.is_empty(),
            "not in corpus/manifest.tsv (stray local files count too): {missing:#?}"
        );
    }

    #[test]
    fn entry_extension() {
        let e = entry("edge-cases/ttl/bom.ttl");
        assert_eq!(e.extension(), Some("ttl"));
        assert!(e.is_ontology());
        assert!(e.is_local());
    }
}
