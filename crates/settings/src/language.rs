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
use toml_edit::{Item, Table, TableLike, Value, value};

use crate::document::{Planned, SettingsDocument, set, tables};
use crate::key::FileKey;
use crate::project::{PROJECT_SETTINGS, SettingsError};
use crate::value::TargetSides;
use crate::wrong::Unfit;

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

/// The file with the targets of `target.file` set to `target` (an entry without targets goes), comments and other
/// keys kept; plans the change without writing it (one undoable step). Afterwards the file has at most one entry for
/// `target.file`, the one that was read, so that no entry the reader ignored can take effect later.
pub fn with_language_target(
    root: &Utf8Path,
    target: &LanguageTarget,
) -> Result<Planned, SettingsError> {
    let mut doc = SettingsDocument::open(&root.join(PROJECT_SETTINGS))?;
    let sides = TargetSides {
        ontology: Some(target.ontology.clone()),
        closure: Some(target.closure.clone()),
    };
    if set_sides(&mut doc, root, &target.file, &sides)? {
        return doc.planned();
    }
    Ok(doc.unchanged())
}

/// Like [`with_language_target`], with the targets `change` makes of those the file has for `file` (none if it has no
/// entry). `change` sees what the plan is made on; a side it leaves as it is stays as the file has it. Its error ends the
/// plan.
pub fn with_language_target_changed<E: From<SettingsError>>(
    root: &Utf8Path,
    file: &FileKey,
    change: impl FnOnce(&mut LanguageTarget) -> Result<(), E>,
) -> Result<Planned, E> {
    let mut doc = SettingsDocument::open(&root.join(PROJECT_SETTINGS))?;
    let mut target = target_of(&mut doc, root, file)?;
    let before = target.clone();
    change(&mut target)?;
    let changed = |was: Vec<String>, is: Vec<String>| (was != is).then_some(is);
    let sides = TargetSides {
        ontology: changed(before.ontology, target.ontology),
        closure: changed(before.closure, target.closure),
    };
    if set_sides(&mut doc, root, file, &sides)? {
        return Ok(doc.planned()?);
    }
    Ok(doc.unchanged())
}

/// The targets `doc` has for `file`, those of the entry that is read; none if it has no entry.
fn target_of(
    doc: &mut SettingsDocument,
    root: &Utf8Path,
    file: &FileKey,
) -> Result<LanguageTarget, SettingsError> {
    let list = doc.existing_tables_mut(&LANGUAGE, TARGET)?;
    let table = list.and_then(|list| {
        list.iter()
            .find(|table| entry_file(root, *table).as_ref() == Some(file))
    });
    let texts = |side: &str| {
        let item = table.and_then(|table| table.get(side));
        target_texts(item, |_| {})
    };
    Ok(LanguageTarget {
        file: file.clone(),
        ontology: texts("ontology"),
        closure: texts("closure"),
    })
}

/// The targets `item` holds, one text or an array of them, without surrounding space and empty ones; `other` is told
/// each value that is no text.
pub(crate) fn target_texts(item: Option<&Item>, mut other: impl FnMut(&Value)) -> Vec<String> {
    let list: Vec<&Value> = match item {
        None => Vec::new(),
        Some(item) => match (item.as_array(), item.as_value()) {
            (Some(array), _) => array.iter().collect(),
            (None, Some(value)) => vec![value],
            (None, None) => Vec::new(),
        },
    };
    list.into_iter()
        .filter_map(|value| {
            let text = value.as_str();
            if text.is_none() {
                other(value);
            }
            text
        })
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect()
}

/// The targets `item`, a side of an entry, holds, and whether it holds anything else.
fn held(item: &Item) -> (Vec<String>, bool) {
    let mut other = item.as_value().is_none();
    let texts = target_texts(Some(item), |_| other = true);
    (texts, other)
}

/// Whether `item`, a side of an entry, holds anything, be it no text.
fn holds_something(item: &Item) -> bool {
    let (texts, other) = held(item);
    other || !texts.is_empty()
}

/// Sets the given `sides` of the targets of `file` in `doc`; one that is `None` stays as it is written, as does one that
/// has its targets already and nothing else. The entry goes if no side holds anything then. `false` if nothing changes.
pub(crate) fn set_sides(
    doc: &mut SettingsDocument,
    root: &Utf8Path,
    file: &FileKey,
    sides: &TargetSides,
) -> Result<bool, SettingsError> {
    if sides.ontology.is_none() && sides.closure.is_none() {
        return Ok(false);
    }
    let sides = [("ontology", &sides.ontology), ("closure", &sides.closure)];
    let file = Some(file);
    let list = doc.existing_tables_mut(&LANGUAGE, TARGET)?;
    let read = list.and_then(|list| {
        list.iter()
            .find(|table| entry_file(root, *table).as_ref() == file)
    });
    let holds = sides.iter().any(|(key, new)| match new {
        Some(texts) => !texts.is_empty(),
        None => read
            .and_then(|table| table.get(key))
            .is_some_and(holds_something),
    });
    if !holds {
        let Some(list) = doc.existing_tables_mut(&LANGUAGE, TARGET)? else {
            return Ok(false);
        };
        let before = list.len();
        list.retain(|table| entry_file(root, table).as_ref() != file);
        if list.len() == before {
            return Ok(false);
        }
        doc.prune(&TARGETS);
        return Ok(true);
    }
    let list = doc.tables_mut(&LANGUAGE, TARGET)?;
    let before = list.len();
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
            table.insert("file", value(file.map_or("", FileKey::as_str)));
            list.push(table);
            list.len() - 1
        }
    };
    let mut changed = list.len() != before;
    let table = list
        .get_mut(at)
        .ok_or_else(|| syntax(root, Unfit::LostEntry("language.target".to_owned())))?;
    for (key, texts) in sides {
        let Some(texts) = texts else { continue };
        let is = table.get(key).map(held);
        if !texts.is_empty() && is.is_some_and(|(is, other)| !other && is == *texts) {
            continue;
        }
        match texts.as_slice() {
            [] => {
                if table.remove(key).is_none() {
                    continue;
                }
            }
            [one] => {
                set(table, key, value(one.as_str()));
            }
            many => {
                let array: toml_edit::Array = many.iter().map(String::as_str).collect();
                set(table, key, value(array));
            }
        }
        changed = true;
    }
    Ok(changed)
}

/// Moves the entries of the files `moves` (from, to) in `doc` to their new files, all at once, so that swapped or
/// chained moves land where each file went; `false` if none of them has an entry. An entry a new file had goes: the
/// moved one takes its place.
pub(crate) fn move_targets(
    doc: &mut SettingsDocument,
    root: &Utf8Path,
    moves: &[(&FileKey, &FileKey)],
) -> Result<bool, SettingsError> {
    // Looked at first: a list nothing follows in stays as it is written.
    let written = LANGUAGE
        .iter()
        .chain([&TARGET])
        .try_fold(doc.doc().as_item(), |item, key| item.get(key));
    let moves_one = |table: &&dyn TableLike| {
        let file = entry_file(root, *table);
        file.is_some_and(|file| moves.iter().any(|(from, _)| **from == file))
    };
    if !tables(written).iter().any(moves_one) {
        return Ok(false);
    }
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
    let mut left = Vec::new();
    list.retain(|table| {
        let stays = decided[index];
        index += 1;
        if !stays {
            left.extend(crate::entries::comments_in(table));
        }
        stays
    });
    for table in list.iter_mut() {
        if let Some(to) = entry_file(root, table).as_ref().and_then(moved_to) {
            set(table, "file", value(to.as_str()));
        }
    }
    doc.leave(left);
    Ok(true)
}

fn syntax(root: &Utf8Path, why: Unfit) -> SettingsError {
    SettingsError::Syntax {
        path: root.join(PROJECT_SETTINGS),
        why,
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
        let bytes = with_language_target(root, target)
            .unwrap_or_else(|e| panic!("{e}"))
            .after;
        fs::write(root.join(PROJECT_SETTINGS), &bytes).unwrap_or_else(|e| panic!("{e}"));
        String::from_utf8(bytes).unwrap_or_default()
    }

    fn targets(root: &Utf8Path) -> Vec<LanguageTarget> {
        crate::Settings::read(None, Some(root), crate::Checks::default()).language_targets()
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
        assert_eq!(targets(&root), [several]);
    }

    #[test]
    fn target_round_trip_keeps_comments() {
        let (_dir, root) = root();
        assert!(targets(&root).is_empty());
        let before = "# Team conventions\n[project]\nname = \"Acme\" # shown\n";
        fs::write(root.join(PROJECT_SETTINGS), before).unwrap_or_else(|e| panic!("{e}"));
        let text = set(&root, &target("mfg.ttl", Some("ALC"), None));
        assert!(
            text.starts_with(&format!("version = 1\n{before}")),
            "{text}"
        );
        assert!(text.contains("[[language.target]]"), "{text}");
        assert!(!text.contains("\n[language]\n"), "{text}");
        set(&root, &target("core.owl", None, Some("EL")));
        set(&root, &target("mfg.ttl", Some("SHIQ(D)"), Some("SROIQ(D)")));
        assert_eq!(
            targets(&root),
            [
                target("mfg.ttl", Some("SHIQ(D)"), Some("SROIQ(D)")),
                target("core.owl", None, Some("EL"))
            ]
        );
        // No targets: the entry goes, and with the last one the table.
        set(&root, &target("mfg.ttl", None, None));
        let text = set(&root, &target("core.owl", None, None));
        assert_eq!(text, format!("version = 1\n{before}"));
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
            targets(&root),
            [
                target("a.ttl", Some("EL"), None),
                target("b.ttl", Some("RL"), None)
            ]
        );
        set(&root, &target("a.ttl", None, None));
        assert_eq!(targets(&root), [target("b.ttl", Some("RL"), None)]);

        fs::write(root.join(PROJECT_SETTINGS), duplicates).unwrap_or_else(|e| panic!("{e}"));
        let text = set(&root, &target("a.ttl", None, Some("QL")));
        assert_eq!(text.matches("a.ttl").count(), 1, "{text}");
        assert_eq!(
            targets(&root),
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
        let read = targets(&root);
        assert_eq!(read.iter().map(|t| &t.file).collect::<Vec<_>>(), [&key]);
        // Set again under its key: the one entry changes, no second one comes.
        let text = set(&root, &target("sub/./mfg.ttl", Some("QL"), None));
        assert_eq!(text.matches("[[language.target]]").count(), 1, "{text}");
        assert_eq!(targets(&root), [target("sub/mfg.ttl", Some("QL"), None)]);
    }

    fn with_language_target_moved(
        root: &Utf8Path,
        from: &str,
        to: &str,
    ) -> Result<Option<Vec<u8>>, SettingsError> {
        let key = |file: &str| FileKey::of_entry(root, file);
        Ok(
            crate::with_file_moved(root, &[(key(from), key(to))], &[key(to)])?
                .settings
                .map(|planned| planned.after),
        )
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
        assert_eq!(targets(&root), [target("old.ttl", Some("QL"), None)]);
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
        assert_eq!(targets(&root), [target("sub/mfg.ttl", Some("ALC"), None)]);
    }
}
