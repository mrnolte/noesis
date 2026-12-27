//! The undo stack of the workspace.
//!
//! The [`Writer`](crate::Writer) owns one stack for the whole workspace and records every applied transaction on
//! it, whoever sent it. Undo and redo move entries between the undo and the redo stack.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use model::{DocId, Document, FileState};
use syntax::{StaleMarks, TextEdit};

use crate::Label;
use crate::save::SavedText;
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
    pub undo: Option<Label>,
    /// The label of the step redo would redo next.
    pub redo: Option<Label>,
    /// How many steps are on the undo stack, including steps without effect that undo will skip.
    pub undo_len: usize,
    /// How many steps are on the redo stack.
    pub redo_len: usize,
    /// How many steps undo reaches back; 0: undo is off.
    pub depth: usize,
    /// The token of the step undo would take next, if it is an external one: its caller does the work
    /// first, then undoes.
    pub undo_external: Option<u64>,
    /// The same for redo.
    pub redo_external: Option<u64>,
}

/// Which stack an operation takes its entry from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The undo stack: the step is undone.
    Undo,
    /// The redo stack: the step is redone.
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

/// What a document was last read or written as: the version, its text and the state of its file.
#[derive(Clone, Debug)]
pub(crate) struct SavedBase {
    pub(crate) version: Arc<Document>,
    pub(crate) text: Option<SavedText>,
    pub(crate) file: FileState,
}

/// The base of a document a step brings back. A merge makes the file on disk the base; undone, the document does not
/// hold what the file has any more, so the base from before it counts again and the file is one changed by others, also
/// if the merge was saved: writing over what the other program wrote needs the user's word. Redone, it takes its base
/// again unless the document was saved since ([`UndoStack::forget_redone_bases`]).
#[derive(Clone, Debug)]
pub(crate) struct BaseStep {
    /// The document.
    pub(crate) doc: DocId,
    /// The base to bring back.
    pub(crate) base: SavedBase,
}

/// What an undo or redo step restores beyond its commands.
#[derive(Clone, Debug, Default)]
pub(crate) struct Restore {
    /// The text changes back, in the order to replay them (the newest input of a merged step first).
    pub(crate) text: Vec<TextStep>,
    /// The stale components of the documents with input, in the state the step restores.
    pub(crate) stale: Vec<(DocId, StaleMarks)>,
    /// Whether the texts must become exactly what `text` makes them. Otherwise a text it does not fit is written anew
    /// from the commands.
    pub(crate) exact: bool,
    /// The base of the document of a merge.
    pub(crate) base: Option<Box<BaseStep>>,
}

/// One undo or redo step.
#[derive(Debug)]
pub(crate) struct Entry {
    /// Applied on the latest revision, it undoes (or redoes) the step; never sets the current ontology.
    pub(crate) inverse: Transaction,
    /// What the step restores beyond its commands.
    pub(crate) restore: Restore,
    /// The documents the step changes.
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
            // A step may change a text and leave the model as it was, and a merge only the base.
            .chain(restore.text.iter().map(|step| step.doc))
            .chain(restore.base.iter().map(|step| step.doc))
            .collect();
        Entry {
            inverse,
            restore,
            documents,
            external: None,
        }
    }

    /// An external step named `label`.
    pub(crate) fn external(label: Label, token: u64) -> Entry {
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
    /// The tokens of the external steps dropped since they were last taken: their owner lets go of what it keeps
    /// for them, and takes them after each change of the stacks.
    dropped: Vec<u64>,
    /// The external step whose caller is doing its work: never dropped meanwhile, its end decides.
    reserved: Option<u64>,
}

impl Default for UndoStack {
    fn default() -> UndoStack {
        UndoStack {
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            depth: DEFAULT_UNDO_DEPTH,
            open: None,
            dropped: Vec::new(),
            reserved: None,
        }
    }
}

impl UndoStack {
    /// Records a new step: merges it into the open group or pushes it, and clears the redo stack. `compact` may
    /// shorten the commands of a merged step. Returns whether it went into the open group.
    pub(crate) fn record(
        &mut self,
        entry: Entry,
        coalesce: Option<Coalesce>,
        compact: impl FnOnce(&mut Vec<Command>),
    ) -> bool {
        let redo = std::mem::take(&mut self.redo);
        self.forget_entries(redo);
        if self.depth == 0 {
            self.open = None;
            self.forget_entries([entry]);
            return false;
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
            return true;
        }
        self.push(Side::Undo, entry);
        self.open = coalesce.map(|input| Group {
            key: input.key,
            last: input.at,
        });
        false
    }

    /// Whether the top entry of `side` is an external step.
    pub(crate) fn top_is_external(&self, side: Side) -> bool {
        self.stack(side)
            .back()
            .is_some_and(|entry| entry.external.is_some())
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
        let excess = stack.len().saturating_sub(depth);
        let trimmed: Vec<Entry> = stack.drain(..excess).collect();
        self.forget_entries(trimmed);
    }

    /// Empties both stacks; the depth stays.
    /// A reservation ends with the history: its end then only lets go of the step.
    pub(crate) fn clear(&mut self) {
        let undo = std::mem::take(&mut self.undo);
        let redo = std::mem::take(&mut self.redo);
        self.forget_entries(undo.into_iter().chain(redo));
        self.reserved = None;
        self.open = None;
    }

    /// Notes the external steps among `entries`, which go; the reserved one is noted when its work ends.
    pub(crate) fn forget_entries(&mut self, entries: impl IntoIterator<Item = Entry>) {
        let reserved = self.reserved;
        self.dropped.extend(
            entries
                .into_iter()
                .filter_map(|entry| entry.external)
                .filter(|token| Some(*token) != reserved),
        );
    }

    /// Reserves the top entry of `side` if it is an external step and none is reserved: its token and label.
    pub(crate) fn reserve_external(&mut self, side: Side) -> Option<(u64, Label)> {
        if self.reserved.is_some() {
            return None;
        }
        let top = self.stack_mut(side).back()?;
        let token = top.external?;
        let label = top.inverse.label.clone();
        self.reserved = Some(token);
        Some((token, label))
    }

    /// The tokens of the external steps dropped since the last call.
    pub(crate) fn take_dropped(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.dropped)
    }

    /// Ends the reservation of the external step `token` from `side`. `done`: its caller did its work, and it moves to
    /// the other side, only from the top: below a newer step it goes, for that step came after its work. Gone from
    /// the redo side (a new step cleared it while its work was redone), it goes onto the undo side as `label`: its
    /// work is done and can be undone. Not done, it stays where it is; dropped meanwhile, it goes now.
    pub(crate) fn finish_external(&mut self, side: Side, token: u64, label: &Label, done: bool) {
        // A history started anew meanwhile has nothing of it.
        if self.reserved != Some(token) {
            self.dropped.push(token);
            return;
        }
        self.reserved = None;
        let held = |stack: &VecDeque<Entry>| stack.iter().any(|e| e.external == Some(token));
        if !done {
            if !held(&self.undo) && !held(&self.redo) {
                self.dropped.push(token);
            }
            return;
        }
        self.open = None;
        let stack = self.stack_mut(side);
        let at = stack.iter().position(|entry| entry.external == Some(token));
        let top = stack.len().checked_sub(1);
        match at {
            Some(at) if Some(at) == top => {
                if let Some(entry) = stack.pop_back() {
                    self.push(side.other(), entry);
                }
            }
            Some(at) => {
                if let Some(entry) = stack.remove(at) {
                    self.forget_entries([entry]);
                }
            }
            None if side == Side::Redo => {
                self.push(Side::Undo, Entry::external(label.clone(), token));
            }
            None => self.dropped.push(token),
        }
    }

    pub(crate) fn depth(&self) -> usize {
        self.depth
    }

    /// Sets the depth; each stack keeps the `depth` entries nearest to the present.
    pub(crate) fn set_depth(&mut self, depth: usize) {
        self.depth = depth;
        let mut trimmed = Vec::new();
        for stack in [&mut self.undo, &mut self.redo] {
            let excess = stack.len().saturating_sub(depth);
            trimmed.extend(stack.drain(..excess));
        }
        self.forget_entries(trimmed);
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

    /// `doc` was saved: no step to redo brings back the base of a merge undone before. One that would do nothing else
    /// goes.
    pub(crate) fn forget_redone_bases(&mut self, doc: DocId) {
        self.redo.retain_mut(|entry| {
            if entry.restore.base.take_if(|step| step.doc == doc).is_none() {
                return true;
            }
            let texts = &entry.restore.text;
            !entry.inverse.commands.is_empty() || texts.iter().any(|step| !step.edits.is_empty())
        });
    }

    /// The documents the steps to redo change.
    pub(crate) fn redo_documents(&self) -> BTreeSet<DocId> {
        let documents = self.redo.iter().flat_map(|entry| &entry.documents);
        documents.copied().collect()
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
            depth: self.depth,
            undo_external: self.undo.back().and_then(|entry| entry.external),
            redo_external: self.redo.back().and_then(|entry| entry.external),
        }
    }

    fn stack(&self, side: Side) -> &VecDeque<Entry> {
        match side {
            Side::Undo => &self.undo,
            Side::Redo => &self.redo,
        }
    }

    fn stack_mut(&mut self, side: Side) -> &mut VecDeque<Entry> {
        match side {
            Side::Undo => &mut self.undo,
            Side::Redo => &mut self.redo,
        }
    }
}

impl logging::LogValue for Side {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Side::Undo => "undo",
            Side::Redo => "redo",
        })
    }
}
