//! How the findings of each rule are told and fixed: one entry per rule ([`Telling`]) with its message, its detail and
//! its quick fixes side by side.

mod annotations;
mod entities;
mod imports;
mod modeling;
mod project;

use std::collections::HashMap;
use std::sync::LazyLock;

use analysis::{Finding, Target};
use model::{AxiomId, DocId, EntityKind, Iri};

use crate::diagnostic::fixes::{Action, Fix, FixContext, Then};
use crate::message::{Arg, Message, msg};

/// The message of a finding and more about it.
type Words = (Message, Option<Message>);

/// How the findings of one rule are told and fixed.
struct Telling {
    rule: &'static str,
    /// Message and detail; `None` for a finding of another kind than the rule makes.
    words: fn(&Finding, &FixContext<'_>) -> Option<Words>,
    /// Appends the fixes, the most relevant first.
    fixes: fn(&Finding, &FixContext<'_>, &mut Vec<Fix>),
}

fn telling(rule: &str) -> Option<&'static Telling> {
    static BY_RULE: LazyLock<HashMap<&'static str, &'static Telling>> = LazyLock::new(|| {
        [
            annotations::TELLINGS,
            entities::TELLINGS,
            imports::TELLINGS,
            modeling::TELLINGS,
            project::TELLINGS,
        ]
        .into_iter()
        .flatten()
        .map(|telling| (telling.rule, telling))
        .collect()
    });
    BY_RULE.get(rule).copied()
}

/// Message and detail of `finding`.
pub(super) fn words(finding: &Finding, cx: &FixContext<'_>) -> Words {
    telling(finding.rule)
        .and_then(|telling| (telling.words)(finding, cx))
        .unwrap_or_else(|| {
            (
                super::rule_words::title(finding.rule),
                super::rule_words::reason(finding.rule),
            )
        })
}

/// The fixes of `finding`, the most relevant first; one without any jumps to its place.
pub(super) fn fixes(finding: &Finding, cx: &FixContext<'_>) -> Vec<Fix> {
    let mut out: Vec<Fix> = Vec::new();
    if let Some(telling) = telling(finding.rule) {
        (telling.fixes)(finding, cx, &mut out);
    }
    // A closure may contain read-only assertions. Offer only fixes that can actually be
    // applied; keeping an imported value can still remove conflicting writable assertions.
    let editable = |doc| {
        cx.snapshot
            .document(doc)
            .is_some_and(|d| d.editable().is_editable())
    };
    out.retain(|(_, action)| match action {
        Action::Commands(commands) => {
            !commands.is_empty()
                && commands
                    .iter()
                    .flat_map(super::rejection::targets)
                    .all(|target| editable(target.doc()))
        }
        Action::Input { then, .. } => {
            let doc = match then {
                Then::OntologyIri(doc)
                | Then::VersionIri(doc)
                | Then::Annotation { doc, .. }
                | Then::Domain { doc, .. } => *doc,
            };
            editable(doc)
        }
        _ => true,
    });
    if out.is_empty()
        && let Some(target) = finding.targets.first()
    {
        out.push((msg!("fix-go-to-problem"), Action::Navigate(target.clone())));
    }
    out
}

/// Why findings of the rule of `finding` are a problem.
fn reason(finding: &Finding) -> Option<Message> {
    super::rule_words::reason(finding.rule)
}

/// The name of `kind` in the cases of the words.
fn kind_case(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Class => "Class",
        EntityKind::ObjectProperty => "ObjectProperty",
        EntityKind::DataProperty => "DataProperty",
        EntityKind::AnnotationProperty => "AnnotationProperty",
        EntityKind::NamedIndividual => "NamedIndividual",
        EntityKind::Datatype => "Datatype",
    }
}

fn entities(iris: &[Iri]) -> impl Iterator<Item = Arg> {
    iris.iter().map(Arg::entity)
}

/// The document of the first target.
fn main_doc(finding: &Finding) -> Option<DocId> {
    finding.targets.first().map(Target::doc)
}

/// The components among the targets.
fn components(finding: &Finding) -> Vec<AxiomId> {
    finding
        .targets
        .iter()
        .filter_map(|t| match t {
            Target::Component { id, .. } | Target::Literal { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

/// The jump to `iri` in `doc`.
fn go_to_entity(doc: DocId, iri: &Iri) -> Fix {
    (
        msg!("fix-go-to-entity", entity = entity(iri)),
        Action::Navigate(Target::Entity {
            doc,
            iri: iri.clone(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use analysis::{Group, ids};

    #[test]
    fn every_rule_of_the_analysis_says_in_one_place_what_it_found_and_how_to_fix_it() {
        // Found by reading, resolving, probing or refusing, not by the analysis.
        let elsewhere = [
            ids::SYNTAX_PARSE_ERROR,
            ids::SYNTAX_DUPLICATE_STATEMENT,
            ids::IMPORT_UNRESOLVED,
            ids::MODELING_NOT_ON_WEB,
            ids::PROJECT_CATALOG_DUPLICATE,
            ids::PROJECT_CATALOG_REPEATED,
            ids::PROJECT_CATALOG_CONFLICT,
            ids::PROJECT_CATALOG_IRI_MISMATCH,
            ids::PROJECT_UNREADABLE,
            ids::PROJECT_PROFILE_EXCEEDED,
            ids::PROJECT_TARGET_UNUSABLE,
            ids::PROJECT_LANGUAGE_CHECK_FAILED,
            ids::OWL_PROFILE_VIOLATION,
            ids::SETTINGS_INVALID,
            ids::SETTINGS_UNKNOWN,
        ];
        let expected: BTreeSet<&str> = analysis::RULES
            .iter()
            .filter(|rule| !matches!(rule.group, Group::Catalog | Group::Commands))
            .map(|rule| rule.id)
            .filter(|rule| !elsewhere.contains(rule))
            .collect();
        let told = [
            super::annotations::TELLINGS,
            super::entities::TELLINGS,
            super::imports::TELLINGS,
            super::modeling::TELLINGS,
            super::project::TELLINGS,
        ];
        let all: Vec<&str> = told.into_iter().flatten().map(|t| t.rule).collect();
        assert_eq!(all.iter().copied().collect::<BTreeSet<_>>(), expected);
        assert_eq!(all.len(), expected.len(), "a rule is told twice");
    }
}
