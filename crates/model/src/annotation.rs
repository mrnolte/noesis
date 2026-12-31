//! Annotation properties, values and value types for the editor, without Horned-OWL types.

use horned_owl::model::{
    AnnotatedComponent, AnnotationAssertion, AnnotationProperty, AnnotationSubject,
    AnnotationValue, Build, Literal, OntologyAnnotation,
};

use crate::{Annotation, Annotations, Comp, Component};

/// What kind of value an annotation has: the value type tag of the editor.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ValueType {
    /// A literal without language and datatype.
    Plain,
    /// A literal with a language tag.
    Language(String),
    /// A literal with a datatype, by IRI.
    Datatype(String),
    /// An IRI.
    Iri,
    /// An anonymous individual (shown, not offered for new values).
    Anonymous,
}

/// The parts of an annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parts {
    /// The annotation property IRI.
    pub property: String,
    /// The lexical form of a literal, the IRI or the id of the anonymous individual.
    pub value: String,
    /// The value type.
    pub value_type: ValueType,
}

/// The parts of `annotation`.
pub fn parts(annotation: &Annotation) -> Parts {
    let (value, value_type) = match &annotation.av {
        AnnotationValue::Literal(Literal::Simple { literal }) => {
            (literal.clone(), ValueType::Plain)
        }
        AnnotationValue::Literal(Literal::Language { literal, lang }) => {
            (literal.clone(), ValueType::Language(lang.clone()))
        }
        AnnotationValue::Literal(Literal::Datatype {
            literal,
            datatype_iri,
        }) => (
            literal.clone(),
            ValueType::Datatype(datatype_iri.to_string()),
        ),
        AnnotationValue::IRI(iri) => (iri.to_string(), ValueType::Iri),
        AnnotationValue::AnonymousIndividual(anonymous) => {
            (anonymous.0.to_string(), ValueType::Anonymous)
        }
    };
    Parts {
        property: annotation.ap.0.to_string(),
        value,
        value_type,
    }
}

/// The annotation of the property IRI `property` with `value` of type `value_type`.
pub fn build(property: &str, value: &str, value_type: &ValueType) -> Annotation {
    let build = Build::new_arc();
    let av = match value_type {
        ValueType::Plain => AnnotationValue::Literal(Literal::Simple {
            literal: value.to_owned(),
        }),
        ValueType::Language(lang) => AnnotationValue::Literal(Literal::Language {
            literal: value.to_owned(),
            lang: lang.clone(),
        }),
        ValueType::Datatype(datatype) => AnnotationValue::Literal(Literal::Datatype {
            literal: value.to_owned(),
            datatype_iri: build.iri(datatype.as_str()),
        }),
        ValueType::Iri => AnnotationValue::IRI(build.iri(value)),
        ValueType::Anonymous => AnnotationValue::AnonymousIndividual(build.anon(value)),
    };
    Annotation {
        ap: AnnotationProperty(build.iri(property)),
        av,
        ann: Annotations::new(),
    }
}

/// The nested annotations of `annotation`.
pub fn nested(annotation: &Annotation) -> &Annotations {
    &annotation.ann
}

/// `annotation` with the nested annotations `annotations`.
pub fn with_nested(annotation: &Annotation, annotations: Annotations) -> Annotation {
    Annotation {
        ann: annotations,
        ..annotation.clone()
    }
}

/// The annotations a row of `comp` shows as its own: those of the axiom, and for an ontology annotation,
/// which carries none of its own, those inside its annotation (OWL 2: `Annotation(annotationAnnotations AP AV)`).
pub fn row_annotations(comp: &Comp) -> &Annotations {
    match &comp.component {
        Component::OntologyAnnotation(annotation) => &annotation.0.ann,
        _ => &comp.ann,
    }
}

/// The component `comp` with `annotations` as the annotations of its row, if they live inside the component (an
/// ontology annotation); `None` if they are the axiom's own, set as such.
pub fn with_row_annotations(comp: &Comp, annotations: Annotations) -> Option<Comp> {
    match &comp.component {
        Component::OntologyAnnotation(annotation) => Some(AnnotatedComponent {
            component: Component::OntologyAnnotation(OntologyAnnotation(with_nested(
                &annotation.0,
                annotations,
            ))),
            ann: comp.ann.clone(),
        }),
        _ => None,
    }
}

/// What `component` states without the annotations of its row ([`row_annotations`]).
pub fn without_row_annotations(component: &Component) -> Component {
    match component {
        Component::OntologyAnnotation(annotation) => Component::OntologyAnnotation(
            OntologyAnnotation(with_nested(&annotation.0, Annotations::new())),
        ),
        other => other.clone(),
    }
}

/// For an ontology annotation: property and value without the annotations inside it, which RDF writes as a
/// reification beside the same triple.
pub fn header_triple(
    component: &Component,
) -> Option<(
    &AnnotationProperty<crate::ArcStr>,
    &AnnotationValue<crate::ArcStr>,
)> {
    match component {
        Component::OntologyAnnotation(annotation) => Some((&annotation.0.ap, &annotation.0.av)),
        _ => None,
    }
}

/// The annotation of `component` if it is an annotation assertion or an ontology annotation.
pub fn of_component(component: &Component) -> Option<&Annotation> {
    match component {
        Component::AnnotationAssertion(assertion) => Some(&assertion.ann),
        Component::OntologyAnnotation(annotation) => Some(&annotation.0),
        _ => None,
    }
}

/// `component` with its annotation replaced, if it is an annotation assertion or an ontology annotation.
pub fn with_annotation(component: &Component, annotation: Annotation) -> Option<Component> {
    match component {
        Component::AnnotationAssertion(assertion) => {
            Some(Component::AnnotationAssertion(AnnotationAssertion {
                subject: assertion.subject.clone(),
                ann: annotation,
            }))
        }
        Component::OntologyAnnotation(_) => Some(Component::OntologyAnnotation(
            OntologyAnnotation(annotation),
        )),
        _ => None,
    }
}

/// The subject IRI of `component` if it is an annotation assertion on an IRI.
pub fn assertion_subject(component: &Component) -> Option<String> {
    match component {
        Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(iri),
            ..
        }) => Some(iri.to_string()),
        _ => None,
    }
}

/// The name (`_:x`) of the subject of `component` if it is an annotation assertion on an anonymous individual.
pub fn assertion_node(component: &Component) -> Option<String> {
    match component {
        Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::AnonymousIndividual(node),
            ..
        }) => Some(node.0.to_string()),
        _ => None,
    }
}

/// The annotation assertion of `annotation` on the IRI `subject`.
pub fn assertion(subject: &str, annotation: Annotation) -> Component {
    Component::AnnotationAssertion(AnnotationAssertion {
        subject: AnnotationSubject::IRI(Build::new_arc().iri(subject)),
        ann: annotation,
    })
}

/// The import of the ontology `iri`.
pub fn import(iri: &str) -> Component {
    Component::Import(horned_owl::model::Import(Build::new_arc().iri(iri)))
}

/// The imported IRI of `component` if it is an import.
pub fn imported(component: &Component) -> Option<String> {
    match component {
        Component::Import(import) => Some(import.0.to_string()),
        _ => None,
    }
}

/// The ontology annotation `annotation`.
pub fn ontology_annotation(annotation: Annotation) -> Component {
    Component::OntologyAnnotation(OntologyAnnotation(annotation))
}

/// `component` with the axiom annotations `annotations`.
pub fn annotated(component: Component, annotations: Annotations) -> Comp {
    AnnotatedComponent {
        component,
        ann: annotations,
    }
}

/// The sub- and super-property IRIs of a `SubAnnotationPropertyOf` axiom.
pub fn sub_property_of(component: &Component) -> Option<(String, String)> {
    match component {
        Component::SubAnnotationPropertyOf(axiom) => {
            Some((axiom.sub.0.to_string(), axiom.sup.0.to_string()))
        }
        _ => None,
    }
}

/// The ontology annotations of a document's store with property `property`: their values (lexical forms or IRIs).
pub fn ontology_values<'a>(
    store: &'a crate::ComponentStore,
    property: &'a str,
) -> impl Iterator<Item = String> + 'a {
    store
        .by_kind(crate::ComponentKind::OntologyAnnotation)
        .filter_map(move |key| match &store.get(key)?.component {
            Component::OntologyAnnotation(annotation) if &*annotation.0.ap.0 == property => {
                Some(parts(&annotation.0).value)
            }
            _ => None,
        })
}

/// Whether `tag` is well-formed BCP 47, as required by the RDF readers.
pub fn is_language_tag(tag: &str) -> bool {
    oxilangtag::LanguageTag::parse(tag).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_and_build_are_inverse() {
        for value_type in [
            ValueType::Plain,
            ValueType::Language("de".to_owned()),
            ValueType::Datatype("http://www.w3.org/2001/XMLSchema#integer".to_owned()),
            ValueType::Iri,
        ] {
            let annotation = build("http://e/p", "http://e/v", &value_type);
            let parts = parts(&annotation);
            assert_eq!(parts.property, "http://e/p");
            assert_eq!(parts.value, "http://e/v");
            assert_eq!(parts.value_type, value_type);
        }
    }

    #[test]
    fn language_tags_follow_bcp_47_syntax() {
        for tag in ["en", "de-CH-1996", "zh-Hant-TW", "x-private1", "i-klingon"] {
            assert!(is_language_tag(tag), "{tag}");
        }
        for tag in [
            "",
            "p",
            "x",
            "-en",
            "en-",
            "en-a",
            "e n",
            "toolonglanguage",
            "1en",
        ] {
            assert!(!is_language_tag(tag), "{tag}");
        }
    }
}
