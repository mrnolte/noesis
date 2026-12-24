//! Linux: a GTK file chooser (action Open), where folders may be chosen with a button „Select Folder“ that takes the
//! selected folder, or else the folder the chooser shows. Modal to the parent window, on the GTK main thread.

use std::path::PathBuf;

use gtk::prelude::*;
use gtk::{FileChooserAction, FileChooserDialog, FileFilter, ResponseType};

use crate::{Error, Request};

/// The response of the button „Select Folder“.
const SELECT_FOLDER_RESPONSE: ResponseType = ResponseType::Other(1);

/// Shows the chooser modal to `parent` and returns the chosen file or folder, or `None` if the user cancelled.
/// Must run on the GTK main thread; blocks until the chooser closes (nested main loop).
pub fn choose(
    parent: Option<&impl IsA<gtk::Window>>,
    request: &Request,
) -> Result<Option<PathBuf>, Error> {
    if !gtk::is_initialized_main_thread() {
        return Err(Error::NotMainThread);
    }
    let cancel = format!("_{}", request.buttons.cancel);
    let open = format!("_{}", request.buttons.open);
    let buttons: &[(&str, ResponseType)] = if request.folders {
        &[
            (&cancel, ResponseType::Cancel),
            (&request.buttons.select_folder, SELECT_FOLDER_RESPONSE),
            (&open, ResponseType::Accept),
        ]
    } else {
        &[
            (&cancel, ResponseType::Cancel),
            (&open, ResponseType::Accept),
        ]
    };
    let dialog = FileChooserDialog::with_buttons(
        Some(request.title.as_str()),
        parent,
        FileChooserAction::Open,
        buttons,
    );
    dialog.set_default_response(ResponseType::Accept);
    for filter in &request.filters {
        let gtk_filter = FileFilter::new();
        gtk_filter.set_name(Some(&filter.label()));
        for pattern in filter.gtk_patterns() {
            gtk_filter.add_pattern(&pattern);
        }
        dialog.add_filter(gtk_filter);
    }
    if let Some(folder) = &request.folder
        && !dialog.set_current_folder(folder)
    {
        tracing::debug!(folder = %folder.display(), "the chooser starts in its own folder");
    }
    let response = dialog.run();
    let chosen = match response {
        ResponseType::Accept => dialog.filename(),
        // A selected folder in the list wins over the folder the chooser shows, as in IntelliJ.
        r if r == SELECT_FOLDER_RESPONSE => dialog
            .filename()
            .filter(|path| path.is_dir())
            .or_else(|| dialog.current_folder()),
        _ => None,
    };
    dialog.close();
    Ok(chosen)
}
