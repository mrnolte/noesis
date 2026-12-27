//! Reloading a project after its files changed.
//!
//! The loader starts with the documents loaded before, unchanged. Only the files that changed are read again, new
//! project files and files that failed before are read, and catalogs are read again; then every import is resolved
//! anew, which costs no parse. Ontologies an import now reaches are loaded, those nothing reaches any more go. A
//! file whose bytes are as before is not read again; a deleted file and a new one with its bytes are a
//! move, also when only the new one was reported, and so is a file whose name changed in letter case alone where the
//! volume ignores case, whatever its bytes. A file loaded before that fails to read again keeps its document and is
//! reported; a deleted one the user has open keeps it too, whether or not an import still leads to it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use model::{ContentHash, Editable, ParsedOntology};
use tasks::TaskGroup;

use crate::cache::CacheEntry;
use crate::catalogs::CatalogFile;
use crate::path::{CATALOG_FILE, absolute, project_files};
use crate::problem::{Problem, WebSource};
use crate::project::{
    Before, Import, LoadedDocument, Loader, OpenError, Origin, ProjectOptions, Resolution, State,
    cache_folder, editable, loaded_document, setup, sort_documents, sort_problems,
};
use crate::spelling::{Disk, Spelling, covers};

/// A document loaded before.
#[derive(Clone, Debug)]
pub struct Known {
    /// Its file.
    pub path: Utf8PathBuf,
    /// Where it comes from.
    pub origin: Origin,
    /// Its ontology id, imports and declarations (other components may be left out), and the state of its file:
    /// what resolving imports and reading the files that import it need.
    pub parsed: Arc<ParsedOntology>,
}

/// What was loaded before: the starting point of [`reload`].
#[derive(Clone, Debug)]
pub struct Previous {
    /// The project folder.
    pub root: Utf8PathBuf,
    /// The file a project opened as a single file was opened from: new files in its folder do not join it, and the
    /// file itself comes back once it is there again, also after it was gone; `None` for a project folder.
    pub single_file: Option<Utf8PathBuf>,
    /// The documents loaded.
    pub known: Vec<Known>,
    /// How the imports resolved; web imports are not fetched again.
    pub imports: Vec<Import>,
    /// What was fetched anew since, by the address fetched ([`Resolution::Web::fetch`]): imports fetching it take
    /// this result, wherever its redirects led before.
    pub refreshed: BTreeMap<String, (CacheEntry, WebSource)>,
    /// The catalogs read; those outside the project are read again only where something still leads to them.
    pub catalogs: Vec<Utf8PathBuf>,
    /// The project files that failed to load: they are tried again.
    pub failed: Vec<Utf8PathBuf>,
    /// Files of documents read again even if their bytes are as before: their unsaved changes are discarded
    /// (the user took the external changes).
    pub reread: BTreeSet<Utf8PathBuf>,
    /// Files of documents whose content is kept as it is although they changed, or are gone under another name: documents
    /// with unsaved changes. Their imports resolve as before. One renamed in letter case alone still moves.
    pub keep: BTreeSet<Utf8PathBuf>,
    /// Files of documents of the project that stay in it, also where the project leaves their files out by now:
    /// whatever their files hold, so that what is unsaved can still be saved or undone.
    pub held: BTreeSet<Utf8PathBuf>,
    /// Files of documents kept as they are when their files are gone: documents the user has open. One whose bytes are
    /// in a new file moved there all the same.
    pub open: BTreeSet<Utf8PathBuf>,
}

/// A file renamed with its bytes kept or in letter case alone, or one whose role changed where it is: the document stays,
/// with the place and role of its path now. One renamed in case alone may be in [`Reload::changed`] too, by its new path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    /// The file before.
    pub from: Utf8PathBuf,
    /// The file now.
    pub to: Utf8PathBuf,
    /// Where it comes from now: a file moved into the project folder is a project file, one moved out of it is
    /// external.
    pub origin: Origin,
    /// Whether it may be changed now, by its origin and file.
    pub editable: Editable,
}

/// What reloading found.
#[derive(Debug, Default)]
pub struct Reload {
    /// Documents loaded before whose files changed, read again; sorted like [`Project::documents`](crate::Project).
    pub changed: Vec<LoadedDocument>,
    /// New documents: new project files, files that loaded now, newly imported ontologies; sorted the same way.
    pub added: Vec<LoadedDocument>,
    /// Files of documents loaded before that are gone or that nothing imports any more, sorted.
    pub removed: Vec<Utf8PathBuf>,
    /// Files renamed, and files whose role changed in place (`from` is `to`), sorted.
    pub moved: Vec<Moved>,
    /// Every import of every loaded document and how it resolved, as after opening.
    pub imports: Vec<Import>,
    /// What went wrong, as after opening.
    pub problems: Vec<Problem>,
    /// The catalogs read.
    pub catalogs: Vec<CatalogFile>,
}

/// Reloads the project `previous` after the files or folders `changed` changed (created, written, deleted,
/// renamed), with the file tasks as children of `group`. Call it outside the I/O pool: it waits for them there.
pub fn reload(
    previous: Previous,
    changed: &BTreeSet<Utf8PathBuf>,
    options: &ProjectOptions,
    group: &TaskGroup,
) -> Result<Reload, OpenError> {
    group.checkpoint().map_err(|_| OpenError::Cancelled)?;
    let root = previous.root;
    let changed: BTreeSet<Utf8PathBuf> = changed
        .iter()
        .chain(previous.refreshed.values().map(|(entry, _)| &entry.content))
        .map(|path| absolute(path).unwrap_or_else(|_| path.clone()))
        .collect();
    let (reread, keep, held, open) = (previous.reread, previous.keep, previous.held, previous.open);
    let told: BTreeSet<Utf8PathBuf> = previous
        .failed
        .iter()
        .filter(|path| !reread.contains(*path) && !covers(&changed, path))
        .cloned()
        .collect();
    let mut spelling = Spelling::new(&root, Disk);
    let files = || {
        let known = previous.known.iter();
        known.filter(|known| !matches!(known.origin, Origin::Web(_)))
    };
    let respelt = spelling.concerned(files().map(|known| known.path.as_path()), &changed);
    let affected = |path: &Utf8Path| {
        !keep.contains(path)
            && (reread.contains(path) || respelt.contains(path) || covers(&changed, path))
    };
    // What lies under the changed paths; a single file is the project whatever else changed.
    let mut candidates: BTreeSet<Utf8PathBuf> = BTreeSet::new();
    let mut catalog_files: BTreeSet<Utf8PathBuf> = previous.catalogs.into_iter().collect();
    let cache = cache_folder(options)?;
    if let Some(file) = &previous.single_file {
        let file = absolute(file).unwrap_or_else(|_| file.clone());
        if file.is_file() {
            candidates.insert(file);
        }
        catalog_files.insert(root.join(CATALOG_FILE));
    }
    for path in changed.iter().filter(|_| previous.single_file.is_none()) {
        if path.is_dir() && path.starts_with(&root) {
            if let Ok((ontologies, catalogs)) = project_files(path, &cache) {
                candidates.extend(ontologies);
                catalog_files.extend(catalogs);
            }
        } else if path.is_file() {
            candidates.insert(path.clone());
            catalog_files.insert(path.clone());
        }
    }
    // One name for each new file and catalog: the one it has.
    let aliases = {
        let names = files().map(|known| &known.path).chain(&candidates);
        let names = names.chain(&catalog_files).chain(&previous.failed);
        spelling.aliases(names.map(Utf8PathBuf::as_path))
    };
    let real = |path: Utf8PathBuf| aliases.get(&path).cloned().unwrap_or(path);
    candidates = candidates.into_iter().map(real).collect();
    let catalog_files: BTreeSet<Utf8PathBuf> = catalog_files.into_iter().map(real).collect();
    let (web, mut loader) = setup(
        options,
        root.clone(),
        previous.single_file.is_some(),
        &catalog_files,
    )?;

    loader.told = told;

    // A document goes along to the name its file has now, also one whose content is kept: written by its old name, the
    // file would get that back. Not if the project does not take the file by that name, or another document has it already
    // (a catalog may spell a file in its own way). It then answers for the file, which is no new one.
    let mut renames: BTreeMap<Utf8PathBuf, Utf8PathBuf> = BTreeMap::new();
    let mut answered: BTreeSet<Utf8PathBuf> = BTreeSet::new();
    {
        let known: BTreeSet<&Utf8Path> = previous.known.iter().map(|k| k.path.as_path()).collect();
        for path in files().map(|known| &known.path) {
            let Some(now) = aliases.get(path) else {
                continue;
            };
            if !known.contains(now.as_path()) && answered.insert(now.clone()) && loader.admits(now)
            {
                renames.insert(path.clone(), now.clone());
            }
        }
    }
    candidates.retain(|path| !answered.contains(path));

    // A renamed file may be reported under its new name first. The old one is gone then, whether reported or not. Only
    // files of the project's folder are looked for: elsewhere a missing one may be out of reach (a network folder).
    let renamed: BTreeSet<Utf8PathBuf> = {
        let known: BTreeSet<&Utf8Path> = previous.known.iter().map(|k| k.path.as_path()).collect();
        let new = || {
            candidates
                .iter()
                .filter(|path| !known.contains(path.as_path()) && loader.admits(path))
        };
        let unreported: Vec<&Known> = match new().next() {
            None => Vec::new(),
            Some(_) => previous
                .known
                .iter()
                .filter(|k| !matches!(k.origin, Origin::Web(_)) && k.path.starts_with(&loader.root))
                .filter(|k| !affected(&k.path) && !keep.contains(&k.path) && !k.path.is_file())
                .collect(),
        };
        let hashes = match unreported[..] {
            [] => HashMap::new(),
            _ => by_hash(new()),
        };
        unreported
            .into_iter()
            .filter(|known| hashes.contains_key(&known.parsed.file.hash))
            .map(|known| known.path.clone())
            .collect()
    };

    // The documents loaded before: those under a changed path are read again, unless they are gone.
    let mut gone: Vec<Known> = Vec::new();
    let mut pending = Vec::new();
    let mut resolve = Vec::new();
    let mut moved = Vec::new();
    for mut known in previous.known {
        let read_again = affected(&known.path);
        if (read_again || renamed.contains(&known.path)) && !known.path.is_file() {
            gone.push(known);
            continue;
        }
        let forced = reread.contains(&known.path);
        let from = known.path.clone();
        let now = renames.remove(&from);
        let read_again = read_again || (now.is_some() && !keep.contains(&from));
        known.path = now.unwrap_or(known.path);
        // The role of a file follows from its place now, not from what it was (an exclusion changed), unless it is held.
        if !matches!(known.origin, Origin::Web(_)) {
            let origin = match &known.origin {
                Origin::Project if held.contains(&from) => Origin::Project,
                _ => loader.origin_of(&known.path),
            };
            if origin != known.origin || known.path != from {
                moved.push(Moved {
                    from: from.clone(),
                    to: known.path.clone(),
                    editable: editable(&known.path, &origin).unwrap_or_default(),
                    origin: origin.clone(),
                });
                known.origin = origin;
            }
        }
        let unit = loader.known(known, from);
        loader.units[unit].reread = forced;
        if read_again {
            pending.push(unit);
        } else {
            resolve.push(unit);
        }
    }

    // New project files: under a changed path, or failed before.
    let failed = previous.failed.into_iter().map(real);
    candidates.extend(failed.filter(|path| path.is_file() && !answered.contains(path)));
    candidates.retain(|path| !loader.by_path.contains_key(path) && loader.admits(path));

    // A gone file whose bytes are in a new one moved there.
    if !gone.is_empty() {
        let places = places_alike(&gone, by_hash(&candidates));
        let mut left = Vec::new();
        for (known, place) in gone.into_iter().zip(places) {
            let Some(path) = place else {
                left.push(known);
                continue;
            };
            candidates.remove(&path);
            let origin = match &known.origin {
                Origin::Web(web) => Origin::Web(web.clone()),
                _ => loader.origin_of(&path),
            };
            moved.push(Moved {
                from: known.path.clone(),
                editable: editable(&path, &origin).unwrap_or_default(),
                to: path.clone(),
                origin: origin.clone(),
            });
            // Its role follows from its new place.
            let from = known.path;
            let now = Known {
                path,
                origin,
                parsed: known.parsed,
            };
            let unit = loader.known(now, from);
            resolve.push(unit);
        }
        gone = left;
    }
    // What is open stays, and imports still lead to it; without one its tab holds the only copy.
    let (stay, gone): (Vec<Known>, Vec<Known>) = gone
        .into_iter()
        .partition(|known| open.contains(&known.path));
    for known in stay {
        let from = known.path.clone();
        let unit = loader.known(known, from);
        loader.kept.insert(unit);
        resolve.push(unit);
    }
    for path in candidates {
        let (unit, new) = loader.unit(path, Origin::Project);
        if new {
            pending.push(unit);
        }
    }

    for (fetch, (entry, source)) in previous.refreshed {
        let (unit, new) = loader.unit(entry.content, Origin::Web(source.clone()));
        if new {
            pending.push(unit);
        } else {
            loader.units[unit].origin = Origin::Web(source);
        }
        loader.units[unit].bytes = Some(entry.bytes);
        loader.fetched.insert(fetch, Ok(unit));
    }
    // Web imports resolved before are not fetched again: under the address fetched, and under the address a redirect
    // ended at, which an import added now may name.
    let Loader {
        fetched, by_path, ..
    } = &mut loader;
    let before = || {
        previous
            .imports
            .iter()
            .filter_map(|import| match &import.resolution {
                Resolution::Web {
                    file,
                    fetch,
                    source,
                } => Some((*by_path.get(file)?, fetch, source)),
                _ => None,
            })
    };
    for (unit, fetch, _) in before() {
        fetched.entry(fetch.clone()).or_insert(Ok(unit));
    }
    for (unit, _, source) in before() {
        fetched.entry(source.iri.clone()).or_insert(Ok(unit));
    }

    loader.close(pending, resolve, &web, group)?;
    loader.read_rdf(group)?;

    let reached = loader.reached();
    let (imports, mut problems) = loader.report(&reached);
    let catalogs = loader.catalogs.files().cloned().collect();
    let mut out = Reload {
        imports,
        catalogs,
        removed: gone.into_iter().map(|known| known.path).collect(),
        ..Reload::default()
    };
    for (index, unit) in loader.units.into_iter().enumerate() {
        let reach = reached.contains(&index);
        match (&unit.before, &unit.state) {
            (Some(before), _) if !reach => out.removed.push(before.path.clone()),
            (Some(_), State::Parsed(..)) => out.changed.extend(loaded_document(unit)),
            (Some(_), _) => {}
            (None, _) if reach => out.added.extend(loaded_document(unit)),
            (None, _) => {}
        }
    }
    out.moved = moved
        .into_iter()
        .filter(|moved| !out.removed.contains(&moved.from))
        .collect();
    sort_documents(&mut out.changed);
    sort_documents(&mut out.added);
    out.removed.sort();
    out.moved.sort_by(|a, b| a.from.cmp(&b.from));
    sort_problems(&mut problems);
    out.problems = problems;
    Ok(out)
}

/// The files `paths` that can be read by their bytes, those alike in the order given.
fn by_hash<'a>(
    paths: impl IntoIterator<Item = &'a Utf8PathBuf>,
) -> HashMap<ContentHash, Vec<Utf8PathBuf>> {
    let mut hashes: HashMap<ContentHash, Vec<Utf8PathBuf>> = HashMap::new();
    for path in paths {
        if let Ok(bytes) = fs::read(path) {
            let alike = hashes.entry(ContentHash::of(&bytes)).or_default();
            alike.push(path.clone());
        }
    }
    hashes
}

/// For each of `gone` the file of `hashes` with its bytes, each file for one: first to those whose name and folders
/// above it are the same the furthest up, as in a folder that was renamed, then what is left in its order.
fn places_alike(
    gone: &[Known],
    mut hashes: HashMap<ContentHash, Vec<Utf8PathBuf>>,
) -> Vec<Option<Utf8PathBuf>> {
    let mut places = vec![None; gone.len()];
    let depth = |known: &Known| match hashes.contains_key(&known.parsed.file.hash) {
        true => known.path.components().count(),
        false => 0,
    };
    let deepest = gone.iter().map(depth).max().unwrap_or(0);
    for same in (0..=deepest).rev() {
        for (known, place) in gone.iter().zip(&mut places) {
            if place.is_some() {
                continue;
            }
            let alike = hashes.get_mut(&known.parsed.file.hash);
            *place = alike.and_then(|alike| {
                let mut paths = alike.iter();
                let at = paths.position(|path| same_end(&known.path, path) >= same)?;
                Some(alike.remove(at))
            });
        }
    }
    places
}

/// How many names at the end of `a` and `b` are the same.
fn same_end(a: &Utf8Path, b: &Utf8Path) -> usize {
    let (a, b) = (a.components().rev(), b.components().rev());
    a.zip(b).take_while(|(a, b)| a == b).count()
}

impl Loader {
    /// The unit of the document `known` loaded before, at its path now; `from` was its path then.
    fn known(&mut self, known: Known, from: Utf8PathBuf) -> usize {
        let (unit, _) = self.unit(known.path.clone(), known.origin);
        let u = &mut self.units[unit];
        u.state = State::Known(Arc::clone(&known.parsed));
        u.before = Some(Before {
            path: from,
            parsed: known.parsed,
        });
        unit
    }
}
