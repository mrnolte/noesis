//! Entries that follow a moved file: every entry of the settings files that names a file by its [`FileKey`].

use camino::Utf8Path;
use toml_edit::{Item, Key, value};

use crate::document::{Planned, SettingsDocument, set};
use crate::entries::{comment_behind, comments_in};
use crate::key::FileKey;
use crate::language::move_targets;
use crate::project::{PROJECT_SETTINGS, SettingsError};
use crate::suppressions::SUPPRESSIONS;

/// The changes of the settings files whose entries follow moved files; `None` for a file that stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FollowedEntries {
    /// `.noesis/settings.toml`: language targets, `[project] exclude`, and the first IDs, namespaces and targets of
    /// new entities.
    pub settings: Option<Planned>,
    /// `.noesis/suppressions.toml`: the `file` of each suppression, and the file its `at` names at an axiom.
    pub suppressions: Option<Planned>,
}

impl FollowedEntries {
    /// Whether no file changes.
    pub fn is_empty(&self) -> bool {
        self.settings.is_none() && self.suppressions.is_none()
    }
}

/// The settings files of the project in `root` with every entry that names a file of `moves` (from, to) naming its
/// new place. A moved language target replaces the one the new place had; a moved exclusion or suppression that
/// the file holds already at the new place goes. Entries the moves do not touch stay as they are, also ones that
/// are alike. `files` are the files of the project after the moves, which tell whether a name without its folder still
/// means one file ([`NameMoves`]). Plans the change against the files as they are now, without writing it.
pub fn with_file_moved(
    root: &Utf8Path,
    moves: &[(FileKey, FileKey)],
    files: &[FileKey],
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
        settings: project_settings(root, &moves, files)?,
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

/// The parts of `file` an entry of `[new_entities]` names an ontology by: the file name and the name without
/// extension.
fn names(file: &FileKey) -> (&str, &str) {
    let name = file.as_str();
    let name = name.rsplit_once('/').map_or(name, |(_, name)| name);
    (name, name.rsplit_once('.').map_or(name, |(stem, _)| stem))
}

/// Whether an entry of `[new_entities]` means `file` by `name`.
fn is_named(file: &FileKey, name: &str) -> bool {
    let (full, stem) = names(file);
    name == full || name == stem
}

/// The files that got another name, for the entries that name a file without its folder: they compare the name as it is
/// written, so a change of its case counts too.
struct NameMoves<'a> {
    renamed: Vec<(&'a FileKey, &'a FileKey)>,
    /// The files that kept their name.
    others: Vec<&'a FileKey>,
}

impl<'a> NameMoves<'a> {
    fn new(moves: &[(&'a FileKey, &'a FileKey)], files: &'a [FileKey]) -> NameMoves<'a> {
        let renamed: Vec<(&FileKey, &FileKey)> = moves
            .iter()
            .filter(|(from, to)| names(from).0 != names(to).0)
            .copied()
            .collect();
        let others = files
            .iter()
            .filter(|file| renamed.iter().all(|(_, to)| to != file))
            .collect();
        NameMoves { renamed, others }
    }

    /// The new name for `name`: of the same kind, with extension or without. With extension also where the name without
    /// it would mean another file too. `None` where the entry stays: no renamed file had the name, one that has it
    /// still is there, the files that had it have different names now, or the new name means another file as well.
    fn new_name(&self, name: &str) -> Option<&'a str> {
        let (had, rest): (Vec<_>, Vec<_>) = self
            .renamed
            .iter()
            .partition(|(from, _)| is_named(from, name));
        let (from, to) = had.first()?;
        let (full, stem) = names(to);
        if had.iter().any(|(_, other)| names(other).0 != full)
            || self.others.iter().any(|file| is_named(file, name))
        {
            return None;
        }
        let free = |name: &&str| {
            let mut others = rest.iter().map(|(_, to)| to).chain(&self.others);
            !others.any(|file| is_named(file, name))
        };
        let same_kind = if names(from).0 == name { full } else { stem };
        [same_kind, full].into_iter().find(free)
    }
}

/// Lets the entries of `[new_entities]` that name an ontology by its file follow `moves`: the names of the first IDs
/// and of the namespaces, and what the targets name. An entry the new name had goes: the moved one takes its place, and
/// its comments stay.
fn new_entity_names(
    doc: &mut SettingsDocument,
    moves: &NameMoves<'_>,
) -> Result<bool, SettingsError> {
    let mut changed = false;
    for list in ["first_ids", "namespaces", "targets"] {
        // Looked at first: a table nothing follows in stays as it is written. What is no table names nothing; the
        // settings report it.
        let entries = doc.doc().get("new_entities").and_then(|t| t.get(list));
        let follows = entries.and_then(Item::as_table_like).is_some_and(|table| {
            let mut names = table.iter().filter_map(|(name, item)| match list {
                "targets" => item.as_str(),
                _ => Some(name),
            });
            names.any(|name| moves.new_name(name.trim()).is_some())
        });
        if !follows {
            continue;
        }
        changed = true;
        let Some(table) = doc.existing_table_mut(&["new_entities", list])? else {
            continue;
        };
        if list == "targets" {
            for (_, item) in table.iter_mut() {
                if let Item::Value(old) = item
                    && let Some(to) = old.as_str().and_then(|name| moves.new_name(name.trim()))
                {
                    let decor = old.decor().clone();
                    *old = to.into();
                    *old.decor_mut() = decor;
                }
            }
            continue;
        }
        let old: Vec<String> = table.iter().map(|(name, _)| name.to_owned()).collect();
        let new: Vec<Option<&str>> = old.iter().map(|name| moves.new_name(name.trim())).collect();
        let entries: Vec<_> = old
            .iter()
            .filter_map(|name| table.remove_entry(name))
            .collect();
        let mut left = Vec::new();
        for ((key, item), to) in entries.into_iter().zip(&new) {
            let gives_way = to.is_none() && new.contains(&Some(key.get().trim()));
            let key = match to {
                Some(to) => Key::new(*to).with_leaf_decor(key.leaf_decor().clone()),
                None => key,
            };
            if gives_way || table.contains_key(key.get()) {
                left.extend(comment_behind(&key, &item));
            } else {
                table.insert_formatted(&key, item);
            }
        }
        doc.leave(left);
    }
    Ok(changed)
}

fn project_settings(
    root: &Utf8Path,
    moves: &[(&FileKey, &FileKey)],
    files: &[FileKey],
) -> Result<Option<Planned>, SettingsError> {
    let path = root.join(PROJECT_SETTINGS);
    if !path.exists() {
        return Ok(None);
    }
    let mut doc = SettingsDocument::open(&path)?;
    let mut changed = move_targets(&mut doc, root, moves)?;
    changed |= new_entity_names(&mut doc, &NameMoves::new(moves, files))?;
    // As above: looked at first.
    let excludes = doc.doc().get("project").and_then(|t| t.get("exclude"));
    let follows = excludes.is_some_and(|item| match item.as_array() {
        Some(array) => {
            let mut texts = array.iter().filter_map(toml_edit::Value::as_str);
            texts.any(|text| moved_to(root, moves, text).is_some())
        }
        None => true,
    });
    if follows
        && let Some(project) = doc.existing_table_mut(&["project"])?
        && let Some(item) = project.get_mut("exclude")
    {
        let array = item.as_array_mut().ok_or_else(|| SettingsError::Syntax {
            path: path.clone(),
            why: crate::wrong::Unfit::Array("project.exclude".to_owned()),
        })?;
        let old: Vec<Option<String>> = array
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect();
        // The places excluded by entries that stay; a moved entry joins them unless one names its new place.
        let mut excluded: Vec<FileKey> = old
            .iter()
            .flatten()
            .filter(|text| moved_to(root, moves, text).is_none())
            .map(|text| FileKey::of_entry(root, text))
            .collect();
        let mut at = 0;
        for text in &old {
            match text.as_deref().and_then(|text| moved_to(root, moves, text)) {
                Some(to) if excluded.contains(to) => {
                    remove_entry(array, at);
                    changed = true;
                    continue;
                }
                Some(to) => {
                    excluded.push(to.clone());
                    changed |= text.as_deref() != Some(to.as_str());
                    array.replace(at, to.as_str());
                }
                None => {}
            }
            at += 1;
        }
    }
    changed.then(|| doc.planned()).transpose()
}

/// Removes the entry `at` of `array`; the comments before it go on before the next one, or the end.
fn remove_entry(array: &mut toml_edit::Array, at: usize) {
    let removed = array.remove(at);
    let text = |raw: Option<&toml_edit::RawString>| {
        raw.and_then(|raw| raw.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    // On one line, the entry that is first now starts where the old one did.
    let before = text(removed.decor().prefix());
    if at == 0
        && let Some(next) = array.get_mut(at)
        && text(next.decor().prefix()).trim().is_empty()
    {
        next.decor_mut().set_prefix(before);
        return;
    }
    let own = before + &text(removed.decor().suffix());
    if !own.contains('#') {
        return;
    }
    // A comment behind the entry, on its line, keeps that line.
    let joined = |after: String| {
        let blank = [' ', '\t'];
        match after.trim_start_matches(blank) {
            comment if comment.starts_with('#') => format!("{own}{comment}"),
            // The line of the entry goes with it.
            _ => {
                let own = own.trim_end_matches(blank);
                let own = match after.starts_with(['\r', '\n']) {
                    true => own.strip_suffix('\n').unwrap_or(own),
                    false => own,
                };
                let own = own.strip_suffix('\r').unwrap_or(own);
                format!("{own}{after}")
            }
        }
    };
    match array.get_mut(at) {
        Some(next) => {
            let prefix = joined(text(next.decor().prefix()));
            next.decor_mut().set_prefix(prefix);
        }
        None => {
            let trailing = joined(text(Some(array.trailing())));
            array.set_trailing(trailing);
        }
    }
}

fn suppressions(
    root: &Utf8Path,
    moves: &[(&FileKey, &FileKey)],
) -> Result<Option<Planned>, SettingsError> {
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
    let mut moved = Vec::new();
    for (at, table) in entries.iter_mut().enumerate() {
        if let Some(file) = text(table, "file")
            && let Some(to) = moved_to(root, moves, &file)
        {
            set(table, "file", value(to.as_str()));
            // The place of an axiom names the file too.
            let from = FileKey::of_entry(root, &file);
            if let Some(at) = text(table, "at")
                && let Some(axiom) = at.strip_prefix(&format!("axiom:{from}#"))
            {
                set(table, "at", value(format!("axiom:{to}#{axiom}")));
            }
            moved.push(at);
        }
    }
    if moved.is_empty() {
        return Ok(None);
    }
    // A moved entry that is now the same as another, field by field, goes; entries that were alike already stay.
    let entry = |table: &toml_edit::Table| -> Option<Vec<(String, String)>> {
        text(table, "rule")?;
        let mut fields: Vec<(String, String)> = table
            .iter()
            .map(|(key, item)| {
                let shown = match (key, item.as_str()) {
                    ("file", Some(file)) => FileKey::of_entry(root, file).as_str().to_owned(),
                    (_, Some(text)) => text.to_owned(),
                    // Without comments and spaces around: the same value written otherwise is the same.
                    _ => {
                        let mut item = item.clone();
                        if let Some(value) = item.as_value_mut() {
                            value.decor_mut().clear();
                        }
                        item.to_string()
                    }
                };
                (key.to_owned(), shown)
            })
            .collect();
        fields.sort();
        Some(fields)
    };
    let mut kept: Vec<Vec<(String, String)>> = entries
        .iter()
        .enumerate()
        .filter(|(at, _)| !moved.contains(at))
        .filter_map(|(_, table)| entry(table))
        .collect();
    let mut gone = Vec::new();
    for at in moved {
        let Some(fields) = entries.get(at).and_then(entry) else {
            continue;
        };
        if kept.contains(&fields) {
            gone.push(at);
        } else {
            kept.push(fields);
        }
    }
    let mut left = Vec::new();
    for at in gone.into_iter().rev() {
        left.extend(entries.get(at).map(comments_in).unwrap_or_default());
        entries.remove(at);
    }
    doc.leave(left);
    doc.planned().map(Some)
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
        with_file_moved(root, &[(key(from), key(to))], &[key(to)]).unwrap_or_else(|e| panic!("{e}"))
    }

    fn text(planned: Option<Planned>) -> String {
        String::from_utf8(planned.unwrap_or_else(|| panic!("changed")).after).unwrap_or_default()
    }

    #[test]
    fn a_move_leaves_alike_entries_of_other_files_as_they_are() {
        let settings = "[project]\nexclude = [\"c.ttl\", \"./c.ttl\", \"a.ttl\"]\n";
        let suppressions = "version = 1\n\
             [[suppress]]\nrule = \"r\"\nfile = \"c.ttl\"\n\n\
             [[suppress]]\nrule = \"r\"\nfile = \"./c.ttl\"\n\n\
             [[suppress]]\nfile = \"c.ttl\"\nnote = \"one\"\n\n\
             [[suppress]]\nfile = \"c.ttl\"\nnote = \"two\"\n\n\
             [[suppress]]\nrule = \"r\"\nfile = \"a.ttl\"\n";
        let (_dir, root) = root(settings, suppressions);
        let followed = moved(&root, "a.ttl", "b.ttl");
        let settings = settings.replace("\"a.ttl\"", "\"b.ttl\"");
        assert_eq!(text(followed.settings), format!("version = 1\n{settings}"));
        assert_eq!(
            text(followed.suppressions),
            suppressions.replace("\"a.ttl\"", "\"b.ttl\"")
        );
    }

    #[test]
    fn a_moved_entry_with_fields_of_its_own_stays_beside_one_at_the_new_place() {
        let (_dir, root) = root(
            "",
            "[[suppress]]\nrule = \"r\"\nfile = \"b.ttl\"\n\n\
             [[suppress]]\nrule = \"r\"\nfile = \"a.ttl\"\nwhy = \"legacy\"\n\n\
             [[suppress]]\nrule = \"s\"\nfile = \"b.ttl\"\n\n\
             [[suppress]]\nrule = \"s\"\nfile = \"a.ttl\"\n",
        );
        let suppressions = text(moved(&root, "a.ttl", "b.ttl").suppressions);
        assert!(suppressions.contains("why = \"legacy\""), "{suppressions}");
        assert_eq!(
            suppressions.matches("rule = \"r\"").count(),
            2,
            "{suppressions}"
        );
        assert_eq!(
            suppressions.matches("rule = \"s\"").count(),
            1,
            "{suppressions}"
        );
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
            &[key("a.ttl"), key("b.ttl")],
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

    /// The settings `[new_entities]` with `first_ids`, given as `name = first` pairs, after `moves` with `files` there.
    fn first_ids(before: &str, moves: &[(&str, &str)], files: &[&str]) -> String {
        let settings = format!("version = 1\n[new_entities.first_ids]\n{before}");
        let (_dir, root) = root(&settings, "");
        let key = |file: &&str| FileKey::of(&root, &root.join(file));
        let moves: Vec<_> = moves.iter().map(|(a, b)| (key(a), key(b))).collect();
        let files: Vec<_> = files.iter().map(key).collect();
        let followed =
            with_file_moved(&root, &moves, &files).unwrap_or_else(|e| panic!("{before}: {e}"));
        let after = followed.settings.map_or(settings, |plan| {
            String::from_utf8(plan.after).unwrap_or_default()
        });
        let entries = after.split_once("first_ids]\n").map(|(_, rest)| rest);
        entries.unwrap_or_default().to_owned()
    }

    #[test]
    fn a_name_follows_its_file_as_long_as_it_means_one() {
        let one = [("a.ttl", "b.ttl")];
        let swapped = [("a.ttl", "b.ttl"), ("b.ttl", "a.ttl")];
        // The entries before, the moves, the files after them and the entries then.
        type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str], &'a str);
        let cases: [Case<'_>; 16] = [
            // By the kind of name it was, also in another folder, another case and with another extension.
            ("a = \"1\"\n", &one, &["b.ttl"], "b = \"1\"\n"),
            (
                "\"a.ttl\" = \"1\"\n",
                &one,
                &["b.ttl"],
                "\"b.ttl\" = \"1\"\n",
            ),
            (
                "a = \"1\"\n",
                &[("a.ttl", "x/b.ttl")],
                &["x/b.ttl"],
                "b = \"1\"\n",
            ),
            (
                "a = \"1\"\n",
                &[("a.ttl", "A.ttl")],
                &["A.ttl"],
                "A = \"1\"\n",
            ),
            (
                "a = \"1\"\n",
                &[("a.ttl", "a.owl")],
                &["a.owl"],
                "a = \"1\"\n",
            ),
            (
                "\"a.ttl\" = \"1\"\n",
                &[("a.ttl", "a.owl")],
                &["a.owl"],
                "\"a.owl\" = \"1\"\n",
            ),
            // A file that only moved has its name still.
            (
                "a = \"1\"\n",
                &[("a.ttl", "x/a.ttl")],
                &["x/a.ttl"],
                "a = \"1\"\n",
            ),
            // Another file has the old name.
            ("a = \"1\"\n", &one, &["b.ttl", "x/a.ttl"], "a = \"1\"\n"),
            ("a = \"1\"\n", &one, &["b.ttl", "a.owl"], "a = \"1\"\n"),
            // Another file has the new name without extension, or all of it.
            (
                "a = \"1\"\n",
                &one,
                &["b.ttl", "b.owl"],
                "\"b.ttl\" = \"1\"\n",
            ),
            ("a = \"1\"\n", &one, &["b.ttl", "x/b.ttl"], "a = \"1\"\n"),
            // Swapped files swap; what was named alike goes along only to one name.
            (
                "a = \"1\" # of a\nb = \"2\"\n",
                &swapped,
                &["a.ttl", "b.ttl"],
                "b = \"1\" # of a\na = \"2\"\n",
            ),
            (
                "a = \"1\"\n",
                &[("a.ttl", "b.ttl"), ("a.owl", "c.owl")],
                &["b.ttl", "c.owl"],
                "a = \"1\"\n",
            ),
            // The moved entry takes the place of the one the new name had.
            ("a = \"1\"\nb = \"2\"\n", &one, &["b.ttl"], "b = \"1\"\n"),
            // Umlauts, other entries and comments.
            (
                "# tools\nö = \"1\"\n\n# rest\nc = \"2\" # c\n",
                &[("ö.ttl", "ü.ttl")],
                &["ü.ttl", "c.ttl"],
                "# tools\n\"ü\" = \"1\"\n\n# rest\nc = \"2\" # c\n",
            ),
            // By its IRI an ontology is the same under any name.
            (
                "\"http://e/a\" = \"1\"\n",
                &one,
                &["b.ttl"],
                "\"http://e/a\" = \"1\"\n",
            ),
        ];
        for (before, moves, files, after) in cases {
            let before = before.replace("ö =", "\"ö\" =");
            assert_eq!(
                first_ids(&before, moves, files),
                after,
                "{moves:?} {files:?}"
            );
        }
    }

    #[test]
    fn names_that_are_no_table_keep_no_other_entry_from_following() {
        let (_dir, root) = root(
            "[project]\nexclude = [\"a.ttl\"]\n\n[new_entities]\nfirst_ids = 5\ntargets = { class = \"a\", other = 1 }\n",
            "",
        );
        let settings = text(moved(&root, "a.ttl", "b.ttl").settings);
        for part in [
            "exclude = [\"b.ttl\"]",
            "first_ids = 5",
            "class = \"b\"",
            "other = 1",
        ] {
            assert!(settings.contains(part), "{part}: {settings}");
        }
    }

    /// The moved entry takes the place of the one the new name had; the comments of that one stay, above it and behind
    /// it, as those of an exclusion that goes do.
    #[test]
    fn comments_of_an_entry_that_gives_way_stay() {
        let before = "a = \"1\" # of a\n# above b\nb = \"2\" # of b\n# end\nc = \"3\"\n";
        assert_eq!(
            first_ids(before, &[("a.ttl", "b.ttl")], &["b.ttl", "c.ttl"]),
            "b = \"1\" # of a\n# above b\n# of b\n\n# end\nc = \"3\"\n"
        );
        let settings = "version = 1\n[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\" # of a\n\n\
             # above b\n[[language.target]] # b\nfile = \"b.ttl\"\nontology = \"QL\" # small\n";
        let suppressions = "version = 1\n[[suppress]]\nrule = \"r\"\nfile = \"b.ttl\"\n\n\
             # above a\n[[suppress]]\nrule = \"r\" # why\nfile = \"a.ttl\"\n";
        let (_dir, root) = root(settings, suppressions);
        let followed = moved(&root, "a.ttl", "b.ttl");
        assert_eq!(
            text(followed.settings),
            "version = 1\n[[language.target]]\nfile = \"b.ttl\"\nontology = \"EL\" # of a\n\n\
             # above b\n# b\n# small\n"
        );
        assert_eq!(
            text(followed.suppressions),
            "version = 1\n[[suppress]]\nrule = \"r\"\nfile = \"b.ttl\"\n\n# above a\n# why\n"
        );
    }

    /// Tables in another form stay as they are where nothing of theirs follows, and so does the whole file if nothing
    /// follows at all.
    #[test]
    fn tables_nothing_follows_in_stay_as_they_are_written() {
        let target = "[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\"\n";
        let inline = "[new_entities]\nfirst_ids = { c = \"X_1\" } # ids\nnamespaces = { c = \"http://e/\" }\n\
             targets = { class = \"c\" }\n";
        let settings = format!("version = 1\n{target}\n{inline}");
        let (_dir, root) = root(&settings, "");
        assert_eq!(
            text(moved(&root, "a.ttl", "b.ttl").settings),
            settings.replace("a.ttl", "b.ttl")
        );
        // Also where one of them does.
        let one = settings.replace("class = \"c\"", "class = \"a\"");
        let (_dir, root) = self::root(&one, "");
        let after = text(moved(&root, "a.ttl", "b.ttl").settings);
        for part in [
            "first_ids = { c = \"X_1\" } # ids",
            "namespaces = { c = \"http://e/\" }",
            "\"b\"",
        ] {
            assert!(after.contains(part), "{part}: {after}");
        }
        // The other entries of the files, too.
        let others = "version = 1\nlanguage = { target = [{ file = \"c.ttl\", ontology = \"EL\" }] }\n\
             project = { exclude = [\"a.ttl\"] }\nnew_entities = { targets = { class = \"c\" } }\n";
        let quiet = "version = 1\nsuppress = [{ rule = \"r\", file = \"c.ttl\" }]\n";
        let (_dir, root) = self::root(others, quiet);
        let followed = moved(&root, "a.ttl", "b.ttl");
        assert_eq!(followed.suppressions, None);
        let after = text(followed.settings);
        for part in [
            "language = { target = [{ file = \"c.ttl\", ontology = \"EL\" }] }",
            "new_entities = { targets = { class = \"c\" } }",
        ] {
            assert!(after.contains(part), "{part}: {after}");
        }
        assert!(after.contains("\"b.ttl\""), "{after}");
        assert!(moved(&root, "x.ttl", "y.ttl").is_empty());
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

    #[test]
    fn an_entry_that_goes_leaves_a_list_on_one_line_as_written() {
        let settings = "version = 1\n[project]\nexclude = [\"a.ttl\", \"b.ttl\"]\n";
        let (_dir, root) = root(settings, "");
        assert_eq!(
            text(moved(&root, "a.ttl", "b.ttl").settings),
            settings.replace("\"a.ttl\", ", "")
        );
        assert_eq!(
            text(moved(&root, "b.ttl", "a.ttl").settings),
            settings.replace(", \"b.ttl\"", "")
        );
    }

    #[test]
    fn an_entry_that_goes_takes_its_line_along() {
        let settings = "version = 1\n[project]\nexclude = [\n    \"a.ttl\",\n    \"b.ttl\",\n    # last\n    \"c.ttl\",\n]\n";
        let (_dir, root) = root(settings, "");
        for (gone, kept) in [("a", "c"), ("b", "c"), ("b", "a")] {
            assert_eq!(
                text(moved(&root, &format!("{gone}.ttl"), &format!("{kept}.ttl")).settings),
                settings.replace(&format!("    \"{gone}.ttl\",\n"), ""),
                "{gone} to {kept}"
            );
        }
        // The last one leaves its comment.
        assert_eq!(
            text(moved(&root, "c.ttl", "a.ttl").settings),
            settings.replace("    \"c.ttl\",\n", "")
        );
        // Also in a file with CRLF whose strings go over several lines.
        let crlf = settings
            .replace("[project]\n", "[project]\nname = '''\na\nb'''\n")
            .replace('\n', "\r\n");
        let (_dir, root) = self::root(&crlf, "");
        assert_eq!(
            text(moved(&root, "b.ttl", "c.ttl").settings),
            crlf.replace("    \"b.ttl\",\r\n", "")
        );
    }

    #[test]
    fn a_move_keeps_the_layout_and_comments_of_the_exclusions() {
        let settings = "version = 1\n[project]\nexclude = [\n    # generated\n    \"a.ttl\", # about a\n    \
                        \"b.ttl\", # about b\n    'c.ttl', # about c\n    # end\n]\n";
        let (_dir, root) = root(settings, "");
        assert_eq!(
            text(moved(&root, "b.ttl", "sub/b.ttl").settings),
            settings.replace("\"b.ttl\"", "\"sub/b.ttl\"")
        );
        // An entry that goes, as the new place is excluded already, leaves the comments around it.
        assert_eq!(
            text(moved(&root, "b.ttl", "c.ttl").settings),
            settings.replace("    \"b.ttl\", # about b\n", "    # about b\n")
        );
        assert_eq!(
            text(moved(&root, "c.ttl", "a.ttl").settings),
            settings.replace("    'c.ttl', # about c\n", "    # about c\n")
        );
    }
}
