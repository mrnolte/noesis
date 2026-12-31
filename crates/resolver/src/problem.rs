//! What loading a project finds wrong: typed problems with the place they belong to. `api` turns them into
//! diagnostics with rule ids.

use std::ops::Range;
use std::time::SystemTime;

use camino::Utf8PathBuf;
use logging::LogValue;

/// A problem found while loading a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What is wrong.
    pub kind: ProblemKind,
    /// The file the problem belongs to: a catalog, or the document that imports or failed to load.
    pub file: Utf8PathBuf,
    /// The line in `file`, counted from 1, if the resolver knows it (catalog entries, parse errors).
    pub line: Option<usize>,
    /// The column in `file`, counted from 1 in characters, if the resolver knows it (parse errors with a byte
    /// offset; for catalog entries `api` takes it from `range`).
    pub column: Option<usize>,
    /// The byte range in `file` (catalog entries: the target attribute value).
    pub range: Option<Range<usize>>,
}

/// The kinds of [`Problem`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    /// One catalog maps an IRI to different targets; its first entry wins.
    CatalogDuplicate {
        /// The mapped IRI.
        iri: String,
        /// The other entry's line in this catalog.
        other_line: usize,
        /// The other entry's target token.
        other_range: Range<usize>,
        /// The conflicting targets, normalized to absolute IRIs.
        targets: [String; 2],
    },
    /// One catalog maps an IRI to the same target again; the later entry has no effect.
    CatalogRepeated {
        /// The mapped IRI.
        iri: String,
        /// The line of the first entry with this mapping in this catalog.
        other_line: usize,
        /// The first entry's target token.
        other_range: Range<usize>,
    },
    /// Different catalogs map the same IRI to different targets.
    CatalogConflict {
        /// The mapped IRI.
        iri: String,
        /// The other catalog.
        other: Utf8PathBuf,
        /// Its entry's line.
        other_line: usize,
        /// The other entry's target token.
        other_range: Range<usize>,
        /// The conflicting targets, normalized to absolute IRIs.
        targets: [String; 2],
    },
    /// A catalog target declares another ontology IRI; it is still loaded.
    CatalogIriMismatch {
        /// The mapped IRI.
        iri: String,
        /// The declared ontology IRI.
        declared: String,
        /// The target file.
        target: Utf8PathBuf,
    },
    /// The file could not be read or loaded as a whole (unreadable, or a syntax error).
    LoadFailed {
        /// What went wrong.
        why: LoadFailure,
    },
    /// The catalog is not a well-formed OASIS catalog.
    CatalogUnreadable {
        /// What is wrong.
        problem: syntax::CatalogProblem,
    },
    /// A `uri` entry maps to a file that does not exist, or a `nextCatalog` names a missing catalog
    /// (`catalog.target-missing`).
    CatalogTargetMissing {
        /// The mapped IRI; `None` for `nextCatalog`.
        name: Option<String>,
        /// The missing file.
        target: Utf8PathBuf,
    },
    /// A `rewriteURI` entry rewrites to a folder that does not exist (`catalog.rewrite-target-missing`).
    CatalogRewriteTargetMissing {
        /// The rewritten start of IRIs.
        start: String,
        /// The missing folder.
        folder: Utf8PathBuf,
    },
    /// A `uri` entry is never used, because a catalog consulted before maps the same IRI to the same file
    /// (`catalog.shadowed`).
    CatalogShadowed {
        /// The IRI.
        iri: String,
        /// The catalog with the entry that is used.
        by: Utf8PathBuf,
        /// Its line.
        by_line: usize,
    },
    /// An import that does not resolve (`import.unresolved`).
    ImportUnresolved {
        /// The imported IRI.
        iri: String,
        /// What was tried, in order.
        attempts: Vec<Attempt>,
    },
    /// An import resolved only from the web or the web cache (`catalog.no-local-copy`).
    NoLocalCopy {
        /// The imported IRI.
        iri: String,
        /// The documents that import it.
        importers: Vec<Utf8PathBuf>,
        /// Where the content came from.
        source: WebSource,
    },
}

/// Why a file did not load.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LoadFailure {
    /// It could not be read at all (`project.unreadable`), with what the system says.
    #[error("{0}")]
    Unreadable(String),
    /// The task that read it failed, with what it says.
    #[error("{0}")]
    Task(String),
    /// The reader rejected it.
    #[error(transparent)]
    Load(#[from] model::LoadError),
    /// The parser failed.
    #[error(transparent)]
    Parse(#[from] syntax::ParseError),
}

/// One failed step of resolving an import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// A catalog entry maps the IRI to a file that does not exist.
    CatalogTargetMissing {
        /// The catalog.
        catalog: Utf8PathBuf,
        /// The line of the entry.
        line: usize,
        /// The missing file.
        target: Utf8PathBuf,
    },
    /// The IRI is neither a file nor an HTTP(S) IRI.
    NotHttp,
    /// Offline and not in the cache.
    Offline,
    /// The server answered with this status.
    Http {
        /// The HTTP status code.
        status: u16,
    },
    /// The request failed (no network, timeout, TLS).
    Network {
        /// What went wrong.
        message: String,
    },
}

/// Where the content of a web import came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebSource {
    /// The IRI after redirects: the cache key.
    pub iri: String,
    /// When the content was fetched.
    pub fetched: SystemTime,
    /// When the server last gave or confirmed this content, as the cache knew when it was taken from there.
    pub checked: SystemTime,
    /// How it was obtained this time.
    pub how: Obtained,
}

impl WebSource {
    /// Whether the content is past its validity and its server did not confirm it.
    pub fn stale(&self) -> bool {
        self.how == Obtained::Cached { stale: true }
    }
}

/// How the content of a web import was obtained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obtained {
    /// Downloaded now.
    Fetched,
    /// The cache was confirmed by a conditional request (HTTP 304).
    Revalidated,
    /// Taken from the cache without a confirmation by the server: still valid, or offline, or the server did not
    /// answer with the content or a confirmation of it.
    Cached {
        /// Whether the entry is older than its validity.
        stale: bool,
    },
}

impl LogValue for LoadFailure {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadFailure::Unreadable(_) => f.write_str("the file cannot be read"),
            LoadFailure::Task(_) => f.write_str("the task that reads it failed"),
            LoadFailure::Load(err) => err.log(f),
            LoadFailure::Parse(err) => err.log(f),
        }
    }
}

impl LogValue for Attempt {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Attempt::CatalogTargetMissing { line, target, .. } => {
                target.log(f)?;
                write!(f, " of line {line} of the catalog is missing")
            }
            Attempt::NotHttp => f.write_str("no address of the web"),
            Attempt::Offline => f.write_str("offline"),
            Attempt::Http { status } => write!(f, "status {status}"),
            Attempt::Network { .. } => f.write_str("no connection"),
        }
    }
}
