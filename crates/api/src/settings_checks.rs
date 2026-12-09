//! What the core checks in settings values beyond their kind, because only it knows the rules, their groups and the
//! grammar of name sources: every settings file is read with [`CHECKS`].

use settings::{At, Checks, Value};

/// The checks of every settings file.
pub(crate) const CHECKS: Checks = Checks(&[
    ("rendering.names", names),
    ("diagnostics.rules", rules),
    ("diagnostics.groups", groups),
]);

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
