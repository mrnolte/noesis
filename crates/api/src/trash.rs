//! The system's trash for files deleted in the Project tool window: what a step on files removes goes
//! there, and undo takes it back. Windows and Linux through the crate `trash`; macOS through an implementation the
//! app installs ([`install`]), as `trash` cannot restore there.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use camino::{Utf8Path, Utf8PathBuf};

/// An item in the trash: the id the trash gives it (a path in the trash), and which files it is. A trash may give the
/// id of an item that is gone to the next one of that name, which is another item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashedItem {
    id: OsString,
    /// The files the trash keeps for it, as they were when it came there.
    kept: Vec<(PathBuf, Stamp)>,
}

/// What tells a file from another at the same path: where it is stored, and when that last changed, as a file system may
/// store the next file in the same place. A file changed in the trash is so taken for another. The file systems of
/// macOS use no place twice, and what macOS notes at a file in the trash must not count. Nothing on Windows, where the
/// ids of a trash are not given twice.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp(#[cfg(unix)] (u64, u64, i64, i64));

#[cfg(unix)]
fn stamp(path: &Path) -> std::io::Result<Stamp> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = fs::symlink_metadata(path)?;
    let (seconds, nanos) = if cfg!(target_os = "macos") {
        (0, 0)
    } else {
        (meta.ctime(), meta.ctime_nsec())
    };
    Ok(Stamp((meta.dev(), meta.ino(), seconds, nanos)))
}

#[cfg(not(unix))]
fn stamp(path: &Path) -> std::io::Result<Stamp> {
    fs::symlink_metadata(path).map(|_| Stamp())
}

impl TrashedItem {
    /// The item `id`, which just came into the trash and which the trash keeps as the files `kept`.
    pub fn new(id: OsString, kept: Vec<PathBuf>) -> Result<TrashedItem, TrashError> {
        let kept = kept
            .into_iter()
            .map(|path| stamp(&path).map(|stamp| (path, stamp)))
            .collect::<std::io::Result<_>>()
            .map_err(|err| TrashError::Untracked(TrashProblem::NotShown(err.to_string())))?;
        Ok(TrashedItem { id, kept })
    }

    /// An item that a trash keeps as the path `to`.
    pub fn moved_to(to: PathBuf) -> Result<TrashedItem, TrashError> {
        TrashedItem::new(to.clone().into_os_string(), vec![to])
    }

    /// Checks that the trash still keeps this item, not another under its id. Only one that is not there is
    /// [`RestoreError::Gone`]; one that cannot be looked at may still come back later.
    fn check(&self) -> Result<(), RestoreError> {
        for (path, before) in &self.kept {
            match stamp(path) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    return Err(RestoreError::Gone);
                }
                Err(err) => {
                    return Err(RestoreError::Failed(TrashProblem::System(err.to_string())));
                }
                Ok(now) if now != *before => {
                    return Err(RestoreError::Failed(TrashProblem::Changed));
                }
                Ok(_) => {}
            }
        }
        Ok(())
    }
}

/// What is wrong with an item of a trash.
#[derive(Debug, thiserror::Error)]
pub enum TrashProblem {
    /// What the system says.
    #[error("{0}")]
    System(String),
    /// The trash does not show the files it keeps for the item, with what the system says.
    #[error("the trash does not show what it took ({0})")]
    NotShown(String),
    /// The trash did not say where it put this path.
    #[error("{0} went to the trash, which did not say where")]
    NoPlace(String),
    /// This path came into the trash more than once meanwhile.
    #[error("{0} came into the trash more than once meanwhile")]
    Several(String),
    /// This path is not in the trash after deleting it.
    #[error("{0} is not in the trash after deleting it")]
    Missing(String),
    /// The trash holds something else as the item.
    #[error("the trash holds something else in its place, or it was changed there")]
    Changed,
    /// The item came from this path, not from the one it should go back to.
    #[error("it came from {0}")]
    FromElsewhere(String),
}

/// Why an item could not come back.
#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    /// It is no longer in the trash.
    #[error("no longer in the trash")]
    Gone,
    /// The trash refused.
    #[error("{0}")]
    Failed(TrashProblem),
}

/// Why an item did not go to the trash as one that can come back.
#[derive(Debug, thiserror::Error)]
pub enum TrashError {
    /// Nothing happened: the trash refused.
    #[error("{0}")]
    Refused(String),
    /// It went to the trash, but the trash does not say as what, so it can only be taken back from the trash by
    /// hand.
    #[error("{0}")]
    Untracked(TrashProblem),
}

/// A trash: moves files and folders there and back.
pub trait Trash: Send + Sync {
    /// Moves `path` (a file or folder) to the trash.
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, TrashError>;
    /// Moves `item` back to `to`, where nothing is.
    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError>;
}

static INSTALLED: OnceLock<Arc<dyn Trash>> = OnceLock::new();

/// Makes `trash` the one of every core made from now on (the app on macOS); the first call wins.
pub fn install(trash: Arc<dyn Trash>) {
    let _ = INSTALLED.set(trash);
}

/// The trash the app gives its cores ([`CoreOptions::trash`](crate::CoreOptions::trash)): the installed one, else the
/// system's, if `trash` supports it here.
pub fn default_trash() -> Option<Arc<dyn Trash>> {
    if let Some(trash) = INSTALLED.get() {
        return Some(Arc::clone(trash));
    }
    system()
}

/// The system's trash, where the crate `trash` can put back (Windows, Linux).
#[cfg(any(windows, target_os = "linux"))]
pub fn system() -> Option<Arc<dyn Trash>> {
    Some(Arc::new(SystemTrash))
}

/// The system's trash, where the crate `trash` can put back (Windows, Linux).
#[cfg(not(any(windows, target_os = "linux")))]
pub fn system() -> Option<Arc<dyn Trash>> {
    None
}

/// The trash of Windows and of freedesktop.org (Linux) through the crate `trash`.
#[cfg(any(windows, target_os = "linux"))]
#[derive(Debug)]
struct SystemTrash;

#[cfg(any(windows, target_os = "linux"))]
impl Trash for SystemTrash {
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, TrashError> {
        let ids = |items: Vec<trash::TrashItem>| {
            items
                .into_iter()
                .map(|item| {
                    let from = item.original_path();
                    (item.id, from)
                })
                .collect::<Vec<_>>()
        };
        // Without knowing where it lies, the item could not be found again: then nothing goes.
        let origin = origin(path).map_err(|e| TrashError::Refused(e.to_string()))?;
        // The item is the one from that path that was not there before.
        let before = trash::os_limited::list().map_err(|e| TrashError::Refused(e.to_string()))?;
        let before: std::collections::HashSet<OsString> =
            ids(before).into_iter().map(|(id, _)| id).collect();
        trash::delete(path.as_std_path()).map_err(|e| TrashError::Refused(e.to_string()))?;
        let after = trash::os_limited::list()
            .map_err(|e| TrashError::Untracked(TrashProblem::System(e.to_string())))?;
        let id = new_item(&origin, &before, ids(after))?;
        let kept = kept_files(&id);
        TrashedItem::new(id, kept)
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        let items = trash::os_limited::list()
            .map_err(|e| RestoreError::Failed(TrashProblem::System(e.to_string())))?;
        let Some(found) = items.into_iter().find(|i| i.id == item.id) else {
            return Err(RestoreError::Gone);
        };
        let origin =
            origin(to).map_err(|e| RestoreError::Failed(TrashProblem::System(e.to_string())))?;
        if !same_origin(&found.original_path(), &origin) {
            return Err(RestoreError::Failed(TrashProblem::FromElsewhere(
                found.original_path().display().to_string(),
            )));
        }
        item.check()?;
        trash::os_limited::restore_all([found])
            .map_err(|e| RestoreError::Failed(TrashProblem::System(e.to_string())))
    }
}

/// The files a trash of freedesktop.org keeps for the item `id`: its info file, which is the id, and the file or
/// folder itself (`info/<name>.trashinfo` and `files/<name>`).
#[cfg(target_os = "linux")]
fn kept_files(id: &std::ffi::OsStr) -> Vec<PathBuf> {
    let info = PathBuf::from(id);
    let file = info
        .parent()
        .and_then(Path::parent)
        .zip(info.file_stem())
        .map(|(trash, name)| trash.join("files").join(name));
    std::iter::once(info).chain(file).collect()
}

/// The id of an item in the Recycle Bin is never given twice.
#[cfg(windows)]
fn kept_files(_: &std::ffi::OsStr) -> Vec<PathBuf> {
    Vec::new()
}

/// Where the trash says a file at `path` came from: the crate `trash` names the folder it really lies in, without the
/// links and other spellings on the way there, and the shell of Windows knows no prefix `\\?\`.
#[cfg(any(windows, target_os = "linux", test))]
fn origin(path: &Utf8Path) -> std::io::Result<PathBuf> {
    let no_place = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
    let folder = match path.parent().ok_or_else(no_place)? {
        folder if folder.as_str().is_empty() => Utf8Path::new("."),
        folder => folder,
    };
    let name = path.file_name().ok_or_else(no_place)?;
    Ok(without_verbatim_prefix(&fs::canonicalize(folder)?).join(name))
}

/// `path` without the prefix `\\?\` or `\\?\UNC\` that canonicalizing gives it on Windows.
#[cfg(any(windows, target_os = "linux", test))]
fn without_verbatim_prefix(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return path.to_owned();
    };
    let start = match prefix.kind() {
        Prefix::VerbatimDisk(disk) => OsString::from(format!("{}:", char::from(disk))),
        Prefix::VerbatimUNC(server, share) => {
            let mut start = OsString::from(r"\\");
            start.push(server);
            start.push(r"\");
            start.push(share);
            start
        }
        _ => return path.to_owned(),
    };
    PathBuf::from(start).join(parts.as_path())
}

/// Whether two paths as the trash names them are the same. The shell of Windows may name a file in another letter
/// case than the one it was deleted under.
#[cfg(any(windows, target_os = "linux", test))]
fn same_origin(a: &Path, b: &Path) -> bool {
    a == b
        || cfg!(windows) && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[cfg(any(windows, target_os = "linux", test))]
/// The id of the one item of `after` (id and original path) from `path` whose id is not among `before`: what deleting `path`
/// put into the trash.
fn new_item(
    path: &Path,
    before: &std::collections::HashSet<OsString>,
    after: Vec<(OsString, std::path::PathBuf)>,
) -> Result<OsString, TrashError> {
    let mut new = after
        .into_iter()
        .filter(|(id, from)| same_origin(from, path) && !before.contains(id));
    match (new.next(), new.next()) {
        (Some((id, _)), None) => Ok(id),
        (Some(_), Some(_)) => Err(TrashError::Untracked(TrashProblem::Several(
            path.display().to_string(),
        ))),
        (None, _) => Err(TrashError::Untracked(TrashProblem::Missing(
            path.display().to_string(),
        ))),
    }
}

/// A trash in a folder: items are moved into it under numbers. For tests, and for a system without a trash of its
/// own when a folder is wanted.
#[derive(Debug)]
pub struct FolderTrash {
    folder: Utf8PathBuf,
    next: AtomicU64,
}

impl FolderTrash {
    /// A trash in `folder`, which is made when needed.
    pub fn new(folder: impl Into<Utf8PathBuf>) -> FolderTrash {
        FolderTrash {
            folder: folder.into(),
            next: AtomicU64::new(1),
        }
    }

    /// The items in it now, by their paths in the trash.
    pub fn items(&self) -> Vec<Utf8PathBuf> {
        let mut out: Vec<Utf8PathBuf> = self
            .folder
            .read_dir_utf8()
            .map(|read| read.flatten().map(|e| e.path().to_owned()).collect())
            .unwrap_or_default();
        out.sort();
        out
    }
}

impl Trash for FolderTrash {
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, TrashError> {
        let refused = |e: std::io::Error| TrashError::Refused(e.to_string());
        fs::create_dir_all(&self.folder).map_err(refused)?;
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let name = path.file_name().unwrap_or("item");
        let to = self.folder.join(format!("{number}-{name}"));
        fs::rename(path, &to).map_err(refused)?;
        TrashedItem::moved_to(to.into_std_path_buf())
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        restore_moved(item, to)
    }
}

/// Puts back an item made with [`TrashedItem::moved_to`], by renaming it to `to`.
pub fn restore_moved(item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
    item.check()?;
    fs::rename(&item.id, to).map_err(|e| RestoreError::Failed(TrashProblem::System(e.to_string())))
}

/// Makes `link` a link to the folder `target`: a junction on Windows.
#[cfg(test)]
pub(crate) fn folder_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap_or_else(|e| panic!("{e}"));
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap_or_else(|e| panic!("create junction: {e}"))
            .status
            .success()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_item_is_the_one_not_there_before() {
        let path = Path::new("/p/a.md");
        let item = |id: &str, from: &str| (OsString::from(id), std::path::PathBuf::from(from));
        let before = std::collections::HashSet::from([OsString::from("1")]);
        // An older item from the same path, deleted in the same second, is told apart by its id.
        let found = new_item(
            path,
            &before,
            vec![
                item("1", "/p/a.md"),
                item("2", "/p/a.md"),
                item("3", "/p/b.md"),
            ],
        );
        assert!(matches!(found, Ok(id) if id == "2"));
        let twice = new_item(
            path,
            &before,
            vec![item("2", "/p/a.md"), item("4", "/p/a.md")],
        );
        assert!(matches!(twice, Err(TrashError::Untracked(_))));
        let none = new_item(path, &before, vec![item("1", "/p/a.md")]);
        assert!(matches!(none, Err(TrashError::Untracked(_))));
    }

    #[test]
    fn an_item_deleted_through_a_link_is_found_where_its_folder_lies() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        // The system's trash names the folder a link leads to, and on Windows without the prefix `\\?\`.
        let real = fs::canonicalize(dir.path()).unwrap_or_else(|e| panic!("{e}"));
        let real = real.to_string_lossy();
        let real = PathBuf::from(real.strip_prefix(r"\\?\").unwrap_or(&real)).join("real");
        fs::create_dir(&real).unwrap_or_else(|e| panic!("{e}"));
        folder_link(&real, &dir.path().join("link"));
        let link = Utf8PathBuf::from_path_buf(dir.path().join("link"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        fs::write(real.join("a.md"), "a").unwrap_or_else(|e| panic!("{e}"));
        let found = |path: &Utf8Path| {
            let origin = origin(path).unwrap_or_else(|e| panic!("{e}"));
            new_item(
                &origin,
                &std::collections::HashSet::new(),
                vec![(OsString::from("1"), real.join("a.md"))],
            )
        };
        assert!(matches!(found(&link.join("a.md")), Ok(id) if id == "1"));
        // Not another file of that folder, and not the file elsewhere.
        assert!(found(&link.join("b.md")).is_err());
        let elsewhere = link.with_file_name("a.md");
        assert!(found(&elsewhere).is_err());
        // Windows finds a file under any letter case; elsewhere another case is another file.
        assert_eq!(found(&link.join("A.md")).is_ok(), cfg!(windows));
        // A link itself lies in its own folder.
        let own = origin(&link).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(own, real.with_file_name("link"));
        assert!(origin(&link.join("missing").join("a.md")).is_err());
    }

    #[test]
    fn only_an_item_that_is_not_there_is_gone() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let to = Utf8PathBuf::from_path_buf(dir.path().join("back.md"))
            .unwrap_or_else(|_| panic!("UTF-8"));
        let missing = dir.path().join("missing.md");
        fs::write(&missing, "x").unwrap_or_else(|e| panic!("{e}"));
        let mut item = TrashedItem::moved_to(missing.clone()).unwrap_or_else(|e| panic!("{e}"));
        fs::remove_file(&missing).unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(restore_moved(&item, &to), Err(RestoreError::Gone)));
        // Below a file, the item cannot be looked at: not known to be gone.
        let file = dir.path().join("file");
        fs::write(&file, "x").unwrap_or_else(|e| panic!("{e}"));
        let below = file.join("item.md");
        item.kept[0].0 = below;
        let result = restore_moved(&item, &to);
        if cfg!(unix) {
            assert!(matches!(result, Err(RestoreError::Failed(_))), "{result:?}");
        } else {
            assert!(result.is_err());
        }
    }

    /// Waits until the file system stamps a change at `probe` later than it stamped `path`.
    #[cfg(unix)]
    fn let_the_clock_go_on(probe: &Path, path: &Path) {
        use std::os::unix::fs::MetadataExt as _;
        let time = |path: &Path| {
            let meta = fs::symlink_metadata(path).unwrap_or_else(|e| panic!("{e}"));
            (meta.ctime(), meta.ctime_nsec())
        };
        let before = time(path);
        loop {
            fs::write(probe, "x").unwrap_or_else(|e| panic!("{e}"));
            if time(probe) > before {
                return;
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn another_file_in_the_place_of_an_item_does_not_come_back() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let trash = FolderTrash::new(root.join("trash"));
        let file = root.join("a.md");
        fs::write(&file, "first").unwrap_or_else(|e| panic!("{e}"));
        let item = trash.trash(&file).unwrap_or_else(|e| panic!("{e}"));
        let kept = &trash.items()[0];
        let_the_clock_go_on(&dir.path().join("probe"), kept.as_std_path());
        fs::remove_file(kept).unwrap_or_else(|e| panic!("{e}"));
        fs::write(kept, "other").unwrap_or_else(|e| panic!("{e}"));
        let result = trash.restore(&item, &file);
        assert!(matches!(result, Err(RestoreError::Failed(_))), "{result:?}");
        assert!(!file.exists() && kept.exists());
    }
}
