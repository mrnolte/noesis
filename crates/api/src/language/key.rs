//! Types the language computations share: which model a result is of, and where a finding is.

use std::sync::{Arc, Weak};

use model::{AxiomId, DocId, Document, Iri, Snapshot};

/// The document versions of a snapshot: a document that changes is another `Arc<Document>`, so two keys are equal
/// exactly when the snapshots hold the same versions. The weak references keep no content, only the addresses from
/// being given to a newer version.
#[derive(Clone, Debug, Default)]
pub(crate) struct ModelKey(Vec<(DocId, Weak<Document>)>);

impl PartialEq for ModelKey {
    fn eq(&self, other: &ModelKey) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(&other.0)
                .all(|((a, v), (b, w))| a == b && Weak::ptr_eq(v, w))
    }
}

impl Eq for ModelKey {}

impl ModelKey {
    /// The key of `snapshot`, in its order of documents.
    pub(crate) fn of(snapshot: &Snapshot) -> ModelKey {
        ModelKey(
            snapshot
                .documents()
                .map(|d| (d.id(), Arc::downgrade(d)))
                .collect(),
        )
    }
}

/// Where a language finding is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Place {
    /// At an axiom.
    Axiom(AxiomId),
    /// At an IRI in a document (an undeclared or misused one).
    Iri(DocId, Iri),
}

/// The documents a language is computed from: a document and its imports closure, the document first.
pub(crate) type Closure = Vec<(DocId, Arc<Document>)>;

#[cfg(test)]
mod tests {
    use model::{Editable, Format, LoadOptions, Workspace, load};

    use super::*;

    #[test]
    fn model_key_changes_with_a_document_version() {
        let options = LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        };
        let parsed = load(b"Ontology(<http://example.org/o>)".as_slice(), &options)
            .unwrap_or_else(|e| panic!("{e}"));
        let mut workspace = Workspace::new();
        let mut change = workspace.change();
        let doc = change.add_document("o.ofn".into(), Editable::default(), parsed);
        let first = change.commit();
        let unchanged = workspace.change().commit();
        assert_eq!(ModelKey::of(&first), ModelKey::of(&unchanged));
        let mut change = workspace.change();
        assert!(change.touch(doc));
        let touched = change.commit();
        assert_ne!(ModelKey::of(&first), ModelKey::of(&touched));
    }
}
