//! Watching the files of a project.
//!
//! [`Watcher`] watches the project folder and the loaded files outside it with `notify` and hands the changed paths
//! on in bundles: once 200 ms pass without a further event, at the latest 2 s after the first ([`Debouncer`]). Only
//! paths count, not the kinds of events, which differ between the systems (a rename comes as a pair or as delete and
//! create, editors save through a temporary file); [`reload`](crate::reload) decides by path and content what
//! changed. A Git checkout thus comes as one bundle. Each bundle also names the other changed paths below the
//! project folder (any file, not in a skipped folder), for the file tree of the Project tool window.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use camino::{Utf8Path, Utf8PathBuf};
use logging::LogValue;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::path::{is_listed, is_project_path};

/// How long no further event must come before a bundle is handed on.
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// How long a bundle waits at most after its first event, while events keep coming.
pub const MAX_DELAY: Duration = Duration::from_secs(2);

/// Collects changed paths into bundles: due once `quiet` passed after the last event, or `max` after the first.
#[derive(Debug)]
pub struct Debouncer<T = Utf8PathBuf> {
    quiet: Duration,
    max: Duration,
    paths: BTreeSet<T>,
    /// The times of the first and the last event of the bundle.
    times: Option<(Instant, Instant)>,
}

impl<T: Ord> Debouncer<T> {
    /// An empty debouncer.
    pub fn new(quiet: Duration, max: Duration) -> Debouncer<T> {
        Debouncer {
            quiet,
            max,
            paths: BTreeSet::new(),
            times: None,
        }
    }

    /// Records that `path` changed at `now`.
    pub fn add(&mut self, path: T, now: Instant) {
        self.paths.insert(path);
        self.times = Some(match self.times {
            Some((first, _)) => (first, now),
            None => (now, now),
        });
    }

    /// When the bundle is due; `None` without one.
    pub fn deadline(&self) -> Option<Instant> {
        self.times
            .map(|(first, last)| (last + self.quiet).min(first + self.max))
    }

    /// The bundle, if it is due at `now`; it starts anew.
    pub fn take(&mut self, now: Instant) -> Option<BTreeSet<T>> {
        if self.deadline()? > now {
            return None;
        }
        self.times = None;
        Some(std::mem::take(&mut self.paths))
    }
}

/// One bundle of changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The changed paths that concern the loaded project: its ontology files and catalogs, folders below the root,
    /// the watched files outside it. What [`reload`](crate::reload) takes.
    pub paths: BTreeSet<Utf8PathBuf>,
    /// All changed paths below the root that are not in a skipped folder: what the file tree shows. After lost
    /// events the root itself: its whole tree may have changed. External files occur only in `paths`.
    pub listed: BTreeSet<Utf8PathBuf>,
    /// The changed paths among the noted ones ([`Watcher::note`]), also in skipped folders, e.g. the project
    /// settings in `.noesis/`; a noted file counts as changed when a folder above it below the root changed.
    pub noted: BTreeSet<Utf8PathBuf>,
}

/// A changed path, whether it concerns the loaded project and whether the file tree shows it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Changed {
    path: Utf8PathBuf,
    project: bool,
    listed: bool,
    noted: bool,
}

/// Why watching could not start.
#[derive(Debug, thiserror::Error)]
pub enum WatchError {
    /// The system refused to watch.
    #[error("cannot watch {path}: {source}")]
    Notify {
        /// The folder.
        path: Utf8PathBuf,
        /// The error.
        source: notify::Error,
    },
    /// The thread of the watcher did not start.
    #[error("cannot start the watcher thread: {0}")]
    Thread(#[from] std::io::Error),
}

/// What the watcher passes on.
#[derive(Debug, Default)]
struct Filter {
    root: Utf8PathBuf,
    /// The loaded files outside the project folder.
    files: BTreeSet<Utf8PathBuf>,
    /// The watched folders whose resolved path differs from the one given, as (resolved, given), longest first:
    /// macOS reports changes under the resolved path (`/var/folders` is `/private/var/folders`).
    aliases: Vec<(Utf8PathBuf, Utf8PathBuf)>,
    /// Files below the root whose changes are reported whatever the folder.
    noted: BTreeSet<Utf8PathBuf>,
}

/// The resolved path of `folder` (symlinks followed) if it differs from `folder`; a Windows path with its
/// `\\?\` prefix is no alias (no event names it).
fn alias(folder: &Utf8Path) -> Option<(Utf8PathBuf, Utf8PathBuf)> {
    let resolved = Utf8PathBuf::from_path_buf(folder.as_std_path().canonicalize().ok()?).ok()?;
    (resolved != folder && !resolved.as_str().starts_with(r"\\?\"))
        .then(|| (resolved, folder.to_owned()))
}

impl Filter {
    /// `path` under the path as given, if an event named it under the resolved one.
    fn given(&self, path: Utf8PathBuf) -> Utf8PathBuf {
        for (resolved, given) in &self.aliases {
            if let Ok(rest) = path.strip_prefix(resolved) {
                return if rest.as_str().is_empty() {
                    given.clone()
                } else {
                    given.join(rest)
                };
            }
        }
        path
    }

    /// The aliases of the root and of `folders`, longest resolved path first (nested folders).
    fn set_aliases<'a>(&mut self, folders: impl IntoIterator<Item = &'a Utf8PathBuf>) {
        let mut aliases: Vec<_> = folders
            .into_iter()
            .filter_map(|folder| alias(folder))
            .chain(alias(&self.root))
            .collect();
        aliases.sort_by_key(|(resolved, _)| std::cmp::Reverse(resolved.as_str().len()));
        self.aliases = aliases;
    }

    /// Whether a change of `path` concerns the project: a project file or a folder below the root, or a watched file
    /// outside it. A path that is gone may have been a folder whatever its name (`modules.v1`), so it counts as one;
    /// a deleted other file then costs a reload that finds nothing to do.
    fn wants(&self, path: &Utf8Path) -> bool {
        if self.files.contains(path) {
            return true;
        }
        if path == self.root || !path.starts_with(&self.root) {
            return false;
        }
        if is_project_path(&self.root, path) {
            return true;
        }
        // A folder below the root, unless it is a skipped one or in one.
        let folder = path.is_dir() || !path.exists();
        folder && is_project_path(&self.root, &path.join("x.ttl"))
    }

    /// What a change of `path`, as an event names it, concerns: the noted files it touches, and the path itself if
    /// the project or the file tree cares.
    fn classify(&self, path: Utf8PathBuf) -> Vec<Changed> {
        let path = self.given(path);
        let mut out: Vec<Changed> = self
            .noted(&path)
            .into_iter()
            .map(|noted| Changed {
                path: noted,
                project: false,
                listed: false,
                noted: true,
            })
            .collect();
        let project = self.wants(&path);
        let listed = self.lists(&path);
        if project || listed {
            out.push(Changed {
                path,
                project,
                listed,
                noted: false,
            });
        }
        out
    }

    /// Everything watched, for when events were lost: the root (its files and its tree), the files outside it and
    /// the noted ones.
    fn scope(&self) -> Vec<Changed> {
        let root = Changed {
            path: self.root.clone(),
            project: true,
            listed: true,
            noted: false,
        };
        let files = self.files.iter().map(|path| Changed {
            path: path.clone(),
            project: true,
            listed: false,
            noted: false,
        });
        let noted = self.noted.iter().map(|path| Changed {
            path: path.clone(),
            project: false,
            listed: false,
            noted: true,
        });
        std::iter::once(root).chain(files).chain(noted).collect()
    }

    /// What `event` concerns.
    fn route(&self, event: notify::Event) -> Vec<Changed> {
        let mut out = Vec::new();
        if event.need_rescan() {
            out.extend(self.scope());
        }
        if matches!(event.kind, EventKind::Access(_)) {
            return out;
        }
        for path in event.paths {
            if let Ok(path) = Utf8PathBuf::from_path_buf(path) {
                out.extend(self.classify(path));
            }
        }
        out
    }

    /// Whether `path` shows in the file tree: below the root, not in a skipped folder.
    fn lists(&self, path: &Utf8Path) -> bool {
        path != self.root && is_listed(&self.root, path)
    }

    /// The noted files that a change of `path` concerns: the file itself, or the ones in a folder `path` below the
    /// root (created, deleted or renamed as a whole).
    fn noted(&self, path: &Utf8Path) -> Vec<Utf8PathBuf> {
        if path == self.root {
            return Vec::new();
        }
        self.noted
            .iter()
            .filter(|noted| noted.starts_with(path))
            .cloned()
            .collect()
    }
}

/// Watches a project folder recursively and loaded files outside it, and calls a function with each bundle of
/// changed paths on a thread of its own. Watching ends when it is dropped.
pub struct Watcher {
    watcher: RecommendedWatcher,
    filter: Arc<Mutex<Filter>>,
    /// The folders of the files outside, with the number of files in each.
    folders: BTreeMap<Utf8PathBuf, usize>,
}

impl Watcher {
    /// Starts watching `root` and the files `outside` it; `on_change` gets each bundle.
    pub fn new(
        root: &Utf8Path,
        outside: impl IntoIterator<Item = Utf8PathBuf>,
        on_change: impl FnMut(Changes) + Send + 'static,
    ) -> Result<Watcher, WatchError> {
        let mut filter = Filter {
            root: root.to_owned(),
            ..Filter::default()
        };
        filter.set_aliases([]);
        let filter = Arc::new(Mutex::new(filter));
        let (sender, receiver) = mpsc::channel::<Changed>();
        let events = Arc::clone(&filter);
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let event = match event {
                    Ok(event) => event,
                    Err(err) => {
                        logging::warn!(
                            "the system does not tell of changed files",
                            why = Watching(&err)
                        );
                        return;
                    }
                };
                let filter = events.lock().unwrap_or_else(PoisonError::into_inner);
                for changed in filter.route(event) {
                    let _ = sender.send(changed);
                }
            })
            .map_err(|source| WatchError::Notify {
                path: root.to_owned(),
                source,
            })?;
        watcher
            .watch(root.as_std_path(), RecursiveMode::Recursive)
            .map_err(|source| WatchError::Notify {
                path: root.to_owned(),
                source,
            })?;
        thread::Builder::new()
            .name("file-watcher".to_owned())
            .spawn(move || bundle(&receiver, on_change))?;
        let mut out = Watcher {
            watcher,
            filter,
            folders: BTreeMap::new(),
        };
        out.watch_files(outside);
        Ok(out)
    }

    /// Reports changes of the files `paths` below the project folder in [`Changes::noted`], also in skipped
    /// folders (the project settings), instead of the ones so far.
    pub fn note(&mut self, paths: impl IntoIterator<Item = Utf8PathBuf>) {
        let mut filter = self.filter.lock().unwrap_or_else(PoisonError::into_inner);
        let noted = paths
            .into_iter()
            .filter(|path| path.starts_with(&filter.root))
            .collect();
        filter.noted = noted;
    }

    /// Watches the files `outside` the project folder instead of the ones so far (after reloading: imports added and
    /// gone). A folder that cannot be watched is logged; its files then go unnoticed.
    ///
    /// The filter changes first, under its lock; the folders are watched after, without it: watching waits for the
    /// thread that delivers the events, and that thread takes the lock for each event.
    pub fn watch_files(&mut self, outside: impl IntoIterator<Item = Utf8PathBuf>) {
        let mut folders: BTreeMap<Utf8PathBuf, usize> = BTreeMap::new();
        {
            let mut filter = self.filter.lock().unwrap_or_else(PoisonError::into_inner);
            let files: BTreeSet<Utf8PathBuf> = outside
                .into_iter()
                .filter(|file| !file.starts_with(&filter.root))
                .collect();
            for file in &files {
                if let Some(folder) = file.parent() {
                    *folders.entry(folder.to_owned()).or_default() += 1;
                }
            }
            filter.set_aliases(folders.keys());
            filter.files = files;
        }
        for folder in self.folders.keys().filter(|f| !folders.contains_key(*f)) {
            if let Err(err) = self.watcher.unwatch(folder.as_std_path()) {
                logging::debug!(
                    "cannot stop watching a folder",
                    folder = folder,
                    why = Watching(&err)
                );
            }
        }
        for folder in folders.keys().filter(|f| !self.folders.contains_key(*f)) {
            if let Err(err) = self
                .watcher
                .watch(folder.as_std_path(), RecursiveMode::NonRecursive)
            {
                logging::warn!(
                    "cannot watch the folder of an import",
                    folder = folder,
                    why = Watching(&err)
                );
            }
        }
        self.folders = folders;
    }
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher")
            .field("folders", &self.folders)
            .finish_non_exhaustive()
    }
}

/// Collects the paths from `receiver` into bundles for `on_change`, until the watcher is dropped.
fn bundle(receiver: &mpsc::Receiver<Changed>, mut on_change: impl FnMut(Changes)) {
    let mut debouncer = Debouncer::new(DEBOUNCE, MAX_DELAY);
    loop {
        let next = match debouncer.deadline() {
            Some(deadline) => {
                receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
            None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(path) => debouncer.add(path, Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if let Some(bundle) = debouncer.take(Instant::now()) {
            logging::debug!("files changed on disk", count = bundle.len());
            let mut changes = Changes::default();
            for Changed {
                path,
                project,
                listed,
                noted,
            } in bundle
            {
                if noted {
                    changes.noted.insert(path.clone());
                }
                if listed {
                    changes.listed.insert(path.clone());
                }
                if project {
                    changes.paths.insert(path);
                }
            }
            on_change(changes);
        }
    }
}

/// An error of the file watching for the log.
struct Watching<'a>(&'a notify::Error);

impl LogValue for Watching<'_> {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0.kind {
            notify::ErrorKind::Io(err) => err.log(f),
            notify::ErrorKind::PathNotFound => f.write_str("the folder is not there"),
            notify::ErrorKind::WatchNotFound => f.write_str("it was not watched"),
            notify::ErrorKind::MaxFilesWatch => f.write_str("the system watches no more files"),
            notify::ErrorKind::InvalidConfig(_) => f.write_str("the system takes no such watching"),
            notify::ErrorKind::Generic(_) => f.write_str(logging::HIDDEN),
        }
    }
}

impl LogValue for WatchError {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WatchError::Notify { path, source } => {
                path.log(f)?;
                f.write_str(": ")?;
                Watching(source).log(f)
            }
            WatchError::Thread(err) => err.log(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that does not exist on this machine, so that every path below it is gone.
    fn gone_root() -> Utf8PathBuf {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().join("p"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        drop(dir);
        root
    }

    fn event(kind: EventKind, paths: &[&Utf8Path]) -> notify::Event {
        paths.iter().fold(notify::Event::new(kind), |event, path| {
            event.add_path(path.as_std_path().to_owned())
        })
    }

    #[test]
    fn deleted_folder_with_a_dot_reloads() {
        let root = gone_root();
        let filter = Filter {
            root: root.clone(),
            ..Filter::default()
        };
        for name in ["modules.v1", "modules", "a.ttl"] {
            let path = root.join(name);
            let routed = filter.route(event(
                EventKind::Remove(notify::event::RemoveKind::Any),
                &[&path],
            ));
            assert_eq!(
                routed,
                vec![Changed {
                    path,
                    project: true,
                    listed: true,
                    noted: false,
                }],
                "{name}"
            );
        }
        let skipped = root.join(".git").join("objects.v1");
        let routed = filter.route(event(
            EventKind::Remove(notify::event::RemoveKind::Any),
            &[&skipped],
        ));
        assert!(routed.is_empty(), "{routed:?}");
    }

    #[test]
    fn rescan_reaches_external_files_and_the_tree() {
        let root = gone_root();
        let outside = Utf8PathBuf::from("/imports/o.ttl");
        let settings = root.join(".noesis").join("settings.toml");
        let filter = Filter {
            root: root.clone(),
            files: BTreeSet::from([outside.clone()]),
            noted: BTreeSet::from([settings.clone()]),
            ..Filter::default()
        };
        let lost = notify::Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);
        let mut routed = filter.route(lost);
        routed.sort();
        let mut expected = vec![
            Changed {
                path: root,
                project: true,
                listed: true,
                noted: false,
            },
            Changed {
                path: outside,
                project: true,
                listed: false,
                noted: false,
            },
            Changed {
                path: settings,
                project: false,
                listed: false,
                noted: true,
            },
        ];
        expected.sort();
        assert_eq!(routed, expected);
    }

    #[test]
    fn resolved_paths_are_reported_as_given() {
        let filter = Filter {
            root: Utf8PathBuf::from("/var/p"),
            files: BTreeSet::from([Utf8PathBuf::from("/imports/o.ttl")]),
            aliases: vec![
                ("/private/var/p".into(), "/var/p".into()),
                ("/real/imports".into(), "/imports".into()),
            ],
            noted: BTreeSet::new(),
        };
        assert_eq!(
            filter.given("/private/var/p/a.ttl".into()),
            Utf8PathBuf::from("/var/p/a.ttl")
        );
        assert_eq!(
            filter.given("/private/var/p".into()),
            Utf8PathBuf::from("/var/p")
        );
        assert_eq!(
            filter.given("/real/imports/o.ttl".into()),
            Utf8PathBuf::from("/imports/o.ttl")
        );
        assert!(filter.wants(&filter.given("/private/var/p/a.ttl".into())));
        assert!(filter.wants(&filter.given("/real/imports/o.ttl".into())));
        // Neither under an alias nor below the root: as it came, and not wanted.
        assert_eq!(
            filter.given("/private/var/q/a.ttl".into()),
            Utf8PathBuf::from("/private/var/q/a.ttl")
        );
        assert!(!filter.wants(&filter.given("/private/var/q/a.ttl".into())));
    }
}
