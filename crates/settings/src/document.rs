//! The one way to change a settings file: find or create a table and change only what is asked.
//!
//! TOML has several forms for the same table: a header (`[project]`), an inline table (`project = { … }`) and dotted
//! keys (`project.name = …`); an array of tables is either `[[suppress]]` or an inline array of inline tables. The
//! readers accept every form. A table on the way of a change takes the form Noesis writes (header, `[[…]]`) with all
//! its values; another type where a table belongs is an error, never replaced.

use camino::{Utf8Path, Utf8PathBuf};
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use toml_edit::{ArrayOfTables, Document, DocumentMut, Item, Key, Table, TableLike, Value};

use crate::entries::set_table;
use crate::project::{SettingsError, read_text};
use crate::wrong::Unfit;

/// The version of the settings files this Noesis writes. A file without `version` is of version 1; one of a newer
/// version is read as far as understood and never written.
pub(crate) const CURRENT_VERSION: i64 = 1;

/// A planned change of a settings file: the bytes it was planned on and the bytes it makes. Written only over the
/// file still holding `before`, so that a change made meanwhile by someone else is neither lost nor undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// The file as read for planning; `None` if there was none.
    pub before: Option<Vec<u8>>,
    /// The file as the change leaves it.
    pub after: Vec<u8>,
}

impl Planned {
    /// Whether the change leaves the file as it was: no file stays no file (an empty plan), and the same bytes stay.
    pub fn changes_nothing(&self) -> bool {
        match &self.before {
            Some(before) => *before == self.after,
            None => self.after.is_empty(),
        }
    }
}

/// A settings file read for a change. It is written with the line ends it had.
pub(crate) struct SettingsDocument {
    path: Utf8PathBuf,
    doc: DocumentMut,
    /// The text as read; `None` without file.
    original: Option<String>,
    /// Whether `doc` holds an [`ANCHOR`] for each line of the text.
    anchored: bool,
    /// Comments behind entries that went, by the number of their line: they stay on a line of their own.
    left: BTreeMap<usize, String>,
}

/// Starts the comment put before each line of a file read for a change, followed by the number of the line. An entry
/// removed takes the comments above it along; the numbers missing afterwards say which, and the next one still there
/// says where they belong.
pub(crate) const ANCHOR: &str = "#\u{E000}";

/// The numbers of the lines of `text` (line ends `\n`) that start within a text over several lines: they are part of the
/// value, whatever they look like.
fn lines_in_texts(text: &str) -> HashSet<usize> {
    fn of_value(value: &Value, out: &mut Vec<Range<usize>>) {
        match value {
            Value::String(_) => out.extend(value.span()),
            Value::Array(array) => array.iter().for_each(|value| of_value(value, out)),
            Value::InlineTable(table) => table.iter().for_each(|(_, value)| of_value(value, out)),
            _ => {}
        }
    }
    fn of_table(table: &Table, out: &mut Vec<Range<usize>>) {
        for (_, item) in table {
            match item {
                Item::Value(value) => of_value(value, out),
                Item::Table(table) => of_table(table, out),
                Item::ArrayOfTables(tables) => tables.iter().for_each(|table| of_table(table, out)),
                Item::None => {}
            }
        }
    }
    let mut texts = Vec::new();
    if let Ok(doc) = Document::parse(text) {
        of_table(doc.as_table(), &mut texts);
    }
    texts.retain(|range| {
        text.get(range.clone())
            .is_some_and(|text| text.contains('\n'))
    });
    let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1));
    starts
        .enumerate()
        .filter(|(_, start)| {
            let mut within = texts.iter();
            within.any(|range| range.start < *start && *start < range.end)
        })
        .map(|(line, _)| line)
        .collect()
}

/// `text` (line ends `\n`) with an [`ANCHOR`] before each line that is neither empty nor in a text over several lines;
/// `None` if it cannot have them.
fn anchored(text: &str) -> Option<DocumentMut> {
    // A byte order mark counts only at the start.
    let text = text.trim_start_matches('\u{FEFF}');
    if text.contains(ANCHOR) {
        return None;
    }
    let in_texts = lines_in_texts(text);
    let mut out = String::with_capacity(text.len() * 2);
    for (at, line) in text.split_inclusive('\n').enumerate() {
        if !line.trim().is_empty() && !in_texts.contains(&at) {
            out.push_str(&format!("{ANCHOR}{at}\n"));
        }
        out.push_str(line);
    }
    out.parse().ok()
}

/// The number of the line whose [`ANCHOR`] stands last in `before`, what stands before an entry.
pub(crate) fn line_of(before: &str) -> Option<usize> {
    before.lines().rev().find_map(anchor)
}

/// The number in the [`ANCHOR`] that is `line`.
fn anchor(line: &str) -> Option<usize> {
    line.trim().strip_prefix(ANCHOR)?.parse().ok()
}

/// The text of `doc` without its anchors, with the comment lines of `original` that went with a removed entry and the
/// comments `left` of such entries: before what followed them and is still there, or at the end.
fn without_anchors(doc: &DocumentMut, original: &str, left: &BTreeMap<usize, String>) -> String {
    let text = doc.to_string();
    let there: HashSet<usize> = text.lines().filter_map(anchor).collect();
    let original_text = original.trim_start_matches('\u{FEFF}');
    let in_texts = lines_in_texts(original_text);
    let before: Vec<&str> = original_text.lines().collect();
    // The lost comments, each with the number of the line it goes before.
    let mut lost: Vec<(usize, usize)> = before
        .iter()
        .enumerate()
        .filter(|(at, line)| {
            let comment = line.trim_start().starts_with('#') && !in_texts.contains(at);
            (comment || left.contains_key(at)) && !there.contains(at)
        })
        .map(|(at, _)| {
            let next = (at..before.len()).find(|at| there.contains(at));
            (next.unwrap_or(usize::MAX), at)
        })
        .collect();
    lost.sort_unstable();
    let mut out: Vec<String> = Vec::new();
    let place = |out: &mut Vec<String>, next: usize| {
        let of_next = lost.iter().filter(|(before, _)| *before == next);
        let mut comments = of_next.map(|&(_, at)| at).peekable();
        if comments.peek().is_none() {
            return;
        }
        // Empty lines there part what follows from the comments.
        let end = out.iter().rposition(|line| !line.trim().is_empty());
        let mut rest = out.split_off(end.map_or(0, |at| at + 1));
        for at in comments {
            let parted = at > 0 && before[at - 1].trim().is_empty();
            if parted && out.last().is_some_and(|line| !line.trim().is_empty()) {
                out.push(String::new());
            }
            let comment = left.get(&at).map_or(before[at], String::as_str);
            out.push(comment.trim_end().to_owned());
        }
        if rest.is_empty() && next != usize::MAX {
            rest.push(String::new());
        }
        out.append(&mut rest);
    };
    for line in text.lines() {
        match anchor(line) {
            Some(next) => place(&mut out, next),
            None => out.push(line.to_owned()),
        }
    }
    place(&mut out, usize::MAX);
    let mut restored = out.join("\n");
    if !restored.is_empty() && (original.ends_with('\n') || text.ends_with('\n')) {
        restored.push('\n');
    }
    if restored.parse::<DocumentMut>().is_ok() {
        return restored;
    }
    // Rather without the lost comments than with a file no one can read.
    text.split_inclusive('\n')
        .filter(|line| anchor(line).is_none())
        .collect()
}

impl SettingsDocument {
    /// The file `path`; empty if it does not exist. A file of a newer version is refused, so that nothing it holds
    /// is lost.
    pub(crate) fn open(path: &Utf8Path) -> Result<SettingsDocument, SettingsError> {
        let (original, doc) = match read_text(path)? {
            Some((text, doc)) => (Some(text), doc),
            None => (None, DocumentMut::new()),
        };
        if let Some(version) = doc
            .get("version")
            .and_then(Item::as_integer)
            .filter(|version| *version > CURRENT_VERSION)
        {
            return Err(SettingsError::Newer {
                path: path.to_owned(),
                version,
            });
        }
        let with_anchors = original
            .as_deref()
            .and_then(|text| anchored(&text.replace("\r\n", "\n")));
        Ok(SettingsDocument {
            path: path.to_owned(),
            anchored: with_anchors.is_some(),
            doc: with_anchors.unwrap_or(doc),
            original,
            left: BTreeMap::new(),
        })
    }

    /// The document as read and changed so far.
    pub(crate) fn doc(&self) -> &DocumentMut {
        &self.doc
    }

    /// The file as read, unchanged: what a change that changes nothing plans. Looking up tables may already have
    /// brought them into the form Noesis writes; this text does not have it.
    pub(crate) fn unchanged(&self) -> Planned {
        let before = self.original.clone().map(String::into_bytes);
        Planned {
            after: before.clone().unwrap_or_default(),
            before,
        }
    }

    /// The change as planned so far, on the file as read. Fails if the change does not come out as TOML: the file then
    /// stays as it is.
    pub(crate) fn planned(&self) -> Result<Planned, SettingsError> {
        Ok(Planned {
            before: self.original.clone().map(String::into_bytes),
            after: self.bytes()?,
        })
    }

    /// The table at `keys`, created where missing (tables above it implicit, so that only the innermost gets a
    /// header).
    pub(crate) fn table_mut(&mut self, keys: &[&str]) -> Result<&mut Table, SettingsError> {
        self.table_at(keys, false)
    }

    /// The table at `keys`, created where missing as in [`table_mut`](Self::table_mut); a created innermost one is
    /// implicit if `implicit` (it only holds tables).
    fn table_at(&mut self, keys: &[&str], implicit: bool) -> Result<&mut Table, SettingsError> {
        let path = self.path.clone();
        let mut table = self.doc.as_table_mut();
        for (depth, key) in keys.iter().enumerate() {
            let created = !table.contains_key(key);
            if created {
                let mut new = Table::new();
                new.set_implicit(implicit || depth + 1 < keys.len());
                table.insert(key, Item::Table(new));
            }
            table =
                as_table(table, key).ok_or_else(|| not_a(&path, &keys[..=depth], Unfit::Table))?;
        }
        Ok(table)
    }

    /// The table at `keys` if it exists; nothing is created.
    pub(crate) fn existing_table_mut(
        &mut self,
        keys: &[&str],
    ) -> Result<Option<&mut Table>, SettingsError> {
        let path = self.path.clone();
        let mut table = self.doc.as_table_mut();
        for (depth, key) in keys.iter().enumerate() {
            if !table.contains_key(key) {
                return Ok(None);
            }
            table =
                as_table(table, key).ok_or_else(|| not_a(&path, &keys[..=depth], Unfit::Table))?;
        }
        Ok(Some(table))
    }

    /// Makes `entries` the entries of the table at `keys`, which is created where missing.
    pub(crate) fn set_table(
        &mut self,
        keys: &[&str],
        entries: &[(String, String)],
    ) -> Result<(), SettingsError> {
        let left = set_table(self.table_mut(keys)?, entries);
        self.leave(left);
        Ok(())
    }

    /// Keeps `comments`, each behind an entry that went, by the number of its line: they stay on a line of their own.
    pub(crate) fn leave(&mut self, comments: impl IntoIterator<Item = (usize, String)>) {
        self.left.extend(comments);
    }

    /// The array of tables `key` in the table `parent`, created where missing.
    pub(crate) fn tables_mut(
        &mut self,
        parent: &[&str],
        key: &str,
    ) -> Result<&mut ArrayOfTables, SettingsError> {
        let path = self.path.clone();
        let table = self.table_at(parent, true)?;
        if !table.contains_key(key) {
            table.insert(key, Item::ArrayOfTables(ArrayOfTables::new()));
        }
        as_tables(table, key).ok_or_else(|| not_a(&path, &[parent, &[key]].concat(), Unfit::Tables))
    }

    /// The array of tables `key` in the table `parent` if it exists; nothing is created.
    pub(crate) fn existing_tables_mut(
        &mut self,
        parent: &[&str],
        key: &str,
    ) -> Result<Option<&mut ArrayOfTables>, SettingsError> {
        let path = self.path.clone();
        let Some(table) = self.existing_table_mut(parent)? else {
            return Ok(None);
        };
        if !table.contains_key(key) {
            return Ok(None);
        }
        as_tables(table, key)
            .map(Some)
            .ok_or_else(|| not_a(&path, &[parent, &[key]].concat(), Unfit::Tables))
    }

    /// Removes the other spellings of the entry `parts` (the names of the tables down to it, then its own) that the
    /// readers take for it, so that a change of the entry is not undone by one of them: a quoted key holding dots in
    /// place of several names, and, with `trimmed`, its own name with spaces around. The spelling Noesis writes stays,
    /// in any form of table. For `["diagnostics", "groups", "naming"]` these are `"diagnostics.groups" = { naming =
    /// … }` and `[diagnostics] "groups.naming" = …`, and with `trimmed` also `" naming "` in any of the tables.
    /// Returns whether one went.
    pub(crate) fn remove_other_spellings(&mut self, parts: &[&str], trimmed: bool) -> bool {
        remove_spellings(self.doc.as_table_mut(), parts, trimmed, true)
    }

    /// Removes the tables and arrays of tables along `keys` that are empty, innermost first, up to the first one
    /// that is not: what a removal left behind.
    pub(crate) fn prune(&mut self, keys: &[&str]) {
        for depth in (0..keys.len()).rev() {
            let Ok(Some(parent)) = self.existing_table_mut(&keys[..depth]) else {
                return;
            };
            let key = keys[depth];
            let empty = match parent.get(key) {
                Some(Item::Table(table)) => table.is_empty(),
                Some(Item::ArrayOfTables(tables)) => tables.is_empty(),
                _ => false,
            };
            if !empty {
                return;
            }
            parent.remove(key);
        }
    }

    /// The text of the file with the changes, with CRLF line ends if the file had them. A changed file without
    /// `version` gets one, first. Comments on lines of their own stay when the entry below them goes.
    fn bytes(&self) -> Result<Vec<u8>, SettingsError> {
        let doc = if self.anchored {
            let original = self.original.as_deref().unwrap_or_default();
            // Never `self.doc` instead: its anchors are not for the user's file.
            without_anchors(&self.doc, &original.replace("\r\n", "\n"), &self.left)
                .parse::<DocumentMut>()
                .map_err(|err| SettingsError::Syntax {
                    path: self.path.clone(),
                    why: Unfit::Change(err.message().to_owned()),
                })?
        } else {
            self.doc.clone()
        };
        let bytes = self.text_of(&doc);
        let unchanged = match &self.original {
            Some(original) => original.as_bytes() == bytes.as_slice(),
            None => bytes.is_empty(),
        };
        if unchanged || doc.contains_key("version") {
            return Ok(bytes);
        }
        Ok(self.text_of(&versioned(&doc)))
    }

    fn text_of(&self, doc: &DocumentMut) -> Vec<u8> {
        let text = doc.to_string();
        let crlf = self
            .original
            .as_deref()
            .is_some_and(|original| original.contains("\r\n"));
        if crlf {
            text.replace("\r\n", "\n")
                .replace('\n', "\r\n")
                .into_bytes()
        } else {
            text.into_bytes()
        }
    }
}

/// `doc` with `version` as its first entry, after a comment that heads the file (one an empty line parts from what
/// follows); a comment right above the first entry stays with it.
fn versioned(doc: &DocumentMut) -> DocumentMut {
    let mut doc = doc.clone();
    let header = take_header(&mut doc);
    let root = doc.as_table_mut();
    let entries: Vec<(Key, Item)> = root
        .iter()
        .filter_map(|(key, _)| root.get_key_value(key))
        .map(|(key, item)| (key.clone(), item.clone()))
        .collect();
    root.clear();
    root.insert("version", toml_edit::value(CURRENT_VERSION));
    if let (Some(header), Some(mut key)) = (header, root.key_mut("version")) {
        key.leaf_decor_mut().set_prefix(header);
    }
    for (key, item) in entries {
        root.insert_formatted(&key, item);
    }
    doc
}

/// Takes the comment that heads `doc` from the decor of its first entry: what comes before the last empty line there.
/// Without entries, that is all there is.
fn take_header(doc: &mut DocumentMut) -> Option<String> {
    if doc.is_empty() {
        let mut all = doc.trailing().as_str()?.to_owned();
        doc.set_trailing("");
        if !all.is_empty() && !all.ends_with('\n') {
            all.push('\n');
        }
        return Some(all);
    }
    let root = doc.as_table_mut();
    let first_value = root
        .iter()
        .find(|(_, item)| item.is_value())
        .map(|(key, _)| key.to_owned());
    // The last empty line, also with CRLF: `at` is the `\n` that ends the line before it.
    let split = |prefix: &str| {
        [prefix.rfind("\n\n"), prefix.rfind("\n\r\n")]
            .into_iter()
            .flatten()
            .max()
            .map(|at| (prefix[..=at].to_owned(), prefix[at + 1..].to_owned()))
    };
    if let Some(name) = first_value {
        let mut key = root.key_mut(&name)?;
        let decor = key.leaf_decor_mut();
        let (header, rest) = split(decor.prefix()?.as_str()?)?;
        decor.set_prefix(rest);
        return Some(header);
    }
    let position = |item: &Item| match item {
        Item::Table(table) => table.position(),
        Item::ArrayOfTables(tables) => tables.iter().next()?.position(),
        _ => None,
    };
    let first_table = root
        .iter()
        .filter_map(|(key, item)| Some((position(item)?, key.to_owned())))
        .min()
        .map(|(_, key)| key)?;
    let table = match root.get_mut(&first_table)? {
        Item::Table(table) => table,
        Item::ArrayOfTables(tables) => tables.iter_mut().next()?,
        _ => return None,
    };
    let decor = table.decor_mut();
    let (header, rest) = split(decor.prefix()?.as_str()?)?;
    decor.set_prefix(rest);
    Some(header)
}

/// Removes from `table` the spellings of the entry `parts` below it, as [`SettingsDocument::remove_other_spellings`]
/// says; `written` while every name so far was a key of its own, as Noesis writes it.
fn remove_spellings(
    table: &mut dyn TableLike,
    parts: &[&str],
    trimmed: bool,
    written: bool,
) -> bool {
    let mut removed = false;
    for taken in 1..=parts.len() {
        let name = parts[..taken].join(".");
        let written = written && taken == 1;
        if taken < parts.len() {
            if let Some(inner) = table.get_mut(&name).and_then(Item::as_table_like_mut) {
                removed |= remove_spellings(inner, &parts[taken..], trimmed, written);
            }
            continue;
        }
        let spellings: Vec<String> = table
            .iter()
            .map(|(key, _)| key)
            .filter(|key| *key == name || (trimmed && key.trim() == name))
            .filter(|key| !(written && *key == name))
            .map(str::to_owned)
            .collect();
        for key in spellings {
            removed |= table.remove(&key).is_some();
        }
    }
    removed
}

/// Sets `key` of `table` to `item`; an existing key keeps its place and the comments around it.
pub(crate) fn set(table: &mut Table, key: &str, mut item: Item) {
    match table.get_mut(key) {
        Some(old) => {
            if let (Item::Value(old), Item::Value(new)) = (&*old, &mut item) {
                *new.decor_mut() = old.decor().clone();
            }
            *old = item;
        }
        None => {
            table.insert(key, item);
        }
    }
}

/// The tables of the array of tables `item` in either form: `[[…]]` or an inline array of inline tables.
pub(crate) fn tables(item: Option<&Item>) -> Vec<&dyn TableLike> {
    match item {
        Some(Item::ArrayOfTables(tables)) => tables.iter().map(|t| t as &dyn TableLike).collect(),
        Some(Item::Value(Value::Array(array))) => array
            .iter()
            .filter_map(Value::as_inline_table)
            .map(|t| t as &dyn TableLike)
            .collect(),
        _ => Vec::new(),
    }
}

/// The table `key` of `parent` as a header table; an inline table or dotted keys become one with all their values.
/// `None` if `key` holds something else.
fn as_table<'a>(parent: &'a mut Table, key: &str) -> Option<&'a mut Table> {
    let item = parent.get_mut(key)?;
    let converted = match item {
        Item::Table(table) => {
            let dotted = table.is_dotted();
            table.set_dotted(false);
            dotted
        }
        Item::Value(Value::InlineTable(_)) => {
            let inline = std::mem::take(item);
            *item = match inline.into_table() {
                Ok(table) => Item::Table(table),
                Err(other) => other,
            };
            true
        }
        _ => return None,
    };
    if converted
        && let Some(comment) = to_header_key(parent, key)
        && let Some(mut key) = parent.key_mut(key)
    {
        key.leaf_decor_mut().set_prefix(comment);
    }
    parent.get_mut(key)?.as_table_mut()
}

/// The array of tables `key` of `parent` as `[[…]]`; an inline array of inline tables becomes one. `None` if `key`
/// holds something else.
fn as_tables<'a>(parent: &'a mut Table, key: &str) -> Option<&'a mut ArrayOfTables> {
    let item = parent.get_mut(key)?;
    if let Item::Value(Value::Array(array)) = item
        && array.iter().all(Value::is_inline_table)
    {
        let inline = std::mem::take(item);
        *item = match inline.into_array_of_tables() {
            Ok(tables) => Item::ArrayOfTables(tables),
            // An empty array.
            Err(_) => Item::ArrayOfTables(ArrayOfTables::new()),
        };
        if let Some(comment) = to_header_key(parent, key) {
            // The key is written in the header of each table; the comment belongs before the first alone.
            if let Some(first) = parent
                .get_mut(key)
                .and_then(Item::as_array_of_tables_mut)
                .and_then(|tables| tables.iter_mut().next())
            {
                first.decor_mut().set_prefix(comment);
            } else if let Some(mut key) = parent.key_mut(key) {
                // An empty array: the table that joins it is the only one.
                key.leaf_decor_mut().set_prefix(comment);
            }
        }
    }
    parent.get_mut(key)?.as_array_of_tables_mut()
}

/// The key `key` of `parent`, written as `key = …` before, made fit for a header: the spaces around it go (they would
/// land inside the brackets). Returns the comment lines before it, which go before the header.
fn to_header_key(parent: &mut Table, key: &str) -> Option<String> {
    let mut key = parent.key_mut(key)?;
    let decor = key.leaf_decor_mut();
    let comment = decor
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .filter(|prefix| prefix.contains('\n'))
        .map(str::to_owned);
    decor.clear();
    comment
}

fn not_a(path: &Utf8Path, keys: &[&str], what: fn(String) -> Unfit) -> SettingsError {
    SettingsError::Syntax {
        path: path.to_owned(),
        why: what(keys.join(".")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_that_is_no_toml_is_refused_and_shows_no_anchor() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
            .unwrap_or_else(|_| panic!("UTF-8"));
        std::fs::write(&path, "[project]\nname = \"n\"\n").unwrap_or_else(|e| panic!("{e}"));
        let mut doc = SettingsDocument::open(&path).unwrap_or_else(|e| panic!("{e}"));
        assert!(doc.anchored);
        doc.doc.set_trailing("no toml\n");
        let planned = doc.planned();
        assert!(
            matches!(&planned, Err(SettingsError::Syntax { path: at, .. }) if *at == path),
            "{planned:?}"
        );
    }
}
