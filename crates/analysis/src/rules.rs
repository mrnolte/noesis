//! The rules, by scope (see [`crate::engine`]): what one IRI, one document, one component, one label, one subject
//! or one cycle gives. Only documents of the project are checked; the others provide declarations.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use model::facts::{self, Characteristic, Operand, Shape, Value};
use model::{AxiomId, ComponentKind, DocId, EntityKind, Iri, Snapshot};

use crate::engine::Analysis;
use crate::finding::{Finding, FindingKind, HeaderPart, Target};
use crate::index::{LabelKey, Property, name_key};
use crate::names;
use crate::rule::ids;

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

/// What one IRI gives: undeclared, deprecated, punned, hijacked, and the pitfalls of the entity it names.
pub(crate) fn entity(analysis: &Analysis, snapshot: &Snapshot, iri: &Iri) -> Vec<Finding> {
    let mut out = Vec::new();
    if names::is_built_in(iri) {
        return out;
    }
    for doc in &analysis.context().project {
        let Some(document) = snapshot.document(*doc) else {
            continue;
        };
        if !document.store().mentions(iri) {
            continue;
        }
        let closure = analysis.closure(*doc);
        let in_closure = declarations(snapshot, &closure, iri);
        let key = format!("{}|{iri}", doc.raw());

        // owl.undeclared-entity (P34, P35).
        if in_closure.is_empty() {
            let used = uses_in(snapshot, *doc, iri, false);
            if let Some((_, kind)) = used.first() {
                out.push(finding(
                    ids::OWL_UNDECLARED_ENTITY,
                    key.clone(),
                    used.iter()
                        .map(|(id, _)| Target::Component {
                            id: *id,
                            iri: Some(iri.clone()),
                        })
                        .collect(),
                    FindingKind::Undeclared {
                        iri: iri.clone(),
                        kind: *kind,
                        similar: similar(analysis, snapshot, &closure, iri, *kind),
                        doc: *doc,
                    },
                ));
            }
        }

        // owl.deprecated-usage.
        if let Some(annotations) = analysis.index.annotations.get(iri)
            && !annotations.deprecated.is_empty()
        {
            let used = uses_in(snapshot, *doc, iri, true);
            if !used.is_empty() {
                out.push(finding(
                    ids::OWL_DEPRECATED_USAGE,
                    key.clone(),
                    used.iter()
                        .map(|(id, _)| Target::Component {
                            id: *id,
                            iri: Some(iri.clone()),
                        })
                        .collect(),
                    FindingKind::Deprecated {
                        iri: iri.clone(),
                        replacement: annotations.replaced_by.values().next().cloned(),
                    },
                ));
            }
        }

        let here: Vec<(EntityKind, AxiomId)> = in_closure
            .iter()
            .filter(|(d, _, _)| d == doc)
            .map(|(_, kind, id)| (*kind, *id))
            .collect();

        // owl.punning.
        if !here.is_empty() {
            let mut kinds: Vec<(EntityKind, AxiomId)> = Vec::new();
            for (_, kind, id) in &in_closure {
                if !kinds.iter().any(|(k, _)| k == kind) {
                    kinds.push((*kind, *id));
                }
            }
            if kinds.len() > 1 {
                out.push(finding(
                    ids::OWL_PUNNING,
                    key.clone(),
                    vec![Target::Entity {
                        doc: *doc,
                        iri: iri.clone(),
                    }],
                    FindingKind::Punning {
                        iri: iri.clone(),
                        kinds,
                    },
                ));
            }
        }

        // modeling.namespace-hijacking (P40).
        if let Some(owner) = analysis.owners.get(names::namespace(iri))
            && owner != doc
            && closure.contains(owner)
            && snapshot
                .document(*owner)
                .is_some_and(|d| d.store().declarations(iri).next().is_none())
        {
            let mut f = finding(
                ids::MODELING_NAMESPACE_HIJACKING,
                key.clone(),
                vec![Target::Entity {
                    doc: *doc,
                    iri: iri.clone(),
                }],
                FindingKind::Entities {
                    iris: vec![iri.clone()],
                    axioms: Vec::new(),
                },
            );
            f.related.push(Target::Document(*owner));
            out.push(f);
        }

        let mut kinds: Vec<EntityKind> = here.iter().map(|(k, _)| *k).collect();
        kinds.dedup();
        for kind in kinds {
            pitfalls(analysis, snapshot, *doc, iri, kind, &mut out);
        }
    }
    out
}

/// The pitfalls of the entity `iri` of `kind` declared in `doc`.
fn pitfalls(
    analysis: &Analysis,
    snapshot: &Snapshot,
    doc: DocId,
    iri: &Iri,
    kind: EntityKind,
    out: &mut Vec<Finding>,
) {
    let local = names::local_name(iri);
    let key = format!("{}|{iri}|{}", doc.raw(), kind_key(kind));
    let at = || {
        vec![Target::Entity {
            doc,
            iri: iri.clone(),
        }]
    };
    let annotations = analysis.index.annotations.get(iri);
    let is_described = matches!(
        kind,
        EntityKind::Class | EntityKind::ObjectProperty | EntityKind::DataProperty
    );

    // annotation.missing-label, annotation.missing-comment (P08); label.missing-language.
    if is_described {
        let labels = annotations.map(|a| a.labels.len()).unwrap_or_default();
        if labels == 0 {
            out.push(finding(
                ids::ANNOTATION_MISSING_LABEL,
                key.clone(),
                at(),
                FindingKind::MissingAnnotation {
                    iri: iri.clone(),
                    kind,
                },
            ));
        }
        if annotations.is_none_or(|a| a.comments.is_empty()) {
            out.push(finding(
                ids::ANNOTATION_MISSING_COMMENT,
                key.clone(),
                at(),
                FindingKind::MissingAnnotation {
                    iri: iri.clone(),
                    kind,
                },
            ));
        }
    }
    if let Some(annotations) = annotations
        && !annotations.labels.is_empty()
        && !analysis.context().languages.is_empty()
    {
        let missing: Vec<String> = analysis
            .context()
            .languages
            .iter()
            .filter(|lang| {
                !annotations
                    .labels
                    .values()
                    .any(|l| l.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(lang)))
            })
            .cloned()
            .collect();
        if !missing.is_empty() {
            out.push(finding(
                ids::LABEL_MISSING_LANGUAGE,
                key.clone(),
                at(),
                FindingKind::LabelMissingLanguage {
                    iri: iri.clone(),
                    languages: missing,
                },
            ));
        }
    }

    // P20 examines value pairs in semantic order, never whichever axiom got the first key.
    if is_described && let Some(annotations) = annotations {
        let text = |id: &AxiomId| -> Option<(String, String, AxiomId)> {
            match facts::shape(&snapshot.component(*id)?.component) {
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
        let pair = labels.iter().find_map(|(lang, l, label)| {
            comments.iter().find_map(|(other_lang, c, comment)| {
                if !lang.is_empty() && !other_lang.is_empty() && lang != other_lang {
                    return None;
                }
                (l.is_empty()
                    || c.is_empty()
                    || l.eq_ignore_ascii_case(c)
                    || l.split_whitespace().count() > c.split_whitespace().count())
                .then_some((*label, *comment, l.clone(), c.clone()))
            })
        });
        if let Some((label, comment, l, c)) = pair {
            out.push(finding(
                ids::MODELING_MISUSED_ANNOTATION,
                key.clone(),
                vec![
                    Target::Literal {
                        id: label,
                        text: l.into(),
                    },
                    Target::Literal {
                        id: comment,
                        text: c.into(),
                    },
                ],
                FindingKind::MisusedAnnotation {
                    iri: iri.clone(),
                    label,
                    comment,
                },
            ));
        }
    }

    // modeling.unconnected (P04).
    if is_described && !analysis.index.logical.contains_key(iri) {
        out.push(finding(
            ids::MODELING_UNCONNECTED,
            key.clone(),
            at(),
            entity_kind(iri, kind, Vec::new(), Vec::new()),
        ));
    }

    if kind == EntityKind::Class {
        if names::joins_concepts(local) {
            out.push(finding(
                ids::MODELING_MERGED_CONCEPTS,
                key.clone(),
                at(),
                entity_kind(iri, kind, Vec::new(), Vec::new()),
            ));
        }
        if names::is_miscellaneous(local) {
            out.push(finding(
                ids::MODELING_MISCELLANEOUS_CLASS,
                key.clone(),
                at(),
                entity_kind(iri, kind, Vec::new(), Vec::new()),
            ));
        }
    }

    if !matches!(kind, EntityKind::ObjectProperty | EntityKind::DataProperty) {
        return;
    }
    let empty = Property::default();
    let property = analysis.index.properties.get(iri).unwrap_or(&empty);

    if kind == EntityKind::ObjectProperty && names::is_is_relationship(local) {
        out.push(finding(
            ids::MODELING_IS_RELATIONSHIP,
            key.clone(),
            at(),
            entity_kind(iri, kind, Vec::new(), Vec::new()),
        ));
    }

    // modeling.missing-domain-range (P11).
    let mut missing = Vec::new();
    if property.domains.is_empty() {
        missing.push("domain");
    }
    if property.ranges.is_empty() {
        missing.push("range");
    }
    if !missing.is_empty() {
        out.push(finding(
            ids::MODELING_MISSING_DOMAIN_RANGE,
            key.clone(),
            at(),
            entity_kind(iri, kind, Vec::new(), missing),
        ));
    }

    // modeling.multiple-domains (P19). Only axioms that one document sees together count: those of the documents in
    // its import closure. The same expression stated in two documents (an ontology and its copy, both loaded, or a
    // domain combined in each document) is one domain, not several; axioms of documents that do not import each
    // other are no conflict.
    let distinct = |axioms: &BTreeMap<AxiomId, Operand>| {
        axioms
            .values()
            .map(|o| o.form)
            .collect::<std::collections::HashSet<u64>>()
            .len()
    };
    let mut reported: std::collections::HashSet<(Vec<AxiomId>, Vec<AxiomId>)> =
        std::collections::HashSet::new();
    for seen_from in analysis.context().project.iter().copied() {
        let closure: std::collections::HashSet<DocId> =
            analysis.closure(seen_from).into_iter().collect();
        let within = |axioms: &BTreeMap<AxiomId, Operand>| -> BTreeMap<AxiomId, Operand> {
            axioms
                .iter()
                .filter(|(id, _)| closure.contains(&id.doc))
                .map(|(id, o)| (*id, o.clone()))
                .collect()
        };
        let (seen_domains, seen_ranges) = (within(&property.domains), within(&property.ranges));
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
            ids::MODELING_MULTIPLE_DOMAINS,
            format!("{key}|{domains:?}|{ranges:?}"),
            domains
                .iter()
                .chain(&ranges)
                .map(|id| Target::Component { id: *id, iri: None })
                .collect(),
            FindingKind::MultipleDomains {
                property: iri.clone(),
                kind,
                domains,
                ranges,
            },
        ));
    }

    // modeling.wrong-equivalent-properties (P27).
    for (axiom, others) in &property.equivalents {
        for other in others {
            let Some(o) = analysis.index.properties.get(other) else {
                continue;
            };
            let differ = |a: &BTreeMap<AxiomId, Operand>, b: &BTreeMap<AxiomId, Operand>| {
                !a.is_empty()
                    && !b.is_empty()
                    && (!same_classes(analysis, &named_set(a), &named_set(b))
                        || anonymous_forms(a) != anonymous_forms(b))
            };
            if differ(&property.domains, &o.domains) || differ(&property.ranges, &o.ranges) {
                out.push(finding(
                    ids::MODELING_WRONG_EQUIVALENT_PROPERTIES,
                    format!("{key}|{other}"),
                    vec![Target::Component {
                        id: *axiom,
                        iri: Some(iri.clone()),
                    }],
                    FindingKind::Entities {
                        iris: vec![iri.clone(), other.clone()],
                        axioms: vec![*axiom],
                    },
                ));
            }
        }
    }

    if kind != EntityKind::ObjectProperty {
        return;
    }

    // modeling.missing-inverse (P13).
    if property.inverses.is_empty() && !property.has(Characteristic::Symmetric) {
        out.push(finding(
            ids::MODELING_MISSING_INVERSE,
            key.clone(),
            at(),
            entity_kind(iri, kind, Vec::new(), Vec::new()),
        ));
    }

    // modeling.inverse-of-symmetric (P26).
    if property.has(Characteristic::Symmetric) {
        for (axiom, other) in &property.inverses {
            if other != iri {
                out.push(finding(
                    ids::MODELING_INVERSE_OF_SYMMETRIC,
                    format!("{key}|{other}"),
                    vec![Target::Component {
                        id: *axiom,
                        iri: Some(iri.clone()),
                    }],
                    FindingKind::Entities {
                        iris: vec![iri.clone(), other.clone()],
                        axioms: vec![*axiom],
                    },
                ));
            }
        }
    }

    // modeling.wrong-symmetric, modeling.wrong-transitive (P28, P29).
    let domains = named_set(&property.domains);
    let ranges = named_set(&property.ranges);
    if !property.domains.is_empty()
        && !property.ranges.is_empty()
        && !same_classes(analysis, &domains, &ranges)
    {
        for (characteristic, rule) in [
            (Characteristic::Symmetric, ids::MODELING_WRONG_SYMMETRIC),
            (Characteristic::Transitive, ids::MODELING_WRONG_TRANSITIVE),
        ] {
            let axioms: Vec<AxiomId> = property
                .characteristics
                .iter()
                .filter(|(_, c)| **c == characteristic)
                .map(|(id, _)| *id)
                .collect();
            if !axioms.is_empty() {
                out.push(finding(
                    rule,
                    key.clone(),
                    axioms
                        .iter()
                        .map(|id| Target::Component {
                            id: *id,
                            iri: Some(iri.clone()),
                        })
                        .collect(),
                    entity_kind(iri, kind, axioms.clone(), Vec::new()),
                ));
            }
        }
    }

    // modeling.wrong-inverse (P05).
    for (axiom, other) in &property.inverses {
        if other == iri {
            continue;
        }
        let Some(o) = analysis.index.properties.get(other) else {
            continue;
        };
        let wrong = (!property.domains.is_empty()
            && !o.ranges.is_empty()
            && !same_classes(
                analysis,
                &named_set(&property.domains),
                &named_set(&o.ranges),
            ))
            || (!property.ranges.is_empty()
                && !o.domains.is_empty()
                && !same_classes(
                    analysis,
                    &named_set(&property.ranges),
                    &named_set(&o.domains),
                ));
        if wrong {
            out.push(finding(
                ids::MODELING_WRONG_INVERSE,
                format!("{key}|{other}"),
                vec![Target::Component {
                    id: *axiom,
                    iri: Some(iri.clone()),
                }],
                FindingKind::Entities {
                    iris: vec![iri.clone(), other.clone()],
                    axioms: vec![*axiom],
                },
            ));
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

/// Declared entities of the project documents in `closure` with a name similar to `iri`'s, the closest first (at most
/// three).
fn similar(
    analysis: &Analysis,
    snapshot: &Snapshot,
    closure: &[DocId],
    iri: &Iri,
    kind: EntityKind,
) -> Vec<Iri> {
    let name = names::local_name(iri);
    let mut candidates: Vec<(usize, Iri)> = Vec::new();
    for doc in closure
        .iter()
        .filter(|d| analysis.context().project.contains(d))
    {
        let Some(document) = snapshot.document(*doc) else {
            continue;
        };
        for (k, candidate) in document.store().declared_iris() {
            if k != kind || candidate == iri {
                continue;
            }
            if let Some(score) = names::similar(name, names::local_name(candidate))
                && !candidates.iter().any(|(_, c)| c == candidate)
            {
                candidates.push((score, candidate.clone()));
            }
        }
    }
    candidates.sort();
    candidates.into_iter().take(3).map(|(_, iri)| iri).collect()
}

/// What one document of the project gives: header, prefixes, imports and document-wide pitfalls.
pub(crate) fn document(analysis: &Analysis, snapshot: &Snapshot, doc: DocId) -> Vec<Finding> {
    let mut out = Vec::new();
    if !analysis.context().project.contains(&doc) {
        return out;
    }
    let Some(document) = snapshot.document(doc) else {
        return out;
    };
    let store = document.store();
    let key = doc.raw().to_string();
    let counts = analysis.counts.get(&doc);

    let ontology = store.ontology_ids().next().map(|(_, id)| id.clone());
    let ontology_iri = ontology.as_ref().and_then(|o| o.iri.clone());
    let header = Target::Header {
        doc,
        part: HeaderPart::OntologyIri,
    };
    if ontology_iri.is_none() {
        out.push(finding(
            ids::PROJECT_MISSING_ONTOLOGY_IRI,
            key.clone(),
            vec![Target::Document(doc)],
            FindingKind::MissingOntologyIri,
        ));
    }
    // project.duplicate-ontology-iri, project.duplicate-version-iri: shown at every header.
    if let Some(id) = &ontology {
        for (part, rule, mine) in [
            (
                HeaderPart::OntologyIri,
                ids::PROJECT_DUPLICATE_ONTOLOGY_IRI,
                id.iri.clone(),
            ),
            (
                HeaderPart::VersionIri,
                ids::PROJECT_DUPLICATE_VERSION_IRI,
                id.viri.clone(),
            ),
        ] {
            let Some(mine) = mine else {
                continue;
            };
            let others: Vec<DocId> = analysis
                .context()
                .project
                .iter()
                .copied()
                .filter(|d| *d != doc)
                .filter(|d| {
                    snapshot.document(*d).is_some_and(|other| {
                        other.store().ontology_ids().any(|(_, o)| match part {
                            HeaderPart::OntologyIri => o.iri.as_ref() == Some(&mine),
                            HeaderPart::VersionIri => o.viri.as_ref() == Some(&mine),
                        })
                    })
                })
                .collect();
            if !others.is_empty() {
                let mut f = finding(
                    rule,
                    format!("{key}|{mine}"),
                    vec![Target::Header { doc, part }],
                    FindingKind::Entities {
                        iris: vec![mine.clone()],
                        axioms: Vec::new(),
                    },
                );
                f.related = others
                    .iter()
                    .map(|d| Target::Header { doc: *d, part })
                    .collect();
                out.push(f);
            }
        }
    }
    let annotations: Vec<(AxiomId, Iri, Value)> = store
        .by_kind(ComponentKind::OntologyAnnotation)
        .filter_map(|k| {
            let comp = store.get(k)?;
            match facts::shape(&comp.component) {
                Shape::OntologyAnnotation { property, value } => {
                    Some((AxiomId { doc, key: k }, property, value))
                }
                _ => None,
            }
        })
        .collect();
    if let Some(iri) = &ontology_iri {
        out.extend(functional_annotations(
            doc,
            iri,
            &annotations,
            &analysis.context().labels,
        ));
    }
    if let Some(version_iri) = ontology.as_ref().and_then(|o| o.viri.clone())
        && let Some(span) = names::version_span(&version_iri)
        && let Some((annotation, _, value)) = annotations
            .iter()
            .find(|(_, p, _)| &**p == model::vocab::OWL_VERSION_INFO)
        && let Some(info) = value.text()
        && !names::same_version(info.trim(), &version_iri[span.clone()])
    {
        let mut f = finding(
            ids::META_VERSION_MISMATCH,
            key.clone(),
            vec![Target::Header {
                doc,
                part: HeaderPart::VersionIri,
            }],
            FindingKind::VersionMismatch {
                version: version_iri[span.clone()].to_owned(),
                span,
                info: info.trim().to_owned(),
                annotation: *annotation,
                version_iri: version_iri.clone(),
            },
        );
        f.related.push(Target::Literal {
            id: *annotation,
            text: info.into(),
        });
        out.push(f);
    }
    if let Some(iri) = &ontology_iri {
        if !annotations
            .iter()
            .any(|(_, p, _)| names::LICENSE_PROPERTIES.contains(&&**p))
        {
            out.push(finding(
                ids::META_NO_LICENSE,
                key.clone(),
                vec![header.clone()],
                FindingKind::NoLicense,
            ));
        }
        if names::has_file_extension(iri) {
            out.push(finding(
                ids::MODELING_IRI_FILE_EXTENSION,
                key.clone(),
                vec![header.clone()],
                FindingKind::Document,
            ));
        }
    }

    // modeling.missing-disjointness (P10).
    let disjoint = [ComponentKind::DisjointClasses, ComponentKind::DisjointUnion]
        .into_iter()
        .map(|k| store.count(k))
        .sum::<usize>();
    if store.count(ComponentKind::DeclareClass) >= 2 && disjoint == 0 {
        out.push(finding(
            ids::MODELING_MISSING_DISJOINTNESS,
            key.clone(),
            vec![if ontology_iri.is_some() {
                header.clone()
            } else {
                Target::Document(doc)
            }],
            FindingKind::Document,
        ));
    }

    // modeling.naming-convention (P22).
    if let Some(counts) = counts
        && counts.conventions.len() > 1
        && let Some((majority, _)) = counts
            .conventions
            .iter()
            .max_by(|a, b| a.1.len().cmp(&b.1.len()).then(b.0.cmp(a.0)))
    {
        let iris: Vec<Iri> = counts
            .conventions
            .iter()
            .filter(|(c, _)| *c != majority)
            .flat_map(|(_, set)| set.iter().cloned())
            .collect();
        // One finding per entity, each at its own place.
        for iri in iris {
            out.push(finding(
                ids::MODELING_NAMING_CONVENTION,
                format!("{key}|{iri}"),
                vec![Target::Entity {
                    doc,
                    iri: iri.clone(),
                }],
                FindingKind::NamingConvention {
                    majority,
                    iris: vec![iri],
                },
            ));
        }
    }

    let unresolved: Vec<&str> = analysis.context().unresolved(doc).collect();
    let used = |namespace: &str| counts.is_some_and(|c| c.uses_namespace(namespace));
    let mut unused: Vec<String> = document
        .prefixes()
        .iter()
        .filter(|(_, namespace)| !names::is_built_in(namespace) && !used(namespace))
        .map(|(name, _)| name.to_owned())
        .collect();
    unused.sort();
    let mut seen: HashMap<&str, &str> = HashMap::new();
    for (name, namespace) in document.prefixes().iter() {
        if names::is_built_in(namespace) {
            continue;
        }
        let at = vec![Target::Prefix {
            doc,
            name: name.to_owned(),
        }];
        let prefix_key = format!("{key}|{name}");
        let used = used(namespace);
        if !used {
            out.push(finding(
                ids::PREFIX_UNUSED,
                prefix_key.clone(),
                at.clone(),
                FindingKind::UnusedPrefix {
                    name: name.to_owned(),
                    namespace: namespace.to_owned(),
                    unused: unused.clone(),
                },
            ));
        }
        if let Some(other) = seen.get(namespace) {
            let mut f = finding(
                ids::PREFIX_DUPLICATE_NAMESPACE,
                prefix_key.clone(),
                at.clone(),
                FindingKind::DuplicateNamespace {
                    name: name.to_owned(),
                    other: (*other).to_owned(),
                    namespace: namespace.to_owned(),
                },
            );
            f.related.push(Target::Prefix {
                doc,
                name: (*other).to_owned(),
            });
            out.push(f);
        } else {
            seen.insert(namespace, name);
        }
        let stem = namespace.trim_end_matches(['#', '/']);
        if let Some(import) = unresolved.iter().find(|import| {
            let import = import.trim_end_matches(['#', '/']);
            !stem.is_empty()
                && (import == stem
                    || import
                        .strip_prefix(stem)
                        .is_some_and(|rest| rest.starts_with(['/', '#'])))
        }) {
            out.push(finding(
                ids::PREFIX_FROM_UNRESOLVED_IMPORT,
                prefix_key.clone(),
                at.clone(),
                FindingKind::PrefixOfUnresolvedImport {
                    name: name.to_owned(),
                    namespace: namespace.to_owned(),
                    import: (*import).to_owned(),
                    unused: !used,
                },
            ));
        }
    }

    // project.import-cycle: an import of `doc` whose closure leads back to `doc`, itself included.
    if let Some(imports) = analysis.context().imports.get(&doc) {
        for import in imports {
            let Some(target) = import.doc else {
                continue;
            };
            if target != doc && !analysis.closure(target).contains(&doc) {
                continue;
            }
            let Some(component) = store.import_of(&import.iri) else {
                continue;
            };
            let component = AxiomId {
                doc,
                key: component,
            };
            out.push(finding(
                ids::PROJECT_IMPORT_CYCLE,
                format!("{key}|{}", import.iri),
                vec![Target::Component {
                    id: component,
                    iri: Some(model::iri(&import.iri)),
                }],
                FindingKind::UnusedImport {
                    import: import.iri.clone(),
                    component,
                },
            ));
        }
    }

    // import.unused.
    if let Some(imports) = analysis.context().imports.get(&doc) {
        for import in imports
            .iter()
            .filter(|i| i.doc.is_some() && i.doc != Some(doc))
        {
            let hits = counts
                .and_then(|c| c.imports.get(&import.iri))
                .copied()
                .unwrap_or_default();
            if hits > 0 {
                continue;
            }
            let Some(component) = store.import_of(&import.iri) else {
                continue;
            };
            let component = AxiomId {
                doc,
                key: component,
            };
            out.push(finding(
                ids::IMPORT_UNUSED,
                format!("{key}|{}", import.iri),
                vec![Target::Component {
                    id: component,
                    iri: Some(model::iri(&import.iri)),
                }],
                FindingKind::UnusedImport {
                    import: import.iri.clone(),
                    component,
                },
            ));
        }
    }
    out
}

/// What one component of the project gives.
pub(crate) fn component(analysis: &Analysis, snapshot: &Snapshot, id: AxiomId) -> Vec<Finding> {
    let mut out = Vec::new();
    if !analysis.context().project.contains(&id.doc) {
        return out;
    }
    let Some(comp) = snapshot.component(id) else {
        return out;
    };
    let key = format!("{}|{}", id.doc.raw(), id.key.raw());
    let at = |iri: Option<&Iri>| {
        vec![Target::Component {
            id,
            iri: iri.cloned(),
        }]
    };
    match facts::shape(&comp.component) {
        Shape::AnnotationAssertion {
            property, value, ..
        }
        | Shape::OntologyAnnotation { property, value } => {
            if value.is_plain_string() && analysis.index.is_text_property(&property) {
                let text: Arc<str> = value.text().unwrap_or_default().into();
                out.push(finding(
                    ids::LITERAL_NO_LANGUAGE,
                    key,
                    vec![Target::Literal {
                        id,
                        text: text.clone(),
                    }],
                    FindingKind::NoLanguage { property, text },
                ));
            }
        }
        Shape::EquivalentClasses(operands) => {
            let named: Vec<&Iri> = operands.iter().filter_map(|o| o.named.as_ref()).collect();
            let synonyms: Vec<Iri> = named
                .iter()
                .filter(|a| {
                    named.iter().any(|b| {
                        a != &b
                            && names::namespace(a) == names::namespace(b)
                            && !names::local_name(a).eq_ignore_ascii_case(names::local_name(b))
                    })
                })
                .map(|i| (*i).clone())
                .collect();
            if synonyms.len() > 1 {
                out.push(finding(
                    ids::MODELING_SYNONYM_CLASSES,
                    key.clone(),
                    at(None),
                    FindingKind::Entities {
                        iris: synonyms,
                        axioms: vec![id],
                    },
                ));
            }
            for operand in &operands {
                if let Some(class) = &operand.named
                    && operands
                        .iter()
                        .any(|o| o.named.is_none() && o.classes.contains(class))
                {
                    out.push(finding(
                        ids::MODELING_RECURSIVE_DEFINITION,
                        format!("{key}|{class}"),
                        at(Some(class)),
                        entity_kind(class, EntityKind::Class, vec![id], Vec::new()),
                    ));
                }
            }
        }
        Shape::SubClassOf { sub, sup } => {
            if let Some(class) = &sub.named
                && sup.named.is_none()
                && sup.classes.contains(class)
            {
                out.push(finding(
                    ids::MODELING_RECURSIVE_DEFINITION,
                    format!("{key}|{class}"),
                    at(Some(class)),
                    entity_kind(class, EntityKind::Class, vec![id], Vec::new()),
                ));
            }
        }
        Shape::Inverse(a, b) if a == b => {
            out.push(finding(
                ids::MODELING_SELF_INVERSE,
                key,
                at(Some(&a)),
                entity_kind(&a, EntityKind::ObjectProperty, vec![id], Vec::new()),
            ));
        }
        Shape::Chain { sup, chain } if chain.len() == 1 => {
            out.push(finding(
                ids::MODELING_SINGLE_PROPERTY_CHAIN,
                key,
                at(Some(&sup)),
                entity_kind(&sup, EntityKind::ObjectProperty, vec![id], Vec::new()),
            ));
        }
        _ => {}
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

/// What one label (or local name) gives: classes with the same label (P32), the same label or name in different
/// namespaces without equivalence (P30, P12).
pub(crate) fn label(analysis: &Analysis, snapshot: &Snapshot, key: &LabelKey) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(members) = analysis.index.labels.get(key) else {
        return out;
    };
    if members.len() < 2 {
        return out;
    }
    let mut classes: Vec<(Iri, Option<DocId>)> = Vec::new();
    let mut properties: Vec<(Iri, Option<DocId>)> = Vec::new();
    for iri in members.keys() {
        let (kinds, project) = declared_kinds(analysis, snapshot, iri);
        if kinds.contains(&EntityKind::Class) {
            classes.push((iri.clone(), project));
        }
        if kinds.contains(&EntityKind::ObjectProperty) || kinds.contains(&EntityKind::DataProperty)
        {
            properties.push((iri.clone(), project));
        }
    }
    let label_key = format!("{}|{}", key.lang, key.text);
    let mut report =
        |rule: &'static str, group: Vec<(Iri, Option<DocId>)>, suffix: &str, classes: bool| {
            if group.len() < 2 || group.iter().all(|(_, p)| p.is_none()) {
                return;
            }
            let equivalent = |a: &Iri, b: &Iri| {
                if classes {
                    analysis.index.equivalent(a, b)
                } else {
                    analysis.index.equivalent_properties(a, b)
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
                format!("{label_key}|{suffix}"),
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
                    snapshot
                        .documents()
                        .find(|d| d.store().declarations(iri).next().is_some())
                        .map(|d| Target::Entity {
                            doc: d.id(),
                            iri: iri.clone(),
                        })
                })
                .collect();
            out.push(f);
        };
    // Same namespace: P32 (labels only); different namespaces: P30 and P12.
    let mut by_namespace: BTreeMap<&str, Vec<(Iri, Option<DocId>)>> = BTreeMap::new();
    for (iri, project) in &classes {
        by_namespace
            .entry(names::namespace(iri))
            .or_default()
            .push((iri.clone(), *project));
    }
    if key.lang != "#name" {
        for (namespace, group) in &by_namespace {
            report(ids::MODELING_SAME_LABEL, group.clone(), namespace, true);
        }
    }
    // A label whose members also share their local name is covered by the finding of the name, if the name gives one:
    // an opaque identifier does not.
    let same_names = |members: &[(Iri, Option<DocId>)]| {
        key.lang != "#name"
            && members.iter().all(|(iri, _)| name_key(iri).is_some())
            && members
                .windows(2)
                .all(|w| name_key(&w[0].0) == name_key(&w[1].0))
    };
    if by_namespace.len() > 1 && !same_names(&classes) {
        let representatives: Vec<(Iri, Option<DocId>)> = by_namespace
            .values()
            .filter_map(|g| representative(g, |(_, project)| project.is_some()).cloned())
            .collect();
        report(
            ids::MODELING_EQUIVALENT_CLASSES_MISSING,
            representatives,
            "",
            true,
        );
    }
    let namespaces: BTreeSet<&str> = properties
        .iter()
        .map(|(i, _)| names::namespace(i))
        .collect();
    if namespaces.len() > 1 && !same_names(&properties) {
        report(
            ids::MODELING_EQUIVALENT_PROPERTIES_MISSING,
            properties.clone(),
            "",
            false,
        );
    }
    out
}

/// What the annotations of one subject give: the same annotation in several ontologies, several values of a
/// functional annotation.
pub(crate) fn subject(analysis: &Analysis, snapshot: &Snapshot, iri: &Iri) -> Vec<Finding> {
    let mut out = Vec::new();
    for doc in &analysis.context().project {
        let closure = analysis.closure(*doc);
        let mut assertions: Vec<(AxiomId, Iri, Value)> = Vec::new();
        for d in &closure {
            let Some(document) = snapshot.document(*d) else {
                continue;
            };
            let store = document.store();
            for key in store.by_iri(iri) {
                let Some(comp) = store.get(key) else {
                    continue;
                };
                if let Shape::AnnotationAssertion {
                    subject: Some(subject),
                    property,
                    value,
                } = facts::shape(&comp.component)
                    && &subject == iri
                {
                    assertions.push((AxiomId { doc: *d, key }, property, value));
                }
            }
        }
        if !assertions.iter().any(|(id, _, _)| id.doc == *doc) {
            continue;
        }
        // The same annotation in several documents.
        let mut same: BTreeMap<(Iri, String), Vec<AxiomId>> = BTreeMap::new();
        for (id, property, value) in &assertions {
            same.entry((property.clone(), format!("{value:?}")))
                .or_default()
                .push(*id);
        }
        for ((property, value), ids_) in same {
            let docs: BTreeSet<DocId> = ids_.iter().map(|i| i.doc).collect();
            if docs.len() > 1 && ids_.iter().any(|i| i.doc == *doc) {
                out.push(finding(
                    ids::PROJECT_DUPLICATE_ANNOTATION,
                    format!(
                        "{}|{iri}|{property}|{:016x}",
                        doc.raw(),
                        crate::finding::FindingId::of("", &value).0
                    ),
                    ids_.iter()
                        .map(|id| Target::Component { id: *id, iri: None })
                        .collect(),
                    FindingKind::AnnotationValues {
                        subject: iri.clone(),
                        property,
                        lang: None,
                        values: vec![ids_],
                    },
                ));
            }
        }
        out.extend(functional_annotations(
            *doc,
            iri,
            &assertions,
            &analysis.context().labels,
        ));
    }
    out
}

/// Functional annotation values, including the no-language group and ontology headers.
fn functional_annotations(
    doc: DocId,
    iri: &Iri,
    assertions: &[(AxiomId, Iri, Value)],
    labels: &names::LabelProperties,
) -> Vec<Finding> {
    let mut out = Vec::new();
    // Several values of a functional annotation: labels per language.
    let mut by_lang: BTreeMap<(Iri, String), BTreeMap<String, Vec<AxiomId>>> = BTreeMap::new();
    for (id, property, value) in assertions {
        if labels.contains(property) {
            let lang = value.lang().unwrap_or_default();
            // One value: the same text apart from surrounding space, of the same kind and datatype.
            let same = match value {
                Value::Literal { text, datatype, .. } => {
                    format!("{}\u{1f}{datatype:?}", text.trim())
                }
                Value::Iri(iri) => format!("<{iri}>"),
                Value::Anonymous => format!("_:{id:?}"),
            };
            by_lang
                .entry((property.clone(), lang.to_lowercase()))
                .or_default()
                .entry(same)
                .or_default()
                .push(*id);
        }
    }
    for ((property, lang), values) in by_lang {
        if values.len() > 1 {
            let values: Vec<Vec<AxiomId>> = values.into_values().collect();
            out.push(finding(
                ids::PROJECT_FUNCTIONAL_ANNOTATION,
                format!("{}|{iri}|{property}|{lang}", doc.raw()),
                values
                    .iter()
                    .flatten()
                    .map(|id| Target::Component { id: *id, iri: None })
                    .collect(),
                FindingKind::AnnotationValues {
                    subject: iri.clone(),
                    property,
                    lang: Some(lang),
                    values,
                },
            ));
        }
    }
    out
}

/// A cycle of named `SubClassOf` edges through `class`, starting at its smallest member; `None` if there is none.
pub(crate) fn cycle(analysis: &Analysis, class: &Iri) -> Option<Vec<Iri>> {
    let supers = &analysis.index.supers;
    supers.get(class)?;
    let mut parent: HashMap<&Iri, &Iri> = HashMap::new();
    let mut queue: VecDeque<&Iri> = VecDeque::new();
    queue.push_back(class);
    while let Some(at) = queue.pop_front() {
        for sup in supers.get(at).into_iter().flat_map(|m| m.keys()) {
            if sup == class {
                let mut path = vec![at.clone()];
                let mut node = at;
                while node != class {
                    node = parent.get(node)?;
                    path.push(node.clone());
                }
                path.reverse();
                // `path` runs from `class` along sub → sup edges to the last class before `class`.
                let start = path
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.cmp(b.1))
                    .map(|(i, _)| i)
                    .unwrap_or_default();
                path.rotate_left(start);
                return Some(path);
            }
            if !parent.contains_key(sup) && sup != class {
                parent.insert(sup, at);
                queue.push_back(sup);
            }
        }
    }
    None
}

/// The classes on a cycle together with one of `from`: the strongly connected components of `supers` with more than
/// one class that hold one of them, in one pass over the edges `from` reaches.
pub(crate) fn classes_in_cycles(
    supers: &HashMap<Iri, BTreeMap<Iri, BTreeSet<AxiomId>>>,
    from: &BTreeSet<Iri>,
) -> Vec<Iri> {
    fn targets<'a>(
        supers: &'a HashMap<Iri, BTreeMap<Iri, BTreeSet<AxiomId>>>,
        class: &Iri,
    ) -> Box<dyn Iterator<Item = &'a Iri> + 'a> {
        Box::new(supers.get(class).into_iter().flat_map(|m| m.keys()))
    }
    let mut out = Vec::new();
    // The order in which a class was reached, and the earliest one on the stack it leads back to.
    let mut order: HashMap<&Iri, usize> = HashMap::new();
    let mut low: HashMap<&Iri, usize> = HashMap::new();
    let mut open: Vec<&Iri> = Vec::new();
    let mut is_open: HashSet<&Iri> = HashSet::new();
    for root in from {
        if order.contains_key(root) {
            continue;
        }
        let mut path = vec![(root, targets(supers, root))];
        while let Some((class, rest)) = path.last_mut() {
            let class = *class;
            if !order.contains_key(class) {
                let at = order.len();
                order.insert(class, at);
                low.insert(class, at);
                open.push(class);
                is_open.insert(class);
            }
            if let Some(next) = rest.next() {
                if !order.contains_key(next) {
                    path.push((next, targets(supers, next)));
                } else if is_open.contains(next) {
                    let reached = order[next].min(low[class]);
                    low.insert(class, reached);
                }
                continue;
            }
            path.pop();
            if let Some((below, _)) = path.last() {
                let reached = low[class].min(low[below]);
                low.insert(below, reached);
            }
            if low[class] == order[class] {
                let start = open.iter().rposition(|c| *c == class).unwrap_or_default();
                let component = open.split_off(start);
                for member in &component {
                    is_open.remove(member);
                }
                if component.len() > 1 && component.iter().any(|c| from.contains(*c)) {
                    out.extend(component.into_iter().cloned());
                }
            }
        }
    }
    out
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

/// The finding of the cycle `members` (sub → sup edges in order, the last back to the first).
pub(crate) fn cycle_findings(analysis: &Analysis, members: &[Iri]) -> Vec<Finding> {
    let project = &analysis.context().project;
    let mut axioms = Vec::new();
    for (at, sub) in members.iter().enumerate() {
        let sup = &members[(at + 1) % members.len()];
        if let Some(id) = analysis
            .index
            .supers
            .get(sub)
            .and_then(|m| m.get(sup))
            .and_then(|ids| representative(ids, |id| project.contains(&id.doc)))
        {
            axioms.push(*id);
        }
    }
    if axioms.len() != members.len()
        || !axioms
            .iter()
            .any(|id| analysis.context().project.contains(&id.doc))
    {
        return Vec::new();
    }
    vec![finding(
        ids::MODELING_CLASS_CYCLE,
        members
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("|"),
        axioms
            .iter()
            .zip(members.iter().cycle().skip(1))
            .map(|(id, sup)| Target::Component {
                id: *id,
                iri: Some(sup.clone()),
            })
            .collect(),
        FindingKind::Cycle {
            classes: members.to_vec(),
            axioms,
        },
    )]
}
