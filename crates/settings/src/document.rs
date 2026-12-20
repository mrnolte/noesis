//! The one way to change a settings file: find or create a table and change only what is asked.
//!
//! TOML has several forms for the same table: a header (`[project]`), an inline table (`project = { … }`) and dotted
//! keys (`project.name = …`); an array of tables is either `[[suppress]]` or an inline array of inline tables. The
//! readers accept every form. A table on the way of a change takes the form Noesis writes (header, `[[…]]`) with all
//! its values; another type where a table belongs is an error, never replaced.

use camino::{Utf8Path, Utf8PathBuf};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Key, Table, TableLike, Value};

use crate::project::{SettingsError, read_text};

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
        Ok(SettingsDocument {
            path: path.to_owned(),
            doc,
            original,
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

    /// The change as planned so far, on the file as read.
    pub(crate) fn planned(&self) -> Planned {
        Planned {
            before: self.original.clone().map(String::into_bytes),
            after: self.bytes(),
        }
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
            table = as_table(table, key).ok_or_else(|| not_a(&path, &keys[..=depth], "a table"))?;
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
            table = as_table(table, key).ok_or_else(|| not_a(&path, &keys[..=depth], "a table"))?;
        }
        Ok(Some(table))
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
        as_tables(table, key)
            .ok_or_else(|| not_a(&path, &[parent, &[key]].concat(), "an array of tables"))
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
            .ok_or_else(|| not_a(&path, &[parent, &[key]].concat(), "an array of tables"))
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
    /// `version` gets one, first.
    fn bytes(&self) -> Vec<u8> {
        let bytes = self.text_of(&self.doc);
        let unchanged = match &self.original {
            Some(original) => original.as_bytes() == bytes.as_slice(),
            None => bytes.is_empty(),
        };
        if unchanged || self.doc.contains_key("version") {
            return bytes;
        }
        self.text_of(&versioned(&self.doc))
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
fn take_header(doc: &mut DocumentMut) -> Option<String> {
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
    let first_table = root
        .iter()
        .filter_map(|(key, item)| item.as_table().map(|t| (key.to_owned(), t.position())))
        .filter_map(|(key, position)| position.map(|p| (p, key)))
        .min()
        .map(|(_, key)| key)?;
    let table = root.get_mut(&first_table)?.as_table_mut()?;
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
    if converted {
        to_header_key(parent, key);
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
        to_header_key(parent, key);
    }
    parent.get_mut(key)?.as_array_of_tables_mut()
}

/// The key `key` of `parent`, written as `key = …` before, made fit for a header: a comment line before it stays
/// before the header, the spaces around it go (they would land inside the brackets).
fn to_header_key(parent: &mut Table, key: &str) {
    let Some(mut key) = parent.key_mut(key) else {
        return;
    };
    let decor = key.leaf_decor_mut();
    let comment = decor
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .filter(|prefix| prefix.contains('\n'))
        .map(str::to_owned);
    decor.clear();
    if let Some(comment) = comment {
        decor.set_prefix(comment);
    }
}

fn not_a(path: &Utf8Path, keys: &[&str], what: &str) -> SettingsError {
    SettingsError::Syntax {
        path: path.to_owned(),
        message: format!("{} must be {what}", keys.join(".")),
    }
}
