//! The pitfalls of an entity a document of the project declares, after the OOPS! catalog.

use std::collections::BTreeMap;

use model::facts::{self, Characteristic, Operand, Shape};
use model::{AxiomId, DocId, EntityKind, Iri, Snapshot};

use super::{anonymous_forms, declarations, entity_kind, finding, named_set, same_classes};
use crate::engine::Analysis;
use crate::finding::{Finding, FindingKind, Target};
use crate::index::{Annotations, Property};
use crate::names;
use crate::rule::ids;

/// A declared entity.
pub(super) struct Declared<'a> {
    analysis: &'a Analysis,
    snapshot: &'a Snapshot,
    doc: DocId,
    iri: &'a Iri,
    kind: EntityKind,
    key: String,
    annotations: Option<&'a Annotations>,
    /// What is known of it as a property; empty for other kinds.
    property: &'a Property,
}

type Check = fn(&Declared<'_>, &'static str, &mut Vec<Finding>);

/// The rules, each with its check.
pub(super) const RULES: &[(&str, Check)] = &[
    (ids::ANNOTATION_MISSING_LABEL, missing_label),
    (ids::ANNOTATION_MISSING_COMMENT, missing_comment),
    (ids::LABEL_MISSING_LANGUAGE, missing_language),
    (ids::MODELING_MISUSED_ANNOTATION, misused_annotation),
    (ids::MODELING_UNCONNECTED, unconnected),
    (ids::MODELING_MERGED_CONCEPTS, merged_concepts),
    (ids::MODELING_MISCELLANEOUS_CLASS, miscellaneous),
    (ids::MODELING_IS_RELATIONSHIP, is_relationship),
    (ids::MODELING_MISSING_DOMAIN_RANGE, missing_domain_range),
    (ids::MODELING_MULTIPLE_DOMAINS, multiple_domains),
    (ids::MODELING_WRONG_EQUIVALENT_PROPERTIES, wrong_equivalents),
    (ids::MODELING_MISSING_INVERSE, missing_inverse),
    (ids::MODELING_INVERSE_OF_SYMMETRIC, inverse_of_symmetric),
    (ids::MODELING_WRONG_SYMMETRIC, wrong_symmetric),
    (ids::MODELING_WRONG_TRANSITIVE, wrong_transitive),
    (ids::MODELING_WRONG_INVERSE, wrong_inverse),
];

/// The pitfalls of the entity `iri` of `kind` declared in `doc`.
pub(super) fn pitfalls(
    analysis: &Analysis,
    snapshot: &Snapshot,
    doc: DocId,
    iri: &Iri,
    kind: EntityKind,
    out: &mut Vec<Finding>,
) {
    let empty = Property::default();
    let declared = Declared {
        analysis,
        snapshot,
        doc,
        iri,
        kind,
        key: format!("{}|{iri}|{}", doc.raw(), kind_key(kind)),
        annotations: analysis.index.annotations.get(iri),
        property: match kind {
            EntityKind::ObjectProperty | EntityKind::DataProperty => {
                analysis.index.properties.get(iri).unwrap_or(&empty)
            }
            _ => &empty,
        },
    };
    for (rule, check) in RULES {
        check(&declared, rule, out);
    }
}

/// Whether an entity of `kind` should have a label, a comment and a place in the model.
fn is_described(kind: EntityKind) -> bool {
    kind == EntityKind::Class || is_property(kind)
}

fn is_property(kind: EntityKind) -> bool {
    matches!(kind, EntityKind::ObjectProperty | EntityKind::DataProperty)
}

/// Whether the label `text` is the name of `iri` spelled out.
fn spells_name(text: &str, iri: &Iri) -> bool {
    names::normalize_label(text) == names::normalize_label(&names::readable_name(iri))
}

impl Declared<'_> {
    fn is_described(&self) -> bool {
        is_described(self.kind)
    }

    fn is_property(&self) -> bool {
        is_property(self.kind)
    }

    fn at(&self) -> Vec<Target> {
        vec![Target::Entity {
            doc: self.doc,
            iri: self.iri.clone(),
        }]
    }

    /// The finding of `rule` at the entity, with what it lacks.
    fn lacking(&self, rule: &'static str, missing: Vec<&'static str>) -> Finding {
        let kind = entity_kind(self.iri, self.kind, Vec::new(), missing);
        finding(rule, self.key.clone(), self.at(), kind)
    }

    /// The finding of `rule` at its axiom `axiom`, which relates it to `other`.
    fn related(&self, rule: &'static str, axiom: AxiomId, other: &Iri) -> Finding {
        finding(
            rule,
            format!("{}|{other}", self.key),
            vec![Target::Component {
                id: axiom,
                iri: Some(self.iri.clone()),
            }],
            FindingKind::Entities {
                iris: vec![self.iri.clone(), other.clone()],
                axioms: vec![axiom],
            },
        )
    }

    fn missing_annotation(&self, rule: &'static str) -> Finding {
        finding(
            rule,
            self.key.clone(),
            self.at(),
            FindingKind::MissingAnnotation {
                iri: self.iri.clone(),
                kind: self.kind,
            },
        )
    }
}

/// No label (P08).
fn missing_label(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.is_described() && p.annotations.is_none_or(|a| a.labels.is_empty()) {
        out.push(p.missing_annotation(rule));
    }
}

/// No comment (P08).
fn missing_comment(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.is_described() && p.annotations.is_none_or(|a| a.comments.is_empty()) {
        out.push(p.missing_annotation(rule));
    }
}

/// Labels, but not in every language of the project.
fn missing_language(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let Some(annotations) = p.annotations else {
        return;
    };
    if annotations.labels.is_empty() {
        return;
    }
    let labels = |lang: &str| {
        annotations
            .labels
            .values()
            .any(|l| l.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(lang)))
    };
    let missing: Vec<String> = p
        .analysis
        .context()
        .languages
        .iter()
        .filter(|lang| !labels(lang))
        .cloned()
        .collect();
    if !missing.is_empty() {
        out.push(finding(
            rule,
            p.key.clone(),
            p.at(),
            FindingKind::LabelMissingLanguage {
                iri: p.iri.clone(),
                languages: missing,
            },
        ));
    }
}

/// A label longer than the comment, or the same (P20), or an only label that describes. Examines value pairs in
/// semantic order, never whichever axiom got the first key; of several, it tells one whose exchange helps.
fn misused_annotation(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let Some(annotations) = p.annotations else {
        return;
    };
    let text = |id: &AxiomId| -> Option<(String, String, AxiomId)> {
        match facts::shape(&p.snapshot.component(*id)?.component) {
            Shape::AnnotationAssertion { value, .. } => Some((
                value.lang().unwrap_or_default().to_lowercase(),
                value.text()?.trim().to_owned(),
                *id,
            )),
            _ => None,
        }
    };
    let mut labels: Vec<_> = annotations.labels.keys().filter_map(text).collect();
    let mut comments: Vec<_> = annotations.comments.iter().filter_map(text).collect();
    labels.sort();
    comments.sort();
    let pairs = labels.iter().flat_map(|(lang, l, label)| {
        comments.iter().filter_map(move |(other_lang, c, comment)| {
            if !lang.is_empty() && !other_lang.is_empty() && lang != other_lang {
                return None;
            }
            (l.is_empty()
                || c.is_empty()
                || l.eq_ignore_ascii_case(c)
                || l.split_whitespace().count() > c.split_whitespace().count())
            .then_some((*label, *comment, l, c))
        })
    });
    let describes = |text: &str| {
        names::describes(text, names::Beside::Nothing) == Some(names::Reads::Described)
    };
    // Exchanged with nothing, the same text or another description, the label would still be none that names.
    let helps = |l: &str, c: &str| names::exchangeable(l, c) && !describes(c);
    let is_comment = |id: &AxiomId| {
        p.snapshot.component(*id).is_some_and(|comp| {
            matches!(facts::shape(&comp.component), Shape::AnnotationAssertion { property, .. }
                if &*property == model::rdfs!("comment"))
        })
    };
    if let [(lang, text, label)] = &labels[..]
        && annotations.labels.len() == 1
        && annotations.uncounted_labels.is_empty()
        && describes(text)
        && !spells_name(text, p.iri)
    {
        let swapped = pairs.clone().any(|(_, _, l, c)| helps(l, c));
        let project: Vec<DocId> = p.analysis.context().project.iter().copied().collect();
        let declared = declarations(p.snapshot, &project, p.iri);
        if !swapped || !declared.iter().any(|(_, kind, _)| is_described(*kind)) {
            // One label is one problem, however often and as whatever the entity is declared.
            if declared.first().map(|(doc, kind, _)| (*doc, *kind)) == Some((p.doc, p.kind)) {
                out.push(finding(
                    rule,
                    format!("{}|{}|label", p.doc.raw(), p.iri),
                    vec![Target::Literal {
                        id: *label,
                        text: text.as_str().into(),
                    }],
                    FindingKind::DescribingLabel {
                        iri: p.iri.clone(),
                        label: *label,
                        // Those the description fills as a comment.
                        empty: (comments.iter())
                            .filter(|(other_lang, c, comment)| {
                                c.is_empty()
                                    && (other_lang.is_empty() || other_lang == lang)
                                    && comment.doc == label.doc
                                    && is_comment(comment)
                            })
                            .map(|(_, _, comment)| *comment)
                            .collect(),
                    },
                ));
            }
            return;
        }
    }
    if p.is_described()
        && let Some((label, comment, l, c)) =
            pairs.min_by_key(|(_, _, l, c)| (!helps(l, c), !names::exchangeable(l, c)))
    {
        out.push(finding(
            rule,
            p.key.clone(),
            vec![
                Target::Literal {
                    id: label,
                    text: l.as_str().into(),
                },
                Target::Literal {
                    id: comment,
                    text: c.as_str().into(),
                },
            ],
            FindingKind::MisusedAnnotation {
                iri: p.iri.clone(),
                label,
                comment,
            },
        ));
    }
}

/// In no logical axiom (P04).
fn unconnected(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.is_described() && !p.analysis.index.logical.contains_key(p.iri) {
        out.push(p.lacking(rule, Vec::new()));
    }
}

/// A class whose name joins two concepts (P07).
fn merged_concepts(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.kind == EntityKind::Class && names::joins_concepts(names::local_name(p.iri)) {
        out.push(p.lacking(rule, Vec::new()));
    }
}

/// A class for what fits nowhere else (P21).
fn miscellaneous(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.kind == EntityKind::Class && names::is_miscellaneous(names::local_name(p.iri)) {
        out.push(p.lacking(rule, Vec::new()));
    }
}

/// A property that repeats `rdfs:subClassOf` or `rdf:type` (P03).
fn is_relationship(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.kind == EntityKind::ObjectProperty && names::is_is_relationship(names::local_name(p.iri)) {
        out.push(p.lacking(rule, Vec::new()));
    }
}

/// A property without domain or range (P11).
fn missing_domain_range(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if !p.is_property() {
        return;
    }
    let mut missing = Vec::new();
    if p.property.domains.is_empty() {
        missing.push("domain");
    }
    if p.property.ranges.is_empty() {
        missing.push("range");
    }
    if !missing.is_empty() {
        out.push(p.lacking(rule, missing));
    }
}

/// Several domains or ranges (P19).
fn multiple_domains(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if !p.is_property() {
        return;
    }
    // Only axioms in the import closure of one document conflict; the same expression in two documents is one domain.
    let distinct = |axioms: &BTreeMap<AxiomId, Operand>| {
        axioms
            .values()
            .map(|o| o.form)
            .collect::<std::collections::HashSet<u64>>()
            .len()
    };
    let mut reported: std::collections::HashSet<(Vec<AxiomId>, Vec<AxiomId>)> =
        std::collections::HashSet::new();
    for seen_from in p.analysis.context().project.iter().copied() {
        let closure: std::collections::HashSet<DocId> =
            p.analysis.closure(seen_from).into_iter().collect();
        let within = |axioms: &BTreeMap<AxiomId, Operand>| -> BTreeMap<AxiomId, Operand> {
            axioms
                .iter()
                .filter(|(id, _)| closure.contains(&id.doc))
                .map(|(id, o)| (*id, o.clone()))
                .collect()
        };
        let (seen_domains, seen_ranges) = (within(&p.property.domains), within(&p.property.ranges));
        let domains: Vec<AxiomId> = if distinct(&seen_domains) > 1 {
            seen_domains.keys().copied().collect()
        } else {
            Vec::new()
        };
        let ranges: Vec<AxiomId> = if distinct(&seen_ranges) > 1 {
            seen_ranges.keys().copied().collect()
        } else {
            Vec::new()
        };
        if (domains.is_empty() && ranges.is_empty())
            || !reported.insert((domains.clone(), ranges.clone()))
        {
            continue;
        }
        out.push(finding(
            rule,
            format!("{}|{domains:?}|{ranges:?}", p.key),
            domains
                .iter()
                .chain(&ranges)
                .map(|id| Target::Component { id: *id, iri: None })
                .collect(),
            FindingKind::MultipleDomains {
                property: p.iri.clone(),
                kind: p.kind,
                domains,
                ranges,
            },
        ));
    }
}

/// Equivalent properties with other domains or ranges (P27).
fn wrong_equivalents(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let differ = |a: &BTreeMap<AxiomId, Operand>, b: &BTreeMap<AxiomId, Operand>| {
        !a.is_empty()
            && !b.is_empty()
            && (!same_classes(p.analysis, &named_set(a), &named_set(b))
                || anonymous_forms(a) != anonymous_forms(b))
    };
    for (axiom, others) in &p.property.equivalents {
        for other in others {
            if let Some(o) = p.analysis.index.properties.get(other)
                && (differ(&p.property.domains, &o.domains)
                    || differ(&p.property.ranges, &o.ranges))
            {
                out.push(p.related(rule, *axiom, other));
            }
        }
    }
}

/// An object property without inverse (P13).
fn missing_inverse(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.kind == EntityKind::ObjectProperty
        && p.property.inverses.is_empty()
        && !p.property.has(Characteristic::Symmetric)
    {
        out.push(p.lacking(rule, Vec::new()));
    }
}

/// A symmetric property with another one as inverse (P26).
fn inverse_of_symmetric(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.kind != EntityKind::ObjectProperty || !p.property.has(Characteristic::Symmetric) {
        return;
    }
    for (axiom, other) in &p.property.inverses {
        if other != p.iri {
            out.push(p.related(rule, *axiom, other));
        }
    }
}

/// Symmetric with different domain and range (P28).
fn wrong_symmetric(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    wrong_characteristic(p, rule, Characteristic::Symmetric, out);
}

/// Transitive with different domain and range (P29).
fn wrong_transitive(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    wrong_characteristic(p, rule, Characteristic::Transitive, out);
}

fn wrong_characteristic(
    p: &Declared<'_>,
    rule: &'static str,
    characteristic: Characteristic,
    out: &mut Vec<Finding>,
) {
    let axioms: Vec<AxiomId> = p
        .property
        .characteristics
        .iter()
        .filter(|(_, c)| **c == characteristic)
        .map(|(id, _)| *id)
        .collect();
    if p.kind != EntityKind::ObjectProperty
        || axioms.is_empty()
        || p.property.domains.is_empty()
        || p.property.ranges.is_empty()
        || same_classes(
            p.analysis,
            &named_set(&p.property.domains),
            &named_set(&p.property.ranges),
        )
    {
        return;
    }
    out.push(finding(
        rule,
        p.key.clone(),
        axioms
            .iter()
            .map(|id| Target::Component {
                id: *id,
                iri: Some(p.iri.clone()),
            })
            .collect(),
        entity_kind(p.iri, p.kind, axioms.clone(), Vec::new()),
    ));
}

/// An inverse whose domain and range are not the range and domain (P05).
fn wrong_inverse(p: &Declared<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if p.kind != EntityKind::ObjectProperty {
        return;
    }
    let differ = |a: &BTreeMap<AxiomId, Operand>, b: &BTreeMap<AxiomId, Operand>| {
        !a.is_empty() && !b.is_empty() && !same_classes(p.analysis, &named_set(a), &named_set(b))
    };
    for (axiom, other) in &p.property.inverses {
        if other != p.iri
            && let Some(o) = p.analysis.index.properties.get(other)
            && (differ(&p.property.domains, &o.ranges) || differ(&p.property.ranges, &o.domains))
        {
            out.push(p.related(rule, *axiom, other));
        }
    }
}

fn kind_key(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Class => "class",
        EntityKind::ObjectProperty => "object-property",
        EntityKind::DataProperty => "data-property",
        EntityKind::AnnotationProperty => "annotation-property",
        EntityKind::NamedIndividual => "individual",
        EntityKind::Datatype => "datatype",
    }
}
