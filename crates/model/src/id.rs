//! Identifiers of documents and axioms.

use std::fmt;

/// Session-local document identity, preserved across file renames and never reissued after commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocId(u32);

impl DocId {
    /// Reconstructs an API-supplied ID without checking whether the document exists.
    pub fn from_raw(raw: u32) -> DocId {
        DocId(raw)
    }

    /// The id's number.
    pub fn raw(self) -> u32 {
        self.0
    }
}

impl fmt::Display for DocId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "doc#{}", self.0)
    }
}

/// A component within one document's [`ComponentStore`](crate::ComponentStore).
///
/// Keys increase in insertion order and are never reissued, allowing undo to restore removed keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AxiomKey(u64);

impl AxiomKey {
    /// The key with the number `raw`.
    pub fn from_raw(raw: u64) -> AxiomKey {
        AxiomKey(raw)
    }

    /// The key's number.
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// A component of the workspace: its document and its key there.
///
/// The id survives editing the component (`ReplaceComponent`), not deleting it; undoing a deletion brings it
/// back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AxiomId {
    /// The document holding the component.
    pub doc: DocId,
    /// The key in that document's store.
    pub key: AxiomKey,
}

impl logging::LogValue for DocId {
    fn log(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
