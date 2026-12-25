//! Changing options in a settings file: [`plan`] and [`plan_values`] give the new bytes for an undoable step, [`write_planned`]
//! writes them over the bytes they were planned on.

use camino::{Utf8Path, Utf8PathBuf};
use toml_edit::{Array, ArrayOfTables, Item, Table, value};

use crate::SettingsError;
use crate::document::{Planned, SettingsDocument, set};
use crate::entries::set_list;
use crate::key::FileKey;
use crate::language::{set_target, target_of};
use crate::schema::{Kind, Setting};
use crate::value::{SettingValue, Value};

/// The name of the user settings file in its folder.
pub const USER_SETTINGS: &str = "settings.toml";

/// The user settings file: `noesis/settings.toml` in the user's configuration folder (`%APPDATA%` on Windows,
/// `~/Library/Application Support` on macOS, `$XDG_CONFIG_HOME` or `~/.config` elsewhere). Only the app asks for it
/// and hands it on, so that nothing else reads the user's settings by itself.
pub fn user_settings_file() -> Option<Utf8PathBuf> {
    let base = Utf8PathBuf::from_path_buf(dirs::config_dir()?).ok()?;
    Some(base.join("noesis").join(USER_SETTINGS))
}

/// The settings file `path` with `setting` set to `value`, or removed for `None` (a table left empty goes; the layers
/// before decide again). Comments and other entries stay. Plans the change, writes nothing; removing what is not there
/// gives the file as it is.
pub fn plan<T: SettingValue>(
    path: &Utf8Path,
    setting: &Setting<T>,
    value: Option<&T>,
) -> Result<Planned, SettingsError> {
    plan_values(
        path,
        None,
        &[Change::of(setting.key(), value.map(SettingValue::to_value))],
    )
}

/// A change of an option in a settings file, or of one entry of an option that is a table or the language targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The option.
    pub key: &'static str,
    /// The name of the entry, for targets the file; `None` for the option as a whole.
    pub entry: Option<String>,
    /// The value in the shared form, for an entry a [`Value::Bool`], a [`Value::Text`] or
    /// [`Value::TargetSides`]; `None` removes it.
    pub value: Option<Value>,
}

impl Change {
    /// A change of the option `key` as a whole.
    pub fn of(key: &'static str, value: Option<Value>) -> Change {
        Change {
            key,
            entry: None,
            value,
        }
    }

    /// A change of the entry `name` of the option `key`.
    pub fn entry(key: &'static str, name: &str, value: Option<Value>) -> Change {
        Change {
            entry: Some(name.to_owned()),
            ..Change::of(key, value)
        }
    }
}

/// As [`plan`], for several options and entries at once. Of two changes of the same the later counts; an option
/// changes as a whole before its entries do. `root`, the project folder, makes the names of files in the file.
pub fn plan_values(
    path: &Utf8Path,
    root: Option<&Utf8Path>,
    changes: &[Change],
) -> Result<Planned, SettingsError> {
    let mut doc = SettingsDocument::open(path)?;
    let mut changed = false;
    for Change { key, value, .. } in changes.iter().filter(|change| change.entry.is_none()) {
        changed |= change(&mut doc, key, value.clone())?;
    }
    for Change { key, entry, value } in changes {
        if let Some(name) = entry {
            changed |= match crate::options::spec(key).map(|spec| spec.kind) {
                Some(Kind::Targets) => {
                    let root = root.unwrap_or(Utf8Path::new(""));
                    change_target(&mut doc, root, name, value.as_ref())?
                }
                _ => change_entry(&mut doc, key, name, value.clone())?,
            };
        }
    }
    if changed {
        doc.planned()
    } else {
        Ok(doc.unchanged())
    }
}

/// Sets the targets of the file `name` in the project folder `root` as `value` says, on what `doc` has of them; without
/// one its entry goes. `false` if that changes nothing.
fn change_target(
    doc: &mut SettingsDocument,
    root: &Utf8Path,
    name: &str,
    value: Option<&Value>,
) -> Result<bool, SettingsError> {
    let mut target = target_of(doc, root, &FileKey::of_entry(root, name))?;
    match value {
        Some(Value::TargetSides(sides)) => {
            if sides.ontology.is_none() && sides.closure.is_none() {
                return Ok(false);
            }
            for (side, new) in [
                (&mut target.ontology, &sides.ontology),
                (&mut target.closure, &sides.closure),
            ] {
                if let Some(new) = new {
                    side.clone_from(new);
                }
            }
        }
        _ => {
            target.ontology.clear();
            target.closure.clear();
        }
    }
    set_target(doc, root, &target)
}

/// Sets the option `key` in `doc` to `value` or removes it; `false` if there was nothing to remove.
fn change(
    doc: &mut SettingsDocument,
    key: &str,
    value: Option<Value>,
) -> Result<bool, SettingsError> {
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, tables)) = parts.split_last() else {
        return Ok(false);
    };
    let other = doc.remove_other_spellings(&parts, false);
    match value {
        Some(Value::List(list)) => {
            let table = doc.table_mut(tables)?;
            if !table.get(last).is_some_and(Item::is_array) {
                set(table, last, toml_edit::value(Array::new()));
            }
            if let Some(array) = table.get_mut(last).and_then(Item::as_array_mut) {
                set_list(array, &list);
            }
        }
        Some(Value::Map(map)) => {
            let table = doc.table_mut(tables)?;
            if table.get(last).is_some_and(|item| !item.is_table_like()) {
                table.remove(last);
            }
            doc.set_table(&parts, &map)?;
            // A table without entries says nothing: those of the layers before count beside its own.
            if map.is_empty() {
                doc.prune(&parts);
            }
        }
        value => match value.and_then(item) {
            Some(item) => set(doc.table_mut(tables)?, last, item),
            None => {
                let removed = doc
                    .existing_table_mut(tables)?
                    .and_then(|table| table.remove(last));
                if removed.is_none() && !other {
                    return Ok(false);
                }
                doc.prune(tables);
            }
        },
    }
    Ok(true)
}

/// Sets the entry `name` of the table that is the option `key` in `doc` to `value` or removes it, with a table left
/// empty; `false` if there was nothing to remove.
fn change_entry(
    doc: &mut SettingsDocument,
    key: &str,
    name: &str,
    value: Option<Value>,
) -> Result<bool, SettingsError> {
    let table: Vec<&str> = key.split('.').collect();
    let parts: Vec<&str> = table.iter().copied().chain([name]).collect();
    // The names of entries are read without spaces around.
    let other = doc.remove_other_spellings(&parts, true);
    if let Some(item) = value.and_then(item) {
        set(doc.table_mut(&table)?, name, item);
        return Ok(true);
    }
    let removed = doc
        .existing_table_mut(&table)?
        .and_then(|table| table.remove(name));
    if removed.is_none() && !other {
        return Ok(false);
    }
    doc.prune(&table);
    Ok(true)
}

/// Writes the plan `planned` of the file `path` atomically under `policy`, only over the bytes it was planned on:
/// `Ok(false)` if someone changed the file since, which then stays as they left it. A plan that changes nothing
/// writes nothing.
pub fn write_planned(
    path: &Utf8Path,
    planned: &Planned,
    policy: &atomic_file::Policy,
) -> Result<bool, SettingsError> {
    // A file that is not there holds nothing: planning nothing for it writes no file.
    if planned.changes_nothing() {
        return Ok(true);
    }
    let unchanged = |now: Option<&[u8]>| {
        if now == planned.before.as_deref() {
            Ok(())
        } else {
            Err(())
        }
    };
    match atomic_file::write_checked(path, &planned.after, policy, unchanged) {
        Ok(_) => Ok(true),
        Err(atomic_file::Error::Refused(())) => Ok(false),
        Err(atomic_file::Error::Io(source)) => Err(SettingsError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

/// How `value` is written; `None` for an empty text, which is written as no entry. A list, the entries of a
/// table and the targets of a file change in place instead.
fn item(written: Value) -> Option<Item> {
    Some(match written {
        Value::Bool(on) => value(on),
        Value::Int(n) => value(n),
        Value::Text(text) if text.trim().is_empty() => return None,
        Value::Text(text) => toml_edit::value(text),
        Value::List(_) | Value::Map(_) | Value::TargetSides(_) => return None,
        Value::Rules(rules) => {
            let mut table = Table::new();
            for (rule, setting) in rules {
                let item = match setting {
                    crate::RuleSetting::Enabled(on) => value(on),
                    crate::RuleSetting::Severity(severity) => value(severity),
                };
                table.insert(&rule, item);
            }
            Item::Table(table)
        }
        Value::Flags(flags) => {
            let mut table = Table::new();
            for (name, on) in flags {
                table.insert(&name, value(on));
            }
            Item::Table(table)
        }
        Value::Targets(targets) => {
            let mut list = ArrayOfTables::new();
            for target in targets {
                let mut table = Table::new();
                table.insert("file", value(target.file));
                for (key, texts) in [("ontology", target.ontology), ("closure", target.closure)] {
                    if !texts.is_empty() {
                        table.insert(
                            key,
                            value(texts.iter().map(String::as_str).collect::<Array>()),
                        );
                    }
                }
                list.push(table);
            }
            Item::ArrayOfTables(list)
        }
    })
}
