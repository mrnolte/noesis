//! Whether a document may be changed.

use crate::DocId;

/// A document-level read-only reason. Inferred axioms have no document and are handled separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReadOnlyReason {
    /// An imported ontology outside the project.
    OutsideProject,
    /// The file is write-protected in the file system.
    WriteProtected,
    /// A setting locks the document.
    LockedBySetting,
}

impl ReadOnlyReason {
    /// All reasons, in the order [`Editable::reasons`] reports them.
    pub const ALL: [ReadOnlyReason; 3] = [
        ReadOnlyReason::OutsideProject,
        ReadOnlyReason::WriteProtected,
        ReadOnlyReason::LockedBySetting,
    ];

    fn bit(self) -> u8 {
        match self {
            ReadOnlyReason::OutsideProject => 1,
            ReadOnlyReason::WriteProtected => 2,
            ReadOnlyReason::LockedBySetting => 4,
        }
    }
}

/// The set of reasons that make a document read-only; editable when empty (the default).
///
/// Removing one reason leaves the others in force.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Editable {
    reasons: u8,
}

impl Editable {
    /// Whether no reason applies.
    pub fn is_editable(&self) -> bool {
        self.reasons == 0
    }

    /// Whether `reason` applies.
    pub fn contains(&self, reason: ReadOnlyReason) -> bool {
        self.reasons & reason.bit() != 0
    }

    /// The applying reasons, in the order of [`ReadOnlyReason::ALL`].
    pub fn reasons(&self) -> impl Iterator<Item = ReadOnlyReason> + use<> {
        let reasons = *self;
        ReadOnlyReason::ALL
            .into_iter()
            .filter(move |r| reasons.contains(*r))
    }

    /// Adds `reason`.
    pub fn insert(&mut self, reason: ReadOnlyReason) {
        self.reasons |= reason.bit();
    }

    /// Lifts `reason`.
    pub fn remove(&mut self, reason: ReadOnlyReason) {
        self.reasons &= !reason.bit();
    }

    /// `Ok` if editable, else the reasons for document `doc`.
    pub fn check(&self, doc: DocId) -> Result<(), ReadOnly> {
        if self.is_editable() {
            Ok(())
        } else {
            Err(ReadOnly {
                doc,
                reasons: self.reasons().collect(),
            })
        }
    }
}

impl FromIterator<ReadOnlyReason> for Editable {
    fn from_iter<I: IntoIterator<Item = ReadOnlyReason>>(iter: I) -> Editable {
        let mut editable = Editable::default();
        for reason in iter {
            editable.insert(reason);
        }
        editable
    }
}

/// A document is read-only.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{doc} is read-only ({reasons:?})")]
pub struct ReadOnly {
    /// The document.
    pub doc: DocId,
    /// All applying reasons, never empty.
    pub reasons: Vec<ReadOnlyReason>,
}
