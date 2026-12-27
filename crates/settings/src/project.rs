//! The settings files of a project and reading them as TOML documents for a change.

use std::fs;
use std::io;

use camino::{Utf8Path, Utf8PathBuf};
use logging::LogValue;
use thiserror::Error;
use toml_edit::{DocumentMut, value};

use crate::document::{Planned, SettingsDocument, set};
use crate::key::FileKey;
use crate::wrong::Unfit;

/// The project settings file, relative to the project folder.
pub const PROJECT_SETTINGS: &str = ".noesis/settings.toml";

/// The project settings of this machine, relative to the project folder; kept out of version control.
pub const LOCAL_SETTINGS: &str = ".noesis/settings.local.toml";

/// Plans an exclusion without writing; the API records the returned settings bytes in one undo step.
pub fn with_excluded_project_file(
    root: &Utf8Path,
    file: &FileKey,
) -> Result<Planned, SettingsError> {
    let path = root.join(PROJECT_SETTINGS);
    let mut doc = SettingsDocument::open(&path)?;
    let project = doc.table_mut(&["project"])?;
    let mut array = match project.get("exclude") {
        None => toml_edit::Array::new(),
        Some(item) => item
            .as_array()
            .cloned()
            .ok_or_else(|| SettingsError::Syntax {
                path: path.clone(),
                why: Unfit::Array("project.exclude".to_owned()),
            })?,
    };
    let excluded = |entry: &toml_edit::Value| {
        entry
            .as_str()
            .is_some_and(|entry| FileKey::of_entry(root, entry) == *file)
    };
    if !array.iter().any(excluded) {
        push_entry(&mut array, file.as_str());
    }
    set(project, "exclude", value(array));
    doc.planned()
}

/// Adds `entry` at the end of `array`. In an array over several lines it gets one of its own; a comment after the last
/// entry stays there.
fn push_entry(array: &mut toml_edit::Array, entry: &str) {
    let text = |raw: Option<&toml_edit::RawString>| {
        raw.and_then(|raw| raw.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let last = array.iter().last().map(|last| {
        let decor = last.decor();
        (text(decor.prefix()), text(decor.suffix()))
    });
    let (prefix, suffix) = last.unwrap_or_default();
    // Without a comma at the end, what follows the last entry is its own.
    let trailing = suffix + &text(Some(array.trailing()));
    let (Some((_, indent)), Some((before, end))) =
        (prefix.rsplit_once('\n'), trailing.rsplit_once('\n'))
    else {
        array.push(entry);
        return;
    };
    let at = array.len() - 1;
    if let Some(last) = array.get_mut(at) {
        last.decor_mut().set_suffix("");
    }
    let mut new = toml_edit::Value::from(entry);
    new.decor_mut().set_prefix(format!("{before}\n{indent}"));
    array.push_formatted(new);
    array.set_trailing(format!("\n{end}"));
}

/// Reading or writing the project settings failed.
#[derive(Debug, Error)]
pub enum SettingsError {
    /// The file cannot be read or written.
    #[error("{path}: {source}")]
    Io {
        /// The file.
        path: Utf8PathBuf,
        /// Why.
        source: io::Error,
    },
    /// The file is no valid TOML, or holds something else where the change goes.
    #[error("{path}: {why}")]
    Syntax {
        /// The file.
        path: Utf8PathBuf,
        /// What is wrong.
        why: Unfit,
    },
    /// The file is of a newer version than this Noesis writes; changing it could lose what it holds.
    #[error("{path} is of version {version}, written by a newer Noesis; it is not changed")]
    Newer {
        /// The file.
        path: Utf8PathBuf,
        /// Its version.
        version: i64,
    },
}

pub(crate) fn read(path: &Utf8Path) -> Result<Option<DocumentMut>, SettingsError> {
    Ok(read_text(path)?.map(|(_, doc)| doc))
}

/// The text of the file `path` and the document it holds; `None` if there is no file.
pub(crate) fn read_text(path: &Utf8Path) -> Result<Option<(String, DocumentMut)>, SettingsError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(SettingsError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    let doc = text
        .parse::<DocumentMut>()
        .map_err(|err| SettingsError::Syntax {
            path: path.to_owned(),
            why: Unfit::Toml(err.to_string()),
        })?;
    Ok(Some((text, doc)))
}

/// Not what a settings file holds: the file and what kind of fault it has.
impl LogValue for SettingsError {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (path, why): (_, &'static str) = match self {
            SettingsError::Io { path, source } => {
                path.log(f)?;
                f.write_str(": ")?;
                return source.log(f);
            }
            SettingsError::Syntax { path, .. } => (path, "it does not read or does not fit"),
            SettingsError::Newer { path, .. } => (path, "written by a newer Noesis"),
        };
        path.log(f)?;
        write!(f, ": {why}")
    }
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
    fn a_file_excluded_in_another_spelling_is_not_excluded_twice() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        let before = "[project]\nexclude = ['x/../sub/./a.ttl']\n";
        fs::write(root.join(PROJECT_SETTINGS), before).unwrap_or_else(|e| panic!("{e}"));
        let key = FileKey::of(&root, &root.join("sub").join("a.ttl"));
        let settings = crate::Settings::read(None, Some(&root), crate::Checks::default());
        assert_eq!(settings.excluded_files(), std::slice::from_ref(&key));
        let after = with_excluded_project_file(&root, &key).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(String::from_utf8(after.after).unwrap_or_default(), before);
    }
}
