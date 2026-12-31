//! The Project tool window: the files of the project folder one level at a time,
//! each sorted into folders, ontologies, catalogs and other files, ontologies with their loaded document.
//!
//! Files opened and added: what dropped paths are ([`inspect`]), the text of a file for
//! the text tab and writing it back ([`read`], [`write`]), and copying files and folders into the project
//! ([`AddPlan`], carried out by a task of the core).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;

use camino::{Utf8Component, Utf8Path, Utf8PathBuf};
use commands::save::FileVersion;
use model::{ContentHash, Snapshot};
use resolver::{FileKind, SKIPPED_FOLDERS, file_kind};
use serde::{Deserialize, Serialize};
use specta::Type;
use tasks::TaskError;

use crate::dto::{DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::message::{Message, foreign};
use crate::project::{Origin, ProjectState};
use crate::refusal::system_error;

/// What an entry of the file tree is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Type)]
pub enum FileEntryKind {
    /// A folder.
    Folder,
    /// An ontology file by its extension (`Format::extensions`).
    Ontology,
    /// A catalog.
    Catalog,
    /// Any other file.
    Other,
}

/// One file or folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FileEntry {
    /// The file name.
    pub name: String,
    /// The path relative to the project folder, with `/`.
    pub path: String,
    /// Where a new item beside this file or inside this folder belongs.
    pub new_file_folder: String,
    /// What it is.
    pub kind: FileEntryKind,
    /// The loaded document of an ontology file; `None` if it is not loaded (e.g. it could not be read, or the
    /// project is one file).
    pub doc: Option<DocIdDto>,
    /// Whether its document may be changed; `false` without one.
    pub editable: bool,
    /// Whether its document is the current ontology.
    pub current: bool,
    /// Whether a folder has an entry the tree shows; it opens only then.
    pub has_children: bool,
}

/// One level of the file tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FileList {
    /// The revision the documents are of.
    pub revision: RevisionDto,
    /// The folder, relative to the project folder with `/`; `""` for the project folder.
    pub folder: String,
    /// Its entries: folders first, then files, each by name ignoring case. Empty if the folder is gone.
    pub entries: Vec<FileEntry>,
}

/// What opening a file shows: a loaded ontology in its view, any other file as text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum FileTarget {
    /// The file is the loaded document `doc`.
    Document {
        /// The document.
        doc: crate::dto::DocIdDto,
    },
    /// Any other file: its text tab, by the path text tabs go by (relative to the project folder with `/` if it lies
    /// in it, else absolute).
    Text {
        /// The path.
        path: String,
    },
}

/// The document of `documents` at the place `path`, else the path of the text tab of `path`.
pub(crate) fn target(
    root: &Utf8Path,
    documents: &[crate::project::DocumentRecord],
    path: &Utf8Path,
) -> FileTarget {
    let path = root.join(path);
    match documents
        .iter()
        .find(|d| crate::paths::same_location(&d.path, &path))
    {
        Some(d) => FileTarget::Document { doc: d.id.into() },
        None => FileTarget::Text {
            path: crate::paths::shown(root, &path),
        },
    }
}

/// Where a file of the project is in the file tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FilePath {
    /// The paths of the folders from the top down to the file, which is the last; each relative to the project
    /// folder with `/`, as [`FileEntry::path`].
    pub path: Vec<String>,
    /// The place of each among the entries of the folder before (the first among those of the project folder), for
    /// loading the page that holds it.
    pub places: Vec<u32>,
}

/// The files whose names contain a text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FileMatches {
    /// The revision the documents are of.
    pub revision: RevisionDto,
    /// How many files match in all.
    pub total: u32,
    /// The first matches, by path.
    pub entries: Vec<FileEntry>,
}

/// The largest file the text tab opens.
pub const TEXT_LIMIT: u64 = 20 * 1024 * 1024;

/// A path dropped on the window, as the core sees it; the UI decides nothing by
/// extensions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PathInfo {
    /// The path as given.
    pub path: String,
    /// The file or folder name.
    pub name: String,
    /// What it is; a path that does not exist counts as another file.
    pub kind: FileEntryKind,
    /// Its path relative to the project folder with `/`, if it is inside it; never for a project of one file,
    /// which new files do not join.
    pub relative: Option<String>,
    /// Its loaded document, for an ontology file of the project.
    pub doc: Option<DocIdDto>,
}

/// What [`Core::inspect_paths`](crate::Core::inspect_paths) found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct InspectedPaths {
    /// Whether files can be added to the project („Copy into Project“): not to a project of one file.
    pub addable: bool,
    /// The paths in the order given.
    pub paths: Vec<PathInfo>,
}

/// The text of a file for the text tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FileText {
    /// The path as given.
    pub path: String,
    /// The text.
    pub text: String,
    /// The hash of the bytes read, for [`Core::write_file`](crate::Core::write_file).
    pub hash: String,
}

/// What to do when a copied file or folder has the name of one in the target folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum CopyPolicy {
    /// Replace the file; a folder is copied into the one there, replacing files of the same name.
    Replace,
    /// Copy under a free name: `name (2).ttl`.
    KeepBoth,
    /// Leave it out.
    Skip,
}

/// A file or folder to copy into the project and what to do on a conflict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AddSource {
    /// The absolute path of the file or folder.
    pub path: String,
    /// What to do if its name is taken in the target folder.
    pub policy: CopyPolicy,
    /// With [`CopyPolicy::Replace`] of a file: the version of the file there the user agreed to replace, as
    /// [`AddConflict::version`] gave it. A file there in another version stays and the source is
    /// [skipped](SkipReason::TargetChanged). Without it, the version found when the copy is planned.
    pub confirmed: Option<crate::save::FileVersionDto>,
}

/// A source whose name is taken in the target folder: what the question before copying is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct AddConflict {
    /// The source it is about, as an index into the sources asked about.
    pub source: u32,
    /// The name taken.
    pub name: String,
    /// What is there now: the version of a file, `None` for a folder (or anything else that is no file).
    pub version: Option<crate::save::FileVersionDto>,
}

/// A file or folder copied into the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct AddedFile {
    /// The source as given.
    pub source: String,
    /// Where it went, relative to the project folder with `/`; `None` if it was skipped.
    pub path: Option<String>,
    /// What inside it was not copied, and why.
    pub skipped: Vec<SkippedEntry>,
}

/// An entry of a copied folder that was not copied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SkippedEntry {
    /// Its path as found in the source.
    pub path: String,
    /// Why.
    pub reason: SkipReason,
    /// More about it: why it cannot be read, or where it should have gone.
    pub detail: Option<Message>,
}

/// Why an entry was not copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum SkipReason {
    /// A link to a folder: folders behind links are not entered, as the file search does not either.
    FolderLink,
    /// It could not be read.
    Unreadable,
    /// Its target appeared while copying; it was not overwritten.
    TargetExists,
    /// The file it was to replace is no longer the one the user agreed to replace; it stays.
    TargetChanged,
    /// Its target lies behind a link in the project folder, which may lead out of it; nothing was written there.
    LinkedTarget,
}

/// The documents of the project's own files by path.
struct Docs<'a> {
    snapshot: &'a Snapshot,
    listed: Listed,
    by_path: HashMap<&'a Utf8Path, model::DocId>,
}

impl<'a> Docs<'a> {
    fn new(state: &'a ProjectState, snapshot: &'a Snapshot) -> Docs<'a> {
        let by_path = state
            .documents
            .iter()
            .filter(|info| info.origin == Origin::Project)
            .map(|info| (info.path.as_path(), info.id))
            .collect();
        Docs {
            snapshot,
            listed: Listed::of(state),
            by_path,
        }
    }

    fn entry(&self, root: &Utf8Path, path: &Utf8Path, folder: bool) -> FileEntry {
        let kind = if folder {
            FileEntryKind::Folder
        } else {
            match file_kind(path) {
                FileKind::Ontology => FileEntryKind::Ontology,
                FileKind::Catalog => FileEntryKind::Catalog,
                FileKind::Other => FileEntryKind::Other,
            }
        };
        let doc = (kind == FileEntryKind::Ontology)
            .then(|| self.by_path.get(path).copied())
            .flatten()
            .filter(|doc| self.snapshot.document(*doc).is_some());
        FileEntry {
            name: path.file_name().unwrap_or_default().to_owned(),
            path: relative(root, path),
            new_file_folder: relative(
                root,
                if folder {
                    path
                } else {
                    path.parent().unwrap_or(root)
                },
            ),
            kind,
            doc: doc.map(DocIdDto::from),
            editable: doc
                .and_then(|doc| self.snapshot.document(doc))
                .is_some_and(|document| document.editable().is_editable()),
            current: doc.is_some() && doc == self.snapshot.current_ontology(),
            has_children: folder && self.listed.has_children(path),
        }
    }
}

/// A loaded file outside the project folder: read-only, under „External
/// Files“ or „Online Resources“ in the Project tool window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ExternalEntry {
    /// The file name; for a web import the IRI it was imported with.
    pub name: String,
    /// The absolute path (for a web import the file in the cache).
    pub path: String,
    /// Its document.
    pub doc: DocIdDto,
    /// The ontology IRI; for a web import the IRI after redirects.
    pub iri: Option<String>,
    /// The catalog it was found through, as [`ShownPath::text`](crate::paths::ShownPath::text) shows it.
    pub via: Option<String>,
    /// The copy of a web import in the cache.
    pub cached: Option<crate::view::CachedCopy>,
    /// For a web import the address fetched, which [`Core::refresh_import`](crate::Core::refresh_import) takes.
    pub address: Option<String>,
}

/// The loaded files outside the project folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ExternalFiles {
    /// The revision the documents are of.
    pub revision: RevisionDto,
    /// Files on disk, reached through a catalog or a `file:` IRI; by name.
    pub files: Vec<ExternalEntry>,
    /// Imports from the web, through the cache; by name.
    pub web: Vec<ExternalEntry>,
}

/// The loaded files outside the project folder.
pub(crate) fn external(state: &ProjectState, snapshot: &Snapshot) -> ExternalFiles {
    let mut files = Vec::new();
    let mut web = Vec::new();
    for info in &state.documents {
        if info.origin == Origin::Project || snapshot.document(info.id).is_none() {
            continue;
        }
        let ontology_iri = snapshot.document(info.id).and_then(|d| {
            d.store()
                .ontology_ids()
                .find_map(|(_, id)| id.iri.as_ref().map(ToString::to_string))
        });
        let import = state.imports.leading_to(&info.path);
        let millis = |time: &std::time::SystemTime| {
            time.duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        };
        match &info.origin {
            Origin::Web { iri, fetched } => web.push(ExternalEntry {
                name: import.map_or_else(|| iri.clone(), |i| i.iri.clone()),
                path: info.path.to_string(),
                doc: info.id.into(),
                iri: Some(iri.clone()),
                via: None,
                cached: crate::view::cached_copy(state, import.map(|i| &i.resolution)).or_else(
                    || {
                        Some(crate::view::CachedCopy {
                            checked_ms: millis(fetched),
                            stale: false,
                        })
                    },
                ),
                address: import.and_then(|i| match &i.resolution {
                    resolver::Resolution::Web { fetch, .. } => Some(fetch.clone()),
                    _ => None,
                }),
            }),
            _ => files.push(ExternalEntry {
                name: info.path.file_name().unwrap_or_default().to_owned(),
                path: info.path.to_string(),
                doc: info.id.into(),
                iri: ontology_iri,
                via: import.and_then(|i| match &i.resolution {
                    resolver::Resolution::Catalog { catalog, .. } => {
                        Some(state.shown(catalog).text().to_owned())
                    }
                    _ => None,
                }),
                cached: None,
                address: None,
            }),
        }
    }
    let by_name = |a: &ExternalEntry, b: &ExternalEntry| {
        (a.name.to_lowercase(), &a.path).cmp(&(b.name.to_lowercase(), &b.path))
    };
    files.sort_by(by_name);
    web.sort_by(by_name);
    ExternalFiles {
        revision: snapshot.revision().into(),
        files,
        web,
    }
}

/// The cache folder that the file tree of the project in `root` leaves out as `settings` say, as a path in `root`:
/// `None` where it shows, lies outside the project folder or holds it.
pub(crate) fn hidden_cache(
    root: &Utf8Path,
    options: &crate::project::OpenOptions,
    settings: &settings::Settings,
) -> Option<Utf8PathBuf> {
    if settings.get(&settings::options::FILES_SHOW_CACHE_FOLDER) {
        return None;
    }
    let cache = crate::project::web_options(options, settings).cache?;
    crate::paths::below(root, &cache)
        .filter(|inside| !inside.is_empty())
        .map(|inside| root.join(inside))
}

/// Which folders the file tree lists: the one rule for listing, opening, filtering and finding files in it.
struct Listed {
    hidden: Option<HiddenFolder>,
}

/// A folder left out, wherever the tree meets it.
struct HiddenFolder {
    place: crate::paths::Located,
    /// The names it may have in the tree, in lower case: as spelt, and its own where that is a link or a short name.
    /// Only for folders of these names the file system is asked.
    names: Vec<String>,
}

impl Listed {
    fn of(state: &ProjectState) -> Listed {
        let hidden = hidden_cache(&state.root, &state.options, &state.settings()).map(|folder| {
            let own = folder.canonicalize_utf8().ok();
            HiddenFolder {
                names: [Some(&folder), own.as_ref()]
                    .into_iter()
                    .flatten()
                    .filter_map(|path| path.file_name())
                    .map(str::to_lowercase)
                    .collect(),
                place: crate::paths::Located::of(&folder),
            }
        });
        Listed { hidden }
    }

    /// Whether the tree lists the folder `path`.
    fn folder(&self, path: &Utf8Path) -> bool {
        let name = path.file_name().unwrap_or_default();
        !SKIPPED_FOLDERS.contains(&name)
            && self.hidden.as_ref().is_none_or(|hidden| {
                !(hidden.names.contains(&name.to_lowercase()) && hidden.place.same_as(path))
            })
    }

    /// Whether the folder `dir` has an entry the tree shows.
    fn has_children(&self, dir: &Utf8Path) -> bool {
        dir.read_dir_utf8().is_ok_and(|read| {
            read.flatten().any(|entry| {
                EntryKind::of(&entry).is_some_and(|kind| !kind.is_dir || self.folder(entry.path()))
            })
        })
    }

    /// Calls `each` with every file below `folder`, folders the tree does not list left out. Links to folders are
    /// neither files nor entered: what they lead to may be outside the project, or the project again.
    fn walk(&self, folder: &Utf8Path, each: &mut impl FnMut(&Utf8Path)) {
        let Ok(read) = folder.read_dir_utf8() else {
            return;
        };
        for entry in read.flatten() {
            let Some(kind) = EntryKind::of(&entry) else {
                continue;
            };
            if kind.is_dir {
                if !kind.link && self.folder(entry.path()) {
                    self.walk(entry.path(), each);
                }
            } else {
                each(entry.path());
            }
        }
    }
}

/// The entries of `folder` (relative, with `/`) of the project.
pub(crate) fn list(
    state: &ProjectState,
    snapshot: &Snapshot,
    folder: &str,
) -> Result<FileList, ApiError> {
    let dir = inside(&state.root, folder)?;
    let docs = Docs::new(state, snapshot);
    let mut entries = Vec::new();
    match dir.read_dir_utf8() {
        Ok(read) => {
            for entry in read.flatten() {
                let Some(EntryKind { is_dir, .. }) = EntryKind::of(&entry) else {
                    continue;
                };
                if is_dir && !docs.listed.folder(entry.path()) {
                    continue;
                }
                entries.push(docs.entry(&state.root, entry.path(), is_dir));
            }
        }
        // A folder that is gone or not a folder has no entries; the tree drops it on the next event.
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) => {}
        Err(err) => logging::warn!("cannot list a folder", folder = dir, why = err),
    }
    entries.sort_by(|a, b| {
        let key = |e: &FileEntry| (e.kind != FileEntryKind::Folder, e.name.to_lowercase());
        key(a).cmp(&key(b)).then_with(|| a.name.cmp(&b.name))
    });
    Ok(FileList {
        revision: snapshot.revision().into(),
        folder: relative(&state.root, &dir),
        entries,
    })
}

/// Where the file `path` (relative to the project folder, or absolute) is in the file tree: `None` outside the
/// project folder, for the folder itself, or if the tree does not list it. Each folder on the way is listed as the
/// tree lists it; an entry is the one spelt alike, else the one that is the same place (case rules of the volume).
pub(crate) fn locate(
    state: &ProjectState,
    snapshot: &Snapshot,
    path: &str,
) -> Result<Option<FilePath>, ApiError> {
    if path.is_empty() {
        return Ok(None);
    }
    let given = Utf8Path::new(path);
    let wanted = if given.is_absolute() {
        given.to_owned()
    } else {
        state.root.join(given)
    };
    let Some(inside) = crate::paths::below(&state.root, &wanted) else {
        return Ok(None);
    };
    if inside.is_empty() {
        return Ok(None);
    }
    let mut found = FilePath {
        path: Vec::new(),
        places: Vec::new(),
    };
    let mut folder = String::new();
    let mut at_disk = state.root.clone();
    for part in inside.split('/') {
        at_disk.push(part);
        let spelt = if folder.is_empty() {
            part.to_owned()
        } else {
            format!("{folder}/{part}")
        };
        let entries = list(state, snapshot, &folder)?.entries;
        // Spelt alike, else the same place among the names that differ only in case; the file system is asked
        // only for those, not for every entry of a large folder.
        let lower = part.to_lowercase();
        let place = entries.iter().position(|e| e.path == spelt).or_else(|| {
            entries.iter().position(|e| {
                e.name.to_lowercase() == lower
                    && crate::paths::same_location(&state.root.join(&e.path), &at_disk)
            })
        });
        let Some(place) = place else {
            return Ok(None);
        };
        let entry = &entries[place];
        found.path.push(entry.path.clone());
        found.places.push(u32::try_from(place).unwrap_or(u32::MAX));
        folder.clone_from(&entry.path);
    }
    Ok(Some(found))
}

/// The files of the project whose names contain `text`, ignoring case: at most `limit`, and how many in all.
pub(crate) fn filter(
    state: &ProjectState,
    snapshot: &Snapshot,
    text: &str,
    limit: u32,
) -> FileMatches {
    let needle = text.trim().to_lowercase();
    let docs = Docs::new(state, snapshot);
    let mut found = Vec::new();
    docs.listed.walk(&state.root, &mut |path| {
        if path
            .file_name()
            .is_some_and(|name| name.to_lowercase().contains(&needle))
        {
            found.push(path.to_owned());
        }
    });
    found.sort();
    FileMatches {
        revision: snapshot.revision().into(),
        total: u32::try_from(found.len()).unwrap_or(u32::MAX),
        entries: found
            .iter()
            .take(limit as usize)
            .map(|path| docs.entry(&state.root, path, false))
            .collect(),
    }
}

/// What an entry of a project folder is, as the file tree and the file search both see it.
struct EntryKind {
    /// A folder, also through a link: the tree shows it as one.
    is_dir: bool,
    /// A link.
    link: bool,
}

impl EntryKind {
    fn of(entry: &camino::Utf8DirEntry) -> Option<EntryKind> {
        let kind = entry.file_type().ok()?;
        let link = kind.is_symlink();
        Some(EntryKind {
            is_dir: kind.is_dir() || (link && entry.path().is_dir()),
            link,
        })
    }
}

/// The folders whose entries `changed` paths (absolute) may have changed: their parents and the folders above
/// those, relative with `/`. The root itself stands for every folder below it: after lost events any may have
/// changed.
pub(crate) fn changed_folders<'a>(
    root: &Utf8Path,
    changed: impl IntoIterator<Item = &'a Utf8PathBuf>,
) -> Vec<String> {
    // The parent's list also shows whether this folder has entries.
    let mut folders: Vec<String> = Vec::new();
    for path in changed {
        if path == root {
            folders.push(String::new());
            Listed { hidden: None }.walk(root, &mut |file| {
                let above = file.ancestors().skip(1);
                folders.extend(
                    above
                        .take_while(|folder| *folder != root && folder.starts_with(root))
                        .map(|folder| relative(root, folder)),
                );
            });
            continue;
        }
        let parent = path.parent();
        folders.extend(
            [parent, parent.and_then(Utf8Path::parent)]
                .into_iter()
                .flatten()
                .filter(|parent| parent.starts_with(root))
                .map(|parent| relative(root, parent)),
        );
    }
    folders.sort();
    folders.dedup();
    folders
}

/// `folder` (relative, with `/`) below `root`; a path that leaves the project folder is refused.
pub(crate) fn inside(root: &Utf8Path, folder: &str) -> Result<Utf8PathBuf, ApiError> {
    let rel = Utf8Path::new(folder);
    if rel
        .components()
        .any(|c| !matches!(c, Utf8Component::Normal(_)))
    {
        return Err(ApiError::OutsideProject(folder.to_owned()));
    }
    Ok(if folder.is_empty() {
        root.to_owned()
    } else {
        root.join(rel)
    })
}

/// What the dropped `paths` are (absolute; a relative path is taken in the project folder).
pub(crate) fn inspect(
    state: &ProjectState,
    snapshot: &Snapshot,
    paths: &[String],
) -> InspectedPaths {
    let docs = Docs::new(state, snapshot);
    let paths = paths
        .iter()
        .map(|given| {
            let path = resolver::absolute(&state.root.join(given))
                .unwrap_or_else(|_| Utf8PathBuf::from(given));
            let entry = docs.entry(&state.root, &path, path.is_dir());
            let relative = if state.single_file.is_some() {
                None
            } else {
                crate::paths::ShownPath::new(&state.root, &path)
                    .relative()
                    .filter(|rel| !rel.is_empty())
                    .map(str::to_owned)
            };
            PathInfo {
                path: given.clone(),
                name: path.file_name().unwrap_or(path.as_str()).to_owned(),
                kind: entry.kind,
                relative,
                doc: entry.doc,
            }
        })
        .collect();
    InspectedPaths {
        addable: state.single_file.is_none(),
        paths,
    }
}

/// The file `path` names: relative to the project folder (it may not leave it), or absolute anywhere.
pub(crate) fn resolve(root: &Utf8Path, path: &str) -> Result<Utf8PathBuf, ApiError> {
    let given = Utf8Path::new(path);
    if given.is_absolute() {
        return resolver::absolute(given).map_err(|source| ApiError::Io {
            path: given.to_owned(),
            source,
        });
    }
    if path.is_empty() {
        return Err(ApiError::OutsideProject(path.to_owned()));
    }
    inside(root, path)
}

/// The text of `file` (`given` as asked): refused if it is not there, larger than [`TEXT_LIMIT`], binary
/// (it has a NUL byte) or not UTF-8.
pub(crate) fn read(file: &Utf8Path, given: &str) -> Result<FileText, ApiError> {
    let io_error = |source: io::Error| {
        if source.kind() == io::ErrorKind::NotFound {
            ApiError::NotFound(file.to_owned())
        } else {
            ApiError::Io {
                path: file.to_owned(),
                source,
            }
        }
    };
    let size = fs::metadata(file).map_err(io_error)?.len();
    if size > TEXT_LIMIT {
        return Err(ApiError::TooLarge {
            path: file.to_owned(),
            size,
        });
    }
    let bytes = fs::read(file).map_err(io_error)?;
    if bytes.contains(&0) {
        return Err(ApiError::Binary(file.to_owned()));
    }
    let hash = ContentHash::of(&bytes).to_string();
    let text = String::from_utf8(bytes).map_err(|_| ApiError::NotUtf8(file.to_owned()))?;
    Ok(FileText {
        path: given.to_owned(),
        text,
        hash,
    })
}

/// Writes `text` to `file` atomically, as saving a document does, and returns the new hash. The file must be in the
/// version `expected`: as read, as the user agreed to overwrite it, or gone; else [`ApiError::ChangedOnDisk`] with
/// what it holds.
pub(crate) fn write(
    file: &Utf8Path,
    text: &str,
    expected: FileVersion,
) -> Result<String, ApiError> {
    let replaces = commands::save::Replaces::OneOf(vec![expected]);
    match commands::save::write_bytes(file, text.as_bytes(), &replaces) {
        Ok(state) => Ok(state.hash.to_string()),
        Err(err) => Err(match err.disk() {
            Some(disk) => ApiError::ChangedOnDisk {
                path: file.to_owned(),
                disk,
            },
            None => err.into(),
        }),
    }
}

/// The sources (absolute) whose names `folder` of the project has already, each with its index and what is there.
pub(crate) fn conflicts(
    root: &Utf8Path,
    sources: &[String],
    folder: &str,
) -> Result<Vec<AddConflict>, ApiError> {
    let dir = inside(root, folder)?;
    let mut found = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let Some(name) = Utf8Path::new(source).file_name() else {
            continue;
        };
        let target = dir.join(name);
        let Ok(meta) = fs::metadata(&target) else {
            continue;
        };
        let version = if meta.is_file() {
            let version =
                commands::save::FileVersion::read(&target).map_err(|err| ApiError::Io {
                    path: target.clone(),
                    source: err,
                })?;
            Some(version.into())
        } else {
            None
        };
        found.push(AddConflict {
            source: u32::try_from(index).unwrap_or(u32::MAX),
            name: name.to_owned(),
            version,
        });
    }
    Ok(found)
}

/// Whether `path` lies behind a link below `root`: `path` itself or a folder between `root` and it is a link
/// (on Windows also a junction). What is written there may land outside the project.
pub(crate) fn behind_link(root: &Utf8Path, path: &Utf8Path) -> bool {
    let Ok(rest) = path.strip_prefix(root) else {
        return true;
    };
    let mut at = root.to_owned();
    for part in rest.components() {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => return true,
            Ok(_) => {}
            // What is not there yet is made by the copy itself.
            Err(err) if err.kind() == io::ErrorKind::NotFound => return false,
            // What cannot be looked at may be a link: not written through.
            Err(_) => return true,
        }
    }
    false
}

/// What copying files into the project does: the sources are decided before the copying task starts, what is in
/// source folders is [collected](AddPlan::collect) by the task, where it can be cancelled.
#[derive(Debug, Default)]
pub(crate) struct AddPlan {
    /// The project folder: nothing is written behind a link below it.
    pub(crate) root: Utf8PathBuf,
    /// Source folders still to read.
    walks: Vec<Walk>,
    /// The folders to create, parents first.
    pub(crate) folders: Vec<Utf8PathBuf>,
    /// The files to copy.
    pub(crate) files: Vec<CopyFile>,
    /// The bytes to copy, for the progress.
    pub(crate) bytes: u64,
    /// The answer, in the order of the sources.
    pub(crate) added: Vec<AddedFile>,
    /// Every target planned so far, by place: no two copies of one job get the same.
    reserved: HashSet<String>,
}

/// A source folder still to read into an [`AddPlan`].
#[derive(Debug)]
struct Walk {
    from: Utf8PathBuf,
    to: Utf8PathBuf,
    /// Whether files of the same name there are replaced.
    merge: bool,
    /// The source it belongs to, in [`AddPlan::added`].
    source: usize,
}

/// One file to copy.
#[derive(Debug)]
pub(crate) struct CopyFile {
    pub(crate) from: Utf8PathBuf,
    pub(crate) to: Utf8PathBuf,
    /// The version of the file there that is replaced; `None`: the copy is new and a file that appeared meanwhile
    /// stays.
    pub(crate) replace: Option<commands::save::FileVersion>,
    /// The source it belongs to, in [`AddPlan::added`].
    pub(crate) source: usize,
    /// Whether it is the source itself, not a file in a source folder.
    pub(crate) whole: bool,
}

impl AddPlan {
    /// The plan for copying `sources` into `folder` of the project in `root`. A source that is not there, or a
    /// folder that would go into itself, is refused. What is in source folders is left to [`collect`](Self::collect).
    pub(crate) fn new(
        root: &Utf8Path,
        sources: &[AddSource],
        folder: &str,
    ) -> Result<AddPlan, ApiError> {
        let dir = inside(root, folder)?;
        let mut plan = AddPlan {
            root: root.to_owned(),
            ..AddPlan::default()
        };
        for source in sources {
            let from =
                resolver::absolute(Utf8Path::new(&source.path)).map_err(|err| ApiError::Io {
                    path: Utf8PathBuf::from(&source.path),
                    source: err,
                })?;
            let Some(name) = from.file_name() else {
                return Err(ApiError::NotFound(from));
            };
            let meta = fs::metadata(&from).map_err(|err| {
                if err.kind() == io::ErrorKind::NotFound {
                    ApiError::NotFound(from.clone())
                } else {
                    ApiError::Io {
                        path: from.clone(),
                        source: err,
                    }
                }
            })?;
            let index = plan.added.len();
            plan.added.push(AddedFile {
                source: source.path.clone(),
                path: None,
                skipped: Vec::new(),
            });
            if behind_link(root, &dir) {
                plan.skip(
                    index,
                    &from,
                    SkipReason::LinkedTarget,
                    Some(foreign(dir.to_string())),
                );
                continue;
            }
            let mut to = dir.join(name);
            let mut replace = false;
            if plan.is_reserved(&to) {
                // Another source of this job goes there: neither replaced nor given up.
                match source.policy {
                    CopyPolicy::Skip => continue,
                    CopyPolicy::KeepBoth | CopyPolicy::Replace => {
                        to = plan.free_name(&dir, name, meta.is_dir());
                    }
                }
            } else if to.exists() {
                match source.policy {
                    CopyPolicy::Skip => continue,
                    CopyPolicy::KeepBoth => to = plan.free_name(&dir, name, meta.is_dir()),
                    CopyPolicy::Replace => replace = true,
                }
            }
            if meta.is_dir() {
                if dir.starts_with(&from) {
                    return Err(ApiError::Io {
                        path: from,
                        source: io::Error::other("a folder cannot be copied into itself"),
                    });
                }
                plan.reserve(&to);
                plan.walks.push(Walk {
                    from,
                    to: to.clone(),
                    merge: replace,
                    source: index,
                });
            } else {
                let replace = if replace {
                    match replaced_version(&to, source.confirmed.as_ref())? {
                        Ok(version) => Some(version),
                        Err(found) => {
                            plan.skip(
                                index,
                                &from,
                                SkipReason::TargetChanged,
                                Some(foreign(found)),
                            );
                            continue;
                        }
                    }
                } else {
                    None
                };
                plan.reserve(&to);
                plan.bytes += meta.len();
                plan.files.push(CopyFile {
                    from,
                    to: to.clone(),
                    replace,
                    source: index,
                    whole: true,
                });
            }
            plan.added[index].path = Some(relative(root, &to));
        }
        Ok(plan)
    }

    /// Whether there is nothing to copy, before [`collect`](Self::collect).
    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty() && self.walks.is_empty()
    }

    /// The number of sources that are copied, before [`collect`](Self::collect).
    pub(crate) fn source_count(&self) -> usize {
        self.files.len() + self.walks.len()
    }

    /// Whether a source is a folder, whose files are counted only by [`collect`](Self::collect).
    pub(crate) fn has_folders(&self) -> bool {
        !self.walks.is_empty()
    }

    /// Reads the source folders: everything in them joins the plan. Inside folders, links to folders and unreadable
    /// entries are skipped and reported; a link to a file is copied as its content. Ends early with what
    /// `checkpoint`, asked before each folder and entry, returns.
    pub(crate) fn collect(
        &mut self,
        checkpoint: &mut dyn FnMut() -> Result<(), TaskError>,
    ) -> Result<(), TaskError> {
        for walk in std::mem::take(&mut self.walks) {
            self.folder(&walk.from, &walk.to, walk.merge, walk.source, checkpoint)?;
        }
        Ok(())
    }

    fn reserve(&mut self, path: &Utf8Path) {
        self.reserved.insert(crate::paths::location_key(path));
    }

    fn is_reserved(&self, path: &Utf8Path) -> bool {
        self.reserved.contains(&crate::paths::location_key(path))
    }

    /// `name` in `dir` with the first number free on disk and in this plan: `name (2).ttl`, a folder `name (2)`.
    fn free_name(&self, dir: &Utf8Path, name: &str, folder: bool) -> Utf8PathBuf {
        let path = Utf8Path::new(name);
        let (stem, ext) = match (folder, path.file_stem(), path.extension()) {
            (false, Some(stem), Some(ext)) => (stem, Some(ext)),
            _ => (name, None),
        };
        (2..)
            .map(|n| match ext {
                Some(ext) => dir.join(format!("{stem} ({n}).{ext}")),
                None => dir.join(format!("{stem} ({n})")),
            })
            .find(|candidate| !candidate.exists() && !self.is_reserved(candidate))
            .unwrap_or_else(|| dir.join(name))
    }

    /// Reports `path` of the source `index` as not copied.
    fn skip(&mut self, index: usize, path: &Utf8Path, reason: SkipReason, detail: Option<Message>) {
        logging::debug!("not copied", file = path, why = reason);
        self.added[index].skipped.push(SkippedEntry {
            path: path.to_string(),
            reason,
            detail,
        });
    }

    /// Adds the folder `from` with everything in it, copied to `to` for the source `index`; with `merge`, files
    /// there of the same name are replaced. Links to folders are not entered: the same rule as the file search.
    fn folder(
        &mut self,
        from: &Utf8Path,
        to: &Utf8Path,
        merge: bool,
        index: usize,
        checkpoint: &mut dyn FnMut() -> Result<(), TaskError>,
    ) -> Result<(), TaskError> {
        tasks::pause::point("copy.collecting");
        checkpoint()?;
        self.folders.push(to.to_owned());
        let read = match from.read_dir_utf8() {
            Ok(read) => read,
            Err(err) => {
                self.skip(
                    index,
                    from,
                    SkipReason::Unreadable,
                    Some(system_error(&err)),
                );
                return Ok(());
            }
        };
        let mut entries = Vec::new();
        for entry in read {
            match entry {
                Ok(entry) => entries.push(entry),
                Err(err) => self.skip(
                    index,
                    from,
                    SkipReason::Unreadable,
                    Some(system_error(&err)),
                ),
            }
        }
        entries.sort_by(|a, b| a.file_name().cmp(b.file_name()));
        for entry in entries {
            checkpoint()?;
            let path = entry.path();
            let link = match entry.file_type() {
                Ok(kind) => kind.is_symlink(),
                Err(err) => {
                    self.skip(
                        index,
                        path,
                        SkipReason::Unreadable,
                        Some(system_error(&err)),
                    );
                    continue;
                }
            };
            let meta = match fs::metadata(path) {
                Ok(meta) => meta,
                Err(err) => {
                    self.skip(
                        index,
                        path,
                        SkipReason::Unreadable,
                        Some(system_error(&err)),
                    );
                    continue;
                }
            };
            let mut target = to.join(entry.file_name());
            if meta.is_dir() {
                if link {
                    self.skip(index, path, SkipReason::FolderLink, None);
                    continue;
                }
                self.reserve(&target);
                self.folder(path, &target, merge, index, checkpoint)?;
            } else {
                if self.is_reserved(&target) {
                    target = self.free_name(to, entry.file_name(), false);
                }
                self.reserve(&target);
                self.bytes += meta.len();
                let replace = if merge && target.exists() {
                    match commands::save::FileVersion::read(&target) {
                        Ok(version) => Some(version),
                        Err(err) => {
                            self.skip(
                                index,
                                path,
                                SkipReason::Unreadable,
                                Some(system_error(&err)),
                            );
                            continue;
                        }
                    }
                } else {
                    None
                };
                self.files.push(CopyFile {
                    from: path.to_owned(),
                    to: target,
                    replace,
                    source: index,
                    whole: false,
                });
            }
        }
        Ok(())
    }
}

/// The version of the file `to` that replacing it may replace: `confirmed` if it still holds that one, else what it
/// holds now. `Err` with what it holds when that is not the confirmed version.
fn replaced_version(
    to: &Utf8Path,
    confirmed: Option<&crate::save::FileVersionDto>,
) -> Result<Result<commands::save::FileVersion, String>, ApiError> {
    let now = commands::save::FileVersion::read(to).map_err(|err| ApiError::Io {
        path: to.to_owned(),
        source: err,
    })?;
    let Some(confirmed) = confirmed else {
        return Ok(Ok(now));
    };
    if confirmed.version()? == now {
        Ok(Ok(now))
    } else {
        Ok(Err(to.to_string()))
    }
}

/// Copies `from` to `to`, which must not exist yet ([`io::ErrorKind::AlreadyExists`] otherwise); returns the bytes
/// copied. The bytes and permissions go to a temporary file in the folder of `to` first, which then takes the name
/// without replacing anything: `to` never shows a part of the copy, and a file another program puts there meanwhile
/// is neither changed nor removed.
pub(crate) fn copy_new(from: &Utf8Path, to: &Utf8Path) -> io::Result<u64> {
    let mut source = fs::File::open(from)?;
    let permissions = source.metadata()?.permissions();
    atomic_file::create_new(to, Some(permissions), |target| {
        let copied = io::copy(&mut source, target)?;
        tasks::pause::point("copy.written");
        Ok(copied)
    })
}

/// The address of `path` in the project tree of `root`, which the UI sends back: its [`FileKey`](settings::FileKey).
pub(crate) fn relative(root: &Utf8Path, path: &Utf8Path) -> String {
    settings::FileKey::of(root, path).to_string()
}

impl logging::LogValue for SkipReason {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SkipReason::FolderLink => "a link to a folder",
            SkipReason::Unreadable => "it cannot be read",
            SkipReason::TargetExists => "its target exists",
            SkipReason::TargetChanged => "its target changed",
            SkipReason::LinkedTarget => "its target is behind a link",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_outside_project_is_refused() {
        let root = Utf8Path::new("/p");
        assert!(inside(root, "../x").is_err());
        assert!(inside(root, "/etc").is_err());
        assert_eq!(inside(root, "a/b").ok(), Some(Utf8PathBuf::from("/p/a/b")));
        assert_eq!(inside(root, "").ok(), Some(Utf8PathBuf::from("/p")));
    }

    #[test]
    fn relative_paths_may_not_leave_the_project() {
        let root = Utf8Path::new("/p");
        assert!(resolve(root, "../x.txt").is_err());
        assert!(resolve(root, "a/../../x.txt").is_err());
        assert!(resolve(root, "").is_err());
        assert_eq!(
            resolve(root, "a/b.txt").ok(),
            Some(Utf8PathBuf::from("/p/a/b.txt"))
        );
        assert_eq!(
            crate::paths::below(root, Utf8Path::new("/p/a/b.txt")).as_deref(),
            Some("a/b.txt")
        );
        assert_eq!(crate::paths::below(root, Utf8Path::new("/q/b.txt")), None);
        assert_eq!(crate::paths::below(root, Utf8Path::new("/pq/b.txt")), None);
    }

    #[test]
    fn changed_folders_are_parents_relative() {
        let root = Utf8Path::new("/p");
        let changed = [
            Utf8PathBuf::from("/p/a.ttl"),
            Utf8PathBuf::from("/p/docs/n.md"),
            Utf8PathBuf::from("/p/docs/m.md"),
            Utf8PathBuf::from("/elsewhere/x.ttl"),
        ];
        assert_eq!(changed_folders(root, &changed), vec!["", "docs"]);
        let deeper = [Utf8PathBuf::from("/p/a/b/n.md")];
        assert_eq!(changed_folders(root, &deeper), vec!["a", "a/b"]);
    }

    #[test]
    fn a_changed_root_lists_every_folder() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        for file in ["a.ttl", "x/y/b.ttl", "z/c.md", ".git/d.ttl"] {
            let path = root.join(file);
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder).unwrap_or_else(|e| panic!("{e}"));
            }
            fs::write(&path, "").unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(
            changed_folders(&root, std::slice::from_ref(&root)),
            vec!["", "x", "x/y", "z"]
        );
    }
}
