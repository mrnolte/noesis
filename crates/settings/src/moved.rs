//! Entries that follow a moved file: every entry of the settings files that names a file by its [`FileKey`].

use camino::Utf8Path;
use toml_edit::{Item, value};

use crate::document::{SettingsDocument, set};
use crate::key::FileKey;
use crate::language::move_targets;
use crate::project::{PROJECT_SETTINGS, SettingsError};
use crate::suppressions::SUPPRESSIONS;

/// The new bytes of the settings files whose entries follow moved files; `None` for a file that stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FollowedEntries {
    /// `.noesis/settings.toml`: language targets and `[project] exclude`.
    pub settings: Option<Vec<u8>>,
    /// `.noesis/suppressions.toml`: the `file` of each suppression.
    pub suppressions: Option<Vec<u8>>,
}

impl FollowedEntries {
    /// Whether no file changes.
    pub fn is_empty(&self) -> bool {
        self.settings.is_none() && self.suppressions.is_none()
    }
}

/// The settings files of the project in `root` with every entry that names a file of `moves` (from, to) naming its
/// new place. A moved language target replaces the one the new place had; a moved exclusion or suppression that
/// the new place has already goes. Plans the change against the files as they are now, without writing it.
pub fn with_file_moved(
    root: &Utf8Path,
    moves: &[(FileKey, FileKey)],
) -> Result<FollowedEntries, SettingsError> {
    let moves: Vec<(&FileKey, &FileKey)> = moves
        .iter()
        .filter(|(from, to)| from != to)
        .map(|(from, to)| (from, to))
        .collect();
    if moves.is_empty() {
        return Ok(FollowedEntries::default());
    }
    Ok(FollowedEntries {
        settings: project_settings(root, &moves)?,
        suppressions: suppressions(root, &moves)?,
    })
}

/// Where `text`, an entry of a settings file, goes: its new key if `moves` moves its file.
fn moved_to<'a>(
    root: &Utf8Path,
    moves: &[(&FileKey, &'a FileKey)],
    text: &str,
) -> Option<&'a FileKey> {
    let key = FileKey::of_entry(root, text);
    moves
        .iter()
        .find(|(from, _)| **from == key)
        .map(|(_, to)| *to)
}

fn project_settings(
    root: &Utf8Path,
    moves: &[(&FileKey, &FileKey)],
) -> Result<Option<Vec<u8>>, SettingsError> {
    let path = root.join(PROJECT_SETTINGS);
    if !path.exists() {
        return Ok(None);
    }
    let mut doc = SettingsDocument::open(&path)?;
    let mut changed = move_targets(&mut doc, root, moves)?;
    if let Some(project) = doc.existing_table_mut(&["project"])?
        && let Some(item) = project.get("exclude")
    {
        let array = item.as_array().ok_or_else(|| SettingsError::Syntax {
            path: path.clone(),
            message: "project.exclude must be an array".into(),
        })?;
        let old: Vec<Option<String>> = array
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect();
        let mut new = toml_edit::Array::new();
        let mut seen: Vec<FileKey> = Vec::new();
        for (value_item, text) in array.iter().zip(&old) {
            let Some(text) = text else {
                new.push_formatted(value_item.clone());
                continue;
            };
            let moved = moved_to(root, moves, text);
            let key = moved
                .cloned()
                .unwrap_or_else(|| FileKey::of_entry(root, text));
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            match moved {
                Some(to) => new.push(to.as_str()),
                None => new.push_formatted(value_item.clone()),
            }
        }
        let now: Vec<Option<String>> = new.iter().map(|v| v.as_str().map(str::to_owned)).collect();
        if now != old {
            set(project, "exclude", value(new));
            changed = true;
        }
    }
    Ok(changed.then(|| doc.bytes()))
}

fn suppressions(
    root: &Utf8Path,
    moves: &[(&FileKey, &FileKey)],
) -> Result<Option<Vec<u8>>, SettingsError> {
    let path = root.join(SUPPRESSIONS);
    if !path.exists() {
        return Ok(None);
    }
    let mut doc = SettingsDocument::open(&path)?;
    let Some(entries) = doc.existing_tables_mut(&[], "suppress")? else {
        return Ok(None);
    };
    let text = |table: &toml_edit::Table, key: &str| {
        table.get(key).and_then(Item::as_str).map(str::to_owned)
    };
    let mut changed = false;
    for table in entries.iter_mut() {
        if let Some(file) = text(table, "file")
            && let Some(to) = moved_to(root, moves, &file)
        {
            set(table, "file", value(to.as_str()));
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    // A moved entry the new place has already is there twice now: the first stays.
    let mut seen: Vec<(Option<String>, Option<FileKey>, Option<String>)> = Vec::new();
    entries.retain(|table| {
        let file = text(table, "file").map(|file| FileKey::of_entry(root, &file));
        let id = (text(table, "rule"), file, text(table, "at"));
        if seen.contains(&id) {
            false
        } else {
            seen.push(id);
            true
        }
    });
    Ok(Some(doc.bytes()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use camino::Utf8PathBuf;

    use super::*;

    fn root(settings: &str, suppressions: &str) -> (tempfile::TempDir, Utf8PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root =
            Utf8PathBuf::from_path_buf(dir.path().to_owned()).unwrap_or_else(|_| panic!("UTF-8"));
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(root.join(PROJECT_SETTINGS), settings).unwrap_or_else(|e| panic!("{e}"));
        fs::write(root.join(SUPPRESSIONS), suppressions).unwrap_or_else(|e| panic!("{e}"));
        (dir, root)
    }

    fn moved(root: &Utf8Path, from: &str, to: &str) -> FollowedEntries {
        let key = |file: &str| FileKey::of(root, &root.join(file));
        with_file_moved(root, &[(key(from), key(to))]).unwrap_or_else(|e| panic!("{e}"))
    }

    fn text(bytes: Option<Vec<u8>>) -> String {
        String::from_utf8(bytes.unwrap_or_else(|| panic!("changed"))).unwrap_or_default()
    }

    #[test]
    fn every_entry_naming_the_file_follows_it() {
        let (_dir, root) = root(
            "[project]\nexclude = [\"a.ttl\", \"keep.ttl\"]\n\n[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\"\n",
            "# hidden\n[[suppress]]\nrule = \"prefix.unused\"\nfile = \"a.ttl\"\n",
        );
        let followed = moved(&root, "a.ttl", "sub/b.ttl");
        let settings = text(followed.settings);
        assert!(
            settings.contains("exclude = [\"sub/b.ttl\", \"keep.ttl\"]"),
            "{settings}"
        );
        assert!(settings.contains("file = \"sub/b.ttl\""), "{settings}");
        let suppressions = text(followed.suppressions);
        assert!(
            suppressions.starts_with("version = 1\n# hidden\n"),
            "{suppressions}"
        );
        assert!(
            suppressions.contains("file = \"sub/b.ttl\""),
            "{suppressions}"
        );
    }

    #[test]
    fn entries_in_another_spelling_follow_their_file() {
        let (_dir, root) = root(
            "[project]\nexclude = ['./a.ttl', 'x/../a.ttl', 'keep.ttl']\n\n\
             [[language.target]]\nfile = 'x/../a.ttl'\nontology = 'EL'\n",
            "[[suppress]]\nrule = 'r'\nfile = './a.ttl'\n\n\
             [[suppress]]\nrule = 'r'\nfile = 'a.ttl'\n",
        );
        let followed = moved(&root, "a.ttl", "b.ttl");
        let settings = text(followed.settings);
        assert!(
            settings.contains("exclude = [\"b.ttl\", 'keep.ttl']"),
            "{settings}"
        );
        assert!(settings.contains("file = \"b.ttl\""), "{settings}");
        let suppressions = text(followed.suppressions);
        assert_eq!(
            suppressions.matches("file = \"b.ttl\"").count(),
            1,
            "{suppressions}"
        );
    }

    #[test]
    fn entries_that_name_the_new_place_already_change_nothing() {
        let (_dir, root) = root(
            "[[language.target]]\nfile = \"sub/b.ttl\"\nontology = \"EL\"\n",
            "[[suppress]]\nrule = \"r\"\nfile = \"sub/b.ttl\"\n",
        );
        assert!(moved(&root, "a.ttl", "sub/b.ttl").is_empty());
    }

    #[test]
    fn swapped_files_swap_their_entries() {
        let (_dir, root) = root(
            "[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\"\n\n[[language.target]]\nfile = \"b.ttl\"\nontology = \"QL\"\n",
            "",
        );
        let key = |file: &str| FileKey::of(&root, &root.join(file));
        let followed = with_file_moved(
            &root,
            &[(key("a.ttl"), key("b.ttl")), (key("b.ttl"), key("a.ttl"))],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        fs::write(root.join(PROJECT_SETTINGS), text(followed.settings))
            .unwrap_or_else(|e| panic!("{e}"));
        let targets =
            crate::Settings::read(None, Some(&root), crate::Checks::default()).language_targets();
        let of = |file: &str| {
            targets
                .iter()
                .find(|t| t.file == file)
                .map(|t| t.ontology.clone())
        };
        assert_eq!(of("b.ttl"), Some(vec!["EL".to_owned()]));
        assert_eq!(of("a.ttl"), Some(vec!["QL".to_owned()]));
    }

    #[test]
    fn a_moved_suppression_the_new_place_has_goes() {
        let (_dir, root) = root(
            "",
            "[[suppress]]\nrule = \"r\"\nfile = \"b.ttl\"\n\n[[suppress]]\nrule = \"r\"\nfile = \"a.ttl\"\n",
        );
        let suppressions = text(moved(&root, "a.ttl", "b.ttl").suppressions);
        assert_eq!(
            suppressions.matches("[[suppress]]").count(),
            1,
            "{suppressions}"
        );
    }
}
