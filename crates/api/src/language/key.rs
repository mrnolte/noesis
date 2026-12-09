//! Types the language computations share: which model a result is of, and where a finding is.

use std::sync::Arc;

use model::{AxiomId, DocId, Document, Iri, Snapshot};

/// The document versions of a snapshot, each by the address of its `Arc<Document>`: a document that changes, changes
/// its address, so two keys are equal exactly when the snapshots hold the same versions.
///
/// An address names a version only while that version lives. Whoever keeps a key to compare it later also keeps the
/// documents it names (the findings their `Arc`s, a language its versions); otherwise a freed address could be taken
/// by a newer version and compare equal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ModelKey(Vec<(DocId, usize)>);

impl ModelKey {
    /// The key of `snapshot`, in its order of documents.
    pub(crate) fn of(snapshot: &Snapshot) -> ModelKey {
        ModelKey(
            snapshot
                .documents()
                .map(|d| (d.id(), Arc::as_ptr(d) as usize))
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
