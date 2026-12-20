//! Adapts the macOS trash path returned by `file-dialog` to the core's undo contract.

use api::trash::{RestoreError, Trash, TrashError, TrashedItem};
use camino::Utf8Path;

/// Moves items through the native trash and restores them with `rename`.
#[derive(Debug)]
pub(crate) struct MacTrash;

impl Trash for MacTrash {
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, TrashError> {
        match file_dialog::trash(path.as_std_path()) {
            Ok(Some(to)) => Ok(TrashedItem(to.into_os_string())),
            Ok(None) => Err(TrashError::Untracked(format!(
                "{path} went to the trash, which did not say where"
            ))),
            Err(err) => Err(TrashError::Refused(err)),
        }
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        api::trash::restore_moved(std::path::Path::new(&item.0), to)
    }
}
