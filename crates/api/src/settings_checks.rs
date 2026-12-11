//! What the core checks in settings values beyond their kind, because only it knows the rules, their groups and the
//! grammar of name sources: every settings file is read with [`CHECKS`].

use settings::{At, Checks, Value};

/// The checks of every settings file.
pub(crate) const CHECKS: Checks = Checks(&[
    ("rendering.names", names),
    ("diagnostics.rules", rules),
    ("diagnostics.groups", groups),
    ("cache.folder", absolute_folder),
]);

/// The folder that `cache.folder` set to `text` names: only an absolute one, as a relative one would depend on where
/// Noesis was started.
pub(crate) fn cache_folder(text: &str) -> Option<camino::Utf8PathBuf> {
    let folder = camino::Utf8Path::new(text.trim());
    folder.is_absolute().then(|| folder.to_owned())
}

/// A `cache.folder` that names no folder by [`cache_folder`]; an empty one leaves the user's.
fn absolute_folder(value: &Value) -> Vec<(At, String)> {
    match value {
        Value::Text(folder) if !folder.trim().is_empty() && cache_folder(folder).is_none() => vec![(
            At::Whole,
            "`cache.folder` must be an absolute path; until it is, the cache folder of the user counts."
                .to_owned(),
        )],
        _ => Vec::new(),
    }
}

/// Entries of `rendering.names` that name no source.
fn names(value: &Value) -> Vec<(At, String)> {
    let Value::List(entries) = value else {
        return Vec::new();
    };
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| crate::view::NameSource::parse(entry).is_none())
        .map(|(at, entry)| {
            (
                At::Index(at),
                format!(
                    "`{entry}` in `rendering.names` names no source: `fragment`, `prefixed`, `iri`, or a property \
                     with an optional `@` and a language tag, `project`, `system` or `*`."
                ),
            )
        })
        .collect()
}

/// Rules of `diagnostics.rules` that Noesis does not have.
fn rules(value: &Value) -> Vec<(At, String)> {
    let Value::Rules(rules) = value else {
        return Vec::new();
    };
    rules
        .keys()
        .filter(|rule| analysis::rule_info(rule).is_none())
        .map(|rule| {
            (
                At::Key(rule.clone()),
                format!("Noesis has no rule `{rule}`."),
            )
        })
        .collect()
}

/// Groups of `diagnostics.groups` that Noesis does not have.
fn groups(value: &Value) -> Vec<(At, String)> {
    let Value::Flags(groups) = value else {
        return Vec::new();
    };
    groups
        .keys()
        .filter(|group| !crate::diagnostic::settings::is_group(group))
        .map(|group| {
            (
                At::Key(group.clone()),
                format!("Noesis has no group of rules `{group}`."),
            )
        })
        .collect()
}
