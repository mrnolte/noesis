//! The labels of entities: the literal values of annotation assertions on
//! an IRI with one of the properties names come from (`rdfs:label`, `skos:prefLabel` or others the settings name).
//! Which one a name shows is the API's choice (by property and language).

use horned_owl::model::{
    AnnotationAssertion, AnnotationSubject, AnnotationValue, ComponentKind, Literal,
};

use crate::{Comp, Component, ComponentStore, Iri};

/// `skos:prefLabel`.
pub const SKOS_PREF_LABEL: &str = "http://www.w3.org/2004/02/skos/core#prefLabel";

/// One label of an IRI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label<'a> {
    /// The IRI it names.
    pub subject: &'a Iri,
    /// The IRI of the property it comes from.
    pub property: &'a str,
    /// Its text.
    pub text: &'a str,
    /// Its language tag; `None` for a literal without one (also one with a datatype).
    pub lang: Option<&'a str>,
}

/// The label `comp` gives, if it is an assertion of a literal on an IRI with one of `properties`.
pub fn label<'a>(comp: &'a Comp, properties: &[&str]) -> Option<Label<'a>> {
    let Component::AnnotationAssertion(AnnotationAssertion {
        subject: AnnotationSubject::IRI(subject),
        ann,
    }) = &comp.component
    else {
        return None;
    };
    let property: &str = ann.ap.0.as_ref();
    if !properties.contains(&property) {
        return None;
    }
    let AnnotationValue::Literal(literal) = &ann.av else {
        return None;
    };
    let (text, lang) = match literal {
        Literal::Simple { literal } | Literal::Datatype { literal, .. } => (literal, None),
        Literal::Language { literal, lang } => (literal, Some(lang.as_str())),
    };
    Some(Label {
        subject,
        property,
        text,
        lang,
    })
}

/// All labels with one of `properties` in `store`.
pub fn labels<'a>(
    store: &'a ComponentStore,
    properties: &'a [&'a str],
) -> impl Iterator<Item = Label<'a>> {
    store
        .by_kind(ComponentKind::AnnotationAssertion)
        .filter_map(|key| store.get(key))
        .filter_map(move |comp| label(comp, properties))
}

/// The labels of `iri` with one of `properties` in `store`.
pub fn labels_of<'a>(
    store: &'a ComponentStore,
    iri: &'a Iri,
    properties: &'a [&'a str],
) -> impl Iterator<Item = Label<'a>> {
    store
        .by_iri(iri)
        .filter_map(|key| store.get(key))
        .filter_map(move |comp| label(comp, properties))
        .filter(move |label| label.subject == iri)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vocab::RDFS_LABEL;
    use crate::{Format, LoadOptions, load};

    fn store(text: &str) -> ComponentStore {
        let options = LoadOptions {
            format: Some(Format::Turtle),
            ..LoadOptions::default()
        };
        let parsed = load(text.as_bytes(), &options).unwrap_or_else(|e| panic!("{e}"));
        ComponentStore::from_components(parsed.components).0
    }

    #[test]
    fn labels_of_an_iri() {
        let store = store(
            r#"@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix skos: <http://www.w3.org/2004/02/skos/core#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
skos:prefLabel a owl:AnnotationProperty .
:A a owl:Class ; rdfs:label "membrane"@en , "Membran"@de ; skos:prefLabel "plain"^^xsd:string ;
   rdfs:comment "not a label" ; rdfs:label :B .
:B a owl:Class ; rdfs:label "b" .
"#,
        );
        let a = crate::iri("http://e/A");
        let both = [RDFS_LABEL, SKOS_PREF_LABEL];
        let mut found: Vec<_> = labels_of(&store, &a, &both)
            .map(|l| (l.property, l.text.to_owned(), l.lang.map(str::to_owned)))
            .collect();
        found.sort();
        assert_eq!(
            found,
            vec![
                (RDFS_LABEL, "Membran".to_owned(), Some("de".to_owned())),
                (RDFS_LABEL, "membrane".to_owned(), Some("en".to_owned())),
                (SKOS_PREF_LABEL, "plain".to_owned(), None),
            ]
        );
        assert_eq!(labels(&store, &both).count(), 4);
        // Settings may select any annotation property.
        let comment = ["http://www.w3.org/2000/01/rdf-schema#comment"];
        assert_eq!(labels(&store, &comment).count(), 1);
    }
}
