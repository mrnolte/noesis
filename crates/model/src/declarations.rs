//! Which declarations a format needs to read components back.
//!
//! RDF types a property or datatype only through its declaration: without one, the reader leaves the triples of a
//! component that uses it unmapped. Manchester Syntax reads property kinds the same way, and writes a component in the
//! frame of its owner, headed by the owner's declaration.
//! Functional Syntax and OWL/XML name the kind of every entity themselves; OBO has no declarations.

use std::collections::BTreeSet;

use crate::frame::{self, Owner};
use crate::{Comp, Component, EntityKind, Format, Iri, facts, hierarchy};

/// What to do when a document lacks declarations its format needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MissingDeclarations {
    /// Refuse to write.
    #[default]
    Reject,
    /// Add them to what is written.
    Add,
}

/// The namespaces of the vocabulary of OWL 2, RDF, RDFS and XSD, whose entities every reader knows.
const RESERVED: [&str; 4] = [
    crate::vocab::OWL,
    crate::vocab::RDF,
    crate::vocab::RDFS,
    crate::vocab::XSD,
];

/// Whether `iri` is in the vocabulary of OWL 2, RDF, RDFS or XSD.
fn is_reserved(iri: &Iri) -> bool {
    RESERVED.iter().any(|ns| iri.as_ref().starts_with(ns))
}

/// Whether the reader of `format` needs a declaration of an entity of `kind` to read a use of it: the kind of a
/// property or datatype shows only in its declaration.
pub fn reading_needs_declaration(format: Format, kind: EntityKind) -> bool {
    match format {
        Format::Turtle | Format::NTriples | Format::RdfXml | Format::Manchester => matches!(
            kind,
            EntityKind::ObjectProperty
                | EntityKind::DataProperty
                | EntityKind::AnnotationProperty
                | EntityKind::Datatype
        ),
        Format::Functional | Format::OwlXml | Format::Obo => false,
    }
}

/// The entities `comps` use whose declarations `format` needs and `declared` does not have, each once, sorted: the
/// properties and datatypes the reader needs ([`reading_needs_declaration`]), and in Manchester Syntax the owners of
/// each component ([`frame::owners`]), whose frames hold it.
pub fn missing_declarations<'a>(
    format: Format,
    comps: impl IntoIterator<Item = &'a Comp>,
    declared: impl Fn(EntityKind, &Iri) -> bool,
) -> Vec<(EntityKind, Iri)> {
    let mut needed = BTreeSet::new();
    for comp in comps {
        // RDF reads ontology annotations and the annotations of an axiom without declarations of their properties.
        let bare;
        let comp = if format.is_rdf() {
            if matches!(comp.component, Component::OntologyAnnotation(_)) {
                continue;
            }
            bare = Comp::from(comp.component.clone());
            &bare
        } else {
            comp
        };
        needed.extend(
            facts::facts(comp)
                .uses
                .into_iter()
                .filter(|(kind, _)| reading_needs_declaration(format, *kind)),
        );
        if format == Format::Manchester {
            needed.extend(
                frame::owners(comp)
                    .into_iter()
                    .filter_map(|owner| match owner {
                        Owner::Entity {
                            iri,
                            kind: Some(kind),
                        } => Some((kind, iri)),
                        _ => None,
                    }),
            );
        }
    }
    needed
        .into_iter()
        .filter(|(kind, iri)| !is_reserved(iri) && !declared(*kind, iri))
        .collect()
}

/// Every entity `comps` use, outside the vocabulary of OWL 2, RDF, RDFS and XSD, each once, sorted.
pub fn used_entities<'a>(comps: impl IntoIterator<Item = &'a Comp>) -> Vec<(EntityKind, Iri)> {
    let mut used = BTreeSet::new();
    for comp in comps {
        used.extend(facts::facts(comp).uses);
    }
    used.into_iter()
        .filter(|(_, iri)| !is_reserved(iri))
        .collect()
}

/// The declaration components of `entities`.
pub fn declarations(entities: &[(EntityKind, Iri)]) -> Vec<Comp> {
    entities
        .iter()
        .map(|(kind, iri)| Comp::from(hierarchy::declaration(*kind, iri)))
        .collect()
}
