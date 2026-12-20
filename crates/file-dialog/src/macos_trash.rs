//! macOS: the trash through `NSFileManager trashItemAtURL:resultingItemURL:`, which says where the item
//! went, so that it can come back with `rename`; the crate `trash` cannot restore on macOS.

use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2_foundation::{NSFileManager, NSString, NSURL};

/// Moves `path` to the trash and returns where it is there; `None` if it moved but the system did not say where.
pub fn trash(path: &Path) -> Result<Option<PathBuf>, String> {
    let text = path
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", path.display()))?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(text));
    let mut resulting: Option<Retained<NSURL>> = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut resulting))
        .map_err(|err| err.localizedDescription().to_string())?;
    Ok(resulting
        .and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string())))
}
