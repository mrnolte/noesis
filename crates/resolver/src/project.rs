//! Opening a project: its ontology files and their import closure, loaded in parallel as tasks.
//!
//! Loading goes in waves. Each wave reads the files found so far in parallel: Turtle and RDF/XML only into their
//! syntax tree, which names the imports ([`syntax::SyntaxTree::header`]); the other formats completely, since
//! their readers need no imports. The imports are resolved (catalogs, project files, web), which brings the next
//! wave. At the end the RDF documents are read with the loaded documents of their closure, dependencies first, so
//! that constructs on imported entities map. An import cycle is read without its other members.
//!
//! Every file task is a child of the caller's task group, weighted by the size of its file; cancelling the
//! group stops opening between the steps. The source texts are not mapped here: each document comes with a
//! [`PendingSource`] that its caller maps once the document is usable.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use camino::{Utf8Path, Utf8PathBuf};
use logging::LogValue;
use model::{Editable, Format, LoadError, LoadOptions, ParsedOntology, ReadOnlyReason, detect};
use syntax::{Header, LoadingTree, PendingSource, ReadError, SyntaxLanguage};
use tasks::{Outcome, Task, TaskCtx, TaskError, TaskGroup, TaskKind, Words};

use crate::cache::{Bytes, Cache};
use crate::catalogs::{CatalogFile, Catalogs};
use crate::path::{CATALOG_FILE, absolute, file_path, is_catalog, is_project_path, project_files};
use crate::problem::{Attempt, LoadFailure, Problem, ProblemKind, WebSource};
use crate::web::{Web, WebOptions};

/// How to open a project.
#[derive(Clone, Debug, Default)]
pub struct ProjectOptions {
    /// Absolute file paths excluded as project roots; imports may still load them.
    pub excluded: BTreeSet<Utf8PathBuf>,
    /// Web access for imports.
    pub web: WebOptions,
    /// The cache folder; `None` takes the per-user folder ([`Cache::default_dir`]).
    pub cache: Option<Utf8PathBuf>,
}

/// A loaded project.
#[derive(Debug)]
pub struct Project {
    /// The project folder.
    pub root: Utf8PathBuf,
    /// The loaded documents: the project's files first, then the rest of the closure, each sorted by path.
    pub documents: Vec<LoadedDocument>,
    /// Every import of every loaded document and how it resolved.
    pub imports: Vec<Import>,
    /// What went wrong, sorted by file and line.
    pub problems: Vec<Problem>,
    /// The catalogs read.
    pub catalogs: Vec<CatalogFile>,
}

/// One loaded document.
#[derive(Debug)]
pub struct LoadedDocument {
    /// The absolute path; for a web import the file in the cache.
    pub path: Utf8PathBuf,
    /// Where the document comes from.
    pub origin: Origin,
    /// Whether it may be changed.
    pub editable: Editable,
    /// The components.
    pub parsed: ParsedOntology,
    /// The source text, for Turtle, Manchester and RDF/XML in UTF-8, before its spans are mapped.
    pub source: Option<PendingSource>,
}

/// Where a document comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A file of the project.
    Project,
    /// A file outside the project folder, reached through a catalog.
    External,
    /// The web, through the cache.
    Web(WebSource),
}

/// One import of a loaded document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    /// The importing document.
    pub from: Utf8PathBuf,
    /// The imported IRI.
    pub iri: String,
    /// How it resolved.
    pub resolution: Resolution,
    /// The catalog asked first for it, if a catalog entry sends it to the web, also if nothing came from there: only a
    /// mapping in this catalog takes the import elsewhere for sure.
    pub sent_by: Option<Utf8PathBuf>,
}

/// How an import resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Through a catalog entry.
    Catalog {
        /// The file.
        file: Utf8PathBuf,
        /// The catalog.
        catalog: Utf8PathBuf,
        /// The line of the entry.
        line: usize,
    },
    /// To the project file that declares the IRI as its ontology or version IRI.
    ProjectFile {
        /// The file.
        file: Utf8PathBuf,
    },
    /// The IRI is a `file:` IRI of an existing file.
    File {
        /// The file.
        file: Utf8PathBuf,
    },
    /// From the web, through the cache.
    Web {
        /// The file in the cache.
        file: Utf8PathBuf,
        /// The address fetched: the IRI, or where a catalog sends it; the key under which a reload reuses it.
        fetch: String,
        /// Where it came from.
        source: WebSource,
    },
    /// Not resolved.
    Unresolved {
        /// What was tried.
        attempts: Vec<Attempt>,
    },
}

impl Resolution {
    /// The file the import resolved to.
    pub fn file(&self) -> Option<&Utf8Path> {
        match self {
            Resolution::Catalog { file, .. }
            | Resolution::ProjectFile { file }
            | Resolution::File { file }
            | Resolution::Web { file, .. } => Some(file),
            Resolution::Unresolved { .. } => None,
        }
    }
}

/// Why a project could not be opened at all.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// The path does not exist or cannot be listed.
    #[error("cannot open {path}: {source}")]
    Io {
        /// The path.
        path: Utf8PathBuf,
        /// The error.
        source: io::Error,
    },
    /// There is no per-user cache folder and none was given.
    #[error("there is no cache folder; give one")]
    NoCacheFolder,
    /// The task group was cancelled.
    #[error("opening was cancelled")]
    Cancelled,
}

/// The web access and the loader of the project at `root`, a single file or a folder, with those of `catalog_files`
/// that are catalogs of the project ([`Loader::starts_at`]) and still files: the one setup of opening and reloading.
pub(crate) fn setup(
    options: &ProjectOptions,
    root: Utf8PathBuf,
    single_file: bool,
    catalog_files: impl IntoIterator<Item = impl AsRef<Utf8Path>>,
) -> Result<(Web, Loader), OpenError> {
    let cache = cache_folder(options)?;
    let web = Web::new(Cache::new(cache.clone()), &options.web);
    let mut loader = Loader::new(root, cache);
    loader.single_file = single_file;
    loader.excluded = options.excluded.clone();
    for catalog in catalog_files {
        let catalog = catalog.as_ref();
        if loader.starts_at(catalog) && catalog.is_file() {
            loader.catalogs.load(catalog);
        }
    }
    Ok((web, loader))
}

/// The cache folder of `options`, absolute. What lies in it is never a file of the project, also where the folder is
/// below the project folder: its files are web documents. Compared by its lexical path like every path key here
/// ([`absolute`]): a link or another letter case naming the same folder is not recognised.
pub(crate) fn cache_folder(options: &ProjectOptions) -> Result<Utf8PathBuf, OpenError> {
    let cache = options
        .cache
        .clone()
        .or_else(Cache::default_dir)
        .ok_or(OpenError::NoCacheFolder)?;
    Ok(absolute(&cache).unwrap_or(cache))
}

/// Opens the project in folder `target`, or the single file `target` (its folder is the root then), with the file
/// tasks as children of `group`. Call it outside the I/O pool: it waits for them there.
pub fn open(
    target: &Utf8Path,
    options: &ProjectOptions,
    group: &TaskGroup,
) -> Result<Project, OpenError> {
    let cancelled = |_| OpenError::Cancelled;
    group.checkpoint().map_err(cancelled)?;
    let io_error = |source| OpenError::Io {
        path: target.to_owned(),
        source,
    };
    let target = absolute(target).map_err(io_error)?;
    let meta = fs::metadata(&target).map_err(io_error)?;
    let (root, files, catalog_files) = if meta.is_dir() {
        let (files, catalogs) =
            project_files(&target, &cache_folder(options)?).map_err(io_error)?;
        (target, files, catalogs)
    } else {
        let root = target
            .parent()
            .map(Utf8Path::to_owned)
            .unwrap_or_else(|| target.clone());
        let catalogs = vec![root.join(CATALOG_FILE)];
        (root, vec![target], catalogs)
    };
    let (web, mut loader) = setup(options, root, !meta.is_dir(), &catalog_files)?;
    let files: Vec<Utf8PathBuf> = files
        .into_iter()
        .filter(|file| loader.admits(file))
        .collect();
    let pending: Vec<usize> = files
        .into_iter()
        .map(|file| loader.unit(file, Origin::Project).0)
        .collect();
    loader.close(pending, Vec::new(), &web, group)?;
    loader.read_rdf(group)?;
    Ok(loader.finish())
}

/// The state of one file while loading.
pub(crate) enum State {
    Pending,
    /// Parsed into a syntax tree of a file in the format, with what was read while parsing; read once its closure is
    /// loaded.
    Tree(Box<LoadingTree>, Header, Format),
    Parsed(Arc<ParsedOntology>, Option<PendingSource>),
    /// Loaded before and unchanged: its ontology id, imports and declarations.
    Known(Arc<ParsedOntology>),
    Failed {
        why: LoadFailure,
        line: Option<usize>,
        column: Option<usize>,
    },
}

/// A document loaded before reloading.
#[derive(Clone, Debug)]
pub(crate) struct Before {
    /// Its path then.
    pub(crate) path: Utf8PathBuf,
    /// Its ontology id, imports and declarations, and the state of its file.
    pub(crate) parsed: Arc<ParsedOntology>,
}

pub(crate) struct Unit {
    pub(crate) path: Utf8PathBuf,
    pub(crate) origin: Origin,
    pub(crate) state: State,
    /// The document loaded from it before, when reloading.
    pub(crate) before: Option<Before>,
    /// Why reading it again failed; it keeps the document loaded before.
    pub(crate) failure: Option<State>,
    /// Whether it is read again even if its bytes are as before.
    pub(crate) reread: bool,
    /// What the cache held when its origin was determined, read instead of the file: the file may hold another
    /// version by then, or be gone.
    pub(crate) bytes: Option<Bytes>,
    /// The time its tasks took to read it, for the log.
    took: Duration,
}

impl Unit {
    fn imports(&self) -> Vec<String> {
        match &self.state {
            State::Tree(_, header, _) => header.imports.clone(),
            State::Parsed(parsed, _) | State::Known(parsed) => parsed.imports(),
            State::Pending | State::Failed { .. } => Vec::new(),
        }
    }

    /// What it loaded, as an import of others.
    fn loaded(&self) -> Option<&Arc<ParsedOntology>> {
        match &self.state {
            State::Parsed(parsed, _) | State::Known(parsed) => Some(parsed),
            _ => None,
        }
    }
}

/// Where an import goes while loading.
enum Target {
    Unit {
        unit: usize,
        new: bool,
        via: Via,
    },
    Web {
        fetch: String,
        attempts: Vec<Attempt>,
        /// The catalog nearest to the importing document.
        catalog: Option<Utf8PathBuf>,
        /// The catalog entry that sends the import there.
        entry: Option<(Utf8PathBuf, usize)>,
    },
    Unresolved(Vec<Attempt>),
}

enum Via {
    Catalog { catalog: Utf8PathBuf, line: usize },
    ProjectFile,
    File,
}

struct Edge {
    from: usize,
    iri: String,
    target: Target,
}

pub(crate) struct Loader {
    pub(crate) excluded: BTreeSet<Utf8PathBuf>,
    /// Whether the project is a single file: then it is the project whatever its name.
    pub(crate) single_file: bool,
    pub(crate) root: Utf8PathBuf,
    pub(crate) units: Vec<Unit>,
    pub(crate) by_path: HashMap<Utf8PathBuf, usize>,
    /// The units that stay whether or not an import leads to them.
    pub(crate) kept: BTreeSet<usize>,
    edges: Vec<Edge>,
    /// The unit each web IRI asked for resolved to, under the IRI asked for (not the one after redirects): the one
    /// map from an import to what it loaded.
    pub(crate) fetched: HashMap<String, Result<usize, Attempt>>,
    pub(crate) catalogs: Catalogs,
    /// The cache folder ([`cache_folder`]).
    pub(crate) cache: Utf8PathBuf,
    /// The files that did not load before and are as they were: the log told so then.
    pub(crate) told: BTreeSet<Utf8PathBuf>,
}

impl Loader {
    fn new(root: Utf8PathBuf, cache: Utf8PathBuf) -> Loader {
        Loader {
            cache,
            excluded: BTreeSet::new(),
            single_file: false,
            root,
            units: Vec::new(),
            by_path: HashMap::new(),
            kept: BTreeSet::new(),
            edges: Vec::new(),
            fetched: HashMap::new(),
            catalogs: Catalogs::default(),
            told: BTreeSet::new(),
        }
    }

    /// Reads the units `pending` and resolves their imports and those of `resolve` (units read before), then of
    /// what they reach, wave by wave, until nothing new is reached.
    pub(crate) fn close(
        &mut self,
        mut pending: Vec<usize>,
        mut resolve: Vec<usize>,
        web: &Web,
        group: &TaskGroup,
    ) -> Result<(), OpenError> {
        let cancelled = |_| OpenError::Cancelled;
        let mut project_iris: Option<HashMap<String, usize>> = None;
        while !pending.is_empty() || !resolve.is_empty() {
            self.scan(&pending, group);
            group.checkpoint().map_err(cancelled)?;
            let project_iris = project_iris.get_or_insert_with(|| self.project_iris());
            let mut next = Vec::new();
            let mut web_wanted = BTreeSet::new();
            let resolving: Vec<usize> = pending.iter().chain(&resolve).copied().collect();
            resolve.clear();
            for unit in resolving {
                self.resolve_imports(unit, project_iris, &mut next, &mut web_wanted);
            }
            let wanted: Vec<String> = web_wanted.into_iter().collect();
            let results = run_all(
                group,
                wanted
                    .iter()
                    .map(|iri| {
                        let web = web.clone();
                        let iri = iri.clone();
                        // The size is not known before; a fetch weighs as a small file.
                        (
                            Doing::Fetch(iri.clone()).title(),
                            1,
                            move |cancelled: &dyn Fn() -> bool| web.get_unless(&iri, cancelled),
                        )
                    })
                    .collect(),
            );
            group.checkpoint().map_err(cancelled)?;
            tasks::pause::point("web.answered");
            for (iri, result) in wanted.into_iter().zip(results) {
                let result = result
                    .unwrap_or_else(|message| Err(Attempt::Network { message }))
                    .inspect_err(|why| not_loaded(&iri, None, std::slice::from_ref(why)))
                    .map(|(entry, source)| {
                        let (unit, new) = self.unit(entry.content, Origin::Web(source.clone()));
                        let u = &mut self.units[unit];
                        if new {
                            next.push(unit);
                        }
                        if matches!(u.state, State::Pending) {
                            // Not read yet, also where a catalog reached the cache file first: content and source
                            // belong together.
                            u.bytes = Some(entry.bytes);
                            u.origin = Origin::Web(source);
                        } else if !matches!(u.origin, Origin::Web(_)) {
                            u.origin = Origin::Web(source);
                        }
                        unit
                    });
                self.fetched.insert(iri, result);
            }
            pending = next;
        }
        Ok(())
    }

    /// Resolves the imports of `unit`: new units go to `next`, web IRIs not fetched yet to `web_wanted`.
    fn resolve_imports(
        &mut self,
        unit: usize,
        project_iris: &HashMap<String, usize>,
        next: &mut Vec<usize>,
        web_wanted: &mut BTreeSet<String>,
    ) {
        for iri in self.units[unit].imports() {
            let target = self.resolve(unit, &iri, project_iris);
            match &target {
                Target::Unit {
                    unit: to,
                    new: true,
                    ..
                } => next.push(*to),
                Target::Web { fetch, .. } if !self.fetched.contains_key(fetch) => {
                    web_wanted.insert(fetch.clone());
                }
                Target::Unresolved(attempts) => {
                    not_loaded(&iri, Some(&self.units[unit].path), attempts);
                }
                _ => {}
            }
            self.edges.push(Edge {
                from: unit,
                iri,
                target,
            });
        }
    }

    /// The unit of `path`, added if new.
    pub(crate) fn unit(&mut self, path: Utf8PathBuf, origin: Origin) -> (usize, bool) {
        if let Some(&unit) = self.by_path.get(&path) {
            return (unit, false);
        }
        let unit = self.units.len();
        self.by_path.insert(path.clone(), unit);
        self.units.push(Unit {
            path,
            origin,
            state: State::Pending,
            before: None,
            failure: None,
            reread: false,
            bytes: None,
            took: Duration::ZERO,
        });
        (unit, true)
    }

    /// Reads the units `pending`; a unit loaded before whose file is as it was keeps what it loaded.
    fn scan(&mut self, pending: &[usize], group: &TaskGroup) {
        let jobs = pending
            .iter()
            .map(|&unit| {
                let u = &mut self.units[unit];
                let path = u.path.clone();
                let given = u.bytes.take();
                let before = u
                    .before
                    .as_ref()
                    .filter(|_| !u.reread)
                    .map(|b| Arc::clone(&b.parsed));
                let title = Doing::load(&path);
                let size = match &given {
                    Some(bytes) => u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                    None => fs::metadata(&path).map_or(1, |m| m.len()),
                };
                (title, size.max(1), move |_: &dyn Fn() -> bool| {
                    timed(|| scan(&path, given.as_deref(), before))
                })
            })
            .collect();
        for (&unit, state) in pending.iter().zip(run_all(group, jobs)) {
            self.settle(unit, state, group);
        }
    }

    /// Gives `unit` its new state, as its task in `group` read it; one loaded before that fails to read again keeps
    /// what it loaded.
    fn settle(&mut self, unit: usize, read: Result<(State, Duration), String>, group: &TaskGroup) {
        let (state, took) = read.unwrap_or_else(|message| {
            let failed = State::Failed {
                why: LoadFailure::Task(message),
                line: None,
                column: None,
            };
            (failed, Duration::ZERO)
        });
        let u = &mut self.units[unit];
        u.took += took;
        match &state {
            State::Parsed(parsed, _) => logging::info!(
                "file loaded",
                file = u.path,
                format = parsed.format,
                components = parsed.components.len(),
                took = u.took
            ),
            // A task that was cancelled says nothing about its file.
            State::Failed { why, line, .. } if !group.is_cancelled() => {
                if self.told.contains(&u.path) {
                    logging::debug!(
                        "file still not loaded",
                        file = u.path,
                        line = line,
                        why = why
                    );
                } else {
                    logging::warn!("file not loaded", file = u.path, line = line, why = why);
                }
            }
            _ => {}
        }
        u.state = match (state, &u.before) {
            (failed @ State::Failed { .. }, Some(before)) => {
                u.failure = Some(failed);
                State::Known(Arc::clone(&before.parsed))
            }
            (state, _) => state,
        };
    }

    /// The project files by their ontology and version IRIs; for an IRI declared by several files the one with the
    /// shortest path.
    fn project_iris(&self) -> HashMap<String, usize> {
        let mut iris: HashMap<String, usize> = HashMap::new();
        for (unit, u) in self.units.iter().enumerate() {
            if u.origin != Origin::Project {
                continue;
            }
            let (ontology, version) = match &u.state {
                State::Tree(_, header, _) => (header.ontology.clone(), header.version.clone()),
                State::Parsed(parsed, _) | State::Known(parsed) => parsed.ontology_id(),
                State::Pending | State::Failed { .. } => (None, None),
            };
            for iri in [ontology, version].into_iter().flatten() {
                let shorter = |other: usize| {
                    let (a, b) = (&u.path, &self.units[other].path);
                    (a.as_str().len(), a) < (b.as_str().len(), b)
                };
                match iris.get(&iri) {
                    Some(&other) if !shorter(other) => {}
                    _ => {
                        iris.insert(iri, unit);
                    }
                }
            }
        }
        iris
    }

    /// Resolves the import `iri` of `from`: catalogs, then project files, then the web.
    fn resolve(&mut self, from: usize, iri: &str, project_iris: &HashMap<String, usize>) -> Target {
        let folder = match &self.units[from].origin {
            Origin::Web(_) => self.root.clone(),
            _ => self.units[from]
                .path
                .parent()
                .map_or_else(|| self.root.clone(), Utf8Path::to_owned),
        };
        let chain = self.catalogs.chain(&folder, &self.root);
        let mut attempts = Vec::new();
        for candidate in self.catalogs.candidates(iri, &chain) {
            if let Some(path) = file_path(&candidate.target) {
                let path = absolute(&path).unwrap_or(path);
                if self.is_there(&path) {
                    let origin = self.origin_of(&path);
                    let (unit, new) = self.unit(path, origin);
                    return Target::Unit {
                        unit,
                        new,
                        via: Via::Catalog {
                            catalog: candidate.catalog,
                            line: candidate.line,
                        },
                    };
                }
                attempts.push(Attempt::CatalogTargetMissing {
                    catalog: candidate.catalog,
                    line: candidate.line,
                    target: path,
                });
            } else if is_http(&candidate.target) {
                return Target::Web {
                    fetch: candidate.target,
                    attempts,
                    catalog: chain.first().cloned(),
                    entry: Some((candidate.catalog, candidate.line)),
                };
            }
        }
        if let Some(&unit) = project_iris.get(iri) {
            return Target::Unit {
                unit,
                new: false,
                via: Via::ProjectFile,
            };
        }
        if let Some(path) = file_path(iri) {
            let path = absolute(&path).unwrap_or(path);
            if self.is_there(&path) {
                let origin = self.origin_of(&path);
                let (unit, new) = self.unit(path, origin);
                return Target::Unit {
                    unit,
                    new,
                    via: Via::File,
                };
            }
        }
        if is_http(iri) {
            return Target::Web {
                fetch: iri.to_owned(),
                attempts,
                catalog: chain.first().cloned(),
                entry: None,
            };
        }
        attempts.push(Attempt::NotHttp);
        Target::Unresolved(attempts)
    }

    /// Whether an import can lead to the file `path`: it is there, or its document stays without it.
    fn is_there(&self, path: &Utf8Path) -> bool {
        let kept = |unit: &usize| self.units[*unit].before.is_some();
        path.is_file() || self.by_path.get(path).is_some_and(kept)
    }

    /// Whether `path` is a file the project loads by itself: not excluded, and in a folder project an ontology file
    /// below the root, not in a skipped folder or the cache. Opening and reloading ask only this.
    pub(crate) fn admits(&self, path: &Utf8Path) -> bool {
        !self.excluded.contains(path)
            && (self.single_file
                || (is_project_path(&self.root, path)
                    && !is_catalog(path)
                    && !path.starts_with(&self.cache)))
    }

    /// Whether `path` is a catalog of the project itself, where reading catalogs starts; the others are reached from
    /// these or from documents outside the project. Opening finds the same ones by listing the folder.
    pub(crate) fn starts_at(&self, path: &Utf8Path) -> bool {
        if self.single_file {
            return path == self.root.join(CATALOG_FILE);
        }
        is_catalog(path) && is_project_path(&self.root, path) && !path.starts_with(&self.cache)
    }

    /// Where the file `path` comes from, by its place: below the root, not excluded and not in the cache is the
    /// project.
    pub(crate) fn origin_of(&self, path: &Utf8Path) -> Origin {
        if path.starts_with(&self.root)
            && !self.excluded.contains(path)
            && !path.starts_with(&self.cache)
        {
            Origin::Project
        } else {
            Origin::External
        }
    }

    /// The units each unit imports directly, by unit.
    fn imports_graph(&self) -> Vec<Vec<u32>> {
        let mut next: Vec<Vec<u32>> = vec![Vec::new(); self.units.len()];
        for edge in &self.edges {
            let target = match &edge.target {
                Target::Unit { unit, .. } => Some(*unit),
                Target::Web { fetch, .. } => self
                    .fetched
                    .get(fetch)
                    .and_then(|r| r.as_ref().ok().copied()),
                Target::Unresolved(_) => None,
            };
            if let (Some(target), Some(list)) = (
                target.and_then(|t| u32::try_from(t).ok()),
                next.get_mut(edge.from),
            ) {
                list.push(target);
            }
        }
        next
    }

    /// The units `unit` imports in `graph` ([`imports_graph`](Self::imports_graph)), directly or not; without
    /// itself.
    fn closure(graph: &[Vec<u32>], unit: usize) -> Vec<usize> {
        let mut seen = BTreeSet::from([unit]);
        let mut stack = vec![unit];
        while let Some(u) = stack.pop() {
            for &target in &graph[u] {
                let target = target as usize;
                if seen.insert(target) {
                    stack.push(target);
                }
            }
        }
        seen.remove(&unit);
        seen.into_iter().collect()
    }

    /// Reads the RDF documents parsed into trees, each with the loaded documents of its closure.
    pub(crate) fn read_rdf(&mut self, group: &TaskGroup) -> Result<(), OpenError> {
        loop {
            group.checkpoint().map_err(|_| OpenError::Cancelled)?;
            let trees: Vec<usize> = (0..self.units.len())
                .filter(|&u| matches!(self.units[u].state, State::Tree(..)))
                .collect();
            if trees.is_empty() {
                return Ok(());
            }
            // A unit reads once everything it imports is read, except the members of its own import cycle: they
            // read together, without one another. Someone importing a cycle waits for it.
            let graph = self.imports_graph();
            let part = model::graph::strongly_connected(&graph);
            let closures: HashMap<usize, Vec<usize>> = trees
                .iter()
                .map(|&u| (u, Loader::closure(&graph, u)))
                .collect();
            let ready: Vec<usize> = trees
                .iter()
                .copied()
                .filter(|u| {
                    closures[u].iter().all(|&d| {
                        part[d] == part[*u] || !matches!(self.units[d].state, State::Tree(..))
                    })
                })
                .collect();
            // Cannot be empty: the part read last of a chain imports no other part still to read. Reading all is
            // the safe answer should it be.
            let ready = if ready.is_empty() {
                logging::warn!("no RDF document is ready to read; reading all");
                trees
            } else {
                ready
            };
            let mut jobs = Vec::new();
            for &unit in &ready {
                let imports: Vec<Arc<ParsedOntology>> = closures[&unit]
                    .iter()
                    .filter_map(|&d| self.units[d].loaded().map(Arc::clone))
                    .collect();
                let State::Tree(parsed, _, format) =
                    std::mem::replace(&mut self.units[unit].state, State::Pending)
                else {
                    continue;
                };
                let title = Doing::load(&self.units[unit].path);
                let size = u64::try_from(parsed.tree().text().len())
                    .unwrap_or(u64::MAX)
                    .max(1);
                jobs.push((title, size, move |_: &dyn Fn() -> bool| {
                    timed(|| read(*parsed, format, &imports))
                }));
            }
            for (&unit, state) in ready.iter().zip(run_all(group, jobs)) {
                self.settle(unit, state, group);
            }
        }
    }

    fn finish(self) -> Project {
        let all: BTreeSet<usize> = (0..self.units.len()).collect();
        let (imports, mut problems) = self.report(&all);
        let mut documents = Vec::new();
        for unit in self.units {
            match unit.state {
                State::Parsed(parsed, source) => {
                    let editable = editable(&unit.path, &unit.origin).unwrap_or_default();
                    documents.push(LoadedDocument {
                        path: unit.path,
                        origin: unit.origin,
                        editable,
                        parsed: Arc::unwrap_or_clone(parsed),
                        source,
                    });
                }
                State::Failed { .. } | State::Pending | State::Tree(..) | State::Known(_) => {}
            }
        }
        sort_documents(&mut documents);
        sort_problems(&mut problems);
        Project {
            root: self.root,
            documents,
            imports,
            problems,
            catalogs: self.catalogs.files().cloned().collect(),
        }
    }

    /// The units reached from the project's files through the imports.
    pub(crate) fn reached(&self) -> BTreeSet<usize> {
        let graph = self.imports_graph();
        let mut seen = BTreeSet::new();
        for (unit, u) in self.units.iter().enumerate() {
            if (u.origin == Origin::Project || self.kept.contains(&unit)) && seen.insert(unit) {
                seen.extend(Loader::closure(&graph, unit));
            }
        }
        seen
    }

    /// How the imports of the units `reached` resolved, and the problems of catalogs, imports and the units that
    /// failed to read.
    pub(crate) fn report(&self, reached: &BTreeSet<usize>) -> (Vec<Import>, Vec<Problem>) {
        let mut problems = self.catalogs.check(&self.root);
        // An entry an import resolved through is used, though catalogs asked before it from the project root on map the
        // same: the importing document asks a nearer catalog first.
        let used: BTreeSet<(&Utf8Path, usize)> = self
            .edges
            .iter()
            .filter(|edge| reached.contains(&edge.from))
            .filter_map(|edge| match &edge.target {
                Target::Unit {
                    via: Via::Catalog { catalog, line },
                    ..
                } => Some((catalog.as_path(), *line)),
                Target::Web {
                    entry: Some((catalog, line)),
                    ..
                } => Some((catalog.as_path(), *line)),
                _ => None,
            })
            .collect();
        problems.retain(|problem| {
            !matches!(problem.kind, ProblemKind::CatalogShadowed { .. })
                || problem
                    .line
                    .is_none_or(|line| !used.contains(&(problem.file.as_path(), line)))
        });
        // Validate even unused mappings when their target is loaded: conflicts are project
        // problems, independent of which imports happened to consult the entry.
        for file in self.catalogs.files() {
            let Ok(catalog) = &file.catalog else { continue };
            for entry in &catalog.entries {
                let syntax::CatalogEntryKind::Uri { name, uri } = &entry.kind else {
                    continue;
                };
                let Some(path) = file_path(uri).and_then(|p| absolute(&p).ok()) else {
                    continue;
                };
                let Some(unit) = self.by_path.get(&path).map(|i| &self.units[*i]) else {
                    continue;
                };
                let Some(parsed) = unit.loaded() else {
                    continue;
                };
                let (ontology, version) = parsed.ontology_id();
                let Some(declared) = ontology else { continue };
                if declared != *name && version.as_ref() != Some(name) {
                    problems.push(Problem {
                        kind: ProblemKind::CatalogIriMismatch {
                            iri: name.clone(),
                            declared,
                            target: path,
                        },
                        file: file.path.clone(),
                        line: Some(entry.line),
                        column: None,
                        range: Some(entry.target.clone()),
                    });
                }
            }
        }
        let mut imports = Vec::new();
        // The importers of each web import, by IRI, the file it is reported at and the unit it led to: catalogs may
        // send one IRI to several addresses.
        let mut web: BTreeMap<(String, Utf8PathBuf, usize), (Vec<Utf8PathBuf>, WebSource)> =
            BTreeMap::new();
        for edge in self.edges.iter().filter(|e| reached.contains(&e.from)) {
            let from = &self.units[edge.from].path;
            let resolution = match &edge.target {
                Target::Unit { unit, via, .. } => {
                    let file = self.units[*unit].path.clone();
                    match via {
                        Via::Catalog { catalog, line } => Resolution::Catalog {
                            file,
                            catalog: catalog.clone(),
                            line: *line,
                        },
                        Via::ProjectFile => Resolution::ProjectFile { file },
                        Via::File => Resolution::File { file },
                    }
                }
                Target::Web {
                    fetch,
                    attempts,
                    catalog,
                    ..
                } => match self.fetched.get(fetch) {
                    Some(Ok(unit)) => {
                        let u = &self.units[*unit];
                        let Origin::Web(source) = &u.origin else {
                            continue;
                        };
                        let place = catalog.clone().unwrap_or_else(|| from.clone());
                        let (importers, _) = web
                            .entry((edge.iri.clone(), place, *unit))
                            .or_insert_with(|| (Vec::new(), source.clone()));
                        if !importers.contains(from) {
                            importers.push(from.clone());
                        }
                        Resolution::Web {
                            file: u.path.clone(),
                            fetch: fetch.clone(),
                            source: source.clone(),
                        }
                    }
                    Some(Err(attempt)) => {
                        let mut attempts = attempts.clone();
                        attempts.push(attempt.clone());
                        Resolution::Unresolved { attempts }
                    }
                    None => Resolution::Unresolved {
                        attempts: attempts.clone(),
                    },
                },
                Target::Unresolved(attempts) => Resolution::Unresolved {
                    attempts: attempts.clone(),
                },
            };
            if let Resolution::Unresolved { attempts } = &resolution {
                problems.push(Problem {
                    kind: ProblemKind::ImportUnresolved {
                        iri: edge.iri.clone(),
                        attempts: attempts.clone(),
                    },
                    file: from.clone(),
                    line: None,
                    column: None,
                    range: None,
                });
            }
            imports.push(Import {
                from: from.clone(),
                iri: edge.iri.clone(),
                resolution,
                sent_by: match &edge.target {
                    Target::Web {
                        catalog,
                        entry: Some(_),
                        ..
                    } => catalog.clone(),
                    _ => None,
                },
            });
        }
        for ((iri, file, _), (importers, source)) in web {
            problems.push(Problem {
                kind: ProblemKind::NoLocalCopy {
                    iri,
                    importers,
                    source,
                },
                file,
                line: None,
                column: None,
                range: None,
            });
        }
        for (unit, u) in self.units.iter().enumerate() {
            let failed = match (&u.state, &u.failure) {
                (_, Some(failure)) => failure,
                (failed @ State::Failed { .. }, None) => failed,
                _ => continue,
            };
            let State::Failed { why, line, column } = failed else {
                continue;
            };
            if reached.contains(&unit) {
                problems.push(Problem {
                    kind: ProblemKind::LoadFailed { why: why.clone() },
                    file: u.path.clone(),
                    line: *line,
                    column: *column,
                    range: None,
                });
            }
        }
        (imports, problems)
    }
}

/// Sorts loaded documents: the project's files first, then the rest of the closure, each by path.
pub(crate) fn sort_documents(documents: &mut [LoadedDocument]) {
    documents.sort_by(|a, b| {
        let rank = |d: &LoadedDocument| d.origin != Origin::Project;
        (rank(a), &a.path).cmp(&(rank(b), &b.path))
    });
}

/// Sorts problems by file and line.
pub(crate) fn sort_problems(problems: &mut [Problem]) {
    problems.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
}

/// What became of a unit after reading: a loaded document, if it loaded.
pub(crate) fn loaded_document(unit: Unit) -> Option<LoadedDocument> {
    match unit.state {
        State::Parsed(parsed, source) => {
            let editable = editable(&unit.path, &unit.origin).unwrap_or_default();
            Some(LoadedDocument {
                path: unit.path,
                origin: unit.origin,
                editable,
                parsed: Arc::unwrap_or_clone(parsed),
                source,
            })
        }
        _ => None,
    }
}

/// Whether the document at `path` from `origin` may be changed, as its place and its file say now; an error if the
/// file says nothing.
pub fn editable(path: &Utf8Path, origin: &Origin) -> io::Result<Editable> {
    let mut editable = Editable::default();
    match origin {
        Origin::Project => {
            if fs::metadata(path)?.permissions().readonly() {
                editable.insert(ReadOnlyReason::WriteProtected);
            }
        }
        Origin::External | Origin::Web(_) => editable.insert(ReadOnlyReason::OutsideProject),
    }
    Ok(editable)
}

pub(crate) fn is_http(iri: &str) -> bool {
    iri.starts_with("http://") || iri.starts_with("https://")
}

/// Reads `path`, or the bytes `given` for it, as far as possible without its imports. With what it loaded `before`, a
/// file that is as it was keeps it.
fn scan(path: &Utf8Path, given: Option<&[u8]>, before: Option<Arc<ParsedOntology>>) -> State {
    let bytes = match given.map_or_else(|| fs::read(path).map(Cow::Owned), |b| Ok(b.into())) {
        Ok(bytes) => bytes,
        Err(err) => {
            logging::debug!("the system does not read a file", file = path, why = err);
            return State::Failed {
                why: LoadFailure::Unreadable(err.to_string()),
                line: None,
                column: None,
            };
        }
    };
    if let Some(before) = before
        && before.file.matches(&bytes)
    {
        return State::Known(before);
    }
    let extension = path.extension();
    let Some(format) = detect(&bytes, extension) else {
        return failed(&bytes, LoadError::UnknownFormat);
    };
    let language = SyntaxLanguage::for_format(format);
    match (language, std::str::from_utf8(&bytes)) {
        // Read block by block; the tree follows with the mapping.
        (Some(SyntaxLanguage::Functional), Ok(text)) => {
            let (parsed, source) = syntax::read_functional_pending(text);
            State::Parsed(Arc::new(ParsedOntology { format, ..parsed }), Some(source))
        }
        (Some(language), Ok(text)) => {
            match logging::span!("syntax_parse")
                .in_scope(|| syntax::parse_for_loading(language, text))
            {
                Ok(loading) if format.is_rdf() => {
                    let header = loading.tree().header();
                    State::Tree(Box::new(loading), header, format)
                }
                Ok(loading) => read(loading, format, &[]),
                Err(err) => State::Failed {
                    why: err.into(),
                    line: None,
                    column: None,
                },
            }
        }
        _ => {
            let options = LoadOptions {
                format: Some(format),
                extension,
                imports: &[],
            };
            match logging::span!("horned_read").in_scope(|| syntax::load(&bytes, &options)) {
                Ok(parsed) => State::Parsed(Arc::new(parsed), None),
                Err(err) => failed(&bytes, err),
            }
        }
    }
}

/// Reads `loading`, the text of a file in `format` as parsed for loading: the syntax reader knows the grammar, the
/// file its format (N-Triples reads with the Turtle grammar).
fn read(loading: LoadingTree, format: Format, imports: &[Arc<ParsedOntology>]) -> State {
    let imports: Vec<&ParsedOntology> = imports.iter().map(Arc::as_ref).collect();
    // A clone of the rope; copied as a whole only if reading fails.
    let text = loading.tree().text().clone();
    match syntax::read_loading_pending(loading, &imports) {
        Ok((parsed, source)) => {
            State::Parsed(Arc::new(ParsedOntology { format, ..parsed }), Some(source))
        }
        Err(ReadError::Load(err)) => failed(text.to_string().as_bytes(), err),
        Err(ReadError::Parse(err)) => State::Failed {
            why: err.into(),
            line: None,
            column: None,
        },
    }
}

fn failed(bytes: &[u8], err: LoadError) -> State {
    let (line, column) = match &err {
        LoadError::Parse {
            offset: Some(offset),
            ..
        } => {
            let end = usize::try_from(*offset)
                .unwrap_or(usize::MAX)
                .min(bytes.len());
            let before = String::from_utf8_lossy(&bytes[..end]);
            let start = before.rfind('\n').map_or(0, |i| i + 1);
            (
                Some(before.matches('\n').count() + 1),
                Some(before[start..].chars().count() + 1),
            )
        }
        _ => (None, None),
    };
    State::Failed {
        why: err.into(),
        line,
        column,
    }
}

/// What a task of the resolver does: the origin of its title ([`Words::origin`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doing {
    /// Reads the file or address with this name.
    Load(String),
    /// Fetches this address.
    Fetch(String),
}

impl Doing {
    fn load(path: &Utf8Path) -> Words {
        Doing::Load(path.file_name().unwrap_or(path.as_str()).to_owned()).title()
    }

    pub(crate) fn title(self) -> Words {
        let text = match &self {
            Doing::Load(name) => format!("Load {name}"),
            Doing::Fetch(address) => format!("Fetch {address}"),
        };
        Words::with_origin(text, self)
    }
}

/// What `read` gives, and the time it took.
fn timed(read: impl FnOnce() -> State) -> (State, Duration) {
    let start = Instant::now();
    let state = read();
    (state, start.elapsed())
}

/// A closure run as a loading task; it is told how to see whether the task was cancelled.
struct Job<F> {
    title: Words,
    work: F,
}

impl<F, T> Task for Job<F>
where
    F: FnOnce(&dyn Fn() -> bool) -> T + Send + 'static,
    T: Send + 'static,
{
    type Output = Mutex<Option<T>>;

    fn title(&self) -> Words {
        self.title.clone()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Load
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.checkpoint()?;
        ctx.indeterminate();
        Ok(Mutex::new(Some((self.work)(&|| ctx.is_cancelled()))))
    }
}

/// Runs `jobs` (title, weight, work) as children of `group` in parallel and returns their results in order.
pub(crate) fn run_all<F, T>(group: &TaskGroup, jobs: Vec<(Words, u64, F)>) -> Vec<Result<T, String>>
where
    F: FnOnce(&dyn Fn() -> bool) -> T + Send + 'static,
    T: Send + 'static,
{
    let handles: Vec<_> = jobs
        .into_iter()
        .map(|(title, weight, work)| group.submit(Job { title, work }, weight))
        .collect();
    handles
        .into_iter()
        .map(|handle| match handle.wait() {
            Outcome::Done(result) => result
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
                .ok_or_else(|| "the task result was taken".to_owned()),
            Outcome::Failed(message) => Err(message.to_string()),
            Outcome::Cancelled => Err("cancelled".to_owned()),
            Outcome::Pending | Outcome::Partial(_) => Err("the task did not end".to_owned()),
        })
        .collect()
}

impl LogValue for Doing {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // The name of a file, or an address.
            Doing::Load(name) => {
                f.write_str("Load ")?;
                Utf8Path::new(name).log(f)
            }
            Doing::Fetch(address) => {
                f.write_str("Fetch ")?;
                logging::iri(address).log(f)
            }
        }
    }
}

/// Tells the log that the import `iri` of `file` is not loaded. Offline, nothing else is to be expected.
fn not_loaded(iri: &str, file: Option<&Utf8Path>, why: &[Attempt]) {
    let iri = logging::iri(iri);
    if why
        .iter()
        .any(|attempt| matches!(attempt, Attempt::Offline))
    {
        logging::info!("an import is not loaded", iri = iri, file = file, why = why);
    } else {
        logging::warn!("an import is not loaded", iri = iri, file = file, why = why);
    }
}
