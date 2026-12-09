//! The recent changes of the workspace, for rebasing transactions planned on an older revision.

use std::collections::{BTreeSet, VecDeque};

use model::Revision;

use crate::{ChangeSet, Touch};

/// How many revisions the writer remembers. A transaction based on an older revision is rejected as a conflict,
/// since overlaps can no longer be ruled out.
pub const HISTORY: usize = 1024;

/// The change sets of the last [`HISTORY`] revisions, oldest first.
#[derive(Debug, Default)]
pub(crate) struct History {
    entries: VecDeque<(Revision, ChangeSet)>,
}

impl History {
    /// Records the changes that led to `revision`.
    pub(crate) fn record(&mut self, revision: Revision, changed: ChangeSet) {
        if self.entries.len() == HISTORY {
            self.entries.pop_front();
        }
        self.entries.push_back((revision, changed));
    }

    /// The parts of `footprint` changed after `expected`, ordered; `None` if the history does not reach back to
    /// the revision after `expected`.
    pub(crate) fn overlap(
        &self,
        expected: Revision,
        footprint: &BTreeSet<Touch>,
    ) -> Option<Vec<Touch>> {
        let first_needed = expected.raw() + 1;
        match self.entries.front() {
            Some((oldest, _)) if oldest.raw() <= first_needed => {}
            _ => return None,
        }
        let since: Vec<&ChangeSet> = self
            .entries
            .iter()
            .filter(|(revision, _)| *revision > expected)
            .map(|(_, changed)| changed)
            .collect();
        Some(
            footprint
                .iter()
                .filter(|touch| since.iter().any(|changed| changed.touches(touch)))
                .cloned()
                .collect(),
        )
    }
}
