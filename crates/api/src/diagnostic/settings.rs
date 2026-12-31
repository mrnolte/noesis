//! Rule switches and severities from the project settings. The findings
//! do not depend on the settings: switching a rule only filters, nothing is computed again.

use analysis::{Group, RULES};
use serde::Serialize;
use settings::{DiagnosticSettings, RuleSetting};
use specta::Type;

use crate::diagnostic::Severity;
use crate::message::{Message, msg};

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
    use crate::diagnostic::{Diagnostic, Location, rules};
    settings
        .problems()
        .map(|problem| {
            let (rule, detail) = match problem.kind {
                settings::ProblemKind::Invalid => {
                    (rules::SETTINGS_INVALID, msg!("detail-setting-invalid"))
                }
                settings::ProblemKind::Unknown => {
                    (rules::SETTINGS_UNKNOWN, msg!("detail-setting-unknown"))
                }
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
                crate::refusal::wrong_setting(&problem.wrong),
                Some(detail),
            )
        })
        .collect()
}

/// A group of rules as the settings dialog and the website show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RuleGroupDto {
    /// The key in the settings, e.g. `imports`.
    pub id: String,
    /// Its title.
    pub title: Message,
    /// Whether settings can turn it and its rules off: a refused change always says why.
    pub switchable: bool,
    /// Its rules.
    pub rules: Vec<RuleDto>,
}

/// A rule as the settings dialog and the website show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RuleDto {
    /// The id, e.g. `import.unused`.
    pub id: String,
    /// A short title.
    pub title: Message,
    /// What the rule finds.
    pub description: Message,
    /// Why a finding is a problem, where the title and the description do not say it.
    pub why: Option<Message>,
    /// A part of a file with such a finding, and the same corrected; `None` for what is in no file.
    pub example: Option<RuleExampleDto>,
    /// The pitfall of the OOPS! catalog, e.g. `P06`.
    pub pitfall: Option<String>,
    /// The severity without settings.
    pub severity: Severity,
}

/// An example of a rule: parts of files, the same in every language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RuleExampleDto {
    /// What the rule finds.
    pub found: String,
    /// The same as the rule asks for it; `None` where nothing in the file would change.
    pub corrected: Option<String>,
    /// Whether `found` is wrong; else it is only worth a look.
    pub wrong: bool,
}

impl From<analysis::Example> for RuleExampleDto {
    fn from(example: analysis::Example) -> RuleExampleDto {
        RuleExampleDto {
            found: example.found.to_owned(),
            corrected: example.corrected.map(str::to_owned),
            wrong: example.wrong,
        }
    }
}

/// Every rule by its group, in the order of the settings page.
pub fn rule_catalog() -> Vec<RuleGroupDto> {
    Group::ALL
        .into_iter()
        .map(|group| RuleGroupDto {
            id: group.key().to_owned(),
            title: Message::new(format!("rule-group-{}", group.key()), []),
            switchable: group != Group::Commands,
            rules: RULES
                .iter()
                .filter(|rule| rule.group == group)
                .map(|rule| RuleDto {
                    id: rule.id.to_owned(),
                    title: super::rule_words::title(rule.id),
                    description: super::rule_words::description(rule.id),
                    why: super::rule_words::why(rule),
                    example: analysis::example(rule.id).map(RuleExampleDto::from),
                    pitfall: rule.pitfall.map(str::to_owned),
                    severity: rule.severity.into(),
                })
                .collect(),
        })
        .collect()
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
        assert!(is_group("modeling"));
    }

    #[test]
    fn every_rule_that_can_be_switched_is_on_the_page() {
        let catalog = rule_catalog();
        let mut listed: Vec<&str> = catalog
            .iter()
            .flat_map(|group| &group.rules)
            .map(|rule| rule.id.as_str())
            .collect();
        listed.sort_unstable();
        let mut every: Vec<&str> = RULES.iter().map(|rule| rule.id).collect();
        every.sort_unstable();
        assert_eq!(listed, every);
        for group in &catalog {
            assert!(is_group(&group.id) && !group.rules.is_empty(), "{group:?}");
            assert_eq!(group.switchable, group.id != "commands");
        }
    }
}
