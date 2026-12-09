//! Names and classes of component kinds for statistics (`noesis stats`).

use horned_owl::model::ComponentKind;

/// The name of `kind` as in Horned-OWL and the OWL 2 structural specification, e.g. `SubClassOf`.
pub fn kind_name(kind: ComponentKind) -> String {
    let debug = format!("{kind:?}");
    debug
        .strip_prefix("ComponentKind::")
        .unwrap_or(&debug)
        .to_owned()
}

/// Whether components of `kind` are logical axioms, as the OWL API counts them: everything but the ontology
/// header (id, imports, ontology annotations), declarations and annotation axioms. SWRL rules count as logical.
pub fn is_logical(kind: ComponentKind) -> bool {
    !matches!(
        kind,
        ComponentKind::OntologyID
            | ComponentKind::DocIRI
            | ComponentKind::Import
            | ComponentKind::OntologyAnnotation
            | ComponentKind::DeclareClass
            | ComponentKind::DeclareObjectProperty
            | ComponentKind::DeclareAnnotationProperty
            | ComponentKind::DeclareDataProperty
            | ComponentKind::DeclareNamedIndividual
            | ComponentKind::DeclareDatatype
            | ComponentKind::AnnotationAssertion
            | ComponentKind::SubAnnotationPropertyOf
            | ComponentKind::AnnotationPropertyDomain
            | ComponentKind::AnnotationPropertyRange
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_are_plain() {
        assert_eq!(kind_name(ComponentKind::SubClassOf), "SubClassOf");
        assert!(is_logical(ComponentKind::SubClassOf));
        assert!(is_logical(ComponentKind::Rule));
        assert!(!is_logical(ComponentKind::DeclareClass));
        assert!(!is_logical(ComponentKind::AnnotationAssertion));
    }
}
