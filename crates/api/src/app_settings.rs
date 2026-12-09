//! The user settings that concern the app's own behaviour, for the app, which has no other way to `settings`.

use camino::Utf8Path;
use settings::UnsavedOnClose;

/// `windows.unsaved_on_close` from the user settings file `file`; settings that do not read count as unset.
pub fn unsaved_on_close(file: Option<&Utf8Path>) -> UnsavedOnClose {
    settings::unsaved_on_close(file).unwrap_or_else(|err| {
        tracing::warn!(%err, "the settings do not read; every window asks about its own unsaved text");
        UnsavedOnClose::default()
    })
}
