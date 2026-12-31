//! Files made and deleted in the Project tool window: what a
//! new file would be and what deleting files would mean, and the steps that do it. Each step keeps what each path
//! held before and after, so that undo and redo can put it back; the core reloads the paths after each.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;

use camino::{Utf8Path, Utf8PathBuf};
use model::hierarchy::declared_entities;
use model::{DocId, Snapshot, tokens};
use resolver::Resolution;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dto::{DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::files::{self, FileEntryKind};
use crate::message::{Arg, Message, msg};
use crate::project::ProjectState;
use crate::refactor::{Check, CheckCode, preview_key};
use crate::trash::{RestoreError, Trash, TrashError, TrashedItem};

/// The most a delete keeps in memory for undo, in bytes, without a trash.
pub const KEEP_LIMIT: u64 = 64 * 1024 * 1024;

/// What a new file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum NewFileKind {
    /// An ontology file with one empty ontology.
    Ontology,
    /// A folder.
    Folder,
    /// An empty text file.
    Text,
    /// An empty OASIS catalog.
    Catalog,
}

/// The format of a new ontology file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum NewFileFormat {
    /// Turtle, the default.
    #[default]
    Turtle,
    /// RDF/XML.
    RdfXml,
    /// OWL Functional Syntax.
    Functional,
    /// Manchester Syntax.
    Manchester,
    /// OWL/XML.
    OwlXml,
}

/// A format a new ontology can have, with its name for views.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NamedNewFileFormat {
    /// The format.
    pub format: NewFileFormat,
    /// Its name (`Manchester Syntax`).
    pub name: String,
}

impl NewFileFormat {
    /// Every format a new ontology can have, the default first, in the order dialogs offer them.
    pub const ALL: [NewFileFormat; 5] = [
        NewFileFormat::Turtle,
        NewFileFormat::RdfXml,
        NewFileFormat::Functional,
        NewFileFormat::Manchester,
        NewFileFormat::OwlXml,
    ];

    /// [`ALL`](NewFileFormat::ALL) with their names.
    pub fn named() -> Vec<NamedNewFileFormat> {
        NewFileFormat::ALL
            .into_iter()
            .map(|format| NamedNewFileFormat {
                format,
                name: format.format().name().to_owned(),
            })
            .collect()
    }

    fn format(self) -> model::Format {
        match self {
            NewFileFormat::Turtle => model::Format::Turtle,
            NewFileFormat::RdfXml => model::Format::RdfXml,
            NewFileFormat::Functional => model::Format::Functional,
            NewFileFormat::Manchester => model::Format::Manchester,
            NewFileFormat::OwlXml => model::Format::OwlXml,
        }
    }

    fn extension(self) -> &'static str {
        self.format().extension()
    }
}

/// What „New …“ in the Project tool window asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NewFileDto {
    /// What to make.
    pub kind: NewFileKind,
    /// The folder it goes to, relative to the project folder with `/` (`""`: the project folder).
    pub folder: String,
    /// Its name; an ontology without extension gets the one of its format, a catalog without one `.xml`.
    pub name: String,
    /// The format of an ontology.
    pub format: Option<NewFileFormat>,
    /// The ontology IRI of an ontology; `None` takes the suggested one.
    pub ontology_iri: Option<String>,
    /// Whether a new ontology becomes the current one.
    pub set_current: bool,
}

/// What a new file would be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NewFilePreview {
    /// Its path, relative to the project folder with `/`.
    pub path: String,
    /// The ontology IRI suggested for an ontology: the folder of the current ontology's IRI with the name.
    pub suggested_iri: Option<String>,
    /// What blocks it.
    pub checks: Vec<Check>,
    /// Names this preview: the file is only made with the key of what the request still means.
    pub key: String,
}

/// A new file that was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NewFileApplied {
    /// Its path, relative to the project folder with `/`.
    pub path: String,
    /// The document of a new ontology, once loaded.
    pub doc: Option<DocIdDto>,
    /// The label of the undo step.
    pub label: Message,
}

/// What deleting one file or folder would mean.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FileConsequences {
    /// Its path, relative to the project folder with `/`.
    pub path: String,
    /// What it is.
    pub kind: FileEntryKind,
    /// What follows from deleting it, from its role in the project, one sentence each. The imports it affects are only
    /// counted.
    pub notes: Vec<Message>,
    /// Those imports one by one, shown on demand; empty without any.
    pub details: Vec<Message>,
}

/// What deleting files would mean.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DeleteFilesPreview {
    /// The revision it was planned on.
    pub revision: RevisionDto,
    /// Per file or folder asked for.
    pub files: Vec<FileConsequences>,
    /// What blocks it.
    pub checks: Vec<Check>,
    /// Whether the files go to the trash; else they are kept in memory for undo.
    pub trash: bool,
    /// Whether Edit ▸ Undo can bring them back: off with an undo depth of 0, which the trash does not change.
    pub undoable: bool,
    /// What the files, their consequences and the checks were: deleting is for this preview only
    /// ([`Core::delete_files`](crate::Core::delete_files)).
    pub key: String,
}

/// What a path holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Node {
    File(Vec<u8>),
    Folder(Vec<(String, Node)>),
    /// In the trash.
    Trashed(TrashedItem),
}

impl Node {
    /// What the node holds, short: equal for equal content.
    pub(crate) fn digest(&self) -> String {
        match self {
            Node::File(bytes) => model::ContentHash::of(bytes).to_string(),
            Node::Folder(entries) => {
                let inner: Vec<String> = entries
                    .iter()
                    .map(|(name, node)| format!("{name}={}", node.digest()))
                    .collect();
                format!("[{}]", inner.join(","))
            }
            Node::Trashed(item) => format!("{item:?}"),
        }
    }

    fn size(&self) -> u64 {
        match self {
            Node::File(bytes) => bytes.len() as u64,
            Node::Folder(entries) => entries.iter().map(|(_, n)| n.size()).sum(),
            Node::Trashed(_) => 0,
        }
    }
}

/// One path of a step: what it held before and after.
#[derive(Clone, Debug)]
pub(crate) struct Change {
    pub(crate) path: Utf8PathBuf,
    pub(crate) before: Option<Node>,
    pub(crate) after: Option<Node>,
    /// Undone and redone only over the file it left, also one it made: a change someone made since is a conflict,
    /// never taken. Without it a file it made goes, whatever it holds by then, and comes back so on redo.
    pub(crate) exact: bool,
}

impl Change {
    /// The planned change of the settings file `path`: written, undone and redone only over the bytes it was planned
    /// on or left.
    pub(crate) fn planned(path: Utf8PathBuf, planned: settings::Planned) -> Change {
        Change {
            path,
            before: planned.before.map(Node::File),
            after: Some(Node::File(planned.after)),
            exact: true,
        }
    }
}

/// What a step on files did.
#[derive(Clone, Debug, Default)]
pub(crate) struct Applied {
    /// The paths to reload.
    pub(crate) paths: Vec<Utf8PathBuf>,
    /// The files it took away, also those in folders; not what was gone before.
    pub(crate) taken: Vec<Utf8PathBuf>,
}

/// A step on files.
#[derive(Clone, Debug)]
pub(crate) struct FileStep {
    pub(crate) label: Message,
    pub(crate) changes: Vec<Change>,
    /// The folders it made above its paths, outermost first: they go again with what they were made for.
    pub(crate) folders: Vec<Utf8PathBuf>,
    /// The files it took when it last ran, also those in folders: putting back what it took brings them again.
    pub(crate) taken: Vec<Utf8PathBuf>,
}

fn io_error(path: &Utf8Path) -> impl FnOnce(io::Error) -> ApiError + '_ {
    move |source| ApiError::Io {
        path: path.to_owned(),
        source,
    }
}

/// What `path` holds now; `None` if nothing. A link at `path` itself is read through (a settings file may be one);
/// below a folder, a link or a name that is not UTF-8 is refused, as it would not come back as it was.
pub(crate) fn capture(path: &Utf8Path) -> Result<Option<Node>, ApiError> {
    capture_at(path, false)
}

fn capture_at(path: &Utf8Path, nested: bool) -> Result<Option<Node>, ApiError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(io_error(path)(err)),
    };
    if nested && meta.file_type().is_symlink() {
        return Err(ApiError::Invalid(msg!(
            "error-link-not-kept",
            file = file(path.to_owned())
        )));
    }
    if meta.is_dir() {
        let mut entries = Vec::new();
        for entry in fs::read_dir(path).map_err(io_error(path))? {
            let entry = entry.map_err(io_error(path))?;
            let name = entry.file_name().into_string().map_err(|name| {
                ApiError::Invalid(msg!(
                    "error-name-not-kept",
                    file = file(path.to_owned()),
                    name = text(name.to_string_lossy().into_owned())
                ))
            })?;
            if let Some(node) = capture_at(&path.join(&name), true)? {
                entries.push((name, node));
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(Some(Node::Folder(entries)))
    } else {
        Ok(Some(Node::File(fs::read(path).map_err(io_error(path))?)))
    }
}

/// Puts `node` at `path`, whose folder exists, as a whole or not at all: a file through an atomic write over `over`
/// (what the step found there; a file someone changed or made since is a conflict), a folder built under a temporary
/// name next to it and renamed into place.
fn write_node(path: &Utf8Path, node: &Node, over: Option<&Node>) -> Result<(), ApiError> {
    match node {
        Node::File(bytes) => {
            // Where the step found no file (nothing, or what went to the trash or was taken as a folder), there must
            // be none now either.
            let expected = match over {
                Some(Node::File(was)) => Some(was.as_slice()),
                _ => None,
            };
            let unchanged = |now: Option<&[u8]>| if now == expected { Ok(()) } else { Err(()) };
            match atomic_file::write_checked(
                path,
                bytes,
                &atomic_file::Policy::PROJECT_FILE,
                unchanged,
            ) {
                Ok(_) => Ok(()),
                Err(atomic_file::Error::Refused(())) => Err(ApiError::Conflict(path.to_owned())),
                Err(atomic_file::Error::Io(source)) => Err(io_error(path)(source)),
            }
        }
        Node::Folder(entries) => {
            let dir = path.parent().unwrap_or(Utf8Path::new("."));
            let built = temporary_folder(dir).map_err(io_error(path))?;
            let done = write_children(&built, entries)
                .and_then(|()| fs::rename(&built, path).map_err(io_error(path)));
            if done.is_err()
                && let Err(err) = fs::remove_dir_all(&built)
            {
                logging::warn!(
                    "cannot remove a folder built for a step",
                    folder = built,
                    why = err
                );
            }
            done
        }
        Node::Trashed(_) => Err(ApiError::Invalid(msg!(
            "error-in-trash",
            file = file(path.to_owned())
        ))),
    }
}

/// A new empty folder in `dir` under a name hidden from the user, `.noesis-<process>-<n>`: short, as the folder it
/// becomes may have a name as long as the file system allows. Made like any folder, so it gets the permissions a
/// folder made in `dir` gets.
fn temporary_folder(dir: &Utf8Path) -> io::Result<Utf8PathBuf> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let candidate = dir.join(format!(".noesis-{}-{n}", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
}

/// Writes a file into a folder that only this step sees yet, so nobody else's change can be there.
fn write_new(path: &Utf8Path, bytes: &[u8]) -> Result<(), ApiError> {
    atomic_file::write(path, bytes, &atomic_file::Policy::PROJECT_FILE)
        .map(|_| ())
        .map_err(io_error(path))
}

/// Writes `entries` into the folder `dir`, which only this step sees yet.
fn write_children(dir: &Utf8Path, entries: &[(String, Node)]) -> Result<(), ApiError> {
    for (name, child) in entries {
        let path = dir.join(name);
        match child {
            Node::File(bytes) => write_new(&path, bytes)?,
            Node::Folder(inner) => {
                fs::create_dir(&path).map_err(io_error(&path))?;
                write_children(&path, inner)?;
            }
            Node::Trashed(_) => {
                return Err(ApiError::Invalid(msg!(
                    "error-in-trash",
                    file = file(path.to_owned())
                )));
            }
        }
    }
    Ok(())
}

/// Creates the missing folders above `path` and returns them, outermost first.
fn create_parents(path: &Utf8Path) -> Result<Vec<Utf8PathBuf>, ApiError> {
    let mut missing = Vec::new();
    let mut parent = path.parent();
    while let Some(dir) = parent {
        if dir.as_str().is_empty() || fs::symlink_metadata(dir).is_ok() {
            break;
        }
        missing.push(dir.to_owned());
        parent = dir.parent();
    }
    missing.reverse();
    for (made, dir) in missing.iter().enumerate() {
        if let Err(err) = fs::create_dir(dir) {
            let _ = remove_parents(&missing[..made]);
            return Err(io_error(dir)(err));
        }
    }
    Ok(missing)
}

/// Removes the folders `created` (outermost first) again; returns those that stay.
fn remove_parents(created: &[Utf8PathBuf]) -> Vec<Utf8PathBuf> {
    created
        .iter()
        .rev()
        .filter(|dir| {
            fs::remove_dir(dir)
                .inspect_err(|err| {
                    logging::warn!(
                        "cannot remove a folder made for a step",
                        folder = dir,
                        why = err
                    )
                })
                .is_err()
        })
        .cloned()
        .collect()
}

/// Deletes what `path` holds for good, a folder whole or not at all: it is renamed out of the way first, which fails
/// before anything goes where a program holds a file in it, and what a failure on the way took comes back from
/// `kept`, the content of the folder. Without `kept`, or if that fails, the error says where the rest is
/// ([`ApiError::RollbackFailed`]).
fn remove(path: &Utf8Path, kept: Option<&Node>) -> Result<(), ApiError> {
    let meta = fs::symlink_metadata(path).map_err(io_error(path))?;
    if !meta.is_dir() {
        return fs::remove_file(path)
            // Windows removes a link to a folder like a folder; what it leads to stays.
            .or_else(|err| match meta.file_type().is_symlink() && cfg!(windows) {
                true => fs::remove_dir(path),
                false => Err(err),
            })
            .map_err(io_error(path));
    }
    // Only its name is needed: a folder is renamed onto nothing.
    let aside =
        temporary_folder(path.parent().unwrap_or(Utf8Path::new("."))).map_err(io_error(path))?;
    fs::remove_dir(&aside)
        .and_then(|()| fs::rename(path, &aside))
        .map_err(io_error(path))?;
    let Err(cause) = fs::remove_dir_all(&aside) else {
        return Ok(());
    };
    let whole = match kept {
        Some(Node::Folder(entries)) => write_missing(&aside, entries)
            .inspect_err(|err| {
                logging::warn!("cannot complete a folder again", folder = path, why = err)
            })
            .is_ok(),
        _ => false,
    };
    let back = fs::rename(&aside, path)
        .inspect_err(|err| {
            logging::warn!(
                "cannot rename a folder back",
                folder = path,
                aside = aside,
                why = err
            )
        })
        .is_ok();
    let cause = io_error(path)(cause);
    if whole && back {
        return Err(cause);
    }
    Err(ApiError::RollbackFailed {
        cause: Box::new(cause),
        left: vec![if back { path.to_owned() } else { aside }],
    })
}

/// Writes those of `entries` that the folder `dir` does not hold any more, `dir` included.
fn write_missing(dir: &Utf8Path, entries: &[(String, Node)]) -> Result<(), ApiError> {
    if fs::symlink_metadata(dir).is_err() {
        fs::create_dir(dir).map_err(io_error(dir))?;
        return write_children(dir, entries);
    }
    for (name, child) in entries {
        let path = dir.join(name);
        match child {
            Node::Folder(inner) => write_missing(&path, inner)?,
            Node::File(bytes) if fs::symlink_metadata(&path).is_err() => write_new(&path, bytes)?,
            Node::File(_) | Node::Trashed(_) => {}
        }
    }
    Ok(())
}

impl FileStep {
    /// Puts every path into its state before (`undo`) or after: a path to be empty is emptied, and what it held is
    /// kept as the other side (in `trash` if there is one); a file rewritten must hold what the step left there
    /// and a path to hold something new must be empty, also when it is written, else nothing changes
    /// ([`ApiError::Conflict`]). All paths or none: a path that fails leaves nothing behind, the
    /// paths before it are put back, with the folders made for them; what cannot be put back is reported
    /// ([`ApiError::RollbackFailed`]). Without `keep` (undo is off) nothing taken is kept: it goes to the trash or
    /// for good.
    pub(crate) fn apply(
        &mut self,
        undo: bool,
        trash: Option<&dyn Trash>,
        keep: bool,
    ) -> Result<Applied, ApiError> {
        for change in &self.changes {
            let want = if undo { &change.before } else { &change.after };
            let file = |node: &Option<Node>| matches!(node, None | Some(Node::File(_)));
            let rewritten = matches!(
                (&change.before, &change.after),
                (Some(Node::File(_)), Some(Node::File(_)))
            );
            if rewritten || (change.exact && file(&change.before) && file(&change.after)) {
                let expected = if undo { &change.after } else { &change.before };
                if &capture(&change.path)? != expected {
                    return Err(ApiError::Conflict(change.path.clone()));
                }
                continue;
            }
            if want.is_some() && fs::symlink_metadata(&change.path).is_ok() {
                return Err(ApiError::Conflict(change.path.clone()));
            }
        }
        tasks::pause::point("file_step.checked");
        let keep = if keep { Keep::Undo } else { Keep::Rollback };
        // One budget for the whole step: what each path keeps in memory adds up.
        let mut budget = KEEP_LIMIT;
        let mut made: Vec<Put> = Vec::with_capacity(self.changes.len());
        let mut taken = Vec::new();
        for at in 0..self.changes.len() {
            let change = &self.changes[at];
            if (if undo { &change.before } else { &change.after }).is_none() {
                files_at(&change.path, &mut taken);
            }
            match put(&mut self.changes[at], undo, trash, keep, &mut budget) {
                Ok(done) => made.push(done),
                Err(err) => {
                    let mut left = Vec::new();
                    for back in (0..at).rev() {
                        let change = &mut self.changes[back];
                        // Gone without being kept: nothing to put back, so it is reported.
                        if made[back].lost {
                            left.push(change.path.clone());
                            continue;
                        }
                        let (made_here, was) = if undo {
                            (&change.before, &change.after)
                        } else {
                            (&change.after, &change.before)
                        };
                        // A file this pass made anew goes for good: the step keeps its content. Anything else goes back
                        // the way it came: a file taken back from the trash returns there (its old item is used up),
                        // a file overwritten gets its content again.
                        let back_out = match (made_here, was) {
                            (Some(node @ (Node::File(_) | Node::Folder(_))), None) => {
                                remove(&change.path, Some(node)).map(|()| Vec::<Utf8PathBuf>::new())
                            }
                            // Taken back from the trash, overwritten, or emptied.
                            (Some(Node::Trashed(_)), None) | (Some(_), Some(_)) | (None, _) => {
                                // Putting back writes what it held; nothing is taken, so nothing counts.
                                let mut unlimited = u64::MAX;
                                put(change, !undo, trash, keep, &mut unlimited).map(|_| Vec::new())
                            }
                        };
                        match back_out {
                            Ok(_) => left.extend(remove_parents(&made[back].parents)),
                            Err(again) => {
                                logging::warn!("cannot put back", file = change.path, why = again);
                                left.push(change.path.clone());
                                // A folder set aside may be left at a name only the error knows.
                                if let ApiError::RollbackFailed { left: aside, .. } = again {
                                    left.extend(aside.into_iter().filter(|p| *p != change.path));
                                }
                            }
                        }
                    }
                    return Err(if left.is_empty() {
                        err
                    } else {
                        ApiError::RollbackFailed {
                            cause: Box::new(err),
                            left,
                        }
                    });
                }
            }
        }
        // A folder someone put something else into stays, and stays known.
        self.folders.retain(|dir| fs::symlink_metadata(dir).is_ok());
        let empty = |dir: &Utf8PathBuf| {
            dir.read_dir_utf8()
                .is_ok_and(|mut entries| entries.next().is_none())
        };
        for at in (0..self.folders.len()).rev() {
            if empty(&self.folders[at]) && remove_parents(&self.folders[at..=at]).is_empty() {
                self.folders.remove(at);
            }
        }
        self.folders
            .extend(made.into_iter().flat_map(|put| put.parents));
        self.taken.clone_from(&taken);
        Ok(Applied {
            paths: self.changes.iter().map(|c| c.path.clone()).collect(),
            taken,
        })
    }
}

/// Adds the file at `path`, or the files in the folder there, to `found`: a link as itself, a folder that cannot be
/// read without its files.
fn files_at(path: &Utf8Path, found: &mut Vec<Utf8PathBuf>) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if !meta.is_dir() {
        found.push(path.to_owned());
    } else if let Ok(entries) = path.read_dir_utf8() {
        for entry in entries.flatten() {
            files_at(entry.path(), found);
        }
    }
}

/// What a step keeps of what it takes from a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keep {
    /// Everything, for undo: what cannot be kept is not taken.
    Undo,
    /// What it can, only to put back if a later path of the step fails (undo is off); what it cannot keep goes and is
    /// reported if the step has to be put back. A trash that was to take it and refuses stops it.
    Rollback,
}

/// What [`put`] did to a path.
struct Put {
    /// The folders made above it.
    parents: Vec<Utf8PathBuf>,
    /// Whether what it held went without being kept.
    lost: bool,
}

/// Puts the path of `change` into its state before (`undo`) or after; what it took is kept as `keep` says, in memory
/// within `budget`, which it uses up. On failure the path and its folders are as they were.
fn put(
    change: &mut Change,
    undo: bool,
    trash: Option<&dyn Trash>,
    keep: Keep,
    budget: &mut u64,
) -> Result<Put, ApiError> {
    let Change {
        path,
        before,
        after,
        exact,
    } = change;
    let (want, other) = if undo {
        (before, after)
    } else {
        (after, before)
    };
    match want {
        Some(node) => {
            let parents = create_parents(path)?;
            let written = match node {
                Node::Trashed(item) => {
                    let trash = trash.ok_or_else(|| {
                        ApiError::Invalid(msg!("error-trash-missing", file = file(path.to_owned())))
                    })?;
                    trash.restore(item, path).map_err(|err| match err {
                        RestoreError::Gone => ApiError::Invalid(msg!(
                            "error-gone-from-trash",
                            file = file(path.to_owned())
                        )),
                        RestoreError::Failed(why) => ApiError::Invalid(msg!(
                            "error-not-restored",
                            file = file(path.to_owned()),
                            why = message(crate::refusal::trash(&why))
                        )),
                    })
                }
                _ => write_node(path, node, other.as_ref()),
            };
            match written {
                Ok(()) => {
                    // The next step back compares with what the trash gave back.
                    if *exact
                        && matches!(node, Node::Trashed(_))
                        && let Ok(Some(back)) = capture(path)
                    {
                        *node = back;
                    }
                    Ok(Put {
                        parents,
                        lost: false,
                    })
                }
                Err(err) => {
                    remove_parents(&parents);
                    Err(err)
                }
            }
        }
        None => {
            let (now, lost) = take(path, trash, keep, budget)?;
            if let Some(now) = now {
                *other = Some(now);
            }
            Ok(Put {
                parents: Vec::new(),
                lost,
            })
        }
    }
}

/// Empties `path` and returns what it held: in `trash` unless it is an empty file or folder or the trash refuses,
/// else in memory within `budget`, which it uses up. `None` if nothing was there or nothing is kept; with
/// [`Keep::Rollback`] also what cannot be kept goes, and the flag says so.
fn take(
    path: &Utf8Path,
    trash: Option<&dyn Trash>,
    keep: Keep,
    budget: &mut u64,
) -> Result<(Option<Node>, bool), ApiError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok((None, false)),
        Err(err) => return Err(io_error(path)(err)),
    };
    let link = meta.file_type().is_symlink();
    let empty = if meta.is_dir() {
        fs::read_dir(path).is_ok_and(|mut read| read.next().is_none())
    } else {
        // A link has no length on Windows.
        !link && meta.len() == 0
    };
    if !empty && let Some(trash) = trash {
        match trash.trash(path) {
            Ok(item) => return Ok((Some(Node::Trashed(item)), false)),
            // Without undo the trash was all that could bring it back: it is not deleted for good instead.
            Err(TrashError::Refused(err)) if keep == Keep::Rollback => {
                return Err(ApiError::Invalid(msg!(
                    "error-trash-refused",
                    file = file(path.to_owned()),
                    why = text(err.to_string())
                )));
            }
            Err(TrashError::Refused(_)) => {
                logging::warn!(
                    "the trash refused a file; it is deleted for good",
                    file = path
                )
            }
            // In the trash under an unknown name: nothing may come back over this path in its stead.
            Err(TrashError::Untracked(err)) => {
                return Err(ApiError::Invalid(msg!(
                    "error-trash-untracked",
                    file = file(path.to_owned()),
                    why = message(crate::refusal::trash(&err))
                )));
            }
        }
    }
    let lose = |path: &Utf8Path| remove(path, None).map(|()| (None, true));
    // A link would come back as a copy of what it points to.
    if link {
        if keep == Keep::Rollback {
            return lose(path);
        }
        return Err(ApiError::Invalid(msg!(
            "error-link-not-kept",
            file = file(path.to_owned())
        )));
    }
    let too_large = || {
        ApiError::Invalid(match trash {
            Some(_) => msg!(
                "error-trash-refused-too-large",
                file = file(path.to_owned())
            ),
            None => msg!("error-too-large-to-keep", file = file(path.to_owned())),
        })
    };
    // Measured before it is read: what is too large to keep is never held.
    if size_below(path) > *budget {
        return if keep == Keep::Rollback {
            lose(path)
        } else {
            Err(too_large())
        };
    }
    let now = capture(path)?;
    let size = now.as_ref().map_or(0, Node::size);
    if size > *budget {
        return if keep == Keep::Rollback {
            lose(path)
        } else {
            Err(too_large())
        };
    }
    *budget -= size;
    remove(path, now.as_ref())?;
    Ok((now, false))
}

/// Whether an ontology of the place `path` is still open although its file is gone: with unsaved changes, or shown by a
/// tab. What comes to that place would be read in its stead, and what it holds is nowhere else.
pub(crate) fn still_open(snapshot: &Snapshot, tabs: &BTreeSet<DocId>, path: &Utf8Path) -> bool {
    if fs::symlink_metadata(path).is_ok() {
        return false;
    }
    let place = crate::paths::location_key(path);
    snapshot
        .documents()
        .filter(|doc| doc.edited() || tabs.contains(&doc.id()))
        .any(|doc| crate::paths::location_key(doc.path()) == place)
}

/// The path of `request` and what blocks it.
fn target(
    state: &ProjectState,
    snapshot: &Snapshot,
    request: &NewFileDto,
) -> (Option<Utf8PathBuf>, String, Vec<Check>) {
    let mut checks = Vec::new();
    let name = request.name.trim();
    let mut file = name.to_owned();
    if name.is_empty() {
        checks.push(Check::blocker(
            CheckCode::NameMissing,
            msg!("check-name-missing"),
        ));
    } else if name.contains(['/', '\\']) || name == "." || name == ".." {
        checks.push(Check::blocker(
            CheckCode::NameInvalid,
            msg!("check-name-separator"),
        ));
    } else if !name.contains('.') {
        match request.kind {
            NewFileKind::Ontology => {
                file = format!("{name}.{}", request.format.unwrap_or_default().extension());
            }
            NewFileKind::Catalog => file = format!("{name}.xml"),
            NewFileKind::Folder | NewFileKind::Text => {}
        }
    }
    let folder = match files::inside(&state.root, &request.folder) {
        Ok(folder) => folder,
        Err(_) => {
            checks.push(Check::blocker(
                CheckCode::OutsideProject,
                msg!("check-folder-outside"),
            ));
            return (None, file, checks);
        }
    };
    let path = folder.join(&file);
    let rel = if request.folder.is_empty() {
        file.clone()
    } else {
        format!("{}/{file}", request.folder)
    };
    if !checks.iter().any(|c| c.blocker) && fs::symlink_metadata(&path).is_ok() {
        checks.push(Check::blocker(
            CheckCode::Exists,
            msg!("check-file-exists", file = text(rel.clone())),
        ));
    } else if still_open(snapshot, &state.session.lock_tabs(), &path) {
        checks.push(Check::blocker(
            CheckCode::Exists,
            msg!("check-still-open", file = text(rel.clone())),
        ));
    }
    (Some(path), rel, checks)
}

/// The ontology IRI suggested for a new ontology file named `name`: the current ontology's IRI up to its last `/`
/// with the name without extension, else `http://example.org/<name>`.
fn suggested_iri(snapshot: &Snapshot, name: &str) -> String {
    let stem = name.trim();
    let stem = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem);
    let base = snapshot
        .current_ontology()
        .and_then(|doc| snapshot.document(doc))
        .and_then(|d| {
            d.store()
                .ontology_ids()
                .find_map(|(_, id)| id.iri.as_ref().map(ToString::to_string))
        })
        .and_then(|iri| iri.rsplit_once('/').map(|(base, _)| format!("{base}/")))
        .filter(|base| base.contains("://") && !base.ends_with("://"))
        .unwrap_or_else(|| "http://example.org/".to_owned());
    format!("{base}{stem}")
}

/// What `request` would make.
pub(crate) fn preview_new_file(
    state: &ProjectState,
    snapshot: &Snapshot,
    request: &NewFileDto,
) -> NewFilePreview {
    new_file(state, snapshot, request).preview
}

/// What a request for a new file means now: the preview shows it, and carrying it out makes just this.
struct NewFile {
    preview: NewFilePreview,
    /// The file; `None` if its folder is not in the project.
    path: Option<Utf8PathBuf>,
    /// The IRI of a new ontology: the one the user wrote, else the suggested one.
    iri: Option<String>,
}

fn new_file(state: &ProjectState, snapshot: &Snapshot, request: &NewFileDto) -> NewFile {
    let (path, rel, mut checks) = target(state, snapshot, request);
    let suggested =
        (request.kind == NewFileKind::Ontology).then(|| suggested_iri(snapshot, &request.name));
    let written = request.ontology_iri.as_deref().map(str::trim);
    let iri = suggested
        .as_deref()
        .map(|suggested| written.unwrap_or(suggested).to_owned());
    if request.kind == NewFileKind::Ontology
        && let Some(iri) = written
        && !model::wellformed::is_absolute_iri(iri)
    {
        checks.push(Check::blocker(
            CheckCode::IriInvalid,
            msg!("check-ontology-iri-not-absolute"),
        ));
    }
    let key = preview_key(&format!(
        "{:?}\n{path:?}\n{iri:?}\n{:?}\n{}\n{checks:?}",
        request.kind, request.format, request.set_current
    ));
    NewFile {
        preview: NewFilePreview {
            path: rel,
            suggested_iri: suggested,
            checks,
            key,
        },
        path,
        iri,
    }
}

/// The namespace of the default prefix of a new ontology with IRI `iri`.
fn default_namespace(iri: &str) -> String {
    if iri.ends_with('#') || iri.ends_with('/') {
        iri.to_owned()
    } else {
        format!("{iri}#")
    }
}

/// The bytes of a new ontology file in `format` with the ontology `iri` and its default prefix (neither if `iri` is
/// empty) and the prefixes of the OWL vocabulary, written by the format's writer.
pub(crate) fn ontology_bytes(format: NewFileFormat, iri: &str) -> Result<Vec<u8>, ApiError> {
    let ns = (!iri.is_empty()).then(|| default_namespace(iri));
    let default = ns.as_deref().map(|ns| ("", ns));
    let vocabulary = model::vocab::STANDARD_PREFIXES;
    let header = model::Component::OntologyID(model::OntologyId {
        iri: (!iri.is_empty()).then(|| model::iri(iri)),
        viri: None,
    });
    let format = format.format();
    let document = model::Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::new(),
        model::Editable::default(),
        model::ParsedOntology {
            format,
            components: vec![std::sync::Arc::new(header.into())],
            prefixes: Some(
                default
                    .into_iter()
                    .chain(vocabulary)
                    .map(|(name, namespace)| (name.to_owned(), namespace.to_owned()))
                    .collect(),
            ),
            unmapped: model::Unmapped::default(),
            file: model::FileState::of(b""),
        },
    );
    syntax::write_whole(
        &document,
        format,
        false,
        model::LineEnd::Lf,
        &[],
        model::MissingDeclarations::Reject,
        // A new file is a few lines: checked always, whatever `write.read_back` says.
        model::ReadBack::Check,
    )
    .map(model::Written::into_bytes)
    .map_err(|err| {
        ApiError::Invalid(msg!(
            "error-new-file-not-written",
            format = text(format.to_string()),
            why = message(crate::refusal::write(&err))
        ))
    })
}

/// An empty OASIS catalog.
pub(crate) const CATALOG_TEXT: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
<catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n</catalog>\n";

/// The step that makes `request`, with its relative path; [`ApiError::PreviewChanged`] if it no longer means the
/// preview `key` the user saw, and an error if a check blocks it.
pub(crate) fn plan_new_file(
    state: &ProjectState,
    snapshot: &Snapshot,
    request: &NewFileDto,
    key: &str,
) -> Result<(FileStep, String), ApiError> {
    let NewFile { preview, path, iri } = new_file(state, snapshot, request);
    if preview.key != key {
        return Err(ApiError::PreviewChanged);
    }
    if let Some(blocker) = preview.checks.iter().find(|c| c.blocker) {
        return Err(ApiError::Invalid(blocker.message.clone()));
    }
    let Some(path) = path else {
        return Err(ApiError::Invalid(msg!("check-folder-outside")));
    };
    let node = match request.kind {
        NewFileKind::Folder => Node::Folder(Vec::new()),
        NewFileKind::Text => Node::File(Vec::new()),
        NewFileKind::Catalog => Node::File(CATALOG_TEXT.as_bytes().to_vec()),
        NewFileKind::Ontology => Node::File(ontology_bytes(
            request.format.unwrap_or_default(),
            iri.as_deref().unwrap_or_default(),
        )?),
    };
    let what = match request.kind {
        NewFileKind::Ontology => "Ontology",
        NewFileKind::Folder => "Folder",
        NewFileKind::Text => "File",
        NewFileKind::Catalog => "Catalog",
    };
    let name = path.file_name().unwrap_or_default().to_owned();
    Ok((
        FileStep {
            label: msg!("undo-new-file", what = case(what), name = text(name)),
            changes: vec![Change {
                path,
                before: None,
                after: Some(node),
                exact: false,
            }],
            folders: Vec::new(),
            taken: Vec::new(),
        },
        preview.path,
    ))
}

/// The paths asked for, absolute, and what blocks them.
fn delete_targets(
    state: &ProjectState,
    paths: &[String],
) -> (Vec<(String, Utf8PathBuf)>, Vec<Check>) {
    let mut checks = Vec::new();
    let mut out = Vec::new();
    for rel in paths {
        match files::inside(&state.root, rel) {
            Ok(path) if !rel.is_empty() => {
                if fs::symlink_metadata(&path).is_err() {
                    checks.push(Check::blocker(
                        CheckCode::Gone,
                        msg!("check-gone", file = text(rel.clone())),
                    ));
                } else if !out
                    .iter()
                    .any(|(_, p): &(String, Utf8PathBuf)| path.starts_with(p))
                {
                    out.retain(|(_, p): &(String, Utf8PathBuf)| !p.starts_with(&path));
                    out.push((rel.clone(), path));
                }
            }
            _ => checks.push(Check::blocker(
                CheckCode::OutsideProject,
                msg!("check-outside", file = text(rel.clone())),
            )),
        }
    }
    if out.is_empty() && checks.is_empty() {
        checks.push(Check::blocker(
            CheckCode::NothingToDo,
            msg!("check-nothing-to-delete"),
        ));
    }
    (out, checks)
}

/// Short names of up to five of `iris`, „and n more“.
fn some(iris: &[String], snapshot: &Snapshot) -> Arg {
    let prefixes = snapshot
        .documents()
        .next()
        .map(|d| d.prefixes().clone())
        .unwrap_or_default();
    let names: Vec<String> = iris
        .iter()
        .take(5)
        .map(|i| tokens::short_name(i, &prefixes))
        .collect();
    let names = names.join(", ");
    match iris.len() {
        0..=5 => Arg::text(names),
        all => Arg::message(msg!(
            "names-and-more",
            names = text(names),
            count = number(all - 5)
        )),
    }
}

/// The files below `path` (itself if a file), absolute.
fn files_below(path: &Utf8Path) -> Vec<Utf8PathBuf> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Vec::new();
    };
    if !meta.is_dir() {
        return vec![path.to_owned()];
    }
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(child) = Utf8PathBuf::from_path_buf(entry.path()) {
                out.extend(files_below(&child));
            }
        }
    }
    out.sort();
    out
}

/// The bytes of the files below `path` (itself if a file); a link counts as itself, not as what it points to.
fn size_below(path: &Utf8Path) -> u64 {
    files_below(path)
        .iter()
        .filter_map(|f| fs::symlink_metadata(f).ok())
        .map(|m| m.len())
        .sum()
}

/// Whether below `path` (or at it) is what a step cannot keep for undo as it is: a link, or a name that is not UTF-8.
fn holds_what_cannot_be_kept(path: &Utf8Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    meta.is_dir()
        && fs::read_dir(path).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| match Utf8PathBuf::from_path_buf(entry.path()) {
                    Ok(child) => holds_what_cannot_be_kept(&child),
                    Err(_) => true,
                })
        })
}

/// The key of a preview of a deletion: its files, their consequences, the checks, the trash, and the size and time of each file
/// that goes, so that another file under the same name is another preview.
fn delete_key(
    files: &[FileConsequences],
    checks: &[Check],
    trash: bool,
    undoable: bool,
    gone: &BTreeSet<Utf8PathBuf>,
) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    for file in files {
        let _ = writeln!(
            text,
            "{}\t{:?}\t{}",
            file.path,
            file.kind,
            file.notes
                .iter()
                .chain(&file.details)
                .map(Message::key)
                .collect::<Vec<_>>()
                .join("\u{1f}")
        );
    }
    for check in checks {
        let _ = writeln!(
            text,
            "{:?}\t{}\t{}",
            check.code,
            check.blocker,
            check.message.key()
        );
    }
    let _ = writeln!(text, "{trash}\t{undoable}");
    for file in gone {
        let (len, time) = stamp(file);
        let _ = writeln!(text, "{file}\t{len}\t{time:?}");
    }
    preview_key(&text)
}

/// What a file below a deleted path was when the preview was made, for its key: changed, it is another file.
fn stamp(path: &Utf8Path) -> (u64, Option<std::time::SystemTime>) {
    fs::symlink_metadata(path).map_or((0, None), |meta| (meta.len(), meta.modified().ok()))
}

/// What deleting the one file `file` would mean, given the files `gone` that go with it, but for the imports it affects
/// ([`imports_affected`]).
fn notes_of(
    state: &ProjectState,
    snapshot: &Snapshot,
    file: &Utf8Path,
    gone: &BTreeSet<Utf8PathBuf>,
) -> Vec<Message> {
    let mut notes = Vec::new();
    if let Some(info) = state.documents.iter().find(|d| d.path == file)
        && let Some(document) = snapshot.document(info.id)
    {
        let doc: DocId = info.id;
        if document.dirty() {
            notes.push(msg!("note-unsaved-lost"));
        }
        if snapshot.current_ontology() == Some(doc) {
            notes.push(msg!("note-current-ontology"));
        }
        let others: Vec<_> = snapshot
            .documents()
            .filter(|d| d.id() != doc && !gone.contains(d.path()))
            .collect();
        let declared: BTreeSet<String> = declared_entities(document.store())
            .map(|(_, iri)| iri.to_string())
            .collect();
        let orphans: Vec<String> = declared
            .iter()
            .filter(|iri| {
                let iri = model::iri(iri);
                !others
                    .iter()
                    .any(|d| d.store().declarations(&iri).next().is_some())
                    && others.iter().any(|d| d.store().mentions(&iri))
            })
            .cloned()
            .collect();
        if !declared.is_empty() {
            notes.push(msg!("note-declares", count = number(declared.len())));
        }
        if !orphans.is_empty() {
            notes.push(msg!(
                "note-become-undeclared",
                count = number(orphans.len()),
                names = same(some(&orphans, snapshot))
            ));
        }
    } else if state.catalogs.contains_key(file) {
        let used = state.imports.iter().any(|import| {
            matches!(&import.resolution, Resolution::Catalog { catalog, .. } if catalog == file)
                && !gone.contains(&import.from)
        });
        if !used {
            notes.push(msg!("note-catalog-unused"));
        }
    } else if state.settings_file(settings::PROJECT_SETTINGS).as_deref() == Some(file) {
        notes.push(msg!("note-project-settings"));
    }
    notes
}

/// The imports of files that stay which `path`, a file or a folder, takes part in, given the files `gone` that go with
/// it: how many there are, and one sentence for each file of `path` and imported IRI. An import whose file and catalog
/// both go counts once, at its file.
fn imports_affected(
    state: &ProjectState,
    path: &Utf8Path,
    gone: &BTreeSet<Utf8PathBuf>,
) -> (Option<Message>, Vec<(Utf8PathBuf, Message)>) {
    let goes = |file: &&Utf8PathBuf| file.starts_with(path) && gone.contains(*file);
    let mut importers: BTreeMap<(&Utf8PathBuf, bool, &str), BTreeSet<&Utf8Path>> = BTreeMap::new();
    for import in state.imports.iter().filter(|i| !gone.contains(&i.from)) {
        let (file, catalog) = match &import.resolution {
            Resolution::Catalog { file, catalog, .. } => (Some(file), Some(catalog)),
            Resolution::ProjectFile { file } | Resolution::File { file } => (Some(file), None),
            Resolution::Web { .. } | Resolution::Unresolved { .. } => (None, None),
        };
        let part = (file.filter(goes).map(|file| (file, false)))
            .or_else(|| catalog.filter(goes).map(|catalog| (catalog, true)));
        if let Some((part, is_catalog)) = part {
            importers
                .entry((part, is_catalog, &import.iri))
                .or_default()
                .insert(&import.from);
        }
    }
    let count: usize = importers.values().map(BTreeSet::len).sum();
    let ontologies: BTreeSet<_> = importers.values().flatten().collect();
    let summary = (count > 0).then(|| {
        msg!(
            "note-imports-affected",
            count = number(count),
            files = number(ontologies.len())
        )
    });
    let details = importers
        .iter()
        .map(|((part, is_catalog, iri), from)| {
            let files: Vec<_> = from
                .iter()
                .map(|from| crate::paths::shown(&state.root, from))
                .collect();
            let files = files.join(", ");
            let detail = if *is_catalog {
                msg!(
                    "note-catalog-used",
                    iri = text((*iri).to_owned()),
                    files = text(files)
                )
            } else {
                msg!(
                    "note-imported",
                    files = text(files),
                    count = number(from.len()),
                    iri = text((*iri).to_owned())
                )
            };
            ((*part).clone(), detail)
        })
        .collect();
    (summary, details)
}

/// What deleting `paths` (relative with `/`) would mean.
pub(crate) fn preview_delete_files(
    state: &ProjectState,
    snapshot: &Snapshot,
    paths: &[String],
    trash: bool,
    undoable: bool,
) -> DeleteFilesPreview {
    let (targets, mut checks) = delete_targets(state, paths);
    let gone: BTreeSet<Utf8PathBuf> = targets.iter().flat_map(|(_, p)| files_below(p)).collect();
    let mut size = 0;
    let mut files_out = Vec::new();
    for (rel, path) in &targets {
        let folder = path.is_dir();
        let (affected, details) = imports_affected(state, path, &gone);
        let of_file = |file: &Utf8Path, note: Message| {
            if !folder {
                return note;
            }
            let name = file.strip_prefix(path).unwrap_or(file).to_string();
            msg!("note-of-file", file = text(name), note = message(note))
        };
        let mut notes = Vec::new();
        if folder {
            let below = files_below(path);
            notes.push(msg!("note-holds", count = number(below.len())));
            notes.extend(affected);
            for file in &below {
                let own = notes_of(state, snapshot, file, &gone);
                notes.extend(own.into_iter().map(|note| of_file(file, note)));
            }
            let tabs = state.session.lock_tabs();
            for info in &state.documents {
                if let Ok(name) = info.path.strip_prefix(path)
                    && still_open(snapshot, &tabs, &info.path)
                {
                    notes.push(msg!("note-gone-stays-open", file = text(name.to_string())));
                }
            }
        } else {
            notes = notes_of(state, snapshot, path, &gone);
            notes.extend(affected);
        }
        if notes.is_empty() {
            notes.push(msg!("note-nothing-depends"));
        }
        size += size_below(path);
        let kind = if folder {
            FileEntryKind::Folder
        } else if state.documents.iter().any(|d| &d.path == path) {
            FileEntryKind::Ontology
        } else if state.catalogs.contains_key(path) {
            FileEntryKind::Catalog
        } else {
            FileEntryKind::Other
        };
        files_out.push(FileConsequences {
            path: rel.clone(),
            kind,
            notes,
            details: details
                .into_iter()
                .map(|(file, detail)| of_file(&file, detail))
                .collect(),
        });
    }
    if !trash
        && undoable
        && targets
            .iter()
            .any(|(_, path)| holds_what_cannot_be_kept(path))
    {
        checks.push(Check::blocker(
            CheckCode::CannotKeep,
            msg!("check-cannot-keep"),
        ));
    }
    if !trash && size > KEEP_LIMIT {
        checks.push(Check::blocker(CheckCode::TooLarge, msg!("check-too-large")));
    }
    let key = delete_key(&files_out, &checks, trash, undoable, &gone);
    DeleteFilesPreview {
        revision: snapshot.revision().into(),
        files: files_out,
        checks,
        trash,
        undoable,
        key,
    }
}

/// The step that deletes `paths`, with undo as `undoable` says; an error if a check blocks it, and
/// [`ApiError::PreviewChanged`] if what deleting means is no longer the preview `key` the user saw, undo among it.
pub(crate) fn plan_delete_files(
    state: &ProjectState,
    snapshot: &Snapshot,
    paths: &[String],
    trash: bool,
    undoable: bool,
    key: &str,
) -> Result<FileStep, ApiError> {
    let preview = preview_delete_files(state, snapshot, paths, trash, undoable);
    if preview.key != key {
        return Err(ApiError::PreviewChanged);
    }
    if let Some(blocker) = preview.checks.iter().find(|c| c.blocker) {
        return Err(ApiError::Invalid(blocker.message.clone()));
    }
    let (targets, _) = delete_targets(state, paths);
    // What each path holds is taken when the step runs (to the trash, or into memory).
    let changes = targets
        .iter()
        .map(|(_, path)| Change {
            path: path.clone(),
            before: None,
            after: None,
            exact: false,
        })
        .collect();
    let label = match targets.as_slice() {
        [(rel, _)] => msg!(
            "undo-delete",
            name = text(rel.rsplit('/').next().unwrap_or(rel).to_owned())
        ),
        many => msg!("undo-delete-files", count = number(many.len())),
    };
    Ok(FileStep {
        label,
        changes,
        folders: Vec::new(),
        taken: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_file_formats_are_named_from_the_format_table() {
        let named = NewFileFormat::named();
        for format in NewFileFormat::ALL {
            // A new format fails to compile here until it is listed.
            match format {
                NewFileFormat::Turtle
                | NewFileFormat::RdfXml
                | NewFileFormat::Functional
                | NewFileFormat::Manchester
                | NewFileFormat::OwlXml => {}
            }
            let row = named.iter().find(|n| n.format == format);
            assert_eq!(row.map(|n| n.name.as_str()), Some(format.format().name()));
        }
        assert_eq!(named.len(), NewFileFormat::ALL.len());
        assert_eq!(named[0].format, NewFileFormat::default());
    }

    fn folder() -> (tempfile::TempDir, Utf8PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_path_buf())
            .unwrap_or_else(|_| panic!("UTF-8"));
        (dir, root)
    }

    fn entries(root: &Utf8Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(root)
            .map(|read| {
                read.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn a_folder_with_the_longest_name_comes_back() {
        let (_dir, root) = folder();
        // Windows: within the 260 characters of a whole path, the temporary folder too.
        let name = "f".repeat(if cfg!(windows) { 150 } else { 255 });
        let mut step = FileStep {
            label: crate::message::foreign("Make"),
            changes: vec![Change {
                path: root.join(&name),
                before: None,
                after: Some(Node::Folder(vec![(
                    "a".to_owned(),
                    Node::File(b"a".to_vec()),
                )])),
                exact: false,
            }],
            folders: Vec::new(),
            taken: Vec::new(),
        };
        step.apply(false, None, true)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(entries(&root), vec![name]);
    }

    #[test]
    fn a_failed_step_writes_back_what_it_overwrote() {
        let (_dir, root) = folder();
        fs::write(root.join("x.toml"), "old").unwrap_or_else(|e| panic!("{e}"));
        let mut step = FileStep {
            label: crate::message::foreign("Change"),
            changes: vec![
                Change {
                    path: root.join("x.toml"),
                    before: Some(Node::File(b"old".to_vec())),
                    after: Some(Node::File(b"new".to_vec())),
                    exact: false,
                },
                Change {
                    // Cannot be written: a NUL in its name.
                    path: root.join("b\0c"),
                    before: None,
                    after: Some(Node::File(b"b".to_vec())),
                    exact: false,
                },
            ],
            folders: Vec::new(),
            taken: Vec::new(),
        };
        assert!(step.apply(false, None, true).is_err());
        assert_eq!(
            fs::read(root.join("x.toml")).unwrap_or_else(|e| panic!("{e}")),
            b"old"
        );
    }

    #[cfg(unix)]
    #[test]
    fn what_cannot_come_back_as_it_was_is_refused_before_anything_changes() {
        use std::os::unix::ffi::OsStrExt;
        let (_dir, root) = folder();
        let odd = root.join("odd");
        fs::create_dir(&odd).unwrap_or_else(|e| panic!("{e}"));
        let name = std::ffi::OsStr::from_bytes(b"\xff.md");
        let mut refused = vec![root.join("link.md")];
        // APFS rejects names that are not UTF-8, so there is no such name to refuse on macOS.
        const EILSEQ: i32 = 92;
        match fs::write(odd.as_std_path().join(name), "x") {
            Ok(()) => refused.push(odd.clone()),
            Err(err) if cfg!(target_os = "macos") => {
                assert_eq!(err.raw_os_error(), Some(EILSEQ), "{err}")
            }
            Err(err) => panic!("{err}"),
        }
        fs::write(root.join("real.md"), "real").unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(root.join("real.md"), root.join("link.md"))
            .unwrap_or_else(|e| panic!("{e}"));
        for path in refused {
            let taken = take(&path, None, Keep::Undo, &mut KEEP_LIMIT.clone());
            assert!(taken.is_err(), "{path}");
            assert!(fs::symlink_metadata(&path).is_ok(), "{path} stays");
        }
        assert_eq!(
            fs::read(root.join("real.md")).unwrap_or_else(|e| panic!("{e}")),
            b"real"
        );
    }

    #[test]
    fn an_exact_step_sees_a_change_after_undo_and_redo() {
        let (_dir, root) = folder();
        let trash = crate::trash::FolderTrash::new(root.join("trash"));
        let path = root.join("settings.toml");
        let mut step = FileStep {
            label: crate::message::foreign("Change"),
            changes: vec![Change {
                path: path.clone(),
                before: None,
                after: Some(Node::File(b"mine".to_vec())),
                exact: true,
            }],
            folders: Vec::new(),
            taken: Vec::new(),
        };
        let mut apply = |undo: bool| step.apply(undo, Some(&trash), true);
        for undo in [false, true, false, true, false] {
            apply(undo).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(path.exists(), !undo);
        }
        fs::write(&path, "theirs").unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(apply(true), Err(ApiError::Conflict(_))));
        assert_eq!(fs::read(&path).unwrap_or_else(|e| panic!("{e}")), b"theirs");
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn a_link_goes_to_the_trash_and_what_it_leads_to_stays() {
        let (_dir, root) = folder();
        let trash = crate::trash::FolderTrash::new(root.join("trash"));
        let (real, link) = (root.join("real"), root.join("link"));
        fs::create_dir(&real).unwrap_or_else(|e| panic!("{e}"));
        fs::write(real.join("a.md"), "a").unwrap_or_else(|e| panic!("{e}"));
        let step = || FileStep {
            label: crate::message::foreign("Delete"),
            changes: vec![Change {
                path: link.clone(),
                before: None,
                after: None,
                exact: false,
            }],
            folders: Vec::new(),
            taken: Vec::new(),
        };
        let is_link = || fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink());
        crate::trash::folder_link(real.as_std_path(), link.as_std_path());
        let mut kept = step();
        kept.apply(false, Some(&trash), true)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!is_link());
        kept.apply(true, Some(&trash), true)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(is_link(), "it comes back as a link");
        // Without a trash and without undo it goes for good, alone.
        step()
            .apply(false, None, false)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!is_link());
        assert_eq!(entries(&real), ["a.md"]);
    }

    #[test]
    fn failed_folder_step_leaves_nothing_behind() {
        let (_dir, root) = folder();
        let mut step = FileStep {
            label: crate::message::foreign("Make"),
            changes: vec![
                Change {
                    path: root.join("new/deep/x.txt"),
                    before: None,
                    after: Some(Node::File(b"x".to_vec())),
                    exact: false,
                },
                Change {
                    path: root.join("f"),
                    before: None,
                    // The second child cannot be written: a NUL in its name.
                    after: Some(Node::Folder(vec![
                        ("a".to_owned(), Node::File(b"a".to_vec())),
                        ("b\0c".to_owned(), Node::File(b"b".to_vec())),
                    ])),
                    exact: false,
                },
            ],
            folders: Vec::new(),
            taken: Vec::new(),
        };
        assert!(step.apply(false, None, true).is_err());
        assert_eq!(entries(&root), Vec::<String>::new());
    }
}
