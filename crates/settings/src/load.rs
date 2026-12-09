//! How a project is loaded: `[load]` in the user settings and the project settings, the project's value before the
//! user's before the default.

use camino::Utf8Path;
use toml_edit::{Item, value};

use crate::SettingsError;
use crate::document::{SettingsDocument, set};
use crate::write::layered;

/// `load.map_read_only_on_demand` from the project in the folder `root` if it sets one, else from the user settings
/// `user_file`, else `true`: whether the source text of a read-only document is mapped only once it is shown, jumped
/// into or changed, instead of in the background after opening. A value that is no boolean counts as unset.
pub fn map_read_only_on_demand(
    user_file: Option<&Utf8Path>,
    root: Option<&Utf8Path>,
) -> Result<bool, SettingsError> {
    Ok(layered(
        user_file,
        root,
        "load",
        "map_read_only_on_demand",
        Item::as_bool,
    )?
    .unwrap_or(true))
}

/// Sets `load.map_read_only_on_demand` in the user settings file `user_file`; the other entries stay.
pub fn set_user_map_read_only_on_demand(
    user_file: &Utf8Path,
    on_demand: bool,
) -> Result<(), SettingsError> {
    let mut doc = SettingsDocument::open(user_file)?;
    set(
        doc.table_mut(&["load"])?,
        "map_read_only_on_demand",
        value(on_demand),
    );
    doc.save(&atomic_file::Policy::PRIVATE)
}

#[cfg(test)]
mod tests {
    use camino::Utf8PathBuf;

    use super::*;
    use crate::PROJECT_SETTINGS;

    #[test]
    fn read_only_documents_are_mapped_on_demand_unless_a_setting_says_otherwise() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let user = path.join("config/noesis/settings.toml");
        let root = path.join("project");
        let get =
            || map_read_only_on_demand(Some(&user), Some(&root)).unwrap_or_else(|e| panic!("{e}"));
        assert!(get());
        std::fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(user.parent().unwrap_or(&path)).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&user, "# mine\n[write]\nread_back = false\n")
            .unwrap_or_else(|e| panic!("{e}"));
        set_user_map_read_only_on_demand(&user, false).unwrap_or_else(|e| panic!("{e}"));
        assert!(!get());
        let text = std::fs::read_to_string(&user).unwrap_or_default();
        assert!(
            text.starts_with("# mine\n[write]\nread_back = false\n"),
            "{text}"
        );
        std::fs::write(
            root.join(PROJECT_SETTINGS),
            "[load]\nmap_read_only_on_demand = true\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(get(), "the project's value first");
        std::fs::write(
            root.join(PROJECT_SETTINGS),
            "[load]\nmap_read_only_on_demand = 1\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(!get(), "a value that is no boolean counts as unset");
    }
}
