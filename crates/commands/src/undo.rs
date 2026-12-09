//! The undo stack of the workspace.
//!
//! The [`Writer`](crate::Writer) owns one stack for the whole workspace and records every applied transaction on
//! it, whoever sent it. Undo and redo move entries between the undo and the redo stack.

use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use model::DocId;
use syntax::{StaleMarks, TextEdit};

use crate::{Command, Transaction};

/// How many steps undo reaches back unless set otherwise.
pub const DEFAULT_UNDO_DEPTH: usize = 500;

/// The longest pause after an input that still lets the next input merge into the same undo step; a longer pause
/// starts a new one.
pub const COALESCE_PAUSE: Duration = Duration::from_secs(1);

/// Marks a transaction as input in the source view, which merges with the input before it into one undo step.
///
/// Inputs merge if the undo step of the previous one is still on top and open, the keys are equal and at most
/// [`COALESCE_PAUSE`] passed since the previous input. Any other undo step, undo, redo and
/// [`forget_undo`](crate::Writer::forget_undo) close the open step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coalesce {
    /// Chosen by the caller, e.g. tab and line: only inputs under the same key merge, so a new line is a new key.
    pub key: String,
    /// When the input happened. The writer never reads the clock; an input earlier than the previous one counts
    /// as no pause.
    pub at: Instant,
}

/// What the undo menu shows ("Undo Rename …").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UndoState {
    /// The label of the step undo would undo next.
    pub undo: Option<String>,
    /// The label of the step redo would redo next.
    pub redo: Option<String>,
    /// How many steps are on the undo stack, including steps without effect that undo will skip.
    pub undo_len: usize,
    /// How many steps are on the redo stack.
    pub redo_len: usize,
    /// The token of the step undo would take next, if it is an external one: its caller does the work
    /// first, then undoes.
    pub undo_external: Option<u64>,
    /// The same for redo.
    pub redo_external: Option<u64>,
}

/// Which stack an operation takes its entry from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Undo,
    Redo,
}

impl Side {
    /// The stack the entry goes to once its step is applied.
    pub(crate) fn other(self) -> Side {
        match self {
            Side::Undo => Side::Redo,
            Side::Redo => Side::Undo,
        }
    }
}

/// The text change of one document in an undo step: on the text whose hash is `after` (the
/// text the step left), `edits` bring back the text before the step byte for byte.
#[derive(Clone, Debug)]
pub(crate) struct TextStep {
    /// The document.
    pub(crate) doc: DocId,
    /// The fingerprint of the text the step left.
    pub(crate) after: syntax::Fingerprint,
    /// The edits back, sorted and apart.
    pub(crate) edits: Vec<TextEdit>,
}

/// What an undo or redo step restores beyond its commands.
#[derive(Clone, Debug, Default)]
pub(crate) struct Restore {
    /// The text changes back, in the order to replay them (the newest input of a merged step first).
    pub(crate) text: Vec<TextStep>,
    /// The stale components of the documents with input, in the state the step restores.
    pub(crate) stale: Vec<(DocId, StaleMarks)>,
}

/// One undo or redo step.
#[derive(Debug)]
pub(crate) struct Entry {
    /// Applied on the latest revision, it undoes (or redoes) the step; never sets the current ontology.
    pub(crate) inverse: Transaction,
    /// What the step restores beyond its commands.
    pub(crate) restore: Restore,
    /// The documents `inverse` changes.
    documents: BTreeSet<DocId>,
    /// The token of an external step; its `inverse` has no commands.
    pub(crate) external: Option<u64>,
}

impl Entry {
    /// The step that applying `inverse` takes; `SetCurrentOntology` is left out, since undo and redo never
    /// change the current ontology. `restore` brings back the source texts byte for byte as
    /// long as nothing else changed them, and the stale components.
    pub(crate) fn new(mut inverse: Transaction, restore: Restore) -> Entry {
        inverse.commands.retain(Command::is_undoable);
        let documents = inverse
            .commands
            .iter()
            .flat_map(Command::written_documents)
            .collect();
        Entry {
            inverse,
            restore,
            documents,
            external: None,
        }
    }

    /// An external step named `label`.
    pub(crate) fn external(label: String, token: u64) -> Entry {
        Entry {
            inverse: Transaction {
                label,
                commands: Vec::new(),
                expected: model::Revision::default(),
            },
            restore: Restore::default(),
            documents: BTreeSet::new(),
            external: Some(token),
        }
    }
}

/// The input step on top of the undo stack that the next input may merge with.
#[derive(Debug)]
struct Group {
    key: String,
    last: Instant,
}

/// The undo and redo stacks; the top of each is at the back.
#[derive(Debug)]
pub(crate) struct UndoStack {
    undo: VecDeque<Entry>,
    redo: VecDeque<Entry>,
    depth: usize,
    /// The group of the top undo entry while it is open.
    open: Option<Group>,
}

impl Default for UndoStack {
    fn default() -> UndoStack {
        UndoStack {
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            depth: DEFAULT_UNDO_DEPTH,
            open: None,
        }
    }
}

impl UndoStack {
    /// Records a new step: merges it into the open group or pushes it, and clears the redo stack. `compact` may
    /// shorten the commands of a merged step.
    pub(crate) fn record(
        &mut self,
        entry: Entry,
        coalesce: Option<Coalesce>,
        compact: impl FnOnce(&mut Vec<Command>),
    ) {
        self.redo.clear();
        if self.depth == 0 {
            self.open = None;
            return;
        }
        if let Some(input) = &coalesce
            && let Some(group) = &mut self.open
            && group.key == input.key
            && input.at.saturating_duration_since(group.last) <= COALESCE_PAUSE
            && let Some(top) = self.undo.back_mut()
        {
            // The newest input is undone first; the label of the first input stays.
            let mut commands = entry.inverse.commands;
            commands.append(&mut top.inverse.commands);
            compact(&mut commands);
            top.inverse.commands = commands;
            // The merged step goes back to the state before the first input: its stale components stay.
            let mut text = entry.restore.text;
            text.append(&mut top.restore.text);
            top.restore.text = text;
            top.documents.extend(entry.documents);
            group.last = input.at;
            return;
        }
        self.push(Side::Undo, entry);
        self.open = coalesce.map(|input| Group {
            key: input.key,
            last: input.at,
        });
    }

    /// Takes the top entry of `side`, closing the open group.
    pub(crate) fn pop(&mut self, side: Side) -> Option<Entry> {
        self.open = None;
        self.stack_mut(side).pop_back()
    }

    /// Puts `entry` on top of `side`; the bottom entry goes if the stack is full.
    pub(crate) fn push(&mut self, side: Side, entry: Entry) {
        let depth = self.depth;
        let stack = self.stack_mut(side);
        stack.push_back(entry);
        while stack.len() > depth {
            stack.pop_front();
        }
    }

    /// Empties both stacks; the depth stays.
    pub(crate) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.open = None;
    }

    pub(crate) fn depth(&self) -> usize {
        self.depth
    }

    /// Sets the depth; each stack keeps the `depth` entries nearest to the present.
    pub(crate) fn set_depth(&mut self, depth: usize) {
        self.depth = depth;
        for stack in [&mut self.undo, &mut self.redo] {
            let excess = stack.len().saturating_sub(depth);
            stack.drain(..excess);
        }
        if self.undo.is_empty() {
            self.open = None;
        }
    }

    /// Removes every entry that changes one of `docs` and returns how many; closes the open group.
    ///
    /// A removed entry stays in effect (or out of effect, on the redo stack) in all its documents, so entries
    /// beyond it that change one of those can no longer be applied either and go too.
    pub(crate) fn forget(&mut self, docs: &BTreeSet<DocId>) -> usize {
        self.forget_documents(docs).0
    }

    /// Like [`forget`](Self::forget); also returns the documents of the removed steps.
    pub(crate) fn forget_documents(&mut self, docs: &BTreeSet<DocId>) -> (usize, BTreeSet<DocId>) {
        self.open = None;
        let mut removed = 0;
        let mut touched = BTreeSet::new();
        for stack in [&mut self.undo, &mut self.redo] {
            let mut affected = docs.clone();
            let mut kept = VecDeque::with_capacity(stack.len());
            // From the top, i.e. from the present outwards.
            while let Some(entry) = stack.pop_back() {
                if entry.documents.is_disjoint(&affected) {
                    kept.push_front(entry);
                } else {
                    affected.extend(&entry.documents);
                    touched.extend(&entry.documents);
                    removed += 1;
                }
            }
            *stack = kept;
        }
        (removed, touched)
    }

    /// The top undo entry.
    #[cfg(test)]
    pub(crate) fn top(&self) -> Option<&Entry> {
        self.undo.back()
    }

    pub(crate) fn state(&self) -> UndoState {
        let label = |stack: &VecDeque<Entry>| stack.back().map(|entry| entry.inverse.label.clone());
        UndoState {
            undo: label(&self.undo),
            redo: label(&self.redo),
            undo_len: self.undo.len(),
            redo_len: self.redo.len(),
            undo_external: self.undo.back().and_then(|entry| entry.external),
            redo_external: self.redo.back().and_then(|entry| entry.external),
        }
    }

    fn stack_mut(&mut self, side: Side) -> &mut VecDeque<Entry> {
        match side {
            Side::Undo => &mut self.undo,
            Side::Redo => &mut self.redo,
        }
    }
}
