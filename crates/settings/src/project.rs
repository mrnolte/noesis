//! Project metadata, rendering and new-entity conventions in `.noesis/settings.toml`.
//! Setters write atomically; planners return bytes for an undoable settings change.

use std::fs;
use std::io;

use camino::{Utf8Path, Utf8PathBuf};
use thiserror::Error;
use toml_edit::{DocumentMut, Item, value};

use crate::document::{SettingsDocument, set};
use crate::key::FileKey;

/// The project settings file, relative to the project folder.
pub const PROJECT_SETTINGS: &str = ".noesis/settings.toml";

/// Explicitly excluded project roots. An excluded file can still be reached as an import.
pub fn project_excluded_files(root: &Utf8Path) -> Result<Vec<FileKey>, SettingsError> {
    let doc = read(&root.join(PROJECT_SETTINGS))?.unwrap_or_default();
    Ok(doc
        .get("project")
        .and_then(|p| p.get("exclude"))
        .and_then(Item::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(|file| FileKey::of_entry(root, file)))
        .collect())
}

/// Plans an exclusion without writing; the API records the returned settings bytes in one undo step.
pub fn with_excluded_project_file(
    root: &Utf8Path,
    file: &FileKey,
) -> Result<Vec<u8>, SettingsError> {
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
                message: "project.exclude must be an array".into(),
            })?,
    };
    let excluded = |entry: &toml_edit::Value| {
        entry
            .as_str()
            .is_some_and(|entry| FileKey::of_entry(root, entry) == *file)
    };
    if !array.iter().any(excluded) {
        array.push(file.as_str());
    }
    set(project, "exclude", value(array));
    Ok(doc.bytes())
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
    /// The file is no valid TOML.
    #[error("{path}: {message}")]
    Syntax {
        /// The file.
        path: Utf8PathBuf,
        /// What is wrong.
        message: String,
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
            message: err.to_string(),
        })?;
    Ok(Some((text, doc)))
}

/// The display name of the project in the folder `root`, if its settings give one (not empty after trimming).
pub fn project_name(root: &Utf8Path) -> Result<Option<String>, SettingsError> {
    let Some(doc) = read(&root.join(PROJECT_SETTINGS))? else {
        return Ok(None);
    };
    Ok(doc
        .get("project")
        .and_then(|project| project.get("name"))
        .and_then(Item::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned))
}

/// The content languages of the project in the folder `root` in their order, if its settings give any:
/// `languages = ["en", "de"]` in `[project]`. Entries that are no text or empty are left out; an empty list counts
/// as none.
pub fn project_languages(root: &Utf8Path) -> Result<Option<Vec<String>>, SettingsError> {
    let Some(doc) = read(&root.join(PROJECT_SETTINGS))? else {
        return Ok(None);
    };
    let languages: Vec<String> = doc
        .get("project")
        .and_then(|project| project.get("languages"))
        .and_then(Item::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str())
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect();
    Ok((!languages.is_empty()).then_some(languages))
}

/// How entities are named, as the settings give it: each key as written, `None` if absent.
/// The API reads the entries of `names`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderingSettings {
    /// `names = ["rdfs:label@project", "rdfs:label", "fragment", …]`: the sources of a name in their order.
    pub names: Option<Vec<String>>,
    /// `disambiguate = true`: two entities with the same name take the next source that tells them apart.
    pub disambiguate: Option<bool>,
    /// `show_ambiguous = true`: the name they share follows in parentheses.
    pub show_ambiguous: Option<bool>,
}

/// The table `[rendering]` of the project in the folder `root`; `None` without file or table.
pub fn project_rendering(root: &Utf8Path) -> Result<Option<RenderingSettings>, SettingsError> {
    let Some(doc) = read(&root.join(PROJECT_SETTINGS))? else {
        return Ok(None);
    };
    let Some(table) = doc.get("rendering") else {
        return Ok(None);
    };
    let flag = |key: &str| table.get(key).and_then(Item::as_bool);
    Ok(Some(RenderingSettings {
        names: table.get("names").and_then(Item::as_array).map(|list| {
            list.iter()
                .filter_map(|value| value.as_str())
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned)
                .collect()
        }),
        disambiguate: flag("disambiguate"),
        show_ambiguous: flag("show_ambiguous"),
    }))
}

/// How new entities are named: each key as written, `None` if absent. The API
/// reads the values and falls back to its defaults for unknown ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewEntitySettings {
    /// `separator = "camel" | "underscore"`: how the words of the name join in the IRI fragment.
    pub separator: Option<String>,
    /// `label_case = "title" | "lower" | "as_typed"`: how the label is written.
    pub label_case: Option<String>,
    /// `iri_display = "prefixed" | "full"`: how the dialog shows the IRI.
    pub iri_display: Option<String>,
    /// `namespace = "ontology" | "<IRI>" | "<prefix>:"`: where the IRIs of new entities begin.
    pub namespace: Option<String>,
    /// `[new_entities.namespaces]`: the namespace for one ontology (key: ontology IRI, file name or name without
    /// extension), in the order of the file.
    pub namespaces: Vec<(String, String)>,
}

/// The table `[new_entities]` of the project in the folder `root`; `None` without file or table.
pub fn project_new_entities(root: &Utf8Path) -> Result<Option<NewEntitySettings>, SettingsError> {
    let Some(doc) = read(&root.join(PROJECT_SETTINGS))? else {
        return Ok(None);
    };
    let Some(table) = doc.get("new_entities") else {
        return Ok(None);
    };
    let text = |key: &str| {
        table
            .get(key)
            .and_then(Item::as_str)
            .map(|v| v.trim().to_owned())
    };
    Ok(Some(NewEntitySettings {
        separator: text("separator"),
        label_case: text("label_case"),
        iri_display: text("iri_display"),
        namespace: text("namespace"),
        namespaces: table
            .get("namespaces")
            .and_then(Item::as_table_like)
            .map(|map| {
                map.iter()
                    .filter_map(|(key, value)| {
                        value
                            .as_str()
                            .map(|v| (key.trim().to_owned(), v.trim().to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }))
}

/// Sets the display name of the project in the folder `root`; `None` or an empty name removes it, so that the
/// folder name shows again. Creates `.noesis/` and the file if needed; makes no file for no name.
pub fn set_project_name(root: &Utf8Path, name: Option<&str>) -> Result<(), SettingsError> {
    let mut doc = SettingsDocument::open(&root.join(PROJECT_SETTINGS))?;
    match name.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => {
            set(doc.table_mut(&["project"])?, "name", value(name));
        }
        None => {
            let removed = doc
                .existing_table_mut(&["project"])?
                .and_then(|project| project.remove("name"));
            if removed.is_none() {
                return Ok(());
            }
            doc.prune(&["project"]);
        }
    }
    doc.save(&atomic_file::Policy::PROJECT_SETTINGS)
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

    fn text(root: &Utf8Path) -> String {
        fs::read_to_string(root.join(PROJECT_SETTINGS)).unwrap_or_else(|e| panic!("{e}"))
    }

    fn name(root: &Utf8Path) -> Option<String> {
        project_name(root).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn a_file_excluded_in_another_spelling_is_not_excluded_twice() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        let before = "[project]\nexclude = ['x/../sub/./a.ttl']\n";
        fs::write(root.join(PROJECT_SETTINGS), before).unwrap_or_else(|e| panic!("{e}"));
        let key = FileKey::of(&root, &root.join("sub").join("a.ttl"));
        assert_eq!(
            project_excluded_files(&root).unwrap_or_else(|e| panic!("{e}")),
            std::slice::from_ref(&key)
        );
        let after = with_excluded_project_file(&root, &key).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(String::from_utf8(after).unwrap_or_default(), before);
    }

    #[test]
    fn new_entities_settings_read() {
        let (_dir, root) = folder();
        assert_eq!(
            project_new_entities(&root).unwrap_or_else(|e| panic!("{e}")),
            None
        );
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(
            root.join(PROJECT_SETTINGS),
            "[new_entities]\nseparator = \"underscore\"\nlabel_case = \" lower \"\nnamespace = \"SOMA:\"\n\n[new_entities.namespaces]\nDUL = \"ontology\"\n\"SOMA-HOME.owl\" = \"http://e/home#\"\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            project_new_entities(&root).unwrap_or_else(|e| panic!("{e}")),
            Some(NewEntitySettings {
                separator: Some("underscore".to_owned()),
                label_case: Some("lower".to_owned()),
                iri_display: None,
                namespace: Some("SOMA:".to_owned()),
                namespaces: vec![
                    ("DUL".to_owned(), "ontology".to_owned()),
                    ("SOMA-HOME.owl".to_owned(), "http://e/home#".to_owned()),
                ],
            })
        );
    }

    #[test]
    fn project_name_from_settings() {
        let (_dir, root) = folder();
        assert_eq!(name(&root), None);
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(
            root.join(PROJECT_SETTINGS),
            "[project]\nname = \"  Acme Manufacturing \"\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(name(&root), Some("Acme Manufacturing".to_owned()));
        fs::write(root.join(PROJECT_SETTINGS), "[project\n").unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            project_name(&root),
            Err(SettingsError::Syntax { .. })
        ));
    }

    #[test]
    fn rename_keeps_other_settings_and_comments() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        let before = "# Team conventions\n[editor]\nformat = \"turtle\" # default\n\n[project]\nname = \"old\"\n";
        fs::write(root.join(PROJECT_SETTINGS), before).unwrap_or_else(|e| panic!("{e}"));
        set_project_name(&root, Some("New Name")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(text(&root), before.replace("\"old\"", "\"New Name\""));
        // No temporary file is left.
        let entries = fs::read_dir(root.join(".noesis"))
            .unwrap_or_else(|e| panic!("{e}"))
            .count();
        assert_eq!(entries, 1);
    }

    #[test]
    fn rendering_from_settings() {
        let (_dir, root) = folder();
        assert_eq!(
            project_rendering(&root).unwrap_or_else(|e| panic!("{e}")),
            None
        );
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(
            root.join(PROJECT_SETTINGS),
            "[rendering]
names = [\"rdfs:label@de\", \" fragment \", 3]
show_ambiguous = false
",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            project_rendering(&root).unwrap_or_else(|e| panic!("{e}")),
            Some(RenderingSettings {
                names: Some(vec!["rdfs:label@de".to_owned(), "fragment".to_owned()]),
                disambiguate: None,
                show_ambiguous: Some(false),
            })
        );
    }

    #[test]
    fn project_languages_from_settings() {
        let (_dir, root) = folder();
        assert_eq!(
            project_languages(&root).unwrap_or_else(|e| panic!("{e}")),
            None
        );
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(
            root.join(PROJECT_SETTINGS),
            "[project]
name = \"x\"
languages = [\"de\", \" en \", 3, \"\"]
",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            project_languages(&root).unwrap_or_else(|e| panic!("{e}")),
            Some(vec!["de".to_owned(), "en".to_owned()])
        );
        fs::write(
            root.join(PROJECT_SETTINGS),
            "[project]
languages = []
",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            project_languages(&root).unwrap_or_else(|e| panic!("{e}")),
            None
        );
    }

    #[test]
    fn empty_name_falls_back_to_folder() {
        let (_dir, root) = folder();
        // Without a name to keep, no file is made.
        set_project_name(&root, Some("  ")).unwrap_or_else(|e| panic!("{e}"));
        assert!(!root.join(".noesis").exists());
        set_project_name(&root, Some("Named")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(text(&root), "[project]\nname = \"Named\"\n");
        set_project_name(&root, None).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(name(&root), None);
        assert_eq!(text(&root), "");
    }
}
