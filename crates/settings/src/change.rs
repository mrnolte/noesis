//! Changing one option in a settings file: [`plan`] gives the new bytes for an undoable step, [`write_planned`]
//! writes them over the bytes they were planned on.

use camino::{Utf8Path, Utf8PathBuf};
use toml_edit::{Array, ArrayOfTables, Item, Table, value};

use crate::SettingsError;
use crate::document::{Planned, SettingsDocument, set};
use crate::schema::Setting;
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
    plan_value(path, setting.key(), value.map(SettingValue::to_value))
}

/// As [`plan`], for the option `key` in the shared form; `value` must be of the option's kind.
pub fn plan_value(
    path: &Utf8Path,
    key: &str,
    value: Option<Value>,
) -> Result<Planned, SettingsError> {
    let mut doc = SettingsDocument::open(path)?;
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, tables)) = parts.split_last() else {
        return Ok(doc.unchanged());
    };
    let other = doc.remove_other_spellings(&parts, false);
    match value.and_then(item) {
        Some(item) => set(doc.table_mut(tables)?, last, item),
        None => {
            let removed = doc
                .existing_table_mut(tables)?
                .and_then(|table| table.remove(last));
            if removed.is_none() && !other {
                return Ok(doc.unchanged());
            }
            doc.prune(tables);
        }
    }
    Ok(doc.planned())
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

/// How `value` is written; `None` for a value that is written as no entry (an empty text).
fn item(written: Value) -> Option<Item> {
    Some(match written {
        Value::Bool(on) => value(on),
        Value::Int(n) => value(n),
        Value::Text(text) if text.trim().is_empty() => return None,
        Value::Text(text) => toml_edit::value(text),
        Value::List(list) => toml_edit::value(list.iter().map(String::as_str).collect::<Array>()),
        Value::Map(map) => {
            let mut table = Table::new();
            for (key, text) in map {
                table.insert(&key, toml_edit::value(text));
            }
            Item::Table(table)
        }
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
