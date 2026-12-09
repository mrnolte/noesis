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

/// A trash: moves files and folders there and back.
pub trait Trash: Send + Sync {
    /// Moves `path` (a file or folder) to the trash.
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, String>;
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
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, String> {
        trash::delete(path.as_std_path()).map_err(|e| e.to_string())?;
        // The newest item from that path is the one just deleted.
        let items = trash::os_limited::list().map_err(|e| e.to_string())?;
        items
            .into_iter()
            .filter(|item| item.original_path() == path.as_std_path())
            .max_by_key(|item| item.time_deleted)
            .map(|item| TrashedItem(item.id))
            .ok_or_else(|| format!("{path} is not in the trash after deleting it"))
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
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, String> {
        fs::create_dir_all(&self.folder).map_err(|e| e.to_string())?;
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let name = path.file_name().unwrap_or("item");
        let to = self.folder.join(format!("{number}-{name}"));
        fs::rename(path, &to).map_err(|e| e.to_string())?;
        Ok(TrashedItem(to.into_string().into()))
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        let from = Utf8PathBuf::from(item.0.to_string_lossy().into_owned());
        if fs::symlink_metadata(&from).is_err() {
            return Err(RestoreError::Gone);
        }
        fs::rename(&from, to).map_err(|e| RestoreError::Failed(e.to_string()))
    }
}
