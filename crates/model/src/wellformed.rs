//! OWL 2 structural rules that the Horned-OWL types do not enforce.
//!
//! Horned's types already fix the shape of every construct; what they leave open are the minimum numbers of
//! operands of n-ary constructs, absolute IRIs, that a version IRI needs an ontology IRI, and that only axioms
//! carry annotations of their own (Horned's types allow them on every component). Profile rules
//! (OWL 2 DL and others) are diagnostics, not structure, and are not checked here.

use horned_owl::model::{ClassExpression, Component, DataRange, IRI, SubObjectPropertyExpression};
use horned_owl::visitor::immutable::{Visit, Walk};

use crate::{ArcStr, Comp, Iri};

/// A violated structural rule.
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum Malformed {
    /// An n-ary construct has fewer operands than OWL 2 requires.
    #[error("{construct} needs at least {min} operands, found {found}")]
    TooFewOperands {
        /// The construct, named as in the OWL 2 functional syntax (e.g. `EquivalentClasses`).
        construct: &'static str,
        /// The minimum number of operands.
        min: usize,
        /// The number found.
        found: usize,
    },
    /// An IRI is relative or contains characters an IRI may not contain.
    #[error("<{0}> is not an absolute IRI")]
    NotAbsoluteIri(Iri),
    /// An ontology id names a version IRI but no ontology IRI.
    #[error("a version IRI needs an ontology IRI")]
    VersionWithoutOntologyIri,
    /// Annotations on a component that is no axiom (ontology id, import, ontology annotation): no OWL 2 syntax
    /// can store them, so saving would lose them. An ontology annotation is annotated inside its annotation.
    #[error("{0} cannot carry annotations of its own")]
    NotAnnotatable(&'static str),
}

/// The structural rules `comp` violates, in the order they occur; each IRI is reported once.
pub fn check(comp: &Comp) -> Vec<Malformed> {
    let mut checker = Checker::default();
    if !comp.ann.is_empty() {
        let header = match &comp.component {
            Component::OntologyID(_) => Some("an ontology id"),
            Component::DocIRI(_) => Some("a document IRI"),
            Component::Import(_) => Some("an import"),
            Component::OntologyAnnotation(_) => Some("an ontology annotation"),
            _ => None,
        };
        checker.found.extend(header.map(Malformed::NotAnnotatable));
    }
    let mut walk = Walk::new(checker);
    walk.annotated_component(comp);
    walk.into_visit().found
}

/// Whether `iri` is an absolute IRI by the grammar of RFC 3987, as the readers take it: the one rule for IRIs from
/// input, settings and generated names, so that what passes it can be written and read back.
pub fn is_absolute_iri(iri: &str) -> bool {
    oxiri::Iri::parse(iri).is_ok()
}

/// Whether `text`, given without brackets, is meant as a full IRI: it has an authority, or a scheme without one that
/// IRIs of ontologies use and something behind it. Otherwise `nope:label` would be an IRI of the scheme `nope` rather
/// than a prefix nobody declared.
pub fn is_full_iri(text: &str) -> bool {
    text.contains("://")
        || ["urn:", "mailto:", "tag:", "info:", "doi:"]
            .iter()
            .any(|scheme| {
                text.strip_prefix(scheme)
                    .is_some_and(|rest| !rest.is_empty())
            })
}

#[derive(Default)]
struct Checker {
    found: Vec<Malformed>,
}

impl Checker {
    fn at_least(&mut self, construct: &'static str, min: usize, found: usize) {
        if found < min {
            self.found.push(Malformed::TooFewOperands {
                construct,
                min,
                found,
            });
        }
    }
}

impl Visit<ArcStr> for Checker {
    fn visit_iri(&mut self, iri: &IRI<ArcStr>) {
        let malformed = Malformed::NotAbsoluteIri(iri.clone());
        if !is_absolute_iri(iri) && !self.found.contains(&malformed) {
            self.found.push(malformed);
        }
    }

    fn visit_component(&mut self, component: &Component<ArcStr>) {
        match component {
            Component::OntologyID(id) if id.iri.is_none() && id.viri.is_some() => {
                self.found.push(Malformed::VersionWithoutOntologyIri);
            }
            Component::EquivalentClasses(c) => self.at_least("EquivalentClasses", 2, c.0.len()),
            Component::DisjointClasses(c) => self.at_least("DisjointClasses", 2, c.0.len()),
            Component::DisjointUnion(c) => self.at_least("DisjointUnion", 2, c.1.len()),
            Component::EquivalentObjectProperties(c) => {
                self.at_least("EquivalentObjectProperties", 2, c.0.len());
            }
            Component::DisjointObjectProperties(c) => {
                self.at_least("DisjointObjectProperties", 2, c.0.len());
            }
            Component::EquivalentDataProperties(c) => {
                self.at_least("EquivalentDataProperties", 2, c.0.len());
            }
            Component::DisjointDataProperties(c) => {
                self.at_least("DisjointDataProperties", 2, c.0.len());
            }
            Component::HasKey(c) => self.at_least("HasKey", 1, c.vpe.len()),
            Component::SameIndividual(c) => self.at_least("SameIndividual", 2, c.0.len()),
            Component::DifferentIndividuals(c) => {
                self.at_least("DifferentIndividuals", 2, c.0.len());
            }
            _ => {}
        }
    }

    fn visit_class_expression(&mut self, ce: &ClassExpression<ArcStr>) {
        match ce {
            ClassExpression::ObjectIntersectionOf(v) => {
                self.at_least("ObjectIntersectionOf", 2, v.len());
            }
            ClassExpression::ObjectUnionOf(v) => self.at_least("ObjectUnionOf", 2, v.len()),
            ClassExpression::ObjectOneOf(v) => self.at_least("ObjectOneOf", 1, v.len()),
            _ => {}
        }
    }

    fn visit_data_range(&mut self, dr: &DataRange<ArcStr>) {
        match dr {
            DataRange::DataIntersectionOf(v) => self.at_least("DataIntersectionOf", 2, v.len()),
            DataRange::DataUnionOf(v) => self.at_least("DataUnionOf", 2, v.len()),
            DataRange::DataOneOf(v) => self.at_least("DataOneOf", 1, v.len()),
            DataRange::DatatypeRestriction(_, v) => {
                self.at_least("DatatypeRestriction", 1, v.len());
            }
            _ => {}
        }
    }

    fn visit_sub_object_property_expression(&mut self, e: &SubObjectPropertyExpression<ArcStr>) {
        if let SubObjectPropertyExpression::ObjectPropertyChain(chain) = e {
            self.at_least("ObjectPropertyChain", 2, chain.len());
        }
    }
}
