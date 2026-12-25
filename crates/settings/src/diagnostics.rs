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

use std::collections::{BTreeMap, BTreeSet};

use camino::Utf8Path;

use crate::change::{Change, plan_values};
use crate::document::Planned;
use crate::key::FileKey;
use crate::options::{DIAGNOSTICS_EXCLUDE, DIAGNOSTICS_RULES, PROJECT_EXCLUDE, PROJECT_LOCKED};
use crate::project::{PROJECT_SETTINGS, SettingsError};
use crate::value::Value;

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
        let pattern = as_pattern(pattern);
        if pattern.is_empty() {
            false
        } else if pattern.contains('/') {
            relative == pattern || relative.starts_with(&format!("{pattern}/"))
        } else {
            parts.contains(&pattern)
        }
    })
}

/// Whether the entries of the list `option` name files of the project.
pub fn names_files(option: &str) -> bool {
    [
        PROJECT_EXCLUDE.key(),
        PROJECT_LOCKED.key(),
        DIAGNOSTICS_EXCLUDE.key(),
    ]
    .contains(&option)
}

/// For each of `entries` of the list `option` ([`names_files`]) whether it names one of `files` of the project in
/// `root`, read as the option reads it: excluded files by their path, the others also by folder or name.
pub fn entries_with_file(
    option: &str,
    root: &Utf8Path,
    entries: &[String],
    files: &BTreeSet<FileKey>,
) -> Vec<bool> {
    if option == PROJECT_EXCLUDE.key() {
        let there = |entry: &String| files.contains(&FileKey::of_entry(root, entry));
        return entries.iter().map(there).collect();
    }
    // What a pattern may be: a file or folder by its path, or by its name.
    let mut named = BTreeSet::new();
    for file in files.iter().filter(|file| file.is_inside()) {
        let path = file.as_str();
        named.extend(path.split('/'));
        named.extend(path.match_indices('/').map(|(at, _)| &path[..at]));
        named.insert(path);
    }
    let there = |entry: &String| named.contains(as_pattern(entry));
    entries.iter().map(there).collect()
}

/// `pattern` without the space and slashes around it.
fn as_pattern(pattern: &str) -> &str {
    pattern.trim().trim_matches('/')
}

/// The settings file of the project in `root` with what it says about rule `rule`; `None` removes it (the default:
/// on). Plans the change, writes nothing.
pub fn with_project_rule(
    root: &Utf8Path,
    rule: &str,
    setting: Option<&RuleSetting>,
) -> Result<Planned, SettingsError> {
    let value = setting.map(|setting| match setting {
        RuleSetting::Enabled(on) => Value::Bool(*on),
        RuleSetting::Severity(severity) => Value::Text(severity.clone()),
    });
    let change = Change::entry(DIAGNOSTICS_RULES.key(), rule, value);
    plan_values(&root.join(PROJECT_SETTINGS), Some(root), &[change])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::DIAGNOSTICS_GROUPS;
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

    #[test]
    fn entries_name_files_as_the_patterns_match_them() {
        let files = ["a.ttl", "sub/a.ttl", "sub/deep/c.ttl", "/far/away/x.ttl"];
        let keys: BTreeSet<FileKey> = files
            .iter()
            .map(|file| FileKey::of(Utf8Path::new("/p"), Utf8Path::new(file)))
            .collect();
        let entries = [
            "a.ttl",
            "sub",
            "sub/",
            " sub/deep ",
            "deep",
            "deep/c.ttl",
            "sub/a",
            "sub/a.ttl",
            "su",
            "",
            "/",
            "x.ttl",
            "far",
            "sub/deep/c.ttl",
            "c.ttl/",
            "b.ttl",
        ]
        .map(str::to_owned);
        let found = entries_with_file(PROJECT_LOCKED.key(), Utf8Path::new("/p"), &entries, &keys);
        for (entry, found) in entries.iter().zip(found) {
            let pattern = std::slice::from_ref(entry);
            let mut inside = keys.iter().filter(|key| key.is_inside());
            let expected = inside.any(|key| matches_any(pattern, key.as_str()));
            assert_eq!(found, expected, "{entry}");
        }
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
        let change = Change::entry(DIAGNOSTICS_GROUPS.key(), group, on.map(Value::Bool));
        write(
            root,
            plan_values(&root.join(PROJECT_SETTINGS), Some(root), &[change]),
        )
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
