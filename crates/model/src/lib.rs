//! Domain model: workspace, documents, axiom ids, provenance and snapshots; the only wrapper around Horned-OWL.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

pub mod annotation;
pub mod declarations;
pub mod diff;
pub mod document;
pub mod editable;
pub mod facts;
pub mod file;
pub mod format;
pub mod frame;
pub mod graph;
pub mod hierarchy;
pub mod id;
mod keyset;
pub mod kinds;
pub mod label;
pub mod language;
pub mod load;
pub mod manchester;
pub mod names;
pub mod owlapi;
pub mod prefixes;
pub mod rdf;
pub mod reading;
pub mod revision;
pub mod serialize;
pub mod snapshot;
pub mod spanned;
pub mod store;
pub mod tokens;
pub mod vocab;
pub mod wellformed;
pub mod workspace;

pub use declarations::{MissingDeclarations, missing_declarations};
pub use diff::{ApplyError, Changed, DocDiff, MatchStage, diff, diff_located, diff_scoped};
pub use document::Document;
pub use editable::{Editable, ReadOnly, ReadOnlyReason};
pub use file::{ContentHash, Encoding, FileState, LineEnd, OutsideEncoding};
pub use format::{Format, detect};
pub use horned_owl::model::NamedOWLEntityKind as EntityKind;
pub use horned_owl::model::{ArcStr, ComponentKind, Kinded};
pub use id::{AxiomId, AxiomKey, DocId};
pub use kinds::{is_logical, kind_name};
pub use load::{
    HornedTriples, LoadError, LoadOptions, ParsedOntology, Unmapped, load, load_pieces,
    load_triples,
};
pub use prefixes::Prefixes;
pub use revision::Revision;
pub use serialize::{
    ReadBack, SerializeError, Written, describe, functional, functional_text, read_back, serialize,
};
pub use snapshot::Snapshot;
pub use store::{
    ComponentStore, InvariantError, StoreError, annotated_key, component_iris, component_key,
    declared,
};
pub use tokens::Token;
pub use workspace::{Change, Workspace};

/// An IRI with shared (`Arc`) string storage.
pub type Iri = horned_owl::model::IRI<ArcStr>;

/// The IRI `text`, as is (not checked).
pub fn iri(text: &str) -> Iri {
    horned_owl::model::Build::new_arc().iri(text)
}

/// One component of an ontology (axiom, declaration, ontology id, import, ontology annotation) with its
/// annotations.
pub type Comp = horned_owl::model::AnnotatedComponent<ArcStr>;

/// A component without its annotations.
pub type Component = horned_owl::model::Component<ArcStr>;

/// An annotation (property and value, possibly annotated itself).
pub type Annotation = horned_owl::model::Annotation<ArcStr>;
/// The annotations of a component or of an annotation: a compact sorted set (our Horned-OWL variant).
pub type Annotations = horned_owl::model::AnnotationSet<ArcStr>;

/// The ontology IRI and version IRI of a document.
pub type OntologyId = horned_owl::model::OntologyID<ArcStr>;

/// Whether `component` is an ontology id without IRI and version IRI.
pub fn is_empty_header(component: &Component) -> bool {
    matches!(component, Component::OntologyID(id) if id.iri.is_none() && id.viri.is_none())
}

/// Whether `comp` needs no place in a written document, so that no writer must keep it: the document IRI, or an
/// ontology id without IRIs and annotations, which says nothing and has no form in RDF.
pub fn says_nothing(comp: &Comp) -> bool {
    comp.kind() == ComponentKind::DocIRI
        || (is_empty_header(&comp.component) && comp.ann.is_empty())
}
