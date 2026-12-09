//! Source input becomes model changes while retaining components in broken regions as stale.
//!
//! An input is one text edit. Both sides of it use the same `analyze`: the planner ([`reparse`], on a snapshot,
//! off the writer thread) reads the changed text and diffs it against the model; the writer
//! ([`input_document`]) applies the edit with the planned model changes and checks that the text carries the
//! model.
//!
//! - Turtle first reads connected statement groups with declaration context, falling back to the whole
//!   document when needed. Manchester is read block by block; only the blocks the edit touches
//!   are read again, unless the prefixes or the `DataProperty:`/`Datatype:` frames change.
//! - A region that does not read ([`Broken`]: a syntax error, a block that does not evaluate) contributes nothing;
//!   the components it held stay in the model as stale ones until it reads again. Horned-OWL learns
//!   their declarations as if imported, so the rest of the document reads as before.
//! - Horned-OWL may reject a Turtle text as a whole although every block parses (an `owl:Axiom` it cannot map).
//!   Then the planner looks for the statements without which it reads, by bisection, and they count as
//!   broken too: rejected blocks. The writer does not run Horned-OWL; it takes them from the input.

mod broken;
mod plan;
mod read;
mod turtle;
mod write;

pub use broken::readable_text;
pub(crate) use broken::{broken_regions, overlapping};
pub use plan::reparse;
pub use read::{
    LoadingTree, read_functional_pending, read_loading_pending, read_tolerant, read_tree,
    read_tree_pending,
};
pub use write::{DocumentInput, input_document};

use plan::Analysis;

use std::collections::BTreeSet;
use std::ops::Range;

use model::{AxiomKey, DocDiff, LoadError};

use crate::write::{PrefixChange, TextEdit};
use crate::{EditError, ParseError, SyntaxLanguage};

/// The model changes an input makes, planned on a snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reparsed {
    /// The diff of the components: unchanged ones keep their keys, stale ones stay.
    pub diff: DocDiff,
    /// Prefixes the input declares, changes or removes, against the document's prefix table.
    pub prefixes: Vec<PrefixChange>,
    /// The blocks of the new text Horned-OWL rejects although they parse, as byte ranges (Turtle).
    pub rejected: Vec<Range<usize>>,
}

/// Why an input could not be planned.
#[derive(Debug, thiserror::Error)]
pub enum ReparseError {
    /// The edit does not fit the text.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// Horned-OWL rejects the readable part of the text although no region is broken for the syntax layer.
    #[error("the text does not read: {0}")]
    Unreadable(String),
    /// Input in the source text of this language is not supported (RDF/XML is read-only in the source view; its
    /// text follows the model).
    #[error("input in the {0} source text is not supported")]
    Unsupported(SyntaxLanguage),
}

/// Why a text could not be read with [`read_tolerant`].
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// The parser failed.
    #[error(transparent)]
    Parse(#[from] ParseError),
    /// Horned-OWL rejects the readable part of the text.
    #[error(transparent)]
    Load(#[from] LoadError),
}

/// What planning an input found out: the analysis of the edit and, for Turtle read block by
/// block, the statements read and the components found in them. The writer takes it instead of working it out again
/// ([`input_document`]) if it is for the same text, edit and rejected statements; the caller checks the text.
pub struct InputPlan {
    edit: TextEdit,
    rejected: Vec<Range<usize>>,
    analysis: Analysis,
    group: Option<GroupPlan>,
}

/// Turtle read block by block: the statements read (indices of the new blocks) and the keys of the components of
/// the document read from them.
pub(crate) struct GroupPlan {
    blocks: BTreeSet<usize>,
    found: Vec<AxiomKey>,
}

impl InputPlan {
    /// Whether the plan is for the input `edit` with the rejected statements `rejected`.
    pub fn fits(&self, edit: &TextEdit, rejected: &[Range<usize>]) -> bool {
        self.edit == *edit && self.rejected == rejected
    }
}

impl std::fmt::Debug for InputPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InputPlan")
            .field("edit", &self.edit.range)
            .field("group", &self.group.as_ref().map(|g| g.blocks.len()))
            .finish_non_exhaustive()
    }
}
