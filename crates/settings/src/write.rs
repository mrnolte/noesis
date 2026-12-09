//! How documents are written: `[write]` in the user settings (`<config>/noesis/settings.toml`) and the project
//! settings, the project's value before the user's before the default.

use camino::{Utf8Path, Utf8PathBuf};
use toml_edit::{Item, value};

use crate::SettingsError;
use crate::document::{SettingsDocument, set};
use crate::project::{PROJECT_SETTINGS, read};

/// What to do when a document lacks declarations its format needs to keep what is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MissingDeclarationsSetting {
    /// Ask before adding them.
    #[default]
    Ask,
    /// Add them without asking.
    Add,
}

impl MissingDeclarationsSetting {
    fn parse(text: &str) -> Option<MissingDeclarationsSetting> {
        match text {
            "ask" => Some(MissingDeclarationsSetting::Ask),
            "add" => Some(MissingDeclarationsSetting::Add),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            MissingDeclarationsSetting::Ask => "ask",
            MissingDeclarationsSetting::Add => "add",
        }
    }
}

/// The user settings file: `noesis/settings.toml` in the user's configuration folder (`%APPDATA%` on Windows,
/// `~/Library/Application Support` on macOS, `$XDG_CONFIG_HOME` or `~/.config` elsewhere).
pub fn user_settings_file() -> Option<Utf8PathBuf> {
    let base = Utf8PathBuf::from_path_buf(dirs::config_dir()?).ok()?;
    Some(base.join("noesis").join("settings.toml"))
}

/// The entry `key` of the table `table` that `parse` takes, from the project in the folder `root` if it sets one,
/// else from the user settings file `user_file`: the first layer with a value that parses wins; one that does not
/// parse counts as unset there, so the next layer decides.
pub(crate) fn layered<T>(
    user_file: Option<&Utf8Path>,
    root: Option<&Utf8Path>,
    table: &str,
    key: &str,
    parse: impl Fn(&Item) -> Option<T>,
) -> Result<Option<T>, SettingsError> {
    for file in [
        root.map(|root| root.join(PROJECT_SETTINGS)),
        user_file.map(Utf8Path::to_owned),
    ]
    .into_iter()
    .flatten()
    {
        let found = read(&file)?.and_then(|doc| {
            doc.get(table)
                .and_then(|table| table.get(key))
                .and_then(&parse)
        });
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// `write.missing_declarations` from the project in the folder `root` if it sets one, else from the user settings
/// `user_file`, else the default. A value other than `"ask"` or `"add"` counts as unset.
pub fn missing_declarations(
    user_file: Option<&Utf8Path>,
    root: Option<&Utf8Path>,
) -> Result<MissingDeclarationsSetting, SettingsError> {
    Ok(
        layered(user_file, root, "write", "missing_declarations", |item| {
            item.as_str().and_then(MissingDeclarationsSetting::parse)
        })?
        .unwrap_or_default(),
    )
}

/// `write.read_back` from the project in the folder `root` if it sets one, else from the user settings `user_file`,
/// else `true`: whether a document written anew is read back before it is saved or converted. A value that is no
/// boolean counts as unset.
pub fn read_back(
    user_file: Option<&Utf8Path>,
    root: Option<&Utf8Path>,
) -> Result<bool, SettingsError> {
    Ok(layered(user_file, root, "write", "read_back", Item::as_bool)?.unwrap_or(true))
}

/// Sets `write.read_back` in the user settings file `user_file`; the other entries stay.
pub fn set_user_read_back(user_file: &Utf8Path, read_back: bool) -> Result<(), SettingsError> {
    let mut doc = SettingsDocument::open(user_file)?;
    set(doc.table_mut(&["write"])?, "read_back", value(read_back));
    doc.save(&atomic_file::Policy::PRIVATE)
}

/// Sets `write.missing_declarations` in the user settings file `user`; the other entries stay.
pub fn set_user_missing_declarations(
    user: &Utf8Path,
    setting: MissingDeclarationsSetting,
) -> Result<(), SettingsError> {
    let mut doc = SettingsDocument::open(user)?;
    set(
        doc.table_mut(&["write"])?,
        "missing_declarations",
        value(setting.name()),
    );
    doc.save(&atomic_file::Policy::PRIVATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Utf8PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        (dir, path)
    }

    #[test]
    fn read_back_is_on_unless_a_setting_turns_it_off() {
        let (_dir, path) = folder();
        let user = path.join("config/noesis/settings.toml");
        let root = path.join("project");
        let get = || read_back(Some(&user), Some(&root)).unwrap_or_else(|e| panic!("{e}"));
        assert!(get());
        std::fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(user.parent().unwrap_or(&path)).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&user, "").unwrap_or_else(|e| panic!("{e}"));
        set_user_read_back(&user, false).unwrap_or_else(|e| panic!("{e}"));
        assert!(!get());
        std::fs::write(root.join(PROJECT_SETTINGS), "[write]\nread_back = true\n")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(get(), "the project's value first");
        std::fs::write(root.join(PROJECT_SETTINGS), "[write]\nread_back = \"no\"\n")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!get(), "a value that is no boolean counts as unset");
    }

    #[test]
    fn project_setting_overrides_user_setting_overrides_default() {
        let (_dir, path) = folder();
        let user = path.join("config/noesis/settings.toml");
        let root = path.join("project");
        let get =
            || missing_declarations(Some(&user), Some(&root)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(get(), MissingDeclarationsSetting::Ask);
        std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&user, "").unwrap_or_default();
        set_user_missing_declarations(&user, MissingDeclarationsSetting::Add)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(get(), MissingDeclarationsSetting::Add);
        std::fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(
            root.join(PROJECT_SETTINGS),
            "[write]\nmissing_declarations = \"ask\"\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(get(), MissingDeclarationsSetting::Ask);
    }

    #[test]
    fn setting_the_user_value_keeps_other_entries() {
        let (_dir, path) = folder();
        let user = path.join("settings.toml");
        std::fs::write(
            &user,
            "# mine\n[other]\nx = 1\n\n[write]\nmissing_declarations = \"ask\"\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        set_user_missing_declarations(&user, MissingDeclarationsSetting::Add)
            .unwrap_or_else(|e| panic!("{e}"));
        let text = std::fs::read_to_string(&user).unwrap_or_default();
        assert_eq!(
            text,
            "# mine\n[other]\nx = 1\n\n[write]\nmissing_declarations = \"add\"\n"
        );
    }
}
