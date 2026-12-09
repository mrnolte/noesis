//! Rule switches and severities from the project settings. The findings
//! do not depend on the settings: switching a rule only filters, nothing is computed again.

use analysis::{Group, RULES, RuleInfo};
use serde::Serialize;
use settings::{DiagnosticSettings, RuleSetting};
use specta::Type;

use crate::diagnostic::Severity;

/// The effective severity of `rule` under `settings`; `None` if it is off. Rules the catalog does not know are on
/// with `default`.
pub(crate) fn effective(
    settings: &DiagnosticSettings,
    rule: &str,
    default: Severity,
) -> Option<Severity> {
    let info = analysis::rule_info(rule);
    if let Some(info) = info
        && settings.groups.get(info.group.key()) == Some(&false)
    {
        return None;
    }
    match settings.rules.get(rule) {
        Some(RuleSetting::Enabled(false)) => None,
        Some(RuleSetting::Severity(name)) => Some(
            analysis::Severity::from_name(name)
                .map(Severity::from)
                .unwrap_or(default),
        ),
        Some(RuleSetting::Enabled(true)) | None => {
            Some(info.map_or(default, |i| i.severity.into()))
        }
    }
}

/// The problems of the settings files in `settings`, as problems of their files.
pub(crate) fn problems(settings: &settings::Settings) -> Vec<crate::diagnostic::Diagnostic> {
    use crate::diagnostic::{Diagnostic, Location, RichText, rules};
    settings
        .problems()
        .map(|problem| {
            let (rule, detail) = match problem.kind {
                settings::ProblemKind::Invalid => (
                    rules::SETTINGS_INVALID,
                    "The value does not count: the one of the layer before, or the default, does.",
                ),
                settings::ProblemKind::Unknown => (
                    rules::SETTINGS_UNKNOWN,
                    "Noesis leaves it as it is and does not use it.",
                ),
            };
            let severity =
                analysis::rule_info(rule).map_or(Severity::Warning, |r| r.severity.into());
            let location = Location {
                file: std::sync::Arc::from(problem.file.as_path()),
                line: problem.line,
                column: problem.column,
                range: problem.range.clone(),
                doc: None,
                axiom: None,
                anchor: None,
                view: None,
            };
            Diagnostic::new(
                rule,
                severity,
                location,
                RichText::new().text(problem.message.clone()),
                RichText::new().text(detail),
            )
        })
        .collect()
}

/// A rule as the settings page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RuleDto {
    /// The id, e.g. `import.unused`.
    pub id: String,
    /// The group key, e.g. `imports`.
    pub group: String,
    /// The title of the group.
    pub group_title: String,
    /// Whether the group is on.
    pub group_enabled: bool,
    /// A short title.
    pub title: String,
    /// What the rule finds.
    pub description: String,
    /// The pitfall of the OOPS! catalog, e.g. `P06`.
    pub pitfall: Option<String>,
    /// The severity without settings.
    pub default_severity: Severity,
    /// Whether the rule is on (its group aside).
    pub enabled: bool,
    /// The severity it has when on.
    pub severity: Severity,
}

/// Every rule with what `settings` say, in the order of the settings page.
pub fn rules(settings: &DiagnosticSettings) -> Vec<RuleDto> {
    RULES.iter().map(|rule| dto(rule, settings)).collect()
}

fn dto(rule: &RuleInfo, settings: &DiagnosticSettings) -> RuleDto {
    let default: Severity = rule.severity.into();
    let (enabled, severity) = match settings.rules.get(rule.id) {
        Some(RuleSetting::Enabled(on)) => (*on, default),
        Some(RuleSetting::Severity(name)) => (
            true,
            analysis::Severity::from_name(name)
                .map(Severity::from)
                .unwrap_or(default),
        ),
        None => (true, default),
    };
    RuleDto {
        id: rule.id.to_owned(),
        group: rule.group.key().to_owned(),
        group_title: rule.group.title().to_owned(),
        group_enabled: settings.groups.get(rule.group.key()) != Some(&false),
        title: rule.title.to_owned(),
        description: rule.description.to_owned(),
        pitfall: rule.pitfall.map(str::to_owned),
        default_severity: default,
        enabled,
        severity,
    }
}

/// Whether `key` names a group.
pub(crate) fn is_group(key: &str) -> bool {
    Group::ALL.iter().any(|g| g.key() == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_can_be_disabled_and_changed() {
        let mut settings = DiagnosticSettings::default();
        assert_eq!(
            effective(&settings, "import.unused", Severity::Info),
            Some(Severity::Warning)
        );
        settings
            .rules
            .insert("import.unused".into(), RuleSetting::Enabled(false));
        assert_eq!(effective(&settings, "import.unused", Severity::Info), None);
        settings.rules.insert(
            "prefix.unused".into(),
            RuleSetting::Severity("Error".into()),
        );
        assert_eq!(
            effective(&settings, "prefix.unused", Severity::Info),
            Some(Severity::Error)
        );
        settings.groups.insert("modeling".into(), false);
        assert_eq!(
            effective(&settings, "modeling.class-cycle", Severity::Info),
            None
        );
        assert!(
            rules(&settings)
                .iter()
                .all(|r| r.group != "modeling" || !r.group_enabled)
        );
        assert!(is_group("modeling"));
    }
}
