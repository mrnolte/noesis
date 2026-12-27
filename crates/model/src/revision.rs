//! Revisions of the workspace.

use std::fmt;

/// Workspace version, starting at zero and increasing with each commit. Responses carry it to identify stale
/// results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(u64);

impl Revision {
    /// The revision with the number `raw`.
    pub fn from_raw(raw: u64) -> Revision {
        Revision(raw)
    }

    /// The revision's number.
    pub fn raw(self) -> u64 {
        self.0
    }

    /// The revision after this one.
    pub(crate) fn next(self) -> Revision {
        Revision(self.0 + 1)
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "rev#{}", self.0)
    }
}

impl logging::LogValue for Revision {
    fn log(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
