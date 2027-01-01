//! The order in which the views show rows, as the settings say: the user's own, or that of the documents. In the
//! user's own order annotations stand by their property, those the settings list first, and everything else by its
//! text. Every view asks [`Order`] and sorts by the text what it gives the same place. Only what shows depends on it:
//! no text of a document, no path of an annotation, and not which name, document or problem counts.

use model::annotation::of_component;
use model::vocab::{OWL, RDF, RDFS};
use model::{Annotation, AxiomKey, Component};
use settings::options::{EDITOR_ANNOTATION_ORDER, EDITOR_ROW_ORDER};
use settings::{Settings, options};
use syntax::SourceText;

use super::name::property_iri;

/// The place of a row among those of its group; rows with the same place follow by their text.
pub(crate) type Place = (usize, usize, usize);

/// Namespaces that entries of `editor.annotation_order` may shorten, whatever prefixes a document has.
const SHORT: [(&str, &str); 6] = [
    ("rdfs", RDFS),
    ("skos", "http://www.w3.org/2004/02/skos/core#"),
    ("dcterms", "http://purl.org/dc/terms/"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("owl", OWL),
    ("rdf", RDF),
];

/// The property an entry of `editor.annotation_order` names: a full IRI, with or without `<>`, or a name with one of
/// the prefixes [`SHORT`]; `None` for an entry that names none.
pub(crate) fn property(entry: &str) -> Option<String> {
    let entry = entry.trim();
    if let Some((prefix, local)) = entry.split_once(':')
        && let Some((_, namespace)) = SHORT.iter().find(|(short, _)| *short == prefix)
        && !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Some(format!("{namespace}{local}"));
    }
    property_iri(entry)
}

/// The order the settings give.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    /// The rows follow the documents.
    document: bool,
    /// The properties whose annotations come first in the user's own order.
    properties: Vec<String>,
}

impl Order {
    /// The order `settings` give. Entries that name no property are left out (the settings file shows them as
    /// problems); without any, annotations stand by their text alone.
    pub(crate) fn from_settings(settings: &Settings) -> Order {
        Order {
            document: settings.get(&EDITOR_ROW_ORDER) == options::RowOrder::Document,
            properties: settings
                .get(&EDITOR_ANNOTATION_ORDER)
                .iter()
                .filter_map(|entry| property(entry))
                .collect(),
        }
    }

    /// Whether the rows follow the documents, so that moving one moves it in its text.
    pub(crate) fn follows_document(&self) -> bool {
        self.document
    }

    /// The place of the row of `component`, `key` in the document with the text `source`, the `nth` of those the view
    /// shows. In the order of the documents, what the text does not place comes last of its document.
    pub(crate) fn place(
        &self,
        nth: usize,
        source: Option<&SourceText>,
        key: AxiomKey,
        component: &Component,
    ) -> Place {
        if self.document {
            let at = source.and_then(|source| syntax::position(source, key));
            let (block, offset) = at.unwrap_or((usize::MAX, usize::MAX));
            return (nth, block, offset);
        }
        (0, of_component(component).map_or(0, |a| self.rank(a)), 0)
    }

    /// The place of `annotation` among others: that of its property in the list, or after all of the list. In the
    /// order of the documents every annotation has the same.
    pub(crate) fn rank(&self, annotation: &Annotation) -> usize {
        if self.document {
            return 0;
        }
        let property: &str = &annotation.ap.0;
        self.properties
            .iter()
            .position(|p| p == property)
            .unwrap_or(self.properties.len())
    }
}
