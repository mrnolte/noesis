//! macOS: an `NSOpenPanel` that takes files, and folders if asked. App-modal, on the main thread.

use std::path::PathBuf;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{NSArray, NSString, NSURL};

use crate::{Error, Request};

/// Shows the panel and returns the chosen file or folder, or `None` if the user cancelled. Must run on the main
/// thread; blocks until the panel closes. Lets through the extensions of [`Request::panel_extensions`].
pub fn choose(request: &Request) -> Result<Option<PathBuf>, Error> {
    let mtm = MainThreadMarker::new().ok_or(Error::NotMainThread)?;
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(request.folders);
    panel.setAllowsMultipleSelection(false);
    panel.setMessage(Some(&NSString::from_str(&request.title)));
    if let Some(folder) = request.folder.as_ref().and_then(|f| f.to_str()) {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(folder))));
    }
    if let Some(extensions) = request.panel_extensions().filter(|e| !e.is_empty()) {
        let types: Vec<Retained<NSString>> =
            extensions.iter().map(|e| NSString::from_str(e)).collect();
        // Deprecated for content types, which would need UniformTypeIdentifiers; extensions are what we have.
        #[allow(deprecated)]
        panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&types)));
    }
    if panel.runModal() != NSModalResponseOK {
        return Ok(None);
    }
    Ok(panel
        .URL()
        .and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string())))
}
