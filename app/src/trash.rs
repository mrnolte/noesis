//! Adapts the macOS trash path returned by `file-dialog` to the core's undo contract.

use std::fs;

use api::trash::{RestoreError, Trash, TrashedItem};
use camino::Utf8Path;

/// Moves items through the native trash and restores them with `rename`.
#[derive(Debug)]
pub(crate) struct MacTrash;

impl Trash for MacTrash {
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, String> {
        file_dialog::trash(path.as_std_path()).map(|to| TrashedItem(to.into_os_string()))
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        let from = std::path::Path::new(&item.0);
        if fs::symlink_metadata(from).is_err() {
            return Err(RestoreError::Gone);
        }
        fs::rename(from, to).map_err(|e| RestoreError::Failed(e.to_string()))
    }
}
