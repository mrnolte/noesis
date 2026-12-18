//! The system's trash for files deleted in the Project tool window: what a step on files removes goes
//! there, and undo takes it back. Windows and Linux through the crate `trash`; macOS through an implementation the
//! app installs ([`install`]), as `trash` cannot restore there.

use std::ffi::OsString;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use camino::{Utf8Path, Utf8PathBuf};

/// An item in the trash, as the trash knows it: an id, a path in the trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashedItem(pub OsString);

/// Why an item could not come back.
#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    /// It is no longer in the trash.
    #[error("no longer in the trash")]
    Gone,
    /// The trash refused.
    #[error("{0}")]
    Failed(String),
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
    Untracked(String),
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
        // The item is the one from that path that was not there before.
        let before = trash::os_limited::list().map_err(|e| TrashError::Refused(e.to_string()))?;
        let before: std::collections::HashSet<OsString> =
            ids(before).into_iter().map(|(id, _)| id).collect();
        trash::delete(path.as_std_path()).map_err(|e| TrashError::Refused(e.to_string()))?;
        let after = trash::os_limited::list().map_err(|e| TrashError::Untracked(e.to_string()))?;
        new_item(path, &before, ids(after))
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        let items = trash::os_limited::list().map_err(|e| RestoreError::Failed(e.to_string()))?;
        let Some(found) = items.into_iter().find(|i| i.id == item.0) else {
            return Err(RestoreError::Gone);
        };
        if found.original_path() != to.as_std_path() {
            return Err(RestoreError::Failed(format!(
                "it came from {}",
                found.original_path().display()
            )));
        }
        trash::os_limited::restore_all([found]).map_err(|e| RestoreError::Failed(e.to_string()))
    }
}

#[cfg(any(windows, target_os = "linux", test))]
/// The one item of `after` (id and original path) from `path` whose id is not among `before`: what deleting `path`
/// put into the trash.
fn new_item(
    path: &Utf8Path,
    before: &std::collections::HashSet<OsString>,
    after: Vec<(OsString, std::path::PathBuf)>,
) -> Result<TrashedItem, TrashError> {
    let mut new = after
        .into_iter()
        .filter(|(id, from)| from == path.as_std_path() && !before.contains(id));
    match (new.next(), new.next()) {
        (Some((id, _)), None) => Ok(TrashedItem(id)),
        (Some(_), Some(_)) => Err(TrashError::Untracked(format!(
            "{path} came into the trash more than once meanwhile"
        ))),
        (None, _) => Err(TrashError::Untracked(format!(
            "{path} is not in the trash after deleting it"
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
        Ok(TrashedItem(to.into_string().into()))
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        restore_moved(std::path::Path::new(&item.0), to)
    }
}

/// Puts back an item a trash keeps as the path `from`, by renaming it to `to`. Only an item that is not there is
/// [`RestoreError::Gone`]; one that cannot be looked at is a failure, and may still come back later.
pub fn restore_moved(from: &std::path::Path, to: &Utf8Path) -> Result<(), RestoreError> {
    match fs::symlink_metadata(from) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err(RestoreError::Gone),
        Err(err) => Err(RestoreError::Failed(err.to_string())),
        Ok(_) => fs::rename(from, to).map_err(|e| RestoreError::Failed(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_item_is_the_one_not_there_before() {
        let path = Utf8Path::new("/p/a.md");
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
        assert!(matches!(found, Ok(TrashedItem(id)) if id == "2"));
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
    fn only_an_item_that_is_not_there_is_gone() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let to = Utf8PathBuf::from_path_buf(dir.path().join("back.md"))
            .unwrap_or_else(|_| panic!("UTF-8"));
        let missing = dir.path().join("missing.md");
        assert!(matches!(
            restore_moved(&missing, &to),
            Err(RestoreError::Gone)
        ));
        // Below a file, the item cannot be looked at: not known to be gone.
        let file = dir.path().join("file");
        fs::write(&file, "x").unwrap_or_else(|e| panic!("{e}"));
        let below = file.join("item.md");
        let result = restore_moved(&below, &to);
        if cfg!(unix) {
            assert!(matches!(result, Err(RestoreError::Failed(_))), "{result:?}");
        } else {
            assert!(result.is_err());
        }
    }
}
