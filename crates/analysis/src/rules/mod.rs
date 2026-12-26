//! The rules, by scope (see [`crate::engine`]): what one IRI, one document, one component, one label, one subject
//! or one cycle gives. Only documents of the project are checked; the others provide declarations. The module of a
//! scope lists its rules, each with the function that checks it alone; what several of them need is in the scope's
//! context.

mod component;
mod cycle;
mod document;
mod entity;
mod label;
mod pitfalls;
mod subject;

use std::collections::{BTreeMap, BTreeSet};

use model::facts::{self, Operand, Shape};
use model::{AxiomId, DocId, EntityKind, Iri, Snapshot};

use crate::engine::Analysis;
use crate::finding::{Finding, FindingKind, Target};

pub(crate) use component::component;
pub(crate) use cycle::{classes_in_cycles, cycle, cycle_findings};
pub(crate) use document::document;
pub(crate) use entity::entity;
pub(crate) use label::label;
pub(crate) use subject::subject;

/// The kind of a finding about the entity `iri` of `kind`: the axioms it concerns and what it lacks.
fn entity_kind(
    iri: &Iri,
    kind: EntityKind,
    axioms: Vec<AxiomId>,
    missing: Vec<&'static str>,
) -> FindingKind {
    FindingKind::Entity {
        iri: iri.clone(),
        kind,
        axioms,
        missing,
    }
}

fn finding(rule: &'static str, key: String, targets: Vec<Target>, kind: FindingKind) -> Finding {
    Finding {
        rule,
        key,
        targets,
        related: Vec::new(),
        kind,
    }
}

/// The declarations of `iri` in `docs`: document, kind, component.
pub(crate) fn declarations(
    snapshot: &Snapshot,
    docs: &[DocId],
    iri: &Iri,
) -> Vec<(DocId, EntityKind, AxiomId)> {
    let mut out = Vec::new();
    for doc in docs {
        if let Some(document) = snapshot.document(*doc) {
            for (kind, key) in document.store().declarations(iri) {
                out.push((*doc, kind, AxiomId { doc: *doc, key }));
            }
        }
    }
    out
}

/// Whether a component with `shape` describes `iri`: its declaration, its annotations, its superclasses, its
/// equivalents, the characteristics of the property.
fn is_about(shape: &Shape, iri: &Iri) -> bool {
    match shape {
        Shape::Declaration => true,
        Shape::AnnotationAssertion { subject, .. } => subject.as_ref() == Some(iri),
        Shape::SubClassOf { sub, .. } => sub.named.as_ref() == Some(iri),
        Shape::EquivalentClasses(operands) => {
            operands.iter().any(|o| o.named.as_ref() == Some(iri))
        }
        Shape::SubPropertyOf { sub, .. } => sub == iri,
        Shape::Domain { property, .. }
        | Shape::Range { property, .. }
        | Shape::Characteristic { property, .. } => property == iri,
        Shape::Inverse(a, b) => a == iri || b == iri,
        Shape::EquivalentProperties { properties, .. } => properties.contains(iri),
        _ => false,
    }
}

/// The components of `doc` that use `iri` as an entity or as the datatype of a literal (not as annotation subject,
/// not its declaration), with the kind of use. `skip_about` leaves out the components that describe `iri` ([`is_about`]).
fn uses_in(
    snapshot: &Snapshot,
    doc: DocId,
    iri: &Iri,
    skip_about: bool,
) -> Vec<(AxiomId, EntityKind)> {
    let Some(document) = snapshot.document(doc) else {
        return Vec::new();
    };
    let store = document.store();
    let mut out = Vec::new();
    for key in store.by_iri(iri) {
        let Some(comp) = store.get(key) else {
            continue;
        };
        if skip_about && is_about(&facts::shape(&comp.component), iri) {
            continue;
        }
        let mut uses = facts::uses_and_literal_datatypes(comp).into_iter();
        if let Some((kind, _)) = uses.find(|(_, used)| used == iri) {
            out.push((AxiomId { doc, key }, kind));
        }
    }
    out
}

fn named_set(operands: &BTreeMap<AxiomId, Operand>) -> BTreeSet<Iri> {
    operands.values().filter_map(|o| o.named.clone()).collect()
}

/// The expressions of `operands` that name no class, by their structure.
fn anonymous_forms(operands: &BTreeMap<AxiomId, Operand>) -> BTreeSet<u64> {
    operands
        .values()
        .filter(|o| o.named.is_none())
        .map(|o| o.form)
        .collect()
}

/// Whether two sets of named classes are the same up to declared equivalence.
fn same_classes(analysis: &Analysis, a: &BTreeSet<Iri>, b: &BTreeSet<Iri>) -> bool {
    a == b
        || (a.len() == 1
            && b.len() == 1
            && a.iter()
                .zip(b.iter())
                .all(|(x, y)| analysis.index.equivalent(x, y)))
}

/// The one of `items` that stands for all of them in a finding: the first in the project if there is one, else the
/// first. Whether a group concerns the project must not depend on which of its members comes first.
fn representative<'a, T>(
    items: impl IntoIterator<Item = &'a T>,
    in_project: impl Fn(&T) -> bool,
) -> Option<&'a T>
where
    T: 'a,
{
    let mut first = None;
    for item in items {
        if in_project(item) {
            return Some(item);
        }
        first = first.or(Some(item));
    }
    first
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crate::rule::ids;

    /// The rules the core checks itself: they need files, settings, commands, the network or the language.
    const ELSEWHERE: &[&str] = &[
        ids::SYNTAX_PARSE_ERROR,
        ids::SYNTAX_DUPLICATE_STATEMENT,
        ids::IMPORT_UNRESOLVED,
        ids::CATALOG_TARGET_MISSING,
        ids::CATALOG_REWRITE_TARGET_MISSING,
        ids::CATALOG_NO_LOCAL_COPY,
        ids::CATALOG_SHADOWED,
        ids::PROJECT_CATALOG_DUPLICATE,
        ids::PROJECT_CATALOG_REPEATED,
        ids::PROJECT_CATALOG_CONFLICT,
        ids::PROJECT_CATALOG_IRI_MISMATCH,
        ids::PROJECT_UNREADABLE,
        ids::PROJECT_PROFILE_EXCEEDED,
        ids::OWL_PROFILE_VIOLATION,
        ids::PROJECT_TARGET_UNUSABLE,
        ids::PROJECT_LANGUAGE_CHECK_FAILED,
        ids::SETTINGS_INVALID,
        ids::SETTINGS_UNKNOWN,
        ids::COMMAND_INVALID,
        ids::COMMAND_READ_ONLY,
        ids::COMMAND_CONFLICT,
        ids::MODELING_NOT_ON_WEB,
    ];

    #[test]
    fn each_rule_is_checked_in_one_place_and_has_its_entry() {
        let checked: Vec<&str> = [
            super::entity::RULES
                .iter()
                .map(|(rule, _)| *rule)
                .collect::<Vec<_>>(),
            super::pitfalls::RULES
                .iter()
                .map(|(rule, _)| *rule)
                .collect(),
            super::document::RULES
                .iter()
                .map(|(rule, _)| *rule)
                .collect(),
            super::component::RULES
                .iter()
                .map(|(rule, _)| *rule)
                .collect(),
            super::label::RULES.iter().map(|(rule, _)| *rule).collect(),
            super::subject::RULES
                .iter()
                .map(|(rule, _)| *rule)
                .collect(),
            vec![super::cycle::CYCLE_RULE],
        ]
        .concat();
        let distinct: BTreeSet<&str> = checked.iter().copied().collect();
        assert_eq!(checked.len(), distinct.len(), "a rule twice: {checked:?}");
        for rule in checked {
            assert!(crate::rule_info(rule).is_some(), "{rule} has no entry");
        }
        let unchecked: Vec<&str> = crate::RULES
            .iter()
            .map(|rule| rule.id)
            .filter(|rule| !distinct.contains(rule) && !ELSEWHERE.contains(rule))
            .collect();
        assert!(unchecked.is_empty(), "nothing checks {unchecked:?}");
        for rule in ELSEWHERE {
            assert!(!distinct.contains(rule), "{rule} is checked here");
        }
    }
}
