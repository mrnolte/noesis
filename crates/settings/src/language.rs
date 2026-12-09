//! The targets of the ontologies in `.noesis/settings.toml`: what an
//! ontology and its imports closure should stay within, OWL 2 profiles and a description logic name, kept as written;
//! the API reads them. One target is a string, several are an array.
//!
//! ```toml
//! [[language.target]]
//! file = "mfg.ttl"        # relative to the project folder, with `/`
//! ontology = "ALC"
//! closure = ["EL", "SROIQ(D)"]
//! ```

use camino::Utf8Path;
use toml_edit::{DocumentMut, Item, Table, TableLike, value};

use crate::document::{SettingsDocument, set, tables};
use crate::key::FileKey;
use crate::project::{PROJECT_SETTINGS, SettingsError, read};

/// The targets of one ontology, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageTarget {
    /// The file.
    pub file: FileKey,
    /// The targets of the ontology itself, in the order written.
    pub ontology: Vec<String>,
    /// The targets of its imports closure.
    pub closure: Vec<String>,
}

/// Where the entries are: the array of tables `target` in the table `language`.
const LANGUAGE: [&str; 1] = ["language"];
const TARGET: &str = "target";
const TARGETS: [&str; 2] = ["language", "target"];

/// The file an entry is for: the one identity of an entry for reading, setting, removing and moving.
fn entry_file(root: &Utf8Path, table: &dyn TableLike) -> Option<FileKey> {
    table
        .get("file")
        .and_then(Item::as_str)
        .map(str::trim)
        .filter(|file| !file.is_empty())
        .map(|file| FileKey::of_entry(root, file))
}

fn of(root: &Utf8Path, table: &dyn TableLike) -> Option<LanguageTarget> {
    // A string or an array of strings; empty texts are left out.
    let texts = |key: &str| -> Vec<String> {
        let item = table.get(key);
        let list: Vec<&str> = match item.and_then(Item::as_array) {
            Some(array) => array.iter().filter_map(|v| v.as_str()).collect(),
            None => item.and_then(Item::as_str).into_iter().collect(),
        };
        list.into_iter()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .collect()
    };
    Some(LanguageTarget {
        file: entry_file(root, table)?,
        ontology: texts("ontology"),
        closure: texts("closure"),
    })
}

fn entries(doc: &DocumentMut) -> Vec<&dyn TableLike> {
    tables(doc.get("language").and_then(|l| l.get("target")))
}

/// The targets of the project in `root`, in the order of the file; none without file. Entries without `file` are
/// left out; of two for the same file the first counts.
pub fn read_language_targets(root: &Utf8Path) -> Result<Vec<LanguageTarget>, SettingsError> {
    let Some(doc) = read(&root.join(PROJECT_SETTINGS))? else {
        return Ok(Vec::new());
    };
    let mut out: Vec<LanguageTarget> = Vec::new();
    for target in entries(&doc).into_iter().filter_map(|t| of(root, t)) {
        if !out.iter().any(|t| t.file == target.file) {
            out.push(target);
        }
    }
    Ok(out)
}

/// The file with the targets of `target.file` set to `target` (an entry without targets goes), comments and other
/// keys kept; plans the change without writing it (one undoable step). Afterwards the file has at most one entry for
/// `target.file`, the one that was read, so that no entry the reader ignored can take effect later.
pub fn with_language_target(
    root: &Utf8Path,
    target: &LanguageTarget,
) -> Result<Vec<u8>, SettingsError> {
    let mut doc = SettingsDocument::open(&root.join(PROJECT_SETTINGS))?;
    let file = Some(&target.file);
    if target.ontology.is_empty() && target.closure.is_empty() {
        let Some(list) = doc.existing_tables_mut(&LANGUAGE, TARGET)? else {
            return Ok(doc.unchanged());
        };
        let before = list.len();
        list.retain(|table| entry_file(root, table).as_ref() != file);
        if list.len() == before {
            return Ok(doc.unchanged());
        }
        doc.prune(&TARGETS);
        return Ok(doc.bytes());
    }
    let list = doc.tables_mut(&LANGUAGE, TARGET)?;
    let mut first = None;
    let mut kept = 0;
    list.retain(|table| {
        let own = entry_file(root, table).as_ref() == file;
        let keep = !own || first.is_none();
        if own && keep {
            first = Some(kept);
        }
        kept += usize::from(keep);
        keep
    });
    let at = match first {
        Some(at) => at,
        None => {
            let mut table = Table::new();
            table.insert("file", value(target.file.as_str()));
            list.push(table);
            list.len() - 1
        }
    };
    let table = list
        .get_mut(at)
        .ok_or_else(|| syntax(root, "language.target lost an entry"))?;
    for (key, texts) in [("ontology", &target.ontology), ("closure", &target.closure)] {
        match texts.as_slice() {
            [] => {
                table.remove(key);
            }
            [one] => {
                set(table, key, value(one.as_str()));
            }
            many => {
                let array: toml_edit::Array = many.iter().map(String::as_str).collect();
                set(table, key, value(array));
            }
        }
    }
    Ok(doc.bytes())
}

/// Moves the entries of the files `moves` (from, to) in `doc` to their new files, all at once, so that swapped or
/// chained moves land where each file went; `false` if none of them has an entry. An entry a new file had goes: the
/// moved one takes its place.
pub(crate) fn move_targets(
    doc: &mut SettingsDocument,
    root: &Utf8Path,
    moves: &[(&FileKey, &FileKey)],
) -> Result<bool, SettingsError> {
    let Some(list) = doc.existing_tables_mut(&LANGUAGE, TARGET)? else {
        return Ok(false);
    };
    let moved_to = |file: &FileKey| {
        moves
            .iter()
            .find(|(from, _)| *from == file)
            .map(|(_, to)| (*to).clone())
    };
    let files: Vec<Option<FileKey>> = list.iter().map(|t| entry_file(root, t)).collect();
    let taken: Vec<FileKey> = files.iter().flatten().filter_map(moved_to).collect();
    if taken.is_empty() {
        return Ok(false);
    }
    let mut kept_moved: Vec<FileKey> = Vec::new();
    let mut keep = files.iter().map(|file| match file {
        Some(file) => match moved_to(file) {
            Some(to) if kept_moved.contains(&to) => false,
            Some(to) => {
                kept_moved.push(to);
                true
            }
            None => !taken.contains(file),
        },
        None => true,
    });
    let decided: Vec<bool> = keep.by_ref().collect();
    let mut index = 0;
    list.retain(|_| {
        let stays = decided[index];
        index += 1;
        stays
    });
    for table in list.iter_mut() {
        if let Some(to) = entry_file(root, table).as_ref().and_then(moved_to) {
            set(table, "file", value(to.as_str()));
        }
    }
    Ok(true)
}

fn syntax(root: &Utf8Path, message: &str) -> SettingsError {
    SettingsError::Syntax {
        path: root.join(PROJECT_SETTINGS),
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use camino::Utf8PathBuf;
    use std::fs;

    fn root() -> (tempfile::TempDir, Utf8PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        (dir, root)
    }

    fn set(root: &Utf8Path, target: &LanguageTarget) -> String {
        let bytes = with_language_target(root, target).unwrap_or_else(|e| panic!("{e}"));
        fs::write(root.join(PROJECT_SETTINGS), &bytes).unwrap_or_else(|e| panic!("{e}"));
        String::from_utf8(bytes).unwrap_or_default()
    }

    fn target(file: &str, ontology: Option<&str>, closure: Option<&str>) -> LanguageTarget {
        LanguageTarget {
            file: FileKey::of(Utf8Path::new("/p"), Utf8Path::new(file)),
            ontology: ontology.map(str::to_owned).into_iter().collect(),
            closure: closure.map(str::to_owned).into_iter().collect(),
        }
    }

    #[test]
    fn several_targets_are_an_array() {
        let (_dir, root) = root();
        let several = LanguageTarget {
            file: FileKey::of_entry(&root, "mfg.ttl"),
            ontology: vec!["EL".to_owned(), "QL".to_owned(), "ALC".to_owned()],
            closure: vec!["DL".to_owned()],
        };
        let text = set(&root, &several);
        assert!(text.contains(r#"ontology = ["EL", "QL", "ALC"]"#), "{text}");
        assert!(text.contains(r#"closure = "DL""#), "{text}");
        assert_eq!(read_language_targets(&root).unwrap_or_default(), [several]);
    }

    #[test]
    fn target_round_trip_keeps_comments() {
        let (_dir, root) = root();
        assert!(read_language_targets(&root).unwrap_or_default().is_empty());
        let before = "# Team conventions\n[project]\nname = \"Acme\" # shown\n";
        fs::write(root.join(PROJECT_SETTINGS), before).unwrap_or_else(|e| panic!("{e}"));
        let text = set(&root, &target("mfg.ttl", Some("ALC"), None));
        assert!(text.starts_with(before), "{text}");
        assert!(text.contains("[[language.target]]"), "{text}");
        assert!(!text.contains("\n[language]\n"), "{text}");
        set(&root, &target("core.owl", None, Some("EL")));
        set(&root, &target("mfg.ttl", Some("SHIQ(D)"), Some("SROIQ(D)")));
        assert_eq!(
            read_language_targets(&root).unwrap_or_default(),
            [
                target("mfg.ttl", Some("SHIQ(D)"), Some("SROIQ(D)")),
                target("core.owl", None, Some("EL"))
            ]
        );
        // No targets: the entry goes, and with the last one the table.
        set(&root, &target("mfg.ttl", None, None));
        let text = set(&root, &target("core.owl", None, None));
        assert_eq!(text, before);
    }

    #[test]
    fn clearing_a_target_leaves_no_hidden_duplicate() {
        let (_dir, root) = root();
        let duplicates = "[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\"\n\n\
            [[language.target]]\nfile = \" a.ttl \"\nontology = \"QL\"\nclosure = \"DL\"\n\n\
            [[language.target]]\nfile = \"b.ttl\"\nontology = \"RL\"\n\n\
            [[language.target]]\nfile = \"a.ttl\"\nclosure = \"EL\"\n";
        fs::write(root.join(PROJECT_SETTINGS), duplicates).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            read_language_targets(&root).unwrap_or_default(),
            [
                target("a.ttl", Some("EL"), None),
                target("b.ttl", Some("RL"), None)
            ]
        );
        set(&root, &target("a.ttl", None, None));
        assert_eq!(
            read_language_targets(&root).unwrap_or_default(),
            [target("b.ttl", Some("RL"), None)]
        );

        fs::write(root.join(PROJECT_SETTINGS), duplicates).unwrap_or_else(|e| panic!("{e}"));
        let text = set(&root, &target("a.ttl", None, Some("QL")));
        assert_eq!(text.matches("a.ttl").count(), 1, "{text}");
        assert_eq!(
            read_language_targets(&root).unwrap_or_default(),
            [
                target("a.ttl", None, Some("QL")),
                target("b.ttl", Some("RL"), None)
            ]
        );
    }

    #[test]
    fn an_entry_in_another_spelling_is_the_same_file() {
        let (_dir, root) = root();
        // On Windows the project folder in another case.
        let folder = if cfg!(windows) {
            root.as_str().to_uppercase()
        } else {
            root.to_string()
        };
        let upper = Utf8Path::new(&folder).join("sub").join("mfg.ttl");
        fs::write(
            root.join(PROJECT_SETTINGS),
            format!("[[language.target]]\nfile = '{upper}'\nontology = 'EL'\n"),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let key = FileKey::of_entry(&root, "sub/mfg.ttl");
        let read = read_language_targets(&root).unwrap_or_default();
        assert_eq!(read.iter().map(|t| &t.file).collect::<Vec<_>>(), [&key]);
        // Set again under its key: the one entry changes, no second one comes.
        let text = set(&root, &target("sub/./mfg.ttl", Some("QL"), None));
        assert_eq!(text.matches("[[language.target]]").count(), 1, "{text}");
        assert_eq!(
            read_language_targets(&root).unwrap_or_default(),
            [target("sub/mfg.ttl", Some("QL"), None)]
        );
    }

    fn with_language_target_moved(
        root: &Utf8Path,
        from: &str,
        to: &str,
    ) -> Result<Option<Vec<u8>>, SettingsError> {
        let key = |file: &str| FileKey::of_entry(root, file);
        Ok(crate::with_file_moved(root, &[(key(from), key(to))])?.settings)
    }

    #[test]
    fn a_moved_target_replaces_the_one_of_its_new_file() {
        let (_dir, root) = root();
        set(&root, &target("old.ttl", Some("EL"), None));
        set(&root, &target("new.ttl", Some("QL"), None));
        let bytes = with_language_target_moved(&root, "new.ttl", "old.ttl")
            .unwrap_or_default()
            .unwrap_or_else(|| panic!("moved"));
        fs::write(root.join(PROJECT_SETTINGS), bytes).unwrap_or_else(|e| panic!("{e}"));
        let text = fs::read_to_string(root.join(PROJECT_SETTINGS)).unwrap_or_default();
        assert_eq!(text.matches("[[language.target]]").count(), 1, "{text}");
        assert_eq!(
            read_language_targets(&root).unwrap_or_default(),
            [target("old.ttl", Some("QL"), None)]
        );
    }

    #[test]
    fn target_follows_a_moved_file() {
        let (_dir, root) = root();
        set(&root, &target("mfg.ttl", Some("ALC"), None));
        assert_eq!(
            with_language_target_moved(&root, "other.ttl", "x.ttl").unwrap_or_default(),
            None
        );
        let bytes = with_language_target_moved(&root, "mfg.ttl", "sub/mfg.ttl")
            .unwrap_or_default()
            .unwrap_or_else(|| panic!("moved"));
        fs::write(root.join(PROJECT_SETTINGS), bytes).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            read_language_targets(&root).unwrap_or_default(),
            [target("sub/mfg.ttl", Some("ALC"), None)]
        );
    }
}
