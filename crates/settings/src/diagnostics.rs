//! The table `[diagnostics]` of the project settings: rules and groups on or off,
//! severities changed. Every rule is on unless the settings switch it off.
//!
//! ```toml
//! [diagnostics.rules]
//! "import.unused" = false        # off
//! "prefix.unused" = "Error"      # on, with another severity
//! [diagnostics.groups]
//! modeling = false
//! ```
//!
//! `exclude` (in `[diagnostics]`) names folders whose files are not checked; without it, every folder is checked.

use std::collections::BTreeMap;

use camino::Utf8Path;
use toml_edit::{Item, Value, value};

use crate::document::{SettingsDocument, set};
use crate::project::{PROJECT_SETTINGS, SettingsError, read};

/// What the settings say about one rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleSetting {
    /// On or off.
    Enabled(bool),
    /// On, with this severity (`Error`, `Warning`, `WeakWarning`, `Info`).
    Severity(String),
}

/// The table `[diagnostics]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticSettings {
    /// By rule id.
    pub rules: BTreeMap<String, RuleSetting>,
    /// By group key: on or off.
    pub groups: BTreeMap<String, bool>,
    /// `exclude = ["imports", "vendor/obo"]`: files not checked, by folder relative to the project (a name without
    /// `/` matches a folder of that name anywhere); `None` if the settings do not say.
    pub exclude: Option<Vec<String>>,
}

/// The folders whose files are not checked when the settings name none: none.
pub const DEFAULT_EXCLUDE: &[&str] = &[];

impl DiagnosticSettings {
    /// Whether the file at `relative` (to the project folder, with `/`) is excluded from the checks.
    pub fn excludes(&self, relative: &str) -> bool {
        let default: Vec<String> = DEFAULT_EXCLUDE.iter().map(|s| (*s).to_owned()).collect();
        let folders = self.exclude.as_ref().unwrap_or(&default);
        let parents: Vec<&str> = relative.split('/').collect();
        let parents = &parents[..parents.len().saturating_sub(1)];
        folders.iter().any(|folder| {
            if folder.contains('/') {
                relative.starts_with(&format!("{folder}/"))
            } else {
                parents.iter().any(|p| p == folder)
            }
        })
    }
}

/// The table `[diagnostics]` of the project in the folder `root`; empty without file or table.
pub fn project_diagnostics(root: &Utf8Path) -> Result<DiagnosticSettings, SettingsError> {
    let Some(doc) = read(&root.join(PROJECT_SETTINGS))? else {
        return Ok(DiagnosticSettings::default());
    };
    let mut out = DiagnosticSettings::default();
    let Some(table) = doc.get("diagnostics") else {
        return Ok(out);
    };
    if let Some(rules) = table.get("rules").and_then(Item::as_table_like) {
        for (key, item) in rules.iter() {
            let setting = if let Some(on) = item.as_bool() {
                RuleSetting::Enabled(on)
            } else if let Some(severity) = item.as_str() {
                RuleSetting::Severity(severity.trim().to_owned())
            } else {
                continue;
            };
            out.rules.insert(key.trim().to_owned(), setting);
        }
    }
    if let Some(exclude) = table.get("exclude").and_then(Item::as_array) {
        out.exclude = Some(
            exclude
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().trim_matches('/').to_owned()))
                .filter(|s| !s.is_empty())
                .collect(),
        );
    }
    if let Some(groups) = table.get("groups").and_then(Item::as_table_like) {
        for (key, item) in groups.iter() {
            if let Some(on) = item.as_bool() {
                out.groups.insert(key.trim().to_owned(), on);
            }
        }
    }
    Ok(out)
}

/// The settings file of the project in `root` with `key` set in the table `keys`, or removed for `None` (a table left
/// empty goes); plans the change, writes nothing. Removing what is not there gives the file as it is.
fn changed(
    root: &Utf8Path,
    keys: &[&str],
    key: &str,
    item: Option<Value>,
) -> Result<Vec<u8>, SettingsError> {
    let mut doc = SettingsDocument::open(&root.join(PROJECT_SETTINGS))?;
    match item {
        Some(item) => {
            set(doc.table_mut(keys)?, key, value(item));
        }
        None => {
            let removed = doc
                .existing_table_mut(keys)?
                .and_then(|table| table.remove(key));
            if removed.is_none() {
                return Ok(doc.unchanged());
            }
            doc.prune(keys);
        }
    }
    Ok(doc.bytes())
}

/// The settings file of the project in `root` with what it says about rule `rule`; `None` removes it (the default:
/// on). Plans the change, writes nothing.
pub fn with_project_rule(
    root: &Utf8Path,
    rule: &str,
    setting: Option<&RuleSetting>,
) -> Result<Vec<u8>, SettingsError> {
    let item = setting.map(|setting| -> Value {
        match setting {
            RuleSetting::Enabled(on) => (*on).into(),
            RuleSetting::Severity(severity) => severity.as_str().into(),
        }
    });
    changed(root, &["diagnostics", "rules"], rule, item)
}

/// The settings file of the project in `root` with group `group` on or off; `None` removes the setting (the default:
/// on). Plans the change, writes nothing.
pub fn with_project_group(
    root: &Utf8Path,
    group: &str,
    on: Option<bool>,
) -> Result<Vec<u8>, SettingsError> {
    changed(root, &["diagnostics", "groups"], group, on.map(Value::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use camino::Utf8PathBuf;

    /// Writes what `plan` gives for the project in `root`, as the core does: nothing if it is the file as it is.
    fn write(root: &Utf8Path, plan: Result<Vec<u8>, SettingsError>) -> Result<(), SettingsError> {
        let bytes = plan?;
        let path = root.join(PROJECT_SETTINGS);
        if std::fs::read(&path).unwrap_or_default() != bytes {
            std::fs::create_dir_all(path.parent().unwrap_or(root))
                .unwrap_or_else(|e| panic!("{e}"));
            std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("{e}"));
        }
        Ok(())
    }

    fn set_project_rule(
        root: &Utf8Path,
        rule: &str,
        setting: Option<&RuleSetting>,
    ) -> Result<(), SettingsError> {
        write(root, with_project_rule(root, rule, setting))
    }

    fn set_project_group(
        root: &Utf8Path,
        group: &str,
        on: Option<bool>,
    ) -> Result<(), SettingsError> {
        write(root, with_project_group(root, group, on))
    }

    #[test]
    fn diagnostics_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        assert_eq!(
            project_diagnostics(&root).unwrap_or_else(|e| panic!("{e}")),
            DiagnosticSettings::default()
        );
        set_project_rule(&root, "import.unused", Some(&RuleSetting::Enabled(false)))
            .unwrap_or_else(|e| panic!("{e}"));
        set_project_rule(
            &root,
            "prefix.unused",
            Some(&RuleSetting::Severity("Error".into())),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        set_project_group(&root, "modeling", Some(false)).unwrap_or_else(|e| panic!("{e}"));
        let read = project_diagnostics(&root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            read.rules.get("import.unused"),
            Some(&RuleSetting::Enabled(false))
        );
        assert_eq!(
            read.rules.get("prefix.unused"),
            Some(&RuleSetting::Severity("Error".into()))
        );
        assert_eq!(read.groups.get("modeling"), Some(&false));
        set_project_rule(&root, "import.unused", None).unwrap_or_else(|e| panic!("{e}"));
        set_project_rule(&root, "prefix.unused", None).unwrap_or_else(|e| panic!("{e}"));
        set_project_group(&root, "modeling", None).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            project_diagnostics(&root).unwrap_or_else(|e| panic!("{e}")),
            DiagnosticSettings::default()
        );
    }

    #[test]
    fn excluded_folders() {
        let default = DiagnosticSettings::default();
        assert!(!default.excludes("imports/bfo.owl"));
        assert!(!default.excludes("ontologies/mfg.ttl"));
        let named = DiagnosticSettings {
            exclude: Some(vec!["imports".into()]),
            ..DiagnosticSettings::default()
        };
        assert!(named.excludes("src/ontology/imports/ro_import.owl"));
        assert!(!named.excludes("imports.ttl"));
        let custom = DiagnosticSettings {
            exclude: Some(vec!["vendor/obo".into()]),
            ..DiagnosticSettings::default()
        };
        assert!(custom.excludes("vendor/obo/x.owl"));
        assert!(!custom.excludes("imports/bfo.owl"));
    }
}
