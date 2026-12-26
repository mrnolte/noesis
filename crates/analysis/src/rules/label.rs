//! What one label (or local name) shared by several entities gives.

use std::collections::BTreeMap;

use model::{DocId, EntityKind, Iri, Snapshot};

use super::{finding, representative};
use crate::engine::Analysis;
use crate::finding::{Finding, FindingKind, Target};
use crate::index::{LabelKey, name_key};
use crate::names;
use crate::rule::ids;

/// An entity with a document of the project that declares it, if one does.
type Member = (Iri, Option<DocId>);

/// A label with the entities that have it.
pub(super) struct Shared<'a> {
    analysis: &'a Analysis,
    snapshot: &'a Snapshot,
    key: &'a LabelKey,
    classes: Vec<Member>,
    properties: Vec<Member>,
}

type Check = fn(&Shared<'_>, &'static str, &mut Vec<Finding>);

/// The rules, each with its check.
pub(super) const RULES: &[(&str, Check)] = &[
    (ids::MODELING_SAME_LABEL, same_label),
    (
        ids::MODELING_EQUIVALENT_CLASSES_MISSING,
        equivalent_classes_missing,
    ),
    (
        ids::MODELING_EQUIVALENT_PROPERTIES_MISSING,
        equivalent_properties_missing,
    ),
];

/// What one label (or local name) gives.
pub(crate) fn label(analysis: &Analysis, snapshot: &Snapshot, key: &LabelKey) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(members) = analysis.index.labels.get(key) else {
        return out;
    };
    if members.len() < 2 {
        return out;
    }
    let mut shared = Shared {
        analysis,
        snapshot,
        key,
        classes: Vec::new(),
        properties: Vec::new(),
    };
    for iri in members.keys() {
        let (kinds, project) = declared_kinds(analysis, snapshot, iri);
        if kinds.contains(&EntityKind::Class) {
            shared.classes.push((iri.clone(), project));
        }
        if kinds.contains(&EntityKind::ObjectProperty) || kinds.contains(&EntityKind::DataProperty)
        {
            shared.properties.push((iri.clone(), project));
        }
    }
    for (rule, check) in RULES {
        check(&shared, rule, &mut out);
    }
    out
}

/// The kinds `iri` is declared as anywhere in the snapshot, with a project declaration if there is one.
fn declared_kinds(
    analysis: &Analysis,
    snapshot: &Snapshot,
    iri: &Iri,
) -> (Vec<EntityKind>, Option<DocId>) {
    let mut kinds = Vec::new();
    let mut project = None;
    for document in snapshot.documents() {
        for (kind, _) in document.store().declarations(iri) {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
            if project.is_none() && analysis.context().project.contains(&document.id()) {
                project = Some(document.id());
            }
        }
    }
    (kinds, project)
}

/// `members` by namespace.
fn by_namespace(members: &[Member]) -> BTreeMap<&str, Vec<Member>> {
    let mut out: BTreeMap<&str, Vec<Member>> = BTreeMap::new();
    for (iri, project) in members {
        out.entry(names::namespace(iri))
            .or_default()
            .push((iri.clone(), *project));
    }
    out
}

impl Shared<'_> {
    /// Whether the key is a local name instead of a label.
    fn is_name(&self) -> bool {
        self.key.lang == "#name"
    }

    /// Whether the finding of the name covers this one: the members of a label also share their local name, and the
    /// name gives a finding, which an opaque identifier does not.
    fn told_by_the_name(&self, members: &[Member]) -> bool {
        !self.is_name()
            && members.iter().all(|(iri, _)| name_key(iri).is_some())
            && members
                .windows(2)
                .all(|w| name_key(&w[0].0) == name_key(&w[1].0))
    }
}

/// Classes of one namespace with the same label (P32).
fn same_label(l: &Shared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if l.is_name() {
        return;
    }
    for (namespace, group) in by_namespace(&l.classes) {
        report(l, rule, group, namespace, true, out);
    }
}

/// Classes of several namespaces with the same label or name, not stated equivalent (P30).
fn equivalent_classes_missing(l: &Shared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let by_namespace = by_namespace(&l.classes);
    if by_namespace.len() > 1 && !l.told_by_the_name(&l.classes) {
        let representatives: Vec<Member> = by_namespace
            .values()
            .filter_map(|g| representative(g, |(_, project)| project.is_some()).cloned())
            .collect();
        report(l, rule, representatives, "", true, out);
    }
}

/// Properties of several namespaces with the same label or name, not stated equivalent (P12).
fn equivalent_properties_missing(l: &Shared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if by_namespace(&l.properties).len() > 1 && !l.told_by_the_name(&l.properties) {
        report(l, rule, l.properties.clone(), "", false, out);
    }
}

/// The finding of `rule` about `group`, unless its members are equivalent or none is of the project; `classes`: whether
/// they are classes, else properties.
fn report(
    l: &Shared<'_>,
    rule: &'static str,
    group: Vec<Member>,
    suffix: &str,
    classes: bool,
    out: &mut Vec<Finding>,
) {
    if group.len() < 2 || group.iter().all(|(_, p)| p.is_none()) {
        return;
    }
    let equivalent = |a: &Iri, b: &Iri| {
        if classes {
            l.analysis.index.equivalent(a, b)
        } else {
            l.analysis.index.equivalent_properties(a, b)
        }
    };
    let all_equivalent = group
        .iter()
        .all(|(a, _)| group.iter().all(|(b, _)| a == b || equivalent(a, b)));
    if all_equivalent {
        return;
    }
    let mut f = finding(
        rule,
        format!("{}|{}|{suffix}", l.key.lang, l.key.text),
        group
            .iter()
            .filter_map(|(iri, p)| {
                p.map(|doc| Target::Entity {
                    doc,
                    iri: iri.clone(),
                })
            })
            .collect(),
        FindingKind::Entities {
            iris: group.iter().map(|(i, _)| i.clone()).collect(),
            axioms: Vec::new(),
        },
    );
    f.related = group
        .iter()
        .filter(|(_, p)| p.is_none())
        .filter_map(|(iri, _)| {
            l.snapshot
                .documents()
                .find(|d| d.store().declarations(iri).next().is_some())
                .map(|d| Target::Entity {
                    doc: d.id(),
                    iri: iri.clone(),
                })
        })
        .collect();
    out.push(f);
}
