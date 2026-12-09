//! The user settings that concern the app's own behaviour, for the app, which has no other way to `settings`.

use settings::UnsavedOnClose;

/// `windows.unsaved_on_close` in the user settings `settings`.
pub fn unsaved_on_close(settings: &crate::UserSettings) -> UnsavedOnClose {
    settings
        .settings()
        .get(&settings::options::WINDOWS_UNSAVED_ON_CLOSE)
}
