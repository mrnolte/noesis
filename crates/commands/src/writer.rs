//! The single writer of the workspace: atomic transactions with labels and inverses, conflict checks against the
//! revision they were planned on, one undo stack, and immutable snapshots for readers.

use std::cell::LazyCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;
use std::sync::{Arc, PoisonError, RwLock};

use camino::Utf8PathBuf;
use model::{
    AxiomId, Change, DocId, Document, Editable, FileState, ParsedOntology, Prefixes, ReadOnly,
    ReadOnlyReason, Revision, Snapshot, Workspace,
};
use syntax::{
    DocChange, Fingerprint, LoadedSource, PendingSource, PrefixChange, SourceText, Sources, Text,
    TextEdit, Written,
};

use crate::Label;
use crate::apply::{self, Move, Progress};
use crate::history::History;
use crate::input::{InputHint, PlannedInput};
use crate::merge;
use crate::save::{SaveJob, SaveRecord, SavedText};
use crate::undo::{BaseStep, Entry, Restore, SavedBase, Side, TextStep, UndoStack};
use crate::{
    Accept, Applied, ChangeSet, Coalesce, Command, ConflictCause, ExternalApplied, ExternalChange,
    ExternalRejection, Rejection, Touch, Transaction, UndoState, Unsaved, Violation, ViolationKind,
};

/// A document as last read or written. One without source text is clean when its content equals this version again.
#[derive(Clone, Debug)]
pub(crate) struct Saved {
    version: Arc<Document>,
    /// The first revision with this base ([`merge::Base`]).
    since: Revision,
}

/// Owns the only [`Workspace`] and applies transactions to it one after the other.
///
/// It runs on the writer thread, which `api` starts. Readers on other threads take snapshots from
/// [`Snapshots`]; each applied transaction publishes the next one, together with the source texts of the same
/// revision. It keeps the one undo stack of the workspace:
/// every transaction it applies is an undo step, whoever sent it. It keeps the dirty flag of each
/// document up to date.
pub struct Writer {
    ws: Workspace,
    history: History,
    published: Snapshots,
    undo: UndoStack,
    sources: Sources,
    /// Each document as last read or written.
    saved: BTreeMap<DocId, Saved>,
    /// Each source text as last read or written: a document with a source text is clean when it has this one again.
    saved_texts: BTreeMap<DocId, SavedText>,
    /// The documents whose source text is still being mapped: commands on them are refused.
    pending: BTreeSet<DocId>,
    /// The import closure of a document, whose declarations count for writing it.
    imports: ImportClosure,
    /// Whether the step applied last went into the undo step before it.
    joined: bool,
}

/// The documents whose declarations count for writing `doc` in `snapshot`: `doc` and those it imports, directly or
/// not, as the project resolves its imports. The writer asks for the state a transaction makes, before it is
/// published.
pub type ImportClosure = Arc<dyn Fn(&Snapshot, DocId) -> Vec<DocId> + Send + Sync>;

impl Writer {
    /// A writer with an empty workspace at revision 0.
    pub fn new() -> Writer {
        let ws = Workspace::new();
        let sources = Sources::new().at(ws.revision());
        let published = Snapshots(Arc::new(RwLock::new(Published {
            model: ws.snapshot(),
            sources: sources.clone(),
        })));
        Writer {
            ws,
            history: History::default(),
            published,
            undo: UndoStack::default(),
            sources,
            saved: BTreeMap::new(),
            saved_texts: BTreeMap::new(),
            pending: BTreeSet::new(),
            imports: Arc::new(|_, doc| vec![doc]),
            joined: false,
        }
    }

    /// A writer of its own on the latest state, for trying out transactions on another thread: what it applies changes
    /// nothing here. It has no undo steps.
    pub fn trial(&self) -> Writer {
        let ws = Workspace::from_snapshot(self.ws.snapshot());
        let sources = self.sources();
        Writer {
            published: Snapshots(Arc::new(RwLock::new(Published {
                model: ws.snapshot(),
                sources: sources.clone(),
            }))),
            ws,
            history: History::default(),
            undo: UndoStack::default(),
            sources,
            saved: self.saved.clone(),
            saved_texts: self.saved_texts.clone(),
            pending: self.pending.clone(),
            imports: Arc::clone(&self.imports),
            joined: false,
        }
    }

    /// Sets how the import closure of a document is found; without, a document counts only its own declarations.
    pub fn set_import_closure(&mut self, imports: ImportClosure) {
        self.imports = imports;
    }

    /// The latest revision.
    pub fn revision(&self) -> Revision {
        self.ws.revision()
    }

    /// The latest snapshot.
    pub fn snapshot(&self) -> Snapshot {
        self.ws.snapshot()
    }

    /// The source texts of the latest revision.
    pub fn sources(&self) -> Sources {
        self.sources.at(self.ws.revision())
    }

    /// A handle for readers on other threads.
    pub fn snapshots(&self) -> Snapshots {
        self.published.clone()
    }

    /// Adds a document holding the components of `parsed` and returns its id. Creates a revision but no undo
    /// step: loading is not a command.
    pub fn add_document(
        &mut self,
        path: Utf8PathBuf,
        editable: Editable,
        parsed: ParsedOntology,
    ) -> DocId {
        self.add(path, editable, parsed, None)
    }

    /// Adds a document like [`Writer::add_document`], with the source text it was read from. `source` must have
    /// been built from the components of `parsed`; it becomes the document's [`syntax::SourceText`] at the same
    /// revision. For RDF formats, whose reader reports no prefixes, the prefix table comes from the syntax tree.
    pub fn add_document_with_source(
        &mut self,
        path: Utf8PathBuf,
        editable: Editable,
        parsed: ParsedOntology,
        source: LoadedSource,
    ) -> DocId {
        self.add(path, editable, parsed, Some(source))
    }

    /// Adds a document like [`Writer::add_document`] whose source text `source` is still being mapped: the
    /// document is usable at once, while the mapping runs as a task on a snapshot of it and hands its
    /// text over with [`attach_source`](Writer::attach_source). Until then, transactions that change the document
    /// are refused ([`Rejection::SourcePending`]). For RDF formats the prefix table comes from the syntax tree.
    pub fn add_document_pending(
        &mut self,
        path: Utf8PathBuf,
        editable: Editable,
        mut parsed: ParsedOntology,
        source: &PendingSource,
    ) -> DocId {
        if parsed.prefixes.is_none() {
            parsed.prefixes = Some(source.prefixes());
        }
        let doc = self.add(path, editable, parsed, None);
        self.pending.insert(doc);
        doc
    }

    /// Whether the source text of `doc` is still being mapped.
    pub fn is_pending(&self, doc: DocId) -> bool {
        self.pending.contains(&doc)
    }

    /// Takes the source text of the pending document `doc`, mapped on its snapshot `version` (the mapping runs
    /// as a task, not here). Creates a revision whose change names the text, but no undo step. The text read is the
    /// file, as in [`add_document_with_source`](Writer::add_document_with_source), so the document stays clean.
    /// `None`, and nothing changes, if `doc` is not pending or `version` is not its current content.
    pub fn attach_source(
        &mut self,
        doc: DocId,
        version: &Arc<Document>,
        text: SourceText,
    ) -> Option<ChangeSet> {
        if !self.pending.contains(&doc) {
            return None;
        }
        let snapshot = self.ws.snapshot();
        let current = snapshot.document(doc)?;
        // The mapping depends on the components under their keys and on the file read; a new path or file state
        // of the same content does not matter, but the same content of another file (a comment changed outside)
        // is another version.
        if !Arc::ptr_eq(current, version)
            && !(current.same_content(version) && current.file().hash == version.file().hash)
        {
            logging::debug!("the source text was mapped on another version", doc = doc);
            return None;
        }
        if current
            .file()
            .matches_chunks(text.text().chunks().map(str::as_bytes))
        {
            self.saved_texts.insert(doc, SavedText::of(&text));
        }
        self.pending.remove(&doc);
        self.sources.insert(doc, Arc::new(text));
        let snapshot = self.ws.change().commit();
        logging::debug!(
            "source text attached",
            doc = doc,
            revision = snapshot.revision()
        );
        // No transaction can depend on a text that was not there: the history records no change, so a command
        // planned while the text was pending does not conflict with it.
        self.publish(snapshot, ChangeSet::default());
        Some(ChangeSet {
            texts: BTreeSet::from([doc]),
            ..ChangeSet::default()
        })
    }

    /// Removes the documents `docs` from the workspace when closing a project or deleting files.
    /// Creates one revision but no undo step, like loading; the undo steps that change one of them go
    /// ([`forget_undo`](Writer::forget_undo)). If one was the current ontology, there is none afterwards. Their ids are
    /// never issued again, and a text still being mapped for one of them is refused when it arrives. Ids that are not
    /// in the workspace are ignored; without any, nothing changes.
    pub fn remove_documents(&mut self, docs: &BTreeSet<DocId>) -> ChangeSet {
        let mut change = self.ws.change();
        let current = change.current_ontology();
        let removed: BTreeSet<DocId> = docs
            .iter()
            .copied()
            .filter(|doc| change.remove_document(*doc).is_some())
            .collect();
        if removed.is_empty() {
            return ChangeSet::default();
        }
        let current_ontology = change.current_ontology() != current;
        let snapshot = change.commit();
        for doc in &removed {
            self.drop_document(*doc);
        }
        self.forget_undo(&removed);
        logging::debug!(
            "documents removed",
            docs = removed,
            revision = snapshot.revision()
        );
        let changed = ChangeSet {
            documents_removed: removed,
            current_ontology,
            ..ChangeSet::default()
        };
        self.publish(snapshot, changed.clone());
        changed
    }

    /// Applies what changed on disk in one revision without an undo step, or refuses it as a
    /// whole if a reloaded document has another version than the one it was read again on
    /// ([`ExternalRejection::Stale`]): read it again on the latest snapshot. Read-only documents change too.
    /// A reloaded or removed document with unsaved changes stays as it is unless [`ExternalChange::unsaved`] says
    /// to discard them ([`ExternalApplied::kept`]).
    ///
    /// A reloaded document takes its new components, prefixes and file state; it is clean, and its new version is
    /// the base of the dirty flag. Its source text goes: the new one is mapped as a task and attached with
    /// [`attach_source`](Writer::attach_source) if [`Reloaded::pending`] says so. Its undo steps go
    /// ([`forget_undo`](Writer::forget_undo)); [`ChangeSet::undo_forgotten`] names the documents that lost
    /// steps, also to a removed one. So do the steps of a moved document that leaves the project: an import from outside
    /// takes none, and one on top would keep all others from being undone. A reloaded document whose file is the one the
    /// writer knows and that has no unsaved changes is left as it is: its own write or a touch. A document whose file is
    /// gone or there again is only marked so. Other moved documents keep their id and undo steps; removed ones go as in
    /// [`remove_documents`](Writer::remove_documents).
    pub fn apply_external(
        &mut self,
        external: ExternalChange,
    ) -> Result<ExternalApplied, ExternalRejection> {
        let base = self.ws.snapshot();
        let mut change = self.ws.change();
        let mut changed = ChangeSet::default();
        let mut reloaded = Vec::new();
        let mut kept = BTreeSet::new();
        for r in &external.reloaded {
            let stale = || ExternalRejection::Stale(r.doc);
            let current = base.document(r.doc).ok_or_else(stale)?;
            if !Arc::ptr_eq(current, &r.version) {
                return Err(stale());
            }
            // The file the writer knows: its own write or a touch, not a change to take or keep.
            if current.file().hash == r.file.hash
                && (!current.edited() || external.unsaved == Unsaved::Keep)
            {
                continue;
            }
            if current.edited() && external.unsaved == Unsaved::Keep {
                kept.insert(r.doc);
                continue;
            }
            let had_text = self.sources.get(r.doc).is_some();
            let document = change.document_mut(r.doc).ok_or_else(stale)?;
            let added = r.diff.apply(document.store_mut()).map_err(|_| stale())?;
            let doc = r.doc;
            let id = |key| AxiomId { doc, key };
            changed
                .removed
                .extend(r.diff.removed.iter().map(|(key, _)| id(*key)));
            changed
                .replaced
                .extend(r.diff.changed.iter().map(|c| id(c.key)));
            changed.added.extend(added.into_iter().map(id));
            let header = r
                .diff
                .removed
                .iter()
                .map(|(_, comp)| comp)
                .chain(r.diff.changed.iter().flat_map(|c| [&c.old, &c.new]))
                .chain(&r.diff.added)
                .any(|comp| apply::is_ontology_id(comp));
            if header {
                changed.headers.insert(doc);
            }
            let prefixes: Prefixes = r.prefixes.iter().cloned().collect();
            let names: BTreeSet<String> = document
                .prefixes()
                .iter()
                .chain(prefixes.iter())
                .map(|(name, _)| name.to_owned())
                .collect();
            for name in names {
                if document.prefixes().get(&name) != prefixes.get(&name) {
                    changed.prefixes.insert((doc, name));
                }
            }
            *document.prefixes_mut() = prefixes;
            if document.gone() {
                changed.moved.insert(doc);
            }
            document.set_file(r.file.clone());
            document.set_dirty(false);
            if had_text || r.pending {
                changed.texts.insert(doc);
            }
            reloaded.push((doc, r.pending));
        }
        let mut outside = BTreeSet::new();
        for moved in &external.moved {
            let known = change
                .document(moved.doc)
                .ok_or(ExternalRejection::Stale(moved.doc))?;
            if (known.path() != moved.path || known.editable() != moved.editable)
                && let Some(document) = change.document_mut(moved.doc)
            {
                let is_outside = |e: Editable| e.contains(ReadOnlyReason::OutsideProject);
                if is_outside(moved.editable) && !is_outside(document.editable()) {
                    outside.insert(moved.doc);
                }
                document.set_path(moved.path.clone());
                document.set_editable(moved.editable);
                changed.moved.insert(moved.doc);
            }
        }
        let current = change.current_ontology();
        let keeps = |document: Option<&Document>| {
            external.unsaved == Unsaved::Keep && document.is_some_and(Document::edited)
        };
        for doc in &external.removed {
            if keeps(change.document(*doc)) {
                kept.insert(*doc);
                continue;
            }
            if change.remove_document(*doc).is_some() {
                changed.documents_removed.insert(*doc);
            }
        }
        for (&doc, &gone) in &external.gone {
            if change.document(doc).is_some_and(|d| d.gone() != gone)
                && let Some(document) = change.document_mut(doc)
            {
                document.set_gone(gone);
                changed.moved.insert(doc);
            }
        }
        let mut added = Vec::with_capacity(external.added.len());
        let mut added_pending = BTreeSet::new();
        for new in external.added {
            let mut was_current = false;
            if let Some(old) = new.replaces {
                if keeps(change.document(old)) {
                    kept.insert(old);
                    added.push(None);
                    continue;
                }
                was_current = change.current_ontology() == Some(old);
                if change.remove_document(old).is_some() {
                    changed.documents_removed.insert(old);
                }
            }
            let editable = new.editable.is_editable();
            let doc = change.add_document(new.path, new.editable, new.parsed);
            if was_current && editable {
                change.set_current_ontology(Some(doc));
            }
            if new.pending {
                added_pending.insert(doc);
            }
            changed.documents_added.insert(doc);
            added.push(Some(doc));
        }
        changed.current_ontology = change.current_ontology() != current;
        if reloaded.is_empty() && !changed.changes_documents() && !changed.current_ontology {
            return Ok(ExternalApplied {
                kept,
                added,
                ..ExternalApplied::default()
            });
        }
        let snapshot = change.commit();
        for (doc, pending) in &reloaded {
            self.sources.remove(*doc);
            self.saved_texts.remove(doc);
            if *pending {
                self.pending.insert(*doc);
            } else {
                self.pending.remove(doc);
            }
            if let Some(document) = snapshot.document(*doc) {
                self.set_saved(*doc, Arc::clone(document));
            }
        }
        for doc in &changed.documents_removed {
            self.drop_document(*doc);
        }
        for doc in added.iter().flatten() {
            if let Some(document) = snapshot.document(*doc) {
                self.set_saved(*doc, Arc::clone(document));
            }
        }
        self.pending.extend(added_pending);
        let docs: BTreeSet<DocId> = reloaded.iter().map(|(doc, _)| *doc).collect();
        let mut without = outside;
        without.extend(docs.iter().chain(&changed.documents_removed));
        let (_, forgotten) = self.undo.forget_documents(&without);
        changed.undo_forgotten = forgotten
            .into_iter()
            .filter(|doc| snapshot.document(*doc).is_some())
            .collect();
        logging::debug!(
            "external change",
            reloaded = docs,
            added = changed.documents_added,
            removed = changed.documents_removed,
            moved = changed.moved,
            revision = snapshot.revision()
        );
        self.publish(snapshot, changed.clone());
        Ok(ExternalApplied {
            changed,
            added,
            kept,
        })
    }

    /// Makes `version` the base of `doc` from the latest revision on, which the caller made for it: a new base, even
    /// if its content is the one before's.
    fn set_saved(&mut self, doc: DocId, version: Arc<Document>) {
        let since = self.ws.revision();
        let saved = Saved { version, since };
        self.saved.insert(doc, saved);
    }

    /// Forgets what the writer keeps beside the model for the removed document `doc`.
    fn drop_document(&mut self, doc: DocId) {
        self.sources.remove(doc);
        self.saved.remove(&doc);
        self.saved_texts.remove(&doc);
        self.pending.remove(&doc);
    }

    fn add(
        &mut self,
        path: Utf8PathBuf,
        editable: Editable,
        mut parsed: ParsedOntology,
        source: Option<LoadedSource>,
    ) -> DocId {
        let components = source.as_ref().map(|_| parsed.components.clone());
        if let Some(source) = &source
            && parsed.prefixes.is_none()
        {
            parsed.prefixes = Some(source.prefixes());
        }
        let mut change = self.ws.change();
        let doc =
            logging::span!("store_add").in_scope(|| change.add_document(path, editable, parsed));
        let snapshot = change.commit();
        if let Some(document) = snapshot.document(doc) {
            self.set_saved(doc, Arc::clone(document));
        }
        if let (Some(source), Some(components), Some(document)) =
            (source, components, snapshot.document(doc))
        {
            let store = document.store();
            let text = logging::span!("source_attach")
                .in_scope(|| source.into_source_text(&components, |comp| store.find(comp)));
            // The text read is the file, unless the caller says otherwise.
            if document
                .file()
                .matches_chunks(text.text().chunks().map(str::as_bytes))
            {
                self.saved_texts.insert(doc, SavedText::of(&text));
            }
            self.sources.insert(doc, Arc::new(text));
        }
        let changed = ChangeSet {
            documents_added: BTreeSet::from([doc]),
            ..ChangeSet::default()
        };
        self.publish(snapshot, changed);
        doc
    }

    /// Applies `tx` atomically, or rejects it and leaves the workspace unchanged.
    ///
    /// An applied transaction is the next undo step and clears the redo stack. A transaction without
    /// effect is dropped: no revision, no event, no undo step; the result names the current revision and an
    /// empty change. One that only sets the current ontology is no undo step either, and undo never
    /// changes the current ontology.
    pub fn apply(&mut self, tx: Transaction) -> Result<Applied, Rejection> {
        self.apply_step(tx, None, None, &Accept::Nothing)
    }

    /// Like [`apply`](Writer::apply), but where Turtle or RDF/XML would read the changed components back as others
    /// ([`syntax::NotWritable::ReadsDifferently`]), the model takes those others: the transaction goes on with the
    /// commands that remove the components the text cannot hold and add what it reads as, in the same undo step.
    /// A change that would read as nothing stays rejected.
    pub fn apply_accepting(&mut self, tx: Transaction) -> Result<Applied, Rejection> {
        self.apply_step(tx, None, None, &Accept::All)
    }

    /// Like [`apply`](Writer::apply), taking of what the texts read back as other components what `accept` says;
    /// a reading back it does not take rejects the transaction with every reading back found
    /// ([`Rejection::read_backs`]).
    pub fn apply_reading_back(
        &mut self,
        tx: Transaction,
        accept: &Accept,
    ) -> Result<Applied, Rejection> {
        self.apply_step(tx, None, None, accept)
    }

    /// Like [`apply`](Writer::apply), for input in the source view: the undo step merges with the one of the
    /// previous input as [`Coalesce`] describes.
    pub fn apply_coalesced(
        &mut self,
        tx: Transaction,
        coalesce: Coalesce,
    ) -> Result<Applied, Rejection> {
        self.apply_step(tx, Some(coalesce), None, &Accept::Nothing)
    }

    /// Like [`apply_coalesced`](Writer::apply_coalesced), for an input planned with
    /// [`plan_input_planned`](crate::plan_input_planned): what planning found out is used if the source text is
    /// still the one planned on.
    pub fn apply_planned(
        &mut self,
        planned: PlannedInput,
        coalesce: Coalesce,
    ) -> Result<Applied, Rejection> {
        self.apply_step(
            planned.transaction,
            Some(coalesce),
            planned.hint,
            &Accept::Nothing,
        )
    }

    /// Undoes the latest undo step and makes it the next redo step. `Ok(None)` if there is nothing to undo.
    ///
    /// The step is applied on the latest revision: everything that changed since is on the undo stack above it
    /// or has removed it ([`forget_undo`](Writer::forget_undo)). If the writer rejects it all the same, the step
    /// stays and the rejection is returned. A step whose undo would change nothing (input typed and deleted
    /// again) is dropped and the one below it undone.
    pub fn undo(&mut self) -> Result<Option<Applied>, Rejection> {
        self.step(Side::Undo)
    }

    /// Redoes the latest undone step, with the same ids. `Ok(None)` if there is nothing to redo.
    pub fn redo(&mut self) -> Result<Option<Applied>, Rejection> {
        self.step(Side::Redo)
    }

    /// The labels and sizes of the undo and redo stacks, for the menu.
    pub fn undo_state(&self) -> UndoState {
        self.undo.state()
    }

    /// How many steps undo reaches back; [`DEFAULT_UNDO_DEPTH`](crate::DEFAULT_UNDO_DEPTH) unless set.
    pub fn undo_depth(&self) -> usize {
        self.undo.depth()
    }

    /// Sets how many steps undo reaches back. Both stacks keep the steps nearest to the present and drop the
    /// rest at once; 0 turns undo off.
    pub fn set_undo_depth(&mut self, depth: usize) {
        self.undo.set_depth(depth);
    }

    /// Records that `job` was written and the file now is in the state `file`: the document
    /// takes the new file state and is clean, unless it changed since the job's revision (input while saving).
    /// Creates a revision but no undo step; the undo stack stays.
    ///
    /// Only a job that started from the document's base counts: if the file was read again or merged since
    /// ([`SaveRecord::Superseded`]), what was read is newer than what the job wrote, and everything stays. A
    /// document that moved meanwhile, with the bytes it was last read or written as, is still the one the job wrote.
    pub fn mark_saved(&mut self, job: &SaveJob, file: FileState) -> SaveRecord {
        let doc = job.doc;
        let Some(current) = self.ws.snapshot().document(doc).cloned() else {
            return SaveRecord::Removed;
        };
        if self
            .saved
            .get(&doc)
            .is_some_and(|saved| saved.since > job.revision)
        {
            logging::debug!(
                "the file was read again since it was written; the save is not recorded",
                doc = doc
            );
            return SaveRecord::Superseded;
        }
        let dirty = match (self.sources.get(doc), &job.text) {
            (Some(source), Some(written)) => source.fingerprint() != written.fingerprint,
            (Some(source), None) => !file.matches_chunks(source.text().chunks().map(str::as_bytes)),
            (None, _) => !current.same_content(&job.version),
        };
        match &job.text {
            Some(written) => {
                self.saved_texts.insert(doc, written.clone());
            }
            None => {
                self.saved_texts.remove(&doc);
            }
        }
        let mut change = self.ws.change();
        if let Some(document) = change.document_mut(doc) {
            document.set_file(file);
            document.set_dirty(dirty);
        }
        let snapshot = change.commit();
        self.set_saved(doc, Arc::clone(&job.version));
        // The file is what was saved now, also once a merge undone before is redone.
        self.undo.forget_redone_bases(doc);
        logging::debug!(
            "save recorded",
            doc = doc,
            revision = snapshot.revision(),
            unsaved = dirty
        );
        let changed = ChangeSet {
            saved: BTreeSet::from([doc]),
            ..ChangeSet::default()
        };
        self.publish(snapshot, changed);
        SaveRecord::Recorded
    }

    /// The version of `doc` as last read or written: the base of a merge.
    pub fn saved_version(&self, doc: DocId) -> Option<merge::Base> {
        let saved = self.saved.get(&doc)?;
        Some(merge::Base {
            version: Arc::clone(&saved.version),
            since: saved.since,
            text: self.saved_texts.get(&doc).map(|saved| saved.text.clone()),
        })
    }

    /// Refuses `external` if it was compared with another base than the document has now.
    pub(crate) fn check_base(
        &self,
        external: &merge::External,
    ) -> Result<(), merge::MergeRejection> {
        match self.saved.get(&external.doc) {
            Some(saved) if saved.since == external.base.since => Ok(()),
            _ => Err(merge::MergeRejection::Stale(external.doc)),
        }
    }

    /// Applies a merge of a file changed on disk ([`merge::External::plan`]): one transaction „Merge External
    /// Changes“, whose text is the one planned; an undo step, also if only the base changes. Afterwards the file is the
    /// document's base and file state, so the next save overwrites it without
    /// [`SaveError::ExternallyChanged`](crate::save::SaveError); the document is clean if it is the file now. Undo steps stay (no version is discarded). Undoing the merge brings the
    /// base from before it back, so that a save finds the file changed again; redoing it takes the merged one,
    /// unless the document was saved since.
    ///
    /// Refused if the document changed since the plan ([`merge::MergeRejection::Changed`]): plan again; or if its base
    /// did ([`merge::MergeRejection::Stale`]): compare again.
    pub fn apply_merge(
        &mut self,
        plan: &merge::Plan,
    ) -> Result<merge::Merged, merge::MergeRejection> {
        let doc = plan.external.doc;
        self.check_base(&plan.external)?;
        let same_text = match (self.sources.get(doc), &plan.source) {
            (Some(now), Some(planned)) => Arc::ptr_eq(now, planned),
            (now, planned) => now.is_none() && planned.is_none(),
        };
        let snapshot = self.ws.snapshot();
        if !same_text
            || !snapshot
                .document(doc)
                .is_some_and(|now| Arc::ptr_eq(now, &plan.mine))
        {
            return Err(merge::MergeRejection::Changed(doc));
        }
        let tx = Transaction {
            label: merge::LABEL.into(),
            commands: plan.commands.clone(),
            expected: self.revision(),
        };
        let texts = Restore {
            text: plan
                .source
                .iter()
                .map(|source| TextStep {
                    doc,
                    after: source.fingerprint(),
                    edits: plan.edits.clone(),
                })
                .collect(),
            exact: true,
            ..Restore::default()
        };
        let theirs = &plan.external.theirs;
        let before = self.saved_base(doc);
        // Also a merge that leaves the document as it is takes the file as its base: without a step for that, undoing
        // what the document did before would write over the file unasked.
        let rebased = before
            .as_ref()
            .is_some_and(|base| base.file != *theirs.file());
        let (mut applied, mut restore) = self
            .try_apply(tx, Some(&texts), None, &Accept::Nothing)
            .map_err(merge::MergeRejection::Rejected)?;
        restore.base = before.map(|base| Box::new(BaseStep { doc, base }));
        if applied.changed.changes_documents() || rebased {
            self.undo
                .record(Entry::new(applied.inverse.clone(), restore), None, |_| {});
        }
        let base = SavedBase {
            version: Arc::clone(theirs),
            text: plan.external.text.as_deref().map(SavedText::of),
            file: theirs.file().clone(),
        };
        self.change_base(doc, base, &mut applied);
        let conflicts = plan.conflicts;
        logging::debug!(
            "merge applied",
            doc = doc,
            conflicts = conflicts,
            revision = applied.revision
        );
        Ok(merge::Merged {
            applied,
            conflicts,
            both: plan.both.clone(),
        })
    }

    /// What `doc` was last read or written as.
    fn saved_base(&self, doc: DocId) -> Option<SavedBase> {
        let saved = self.saved.get(&doc)?;
        Some(SavedBase {
            version: Arc::clone(&saved.version),
            text: self.saved_texts.get(&doc).cloned(),
            file: self.ws.snapshot().document(doc)?.file().clone(),
        })
    }

    /// Makes `base` what `doc` was last read or written as, at a revision of its own, as the last part of `applied`.
    fn change_base(&mut self, doc: DocId, base: SavedBase, applied: &mut Applied) {
        let text = self.sources.get(doc).map(|source| source.fingerprint());
        let mut change = self.ws.change();
        if let Some(document) = change.document_mut(doc) {
            let dirty = match text {
                Some(text) => base
                    .text
                    .as_ref()
                    .is_none_or(|saved| saved.fingerprint != text),
                None => !document.same_content(&base.version),
            };
            document.set_file(base.file);
            document.set_dirty(dirty);
        }
        match base.text {
            Some(text) => self.saved_texts.insert(doc, text),
            None => self.saved_texts.remove(&doc),
        };
        let snapshot = change.commit();
        applied.revision = snapshot.revision();
        self.set_saved(doc, base.version);
        self.publish(
            snapshot,
            ChangeSet {
                saved: BTreeSet::from([doc]),
                ..ChangeSet::default()
            },
        );
        applied.changed.saved.insert(doc);
    }

    /// Brings back the base of `step`, applied as `applied`, and returns the step that takes it back.
    fn step_base(&mut self, step: &BaseStep, applied: &mut Applied) -> Option<BaseStep> {
        let doc = step.doc;
        let base = self.saved_base(doc)?;
        self.change_base(doc, step.base.clone(), applied);
        Some(BaseStep { doc, base })
    }

    /// Whether the transaction or input applied last went into the undo step before it, as typing does.
    pub fn joined_step(&self) -> bool {
        self.joined
    }

    /// The documents the steps to redo change.
    pub fn redo_documents(&self) -> BTreeSet<DocId> {
        self.undo.redo_documents()
    }

    /// Removes the undo and redo steps that change one of `docs`, after those documents changed outside the
    /// writer, and returns how many went, for the hint in the UI. Steps beyond a removed one that
    /// change a document it changed go too; steps of other documents stay.
    pub fn forget_undo(&mut self, docs: &BTreeSet<DocId>) -> usize {
        let removed = self.undo.forget(docs);
        logging::debug!("undo steps forgotten", docs = docs, removed = removed);
        removed
    }

    fn apply_step(
        &mut self,
        tx: Transaction,
        coalesce: Option<Coalesce>,
        hint: Option<InputHint>,
        accept: &Accept,
    ) -> Result<Applied, Rejection> {
        self.joined = false;
        let result = self.try_apply(tx, None, hint, accept);
        match result {
            Ok((applied, restore)) => {
                logging::debug!(
                    "step applied",
                    step = applied.inverse.label,
                    revision = applied.revision
                );
                if applied.changed.changes_documents() {
                    let sources = &self.sources;
                    self.joined = self.undo.record(
                        Entry::new(applied.inverse.clone(), restore),
                        coalesce,
                        |commands| compact_text_edits(commands, sources),
                    );
                }
                Ok(applied)
            }
            Err(rejection) => {
                logging::debug!("step refused", why = rejection);
                Err(rejection)
            }
        }
    }

    /// Starts a new undo history: both stacks empty, the depth kept. Steps of a project that was closed do not
    /// belong to the next one.
    pub fn new_history(&mut self) {
        self.undo.clear();
        logging::debug!("new undo history");
    }

    /// Records an external step: work outside the model, e.g. on files, that its caller did and can undo.
    /// It goes on the undo stack like a transaction, with `label`, and clears the redo stack. Undo and redo move it
    /// between the stacks without changing the model and return `token` in [`Applied::external`].
    ///
    /// Without `undoable` its caller kept nothing to undo it with, as undo was off: if undo is on by now, the step
    /// goes all the same.
    pub fn record_external(&mut self, label: Label, token: u64, undoable: bool) {
        let entry = Entry::external(label, token);
        if undoable {
            self.undo.record(entry, None, |_| {});
        } else {
            self.undo.forget_entries([entry]);
        }
    }

    /// Reserves the external step on top of `side` for its caller, who then does its work: its token and label;
    /// `None` if the top is no external step or one is reserved already. A reserved step is never dropped while its
    /// work runs; [`finish_external`](Writer::finish_external) ends the reservation.
    pub fn reserve_external(&mut self, side: Side) -> Option<(u64, Label)> {
        self.undo.reserve_external(side)
    }

    /// Ends the reservation of the external step `token` from `side`; `done` if its caller did its work. Done, it
    /// moves to the other stack if it is still the latest step of `side`, else it goes; redone after a new step
    /// cleared the redo stack, it goes onto the undo stack as `label`. Not done, it stays.
    pub fn finish_external(&mut self, side: Side, token: u64, label: &Label, done: bool) {
        self.undo.finish_external(side, token, label, done);
    }

    /// The tokens of the external steps the stacks dropped since the last call (trimmed, a redo stack cleared, undo
    /// turned off): their callers let go of what they keep for them.
    pub fn take_dropped_external(&mut self) -> Vec<u64> {
        self.undo.take_dropped()
    }

    /// Applies the top entry of `side` on the latest revision and moves it to the other stack. An external step on
    /// top stays: its work is its caller's ([`reserve_external`](Writer::reserve_external)). So does one that comes
    /// on top once the steps without effect above it are dropped: `Ok(None)`, and the caller reserves it, so that no
    /// older step is reached past it.
    fn step(&mut self, side: Side) -> Result<Option<Applied>, Rejection> {
        while !self.undo.top_is_external(side)
            && let Some(entry) = self.undo.pop(side)
        {
            let tx = Transaction {
                expected: self.ws.revision(),
                ..entry.inverse.clone()
            };
            match self.try_apply(tx, Some(&entry.restore), None, &Accept::Nothing) {
                Err(rejection) => {
                    logging::debug!(
                        "undo or redo refused",
                        side = side,
                        step = entry.inverse.label,
                        why = rejection
                    );
                    self.undo.push(side, entry);
                    return Err(rejection);
                }
                Ok((mut applied, mut restore)) => {
                    restore.base = entry
                        .restore
                        .base
                        .as_deref()
                        .and_then(|step| self.step_base(step, &mut applied))
                        .map(Box::new);
                    if applied.changed.is_empty() {
                        logging::debug!(
                            "a step without effect is dropped",
                            side = side,
                            step = entry.inverse.label
                        );
                        continue;
                    }
                    logging::debug!(
                        "undo or redo applied",
                        side = side,
                        step = applied.inverse.label,
                        revision = applied.revision
                    );
                    self.undo
                        .push(side.other(), Entry::new(applied.inverse.clone(), restore));
                    return Ok(Some(applied));
                }
            }
        }
        Ok(None)
    }

    /// Applies `tx`, writes its changes into the source texts and returns what undoing it restores beyond its
    /// commands. `replay`: what the undo or redo entry being applied restores; its text steps are tried before
    /// writing anew, and its commands may say what no input may: they bring back what was there, also what a file was
    /// loaded with. `hint`: what planning the input of `tx` found out. `accept`: which readings back it takes. Every
    /// reading back is followed as if taken, so that a rejection names all of them.
    fn try_apply(
        &mut self,
        tx: Transaction,
        replay: Option<&Restore>,
        mut hint: Option<InputHint>,
        accept: &Accept,
    ) -> Result<(Applied, Restore), Rejection> {
        let current = self.ws.revision();
        if tx.expected > current {
            return Err(Rejection::UnknownRevision {
                expected: tx.expected,
                current,
            });
        }
        let base = self.ws.snapshot();
        check_documents(&tx, &base)?;
        // Only a safeguard: the API waits for the mapping before it sends a command.
        if let Some(&doc) = tx.documents().intersection(&self.pending).next() {
            return Err(Rejection::SourcePending(doc));
        }
        if tx.expected < current {
            self.check_conflicts(&tx, current)?;
        }
        let inputs = check_inputs(&tx, &self.sources)?;
        let input_docs: BTreeSet<DocId> = inputs.keys().copied().collect();
        if replay.is_none() {
            let violations = apply::static_violations(&tx, &base, &input_docs);
            if !violations.is_empty() {
                return Err(Rejection::Invalid(violations));
            }
        }

        let sources = &self.sources;
        let writes_label = |doc: DocId, label: &str| {
            sources
                .get(doc)
                .is_some_and(|source| source.writes_blank_label(label))
        };
        let ctx = apply::Context {
            input: &input_docs,
            writes_label: &writes_label,
        };
        let mut change = self.ws.change();
        let mut progress = Progress::default();
        for (command, cmd) in tx.commands.iter().enumerate() {
            // An error drops `change`, which discards every step so far.
            apply::apply(&mut change, cmd, &mut progress, &ctx)
                .map_err(|kind| Rejection::Invalid(vec![Violation { command, kind }]))?;
        }
        // The command a document that cannot be written is rejected for.
        let command_of = |doc: DocId| match inputs.get(&doc) {
            Some(input) => input.command,
            None => tx
                .commands
                .iter()
                .position(|cmd| match cmd {
                    // A move fails on its own text; a model command on the model's.
                    Command::MoveInText { doc: d, .. } => *d == doc,
                    _ => false,
                })
                .or_else(|| {
                    tx.commands
                        .iter()
                        .position(|cmd| cmd.written_documents().contains(&doc))
                })
                .unwrap_or(0),
        };
        // What was followed as read back, so that the same refusal again ends the rounds.
        let mut accepted: Vec<(DocId, Vec<Arc<model::Comp>>)> = Vec::new();
        // Every reading back followed, and whether one of them is not taken.
        let mut seen: Vec<Violation> = Vec::new();
        let mut refused = false;
        let (mut changed, written) = loop {
            let changed = apply::net_changes(&base, &change, &progress);
            let missing = missing_declarations(
                &tx,
                &base,
                &change.preview(),
                &changed,
                &inputs,
                &self.imports,
            );
            if !missing.is_empty() {
                // A reading back not taken comes first: what it would need is no question then.
                return Err(Rejection::Invalid(if refused { seen } else { missing }));
            }
            if changed.is_empty()
                && progress.moves.is_empty()
                && !replay.is_some_and(|replay| changes_texts(replay, &self.sources))
                && inputs.values().all(|input| input.edit.is_noop())
            {
                if refused {
                    return Err(Rejection::Invalid(seen));
                }
                drop(change);
                let applied = Applied {
                    revision: current,
                    inverse: Transaction {
                        label: tx.label.clone(),
                        commands: Vec::new(),
                        expected: current,
                    },
                    changed,
                    created: Vec::new(),
                };
                return Ok((applied, Restore::default()));
            }
            // The model first, then the text; a change that cannot be written rejects the transaction. Input:
            // the text is given, and must carry the model.
            let reason = match write_sources(
                &self.sources,
                &base,
                &change,
                (&changed, &progress.moves),
                replay.unwrap_or(&Restore::default()),
                &inputs,
                // What planning the input found out holds for the text as planned: the first round only.
                hint.take(),
            ) {
                Ok(_) if refused => return Err(Rejection::Invalid(seen)),
                Ok(written) => break (changed, written),
                Err((doc, reason)) => (doc, reason),
            };
            let (doc, reason) = reason;
            let command = command_of(doc);
            // With the readings back followed before, if one of them is not taken.
            let rejected = |reason| {
                let mut violations = if refused { seen.clone() } else { Vec::new() };
                violations.push(Violation {
                    command,
                    kind: ViolationKind::NotWritable { doc, reason },
                });
                Rejection::Invalid(violations)
            };
            let syntax::NotWritable::ReadsDifferently {
                components,
                reads_as,
            } = &reason
            else {
                return Err(rejected(reason));
            };
            if inputs.contains_key(&doc) || accepted.contains(&(doc, components.clone())) {
                return Err(rejected(reason));
            }
            let Some(commands) = change
                .document(doc)
                .and_then(|after| read_back_commands(after, components, reads_as))
            else {
                return Err(rejected(reason));
            };
            let taken = match accept {
                Accept::Nothing => false,
                Accept::These(agreed) => agreed.iter().any(|a| a.is(doc, components, reads_as)),
                Accept::All => true,
            };
            refused |= !taken;
            accepted.push((doc, components.clone()));
            seen.push(Violation {
                command,
                kind: ViolationKind::NotWritable {
                    doc,
                    reason: reason.clone(),
                },
            });
            for cmd in &commands {
                if let Err(kind) = apply::apply(&mut change, cmd, &mut progress, &ctx) {
                    return Err(Rejection::Invalid(vec![Violation { command, kind }]));
                }
            }
        };
        let mut texts: BTreeMap<DocId, Fingerprint> = BTreeMap::new();
        // Prefixes the text declared on its own (RDF/XML: namespaces of new element names) join the prefix table;
        // undo takes them out again.
        let mut implicit_inverse = Vec::new();
        for w in &written {
            if !w.written.edit.is_noop() {
                changed.texts.insert(w.doc);
            }
            texts.insert(w.doc, w.written.source.fingerprint());
            for prefix in &w.written.prefixes {
                let (Some(namespace), Some(document)) = (&prefix.new, change.document_mut(w.doc))
                else {
                    continue;
                };
                if document
                    .prefixes_mut()
                    .set(prefix.name.clone(), namespace.clone())
                    .is_none()
                {
                    changed.prefixes.insert((w.doc, prefix.name.clone()));
                    implicit_inverse.push(Command::RemovePrefix {
                        doc: w.doc,
                        prefix: prefix.name.clone(),
                    });
                }
            }
        }
        // A new text is a new version of its document, also where the model stays as it was (a comment).
        for doc in &changed.texts {
            change.touch(*doc);
        }
        update_dirty(
            &mut change,
            &changed.documents(),
            &texts,
            &self.sources,
            &self.saved,
            &self.saved_texts,
        );
        let snapshot = change.commit();
        let revision = snapshot.revision();
        let mut restore = Restore::default();
        let mut text_inverse = Vec::new();
        for WrittenDoc {
            doc,
            old,
            written,
            input,
            moved,
        } in written
        {
            if !written.edit.is_noop() {
                text_inverse.extend(moved);
            }
            if input {
                if !written.edit.is_noop() {
                    // Undo brings back the old text with the statements Horned-OWL rejected in it.
                    let rejected = self
                        .sources
                        .get(doc)
                        .map(|source| source.rejected().to_vec())
                        .unwrap_or_default();
                    text_inverse.push(Command::ApplyTextEdits {
                        doc,
                        edits: vec![written.edit.inverse(old.text())],
                        rejected,
                    });
                }
                if let Some(marks) = self
                    .sources
                    .get(doc)
                    .map(|source| source.stale_marks())
                    .filter(|marks| !marks.is_empty())
                {
                    restore.stale.push((doc, marks));
                }
            } else {
                restore.text.push(TextStep {
                    doc,
                    after: written.source.fingerprint(),
                    edits: TextEdit::inverse_all(&written.pieces, old.text()),
                });
            }
            self.sources.insert(doc, Arc::new(written.source));
        }
        self.publish(snapshot, changed.clone());
        let mut inverse = progress.inverse;
        inverse.reverse();
        inverse.extend(implicit_inverse);
        // The text of an input document is the inverse edit's alone; where it stands among the model commands
        // does not matter.
        inverse.splice(0..0, text_inverse);
        let applied = Applied {
            revision,
            inverse: Transaction {
                label: tx.label,
                commands: inverse,
                expected: revision,
            },
            created: progress
                .created
                .into_iter()
                .filter(|id| changed.added.contains(id))
                .collect(),
            changed,
        };
        Ok((applied, restore))
    }

    /// `tx` was planned on an older revision; it applies unless a change since touched what it
    /// depends on.
    fn check_conflicts(&self, tx: &Transaction, current: Revision) -> Result<(), Rejection> {
        let footprint: BTreeSet<Touch> = tx.commands.iter().flat_map(apply::footprint).collect();
        let cause = match self.history.overlap(tx.expected, &footprint) {
            None => ConflictCause::HistoryExpired,
            Some(overlap) if !overlap.is_empty() => ConflictCause::Overlap(overlap),
            Some(_) => return Ok(()),
        };
        Err(Rejection::Conflict {
            expected: tx.expected,
            current,
            cause,
        })
    }

    /// Publishes `snapshot` with the source texts at its revision.
    fn publish(&mut self, snapshot: Snapshot, changed: ChangeSet) {
        self.history.record(snapshot.revision(), changed);
        let sources = self.sources.at(snapshot.revision());
        self.published.publish(Published {
            model: snapshot,
            sources,
        });
    }
}

impl Default for Writer {
    fn default() -> Writer {
        Writer::new()
    }
}

impl fmt::Debug for Writer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Writer")
            .field("workspace", &self.ws)
            .finish_non_exhaustive()
    }
}

/// The commands that make `after` hold what its text reads back as: remove the `components` that are not among
/// `reads_as`, add those of `reads_as` it lacks. `None` if that is nothing or would drop the change unseen (`reads_as`
/// empty), or if a component is not in `after`.
fn read_back_commands(
    after: &Document,
    components: &[Arc<model::Comp>],
    reads_as: &[Arc<model::Comp>],
) -> Option<Vec<Command>> {
    if reads_as.is_empty() {
        return None;
    }
    let doc = after.id();
    let mut commands = Vec::new();
    let mut removed = BTreeSet::new();
    for comp in components {
        if reads_as.contains(comp) {
            continue;
        }
        let key = after.store().find(comp)?;
        if removed.insert(key) {
            commands.push(Command::RemoveComponent {
                id: AxiomId { doc, key },
            });
        }
    }
    let mut added: Vec<&Arc<model::Comp>> = Vec::new();
    for comp in reads_as {
        if after.store().find(comp).is_none() && !added.contains(&comp) {
            added.push(comp);
            commands.push(Command::AddComponent {
                doc,
                component: Arc::clone(comp),
            });
        }
    }
    (!commands.is_empty()).then_some(commands)
}

/// For each document `changed` changes, except those with input (their text is what is read), the declarations
/// its format needs for the components that are new or changed in it and that neither it nor its import closure
/// has: without them its text would not read back to them. Documents and imports count as `after`, the state after
/// all commands, has them.
fn missing_declarations(
    tx: &Transaction,
    base: &Snapshot,
    after: &Snapshot,
    changed: &ChangeSet,
    inputs: &BTreeMap<DocId, Input>,
    imports: &ImportClosure,
) -> Vec<Violation> {
    let mut out = Vec::new();
    for doc in changed.documents() {
        let Some(document) = after.document(doc).filter(|_| !inputs.contains_key(&doc)) else {
            continue;
        };
        let format = document.format();
        let new = changed
            .added
            .iter()
            .chain(&changed.replaced)
            .filter(|id| id.doc == doc)
            .filter_map(|id| document.store().get(id.key));
        // Most documents declare what they use; then nobody asks for the closure.
        let closure = LazyCell::new(|| imports(after, doc));
        let entities = model::missing_declarations(format, new, |kind, iri| {
            let declares = |d: &Document| d.store().declarations(iri).any(|(k, _)| k == kind);
            declares(document)
                || closure
                    .iter()
                    .filter_map(|d| after.document(*d))
                    .any(|d| declares(d))
        });
        if entities.is_empty() {
            continue;
        }
        let command = tx
            .commands
            .iter()
            .position(|cmd| cmd.written_documents().contains(&doc))
            .unwrap_or(0);
        out.push(Violation {
            command,
            kind: ViolationKind::MissingDeclarations {
                doc,
                format,
                entities,
            },
        });
    }
    out.extend(removed_declarations_in_use(
        tx, base, after, changed, inputs, imports,
    ));
    out
}

/// For each document that loses a declaration in `changed`, directly or through its import closure, the removed
/// declarations its components still need to read in its format. Input removes a declaration as the text says, like
/// a change of the file: it does not count.
fn removed_declarations_in_use(
    tx: &Transaction,
    base: &Snapshot,
    after: &Snapshot,
    changed: &ChangeSet,
    inputs: &BTreeMap<DocId, Input>,
    imports: &ImportClosure,
) -> Vec<Violation> {
    let removed: BTreeSet<(model::EntityKind, model::Iri)> = changed
        .removed
        .iter()
        .chain(&changed.replaced)
        .filter(|id| !inputs.contains_key(&id.doc))
        .filter_map(|id| {
            let (kind, iri) =
                model::declared(&base.document(id.doc)?.store().get(id.key)?.component)?;
            Some((kind, iri.clone()))
        })
        .collect();
    if removed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for document in after.documents() {
        let doc = document.id();
        let closure: Vec<&Arc<Document>> = imports(after, doc)
            .into_iter()
            .filter_map(|d| after.document(d))
            .collect();
        let users = removed
            .iter()
            .flat_map(|(_, iri)| document.store().by_iri(iri));
        let users: BTreeSet<model::AxiomKey> = users.collect();
        let entities: Vec<(model::EntityKind, model::Iri)> = model::missing_declarations(
            document.format(),
            users.iter().filter_map(|key| document.store().get(*key)),
            |kind, iri| {
                closure
                    .iter()
                    .any(|d| d.store().declarations(iri).any(|(k, _)| k == kind))
            },
        )
        .into_iter()
        // A frame that loses the declaration of its subject the format's writer refuses on its own.
        .filter(|entity| {
            removed.contains(entity)
                && model::declarations::reading_needs_declaration(document.format(), entity.0)
        })
        .collect();
        if entities.is_empty() {
            continue;
        }
        let command = tx
            .commands
            .iter()
            .position(|cmd| {
                cmd.written_documents()
                    .iter()
                    .any(|d| closure.iter().any(|c| c.id() == *d))
            })
            .unwrap_or(0);
        out.push(Violation {
            command,
            kind: ViolationKind::DeclarationStillUsed {
                doc,
                format: document.format(),
                entities,
            },
        });
    }
    out
}

/// The new source texts of the documents `changed` touches that have one, and of the documents with input, each
/// with the old text, and of the documents with moves (`changed`: the net changes and the moves). The text steps in
/// `replay` are used where they still fit.
fn write_sources(
    sources: &Sources,
    base: &Snapshot,
    change: &Change<'_>,
    (changed, moves): (&ChangeSet, &[Move]),
    replay: &Restore,
    inputs: &BTreeMap<DocId, Input>,
    mut hint: Option<InputHint>,
) -> Result<Vec<WrittenDoc>, (DocId, syntax::NotWritable)> {
    let mut out = Vec::new();
    let mut docs = changed.documents();
    docs.extend(inputs.keys().copied());
    docs.extend(moves.iter().map(|(doc, _, _)| *doc));
    docs.extend(replay.text.iter().map(|step| step.doc));
    for doc in docs {
        let doc_moves: Vec<&Move> = moves.iter().filter(|(d, _, _)| *d == doc).collect();
        let (Some(source), Some(before), Some(after)) =
            (sources.get(doc), base.document(doc), change.document(doc))
        else {
            if !doc_moves.is_empty() {
                return Err((doc, syntax::NotWritable::NoForm(syntax::NoForm::NoSource)));
            }
            continue;
        };
        if !doc_moves.is_empty() && inputs.contains_key(&doc) {
            return Err((
                doc,
                syntax::NotWritable::Partial(syntax::OnlyPart::MoveWithInput),
            ));
        }
        let doc_change = doc_change(doc, before, after, changed);
        if let Some(input) = inputs.get(&doc) {
            let restores = replay
                .stale
                .iter()
                .find(|(d, _)| *d == doc)
                .map(|(_, marks)| marks);
            // What planning found out, if it was planned on this very text.
            let plan = hint
                .take_if(|h| h.doc == doc && Arc::ptr_eq(&h.base, source))
                .map(|h| h.plan);
            let written = syntax::input_document(syntax::DocumentInput {
                source,
                before,
                after,
                change: &doc_change,
                edit: &input.edit,
                restores,
                rejected: &input.rejected,
                plan,
            })
            .map_err(|err| (doc, err))?;
            out.push(WrittenDoc {
                doc,
                old: Arc::clone(source),
                written,
                input: true,
                moved: Vec::new(),
            });
            continue;
        }
        let steps: Vec<&TextStep> = replay.text.iter().filter(|s| s.doc == doc).collect();
        let edits = replayed_edits(source, &steps);
        if doc_change.is_empty() && doc_moves.is_empty() && edits.as_ref().is_none_or(Vec::is_empty)
        {
            continue;
        }
        if !doc_moves.is_empty() {
            // The model commands first, then the moves on the text they wrote. The inverse moves come
            // from the text; undo and redo replay the text step where it fits, which keeps split lists as they were.
            let mut written = if doc_change.is_empty() {
                unchanged(source)
            } else {
                syntax::write_document(source, before, after, &doc_change)
                    .map_err(|err| (doc, err))?
            };
            let mut moved = Vec::new();
            for (_, item, target) in &doc_moves {
                let (next, old_next) =
                    syntax::move_before(&written.source, after, item, target.as_ref())
                        .map_err(|err| (doc, err))?;
                moved.push(Command::MoveInText {
                    doc,
                    item: item.clone(),
                    before: old_next,
                });
                written = then(source, written, next).map_err(|err| (doc, err))?;
            }
            moved.reverse();
            if let Some(replayed) = edits.and_then(|edits| {
                syntax::replay_document(source, before, after, &doc_change, &edits).ok()
            }) {
                written = replayed;
            }
            out.push(WrittenDoc {
                doc,
                old: Arc::clone(source),
                written,
                input: false,
                moved,
            });
            continue;
        }
        let replayed = match edits
            .map(|edits| syntax::replay_document(source, before, after, &doc_change, &edits))
        {
            Some(Err(err)) if replay.exact => return Err((doc, err)),
            Some(Err(_)) => {
                logging::debug!("replaying the text step failed; writing anew", doc = doc);
                None
            }
            Some(Ok(written)) => Some(written),
            None => None,
        };
        let written = match replayed {
            Some(written) => written,
            None => syntax::write_document(source, before, after, &doc_change)
                .map_err(|err| (doc, err))?,
        };
        out.push(WrittenDoc {
            doc,
            old: Arc::clone(source),
            written,
            input: false,
            moved: Vec::new(),
        });
    }
    Ok(out)
}

/// The text of `source` as it is, as a written result.
fn unchanged(source: &SourceText) -> Written {
    Written {
        source: source.clone(),
        edit: TextEdit {
            range: 0..0,
            text: String::new(),
        },
        pieces: Vec::new(),
        prefixes: Vec::new(),
    }
}

/// `first` (a change of `source`) and then `second` (a change of the text `first` made) as one change of `source`.
fn then(
    source: &SourceText,
    first: Written,
    second: Written,
) -> Result<Written, syntax::NotWritable> {
    if second.edit.is_noop() {
        return Ok(first);
    }
    if first.edit.is_noop() {
        return Ok(Written {
            prefixes: first.prefixes,
            ..second
        });
    }
    let edit = first
        .edit
        .compose(&second.edit, source.text())
        .ok_or_else(|| syntax::NotWritable::Check(syntax::EditsError::NotComposed.into()))?;
    let pieces =
        TextEdit::compose_all(&first.pieces, &second.pieces).unwrap_or_else(|| vec![edit.clone()]);
    Ok(Written {
        source: second.source,
        edit,
        pieces,
        prefixes: first.prefixes,
    })
}

/// Sets the dirty flag of each of `docs` in `change`. A document with a source text is dirty
/// if the text (the new one, whose fingerprint is in `texts`, else the one in `sources`) is not the file as last
/// read or written (in `saved_texts`); one without, if its content differs from the version in
/// `saved`. So undo back to the saved state makes it clean.
fn update_dirty(
    change: &mut Change<'_>,
    docs: &BTreeSet<DocId>,
    texts: &BTreeMap<DocId, Fingerprint>,
    sources: &Sources,
    saved: &BTreeMap<DocId, Saved>,
    saved_texts: &BTreeMap<DocId, SavedText>,
) {
    for &doc in docs {
        let Some(document) = change.document(doc) else {
            continue;
        };
        let text = texts
            .get(&doc)
            .copied()
            .or_else(|| sources.get(doc).map(|source| source.fingerprint()));
        let dirty = match text {
            Some(text) => saved_texts
                .get(&doc)
                .is_none_or(|saved| saved.fingerprint != text),
            None => saved
                .get(&doc)
                .is_none_or(|saved| !document.same_content(&saved.version)),
        };
        if document.edited() != dirty
            && let Some(document) = change.document_mut(doc)
        {
            document.set_dirty(dirty);
        }
    }
}

/// The new source text of a document and the one it replaces.
struct WrittenDoc {
    doc: DocId,
    old: Arc<SourceText>,
    written: Written,
    /// Whether the text came from input rather than from the model.
    input: bool,
    /// The inverses of the moves of the transaction in this document, in the order they undo.
    moved: Vec<Command>,
}

/// The input of a transaction for one document.
struct Input {
    /// All its `ApplyTextEdits` as one edit of the text before the transaction.
    edit: TextEdit,
    /// The rejected statements of the text after it: those of the last `ApplyTextEdits`.
    rejected: Vec<Range<usize>>,
    /// The first command with input for the document.
    command: usize,
}

/// The input of one document while checking.
struct InputSoFar {
    /// The first command with input for the document.
    command: usize,
    /// The edits so far as one edit of the source text.
    edit: TextEdit,
    /// The text so far, made only when a second `ApplyTextEdits` needs it.
    text: Option<Text>,
    /// The rejected statements of the last `ApplyTextEdits`.
    rejected: Vec<Range<usize>>,
}

/// The input of `tx` per document: every `ApplyTextEdits` needs a source text and edits that fit the text as the
/// commands before it left it. The edits become one edit of the source text without copying it, as the
/// planner makes it.
fn check_inputs(tx: &Transaction, sources: &Sources) -> Result<BTreeMap<DocId, Input>, Rejection> {
    let mut texts: BTreeMap<DocId, InputSoFar> = BTreeMap::new();
    let mut violations = Vec::new();
    for (command, cmd) in tx.commands.iter().enumerate() {
        let Command::ApplyTextEdits {
            doc,
            edits,
            rejected,
        } = cmd
        else {
            continue;
        };
        let Some(source) = sources.get(*doc) else {
            violations.push(Violation {
                command,
                kind: ViolationKind::NoSourceText(*doc),
            });
            continue;
        };
        // Input in the RDF/XML source text is not supported yet.
        if source.tree().language() == syntax::SyntaxLanguage::RdfXml {
            violations.push(Violation {
                command,
                kind: ViolationKind::InputNotSupported {
                    doc: *doc,
                    language: syntax::SyntaxLanguage::RdfXml,
                },
            });
            continue;
        }
        let invalid = |reason: syntax::EditsError| Violation {
            command,
            kind: ViolationKind::InvalidTextEdits { doc: *doc, reason },
        };
        match texts.get_mut(doc) {
            None => match TextEdit::combine(source.text(), edits) {
                Ok(edit) => {
                    texts.insert(
                        *doc,
                        InputSoFar {
                            command,
                            edit,
                            text: None,
                            rejected: rejected.clone(),
                        },
                    );
                }
                Err(reason) => violations.push(invalid(reason)),
            },
            Some(so_far) => {
                let text = so_far
                    .text
                    .get_or_insert_with(|| so_far.edit.apply_to(source.text()));
                let next = match TextEdit::combine(text, edits) {
                    Ok(next) => next,
                    Err(reason) => {
                        violations.push(invalid(reason));
                        continue;
                    }
                };
                *text = next.apply_to(text);
                match so_far.edit.compose(&next, source.text()) {
                    Some(edit) => so_far.edit = edit,
                    None => violations.push(invalid(syntax::EditsError::NotComposed)),
                }
                so_far.rejected.clone_from(rejected);
            }
        }
    }
    if !violations.is_empty() {
        return Err(Rejection::Invalid(violations));
    }
    Ok(texts
        .into_iter()
        .map(|(doc, so_far)| {
            (
                doc,
                Input {
                    edit: so_far.edit,
                    rejected: so_far.rejected,
                    command: so_far.command,
                },
            )
        })
        .collect())
}

/// Merges the `ApplyTextEdits` of each document in the merged undo step `commands` into one:
/// applied on the latest texts in `sources`, one after the other, they make the same text as the one edit.
fn compact_text_edits(commands: &mut Vec<Command>, sources: &Sources) {
    let mut by_doc: BTreeMap<DocId, Vec<usize>> = BTreeMap::new();
    for (i, cmd) in commands.iter().enumerate() {
        if let Command::ApplyTextEdits { doc, .. } = cmd {
            by_doc.entry(*doc).or_default().push(i);
        }
    }
    let mut drop: Vec<usize> = Vec::new();
    'docs: for (doc, positions) in by_doc {
        let (Some(source), [first, rest @ ..]) = (sources.get(doc), positions.as_slice()) else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        // One edit of the latest text, composed without copying it (the writer's inverse edits are single ones).
        let mut composed: Option<TextEdit> = None;
        let mut last = Vec::new();
        for &i in &positions {
            let Command::ApplyTextEdits {
                edits, rejected, ..
            } = &commands[i]
            else {
                continue 'docs;
            };
            let [edit] = edits.as_slice() else {
                continue 'docs;
            };
            composed = match &composed {
                None => edit.fits(source.text()).then(|| edit.clone()),
                Some(so_far) => so_far.compose(edit, source.text()),
            };
            if composed.is_none() {
                continue 'docs;
            }
            last.clone_from(rejected);
        }
        let Some(edit) = composed else {
            continue;
        };
        commands[*first] = Command::ApplyTextEdits {
            doc,
            edits: vec![edit.trimmed(source.text())],
            rejected: last,
        };
        drop.extend(rest);
    }
    drop.sort_unstable();
    for i in drop.into_iter().rev() {
        commands.remove(i);
    }
}

/// The net change of `doc` in `changed`: removed and replaced components with their old values, added and
/// replaced ones with their new values, and changed prefixes.
fn doc_change(
    doc: DocId,
    before: &model::Document,
    after: &model::Document,
    changed: &ChangeSet,
) -> DocChange {
    let of_doc = |ids: &BTreeSet<model::AxiomId>| -> Vec<model::AxiomKey> {
        ids.iter()
            .filter(|id| id.doc == doc)
            .map(|id| id.key)
            .collect()
    };
    let shared = |document: &model::Document, key| {
        document
            .store()
            .get(key)
            .map(|comp| (key, Arc::new(comp.clone())))
    };
    let replaced = of_doc(&changed.replaced);
    let removed = of_doc(&changed.removed)
        .into_iter()
        .chain(replaced.iter().copied())
        .filter_map(|key| shared(before, key))
        .collect();
    let added = of_doc(&changed.added)
        .into_iter()
        .chain(replaced.iter().copied())
        .filter_map(|key| shared(after, key))
        .collect();
    let prefixes = changed
        .prefixes
        .iter()
        .filter(|(d, _)| *d == doc)
        .map(|(_, name)| PrefixChange {
            name: name.clone(),
            old: before.prefixes().get(name).map(str::to_owned),
            new: after.prefixes().get(name).map(str::to_owned),
        })
        .collect();
    DocChange {
        removed,
        added,
        prefixes,
    }
}

/// Whether the text steps of `replay` change a text of `sources` they fit.
fn changes_texts(replay: &Restore, sources: &Sources) -> bool {
    replay.text.iter().any(|step| {
        sources
            .get(step.doc)
            .and_then(|source| replayed_edits(source, &[step]))
            .is_some_and(|edits| !edits.is_empty())
    })
}

/// The edit that replays `steps` on `source`, if it finds the text it expects. The writer records one text step per
/// document and undo step; with several, the text is written anew.
fn replayed_edits(source: &SourceText, steps: &[&TextStep]) -> Option<Vec<TextEdit>> {
    let [step] = steps else {
        return None;
    };
    let fits = step.edits.iter().all(|edit| edit.fits(source.text()));
    (source.fingerprint() == step.after && fits).then(|| step.edits.clone())
}

/// Every document `tx` refers to exists, and every one it changes is editable.
fn check_documents(tx: &Transaction, base: &Snapshot) -> Result<(), Rejection> {
    let mut unknown = Vec::new();
    for (command, cmd) in tx.commands.iter().enumerate() {
        let mut docs = cmd.documents();
        docs.dedup();
        for doc in docs {
            if base.document(doc).is_none() {
                unknown.push(Violation {
                    command,
                    kind: crate::ViolationKind::UnknownDocument(doc),
                });
            }
        }
    }
    if !unknown.is_empty() {
        return Err(Rejection::Invalid(unknown));
    }
    let mut read_only: BTreeMap<DocId, ReadOnly> = BTreeMap::new();
    for doc in tx.commands.iter().flat_map(|cmd| cmd.written_documents()) {
        if let Some(Err(err)) = base.document(doc).map(|d| d.check_editable()) {
            read_only.insert(doc, err);
        }
    }
    if read_only.is_empty() {
        Ok(())
    } else {
        Err(Rejection::ReadOnly(read_only.into_values().collect()))
    }
}

/// The latest snapshot for readers on any thread. Cloning is cheap; all clones see each new revision.
#[derive(Clone)]
pub struct Snapshots(Arc<RwLock<Published>>);

/// A model snapshot and the source texts of the same revision.
struct Published {
    model: Snapshot,
    sources: Sources,
}

impl Snapshots {
    /// The latest published model snapshot. Only the cheap clone happens under the lock.
    pub fn latest(&self) -> Snapshot {
        // A panic while holding the lock cannot leave a half-written snapshot: the swap is one assignment.
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .model
            .clone()
    }

    /// The latest published model snapshot and the source texts of the same revision, taken together.
    pub fn latest_with_sources(&self) -> (Snapshot, Sources) {
        let published = self.0.read().unwrap_or_else(PoisonError::into_inner);
        (published.model.clone(), published.sources.clone())
    }

    fn publish(&self, published: Published) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = published;
    }
}

impl fmt::Debug for Snapshots {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Snapshots")
            .field(&self.latest().revision())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use horned_owl::model::{Build, DeclareClass};
    use model::{Comp, Component, LoadOptions, load};

    use super::*;
    use crate::{Command, ViolationKind};

    /// What RDF reads as nothing is not taken: it would drop the change unseen. Nor is a change that takes
    /// nothing.
    #[test]
    fn reading_back_as_nothing_or_as_the_same_takes_nothing() {
        let text = "@prefix : <http://example.org/> .\n\
                    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                    :A a owl:Class .\n";
        let (parsed, _) = syntax::read_tolerant(syntax::SyntaxLanguage::Turtle, text, &[]).unwrap();
        let mut writer = Writer::new();
        let doc = writer.add_document("o.ttl".into(), Editable::default(), parsed);
        let snapshot = writer.snapshot();
        let after = snapshot.document(doc).unwrap();
        let comps: Vec<Arc<Comp>> = after
            .store()
            .iter()
            .map(|(_, c)| Arc::new(c.clone()))
            .collect();
        assert!(!comps.is_empty());
        assert_eq!(read_back_commands(after, &comps, &[]), None);
        assert_eq!(read_back_commands(after, &comps, &comps), None);
        let other: Arc<Comp> = Arc::new(
            Component::from(DeclareClass(Build::new_arc().class("http://example.org/B"))).into(),
        );
        assert_eq!(
            read_back_commands(after, &comps, std::slice::from_ref(&other)).map(|c| c.len()),
            Some(comps.len() + 1)
        );
    }

    #[test]
    fn merged_inputs_hold_one_text_edit() {
        let text = "@prefix : <http://example.org/> .\n\
                    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                    :A a owl:Class .\n";
        let (parsed, source) =
            syntax::read_tolerant(syntax::SyntaxLanguage::Turtle, text, &[]).unwrap();
        let mut writer = Writer::new();
        let doc =
            writer.add_document_with_source("o.ttl".into(), Editable::default(), parsed, source);
        let start = std::time::Instant::now();
        let at = text.len();
        for (i, typed) in [":", "B", " a owl:Class ."].into_iter().enumerate() {
            let position = at + [0, 1, 2][i];
            let edit = TextEdit {
                range: position..position,
                text: typed.to_owned(),
            };
            let (snapshot, sources) = writer.snapshots().latest_with_sources();
            let tx =
                crate::plan_input(&snapshot, &sources, doc, vec![edit], &[], "Typing").unwrap();
            let coalesce = Coalesce {
                key: "line 3".to_owned(),
                at: start,
            };
            writer.apply_coalesced(tx, coalesce).unwrap();
        }
        let top = writer.undo.top().unwrap();
        let edits: Vec<&Command> = top
            .inverse
            .commands
            .iter()
            .filter(|cmd| matches!(cmd, Command::ApplyTextEdits { .. }))
            .collect();
        assert_eq!(edits.len(), 1, "{:?}", top.inverse.commands);
        writer.undo().unwrap();
        assert_eq!(writer.sources().get(doc).unwrap().text(), text);
    }

    /// A Turtle document with a few statements, and an edit that adds a superclass to `:A`.
    fn planned_setup() -> (Writer, DocId, TextEdit) {
        let text = "@prefix : <http://example.org/> .\n\
                    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\n\
                    :A a owl:Class .\n\n\
                    :B a owl:Class .\n\n\
                    :C a owl:Class ; rdfs:subClassOf :B .\n";
        let (parsed, source) =
            syntax::read_tolerant(syntax::SyntaxLanguage::Turtle, text, &[]).unwrap();
        let mut writer = Writer::new();
        let doc =
            writer.add_document_with_source("o.ttl".into(), Editable::default(), parsed, source);
        let at = text.find(":A a owl:Class").unwrap() + ":A a owl:Class".len();
        let edit = TextEdit {
            range: at..at,
            text: " ; rdfs:subClassOf :B".to_owned(),
        };
        (writer, doc, edit)
    }

    fn plan(writer: &Writer, doc: DocId, edit: &TextEdit) -> crate::PlannedInput {
        let (snapshot, sources) = writer.snapshots().latest_with_sources();
        crate::plan_input_planned(&snapshot, &sources, doc, vec![edit.clone()], &[], "Typing")
            .unwrap()
    }

    fn coalesce() -> Coalesce {
        Coalesce {
            key: "line".to_owned(),
            at: std::time::Instant::now(),
        }
    }

    /// The state of `doc`: its text, and its components with their spans (keys differ from load to load).
    fn state(writer: &Writer, doc: DocId) -> (String, Vec<(String, Vec<syntax::Span>)>) {
        let snapshot = writer.snapshot();
        let store = snapshot.document(doc).unwrap().store();
        let sources = writer.sources();
        let source = sources.get(doc).unwrap();
        let mut comps: Vec<(String, Vec<syntax::Span>)> = store
            .iter()
            .map(|(key, c)| (format!("{c:?}"), source.spans(key)))
            .collect();
        comps.sort_by(|a, b| a.0.cmp(&b.0));
        (source.text().to_string(), comps)
    }

    #[test]
    fn writer_uses_the_planned_input() {
        // What planning found out spares the writer working the input out again; the result is the same.
        let (mut planned_writer, doc, edit) = planned_setup();
        let planned = plan(&planned_writer, doc, &edit);
        assert!(planned.hint.is_some());
        planned_writer.apply_planned(planned, coalesce()).unwrap();
        let (mut plain_writer, doc, edit) = planned_setup();
        let tx = plan(&plain_writer, doc, &edit).transaction;
        plain_writer.apply_coalesced(tx, coalesce()).unwrap();
        assert_eq!(state(&planned_writer, doc), state(&plain_writer, doc));
    }

    #[test]
    fn writer_plans_anew_when_the_source_changed() {
        // A plan made on another source text (here: an equal copy) is not used; the writer works the input out
        // again and comes to the same result.
        let (mut writer, doc, edit) = planned_setup();
        let mut planned = plan(&writer, doc, &edit);
        if let Some(hint) = planned.hint.as_mut() {
            hint.base = Arc::new((*hint.base).clone());
        }
        writer.apply_planned(planned, coalesce()).unwrap();
        let (mut plain_writer, doc, edit) = planned_setup();
        let tx = plan(&plain_writer, doc, &edit).transaction;
        plain_writer.apply(tx).unwrap();
        assert_eq!(state(&writer, doc), state(&plain_writer, doc));
        let sources = writer.sources();
        assert!(
            sources
                .get(doc)
                .unwrap()
                .text()
                .to_string()
                .contains(":A a owl:Class ; rdfs:subClassOf :B")
        );
    }

    #[test]
    fn rejected_undo_keeps_the_step() {
        // Through the writer, every change is an undo step or removes the steps it breaks; only a change past
        // the writer (reloading without `forget_undo`) can make undo fail. Simulate one.
        let mut writer = Writer::new();
        let parsed = load(
            "Ontology(<http://example.org/o>)".as_bytes(),
            &LoadOptions::default(),
        )
        .unwrap();
        let doc = writer.add_document("o.ofn".into(), Editable::default(), parsed);
        let comp: Comp =
            Component::from(DeclareClass(Build::new_arc().class("http://example.org/X"))).into();
        let tx = Transaction {
            label: "Add X".into(),
            commands: vec![Command::AddComponent {
                doc,
                component: Arc::new(comp),
            }],
            expected: writer.revision(),
        };
        let id = writer.apply(tx).unwrap().created[0];
        let mut change = writer.ws.change();
        change
            .document_mut(doc)
            .unwrap()
            .store_mut()
            .remove(id.key)
            .unwrap();
        let snapshot = change.commit();
        writer.publish(snapshot, ChangeSet::default());

        let state = writer.undo_state();
        let revision = writer.revision();
        assert_eq!(
            writer.undo(),
            Err(Rejection::Invalid(vec![Violation {
                command: 0,
                kind: ViolationKind::UnknownComponent(id),
            }]))
        );
        assert_eq!(writer.undo_state(), state);
        assert_eq!(writer.revision(), revision);
    }
}
