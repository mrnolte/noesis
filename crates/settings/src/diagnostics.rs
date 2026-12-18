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
//! The values are read with the other options ([`crate::Settings::diagnostics`]); this module plans changes.

use std::collections::BTreeMap;

use camino::Utf8Path;
use toml_edit::{Value, value};

use crate::document::{Planned, SettingsDocument, set};
use crate::project::{PROJECT_SETTINGS, SettingsError};

/// What the settings say about one rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleSetting {
    /// On or off.
    Enabled(bool),
    /// On, with this severity (`Error`, `Warning`, `WeakWarning`, `Info`).
    Severity(String),
}

/// What the settings say about the diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticSettings {
    /// By rule id.
    pub rules: BTreeMap<String, RuleSetting>,
    /// By group key: on or off.
    pub groups: BTreeMap<String, bool>,
    /// Folders whose files are not checked, relative to the project (a name without `/` matches a folder of that
    /// name anywhere).
    pub exclude: Vec<String>,
}

/// The severities a rule can be given, as the settings write them.
pub const SEVERITIES: &[&str] = &["Error", "Warning", "WeakWarning", "Info"];

impl DiagnosticSettings {
    /// Whether the file at `relative` (to the project folder, with `/`) is excluded from the checks.
    pub fn excludes(&self, relative: &str) -> bool {
        matches_any(&self.exclude, relative)
    }
}

/// Whether the file at `relative` (to the project folder, with `/`) lies in one of `patterns`: a pattern with `/` is
/// a file or folder relative to the project folder, one without a file or folder of that name anywhere.
pub(crate) fn matches_any(patterns: &[String], relative: &str) -> bool {
    let parts: Vec<&str> = relative.split('/').collect();
    patterns.iter().any(|pattern| {
        let pattern = pattern.trim().trim_matches('/');
        if pattern.is_empty() {
            false
        } else if pattern.contains('/') {
            relative == pattern || relative.starts_with(&format!("{pattern}/"))
        } else {
            parts.contains(&pattern)
        }
    })
}

/// The settings file of the project in `root` with `key` set in the table `keys`, or removed for `None` (a table left
/// empty goes); plans the change, writes nothing. Removing what is not there gives the file as it is.
fn changed(
    root: &Utf8Path,
    keys: &[&str],
    key: &str,
    item: Option<Value>,
) -> Result<Planned, SettingsError> {
    let mut doc = SettingsDocument::open(&root.join(PROJECT_SETTINGS))?;
    let parts: Vec<&str> = keys.iter().copied().chain([key]).collect();
    // The names of rules and groups are read without spaces around.
    let other = doc.remove_other_spellings(&parts, true);
    match item {
        Some(item) => {
            set(doc.table_mut(keys)?, key, value(item));
        }
        None => {
            let removed = doc
                .existing_table_mut(keys)?
                .and_then(|table| table.remove(key));
            if removed.is_none() && !other {
                return Ok(doc.unchanged());
            }
            doc.prune(keys);
        }
    }
    Ok(doc.planned())
}

/// The settings file of the project in `root` with what it says about rule `rule`; `None` removes it (the default:
/// on). Plans the change, writes nothing.
pub fn with_project_rule(
    root: &Utf8Path,
    rule: &str,
    setting: Option<&RuleSetting>,
) -> Result<Planned, SettingsError> {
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
) -> Result<Planned, SettingsError> {
    changed(root, &["diagnostics", "groups"], group, on.map(Value::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use camino::Utf8PathBuf;

    /// Writes what `plan` gives for the project in `root`, as the core does: nothing if it is the file as it is.
    fn write(root: &Utf8Path, plan: Result<Planned, SettingsError>) -> Result<(), SettingsError> {
        let bytes = plan?.after;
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
        let read =
            || crate::Settings::read(None, Some(&root), crate::Checks::default()).diagnostics();
        assert_eq!(read(), DiagnosticSettings::default());
        set_project_rule(&root, "import.unused", Some(&RuleSetting::Enabled(false)))
            .unwrap_or_else(|e| panic!("{e}"));
        set_project_rule(
            &root,
            "prefix.unused",
            Some(&RuleSetting::Severity("Error".into())),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        set_project_group(&root, "modeling", Some(false)).unwrap_or_else(|e| panic!("{e}"));
        let now = read();
        assert_eq!(
            now.rules.get("import.unused"),
            Some(&RuleSetting::Enabled(false))
        );
        assert_eq!(
            now.rules.get("prefix.unused"),
            Some(&RuleSetting::Severity("Error".into()))
        );
        assert_eq!(now.groups.get("modeling"), Some(&false));
        set_project_rule(&root, "import.unused", None).unwrap_or_else(|e| panic!("{e}"));
        set_project_rule(&root, "prefix.unused", None).unwrap_or_else(|e| panic!("{e}"));
        set_project_group(&root, "modeling", None).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(read(), DiagnosticSettings::default());
    }

    #[test]
    fn excluded_folders() {
        let default = DiagnosticSettings::default();
        assert!(!default.excludes("imports/bfo.owl"));
        assert!(!default.excludes("ontologies/mfg.ttl"));
        let named = DiagnosticSettings {
            exclude: vec!["imports".into()],
            ..DiagnosticSettings::default()
        };
        assert!(named.excludes("src/ontology/imports/ro_import.owl"));
        assert!(!named.excludes("imports.ttl"));
        let custom = DiagnosticSettings {
            exclude: vec!["vendor/obo".into()],
            ..DiagnosticSettings::default()
        };
        assert!(custom.excludes("vendor/obo/x.owl"));
        assert!(!custom.excludes("imports/bfo.owl"));
        assert!(!custom.excludes("vendor/obo2/x.owl"));
        let file = DiagnosticSettings {
            exclude: vec!["core.ttl".into(), "/a/b.ttl/".into()],
            ..DiagnosticSettings::default()
        };
        assert!(
            file.excludes("core.ttl") && file.excludes("x/core.ttl") && file.excludes("a/b.ttl")
        );
        assert!(!file.excludes("a/b.ttl.bak"));
    }
}
