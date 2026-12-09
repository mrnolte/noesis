//! How the app's windows behave: `[windows]` in the user settings only, since it is the app's behaviour, not the
//! project's.

use camino::Utf8Path;
use toml_edit::Item;

use crate::SettingsError;
use crate::project::read;

/// Who asks about unsaved text when a project window closes together with its editor windows (closing the window,
/// closing or replacing its project, „Exit“).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnsavedOnClose {
    /// Every editor window asks about its own text, one after the other; then the project window asks about its own.
    #[default]
    EachWindow,
    /// The project window asks once, naming the text of its editor windows too, which save it on „Save All“.
    ProjectWindow,
}

impl UnsavedOnClose {
    fn parse(text: &str) -> Option<UnsavedOnClose> {
        match text {
            "each_window" => Some(UnsavedOnClose::EachWindow),
            "project_window" => Some(UnsavedOnClose::ProjectWindow),
            _ => None,
        }
    }
}

/// `windows.unsaved_on_close` from the user settings `file`, else the default. A value other than `"each_window"` or
/// `"project_window"` counts as unset.
pub fn unsaved_on_close(file: Option<&Utf8Path>) -> Result<UnsavedOnClose, SettingsError> {
    let Some(file) = file else {
        return Ok(UnsavedOnClose::default());
    };
    let found = read(file)?.and_then(|doc| {
        doc.get("windows")
            .and_then(|windows| windows.get("unsaved_on_close"))
            .and_then(Item::as_str)
            .and_then(UnsavedOnClose::parse)
    });
    Ok(found.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_setting(text: Option<&str>) -> UnsavedOnClose {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let user = camino::Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        if let Some(text) = text {
            std::fs::write(&user, text).unwrap_or_else(|e| panic!("{e}"));
        }
        unsaved_on_close(Some(&user)).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn unsaved_on_close_defaults_to_each_window() {
        assert_eq!(
            unsaved_on_close(None).ok(),
            Some(UnsavedOnClose::EachWindow)
        );
        assert_eq!(read_setting(None), UnsavedOnClose::EachWindow);
        assert_eq!(read_setting(Some("[write]\n")), UnsavedOnClose::EachWindow);
        assert_eq!(
            read_setting(Some("[windows]\nunsaved_on_close = \"project_window\"\n")),
            UnsavedOnClose::ProjectWindow
        );
        assert_eq!(
            read_setting(Some("[windows]\nunsaved_on_close = \"each_window\"\n")),
            UnsavedOnClose::EachWindow
        );
    }

    #[test]
    fn invalid_unsaved_on_close_counts_as_unset() {
        assert_eq!(
            read_setting(Some("[windows]\nunsaved_on_close = \"owner\"\n")),
            UnsavedOnClose::EachWindow
        );
        assert_eq!(
            read_setting(Some("[windows]\nunsaved_on_close = 1\n")),
            UnsavedOnClose::EachWindow
        );
        assert_eq!(
            read_setting(Some("windows = \"project_window\"\n")),
            UnsavedOnClose::EachWindow
        );
    }
}
