//! Source mapping after opening or reloading: one task per document
//! hands its text to the writer. Commands wait for the documents they change;
//! views of pending documents are partial. The mapping of a document can be put off until someone raises or waits
//! for it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use model::{Comp, DocId, Document};
use syntax::{Boundaries, PendingSource, Provisional, SourceText, SyntaxLanguage, Text};
use tasks::{Priority, Task, TaskCtx, TaskError, TaskHandle, TaskKind};

use crate::error::ApiError;
use crate::message::{Message, msg};

/// Hands the text of a mapping (document, its number) to the writer; `false` if the writer did not take it.
pub(crate) type Deliver = Box<dyn FnOnce(DocId, u64, Arc<Document>, SourceText) -> bool + Send>;

/// Submits a mapping task that was put off; `None` if the tasks are gone (the core shuts down).
pub(crate) type Start = Box<dyn Fn(MapSource) -> Option<TaskHandle<()>> + Send + Sync>;

/// Tells the writer that the mapping of a document (with its number) failed.
pub(crate) type TellFailed = Box<dyn Fn(DocId, u64) + Send + Sync>;

/// Which documents are pending, and waiting for them.
#[derive(Default)]
pub(crate) struct Mapping {
    state: Mutex<State>,
    changed: Condvar,
    /// Starts the mappings put off ([`Mapping::defer`]) once they are raised.
    start: OnceLock<Start>,
    /// Tells of each mapping that failed.
    tell_failed: OnceLock<TellFailed>,
}

/// The text of a document without a source text, as read.
pub(crate) struct UnmappedText {
    pub(crate) text: Text,
    pub(crate) language: SyntaxLanguage,
    /// Why its mapping failed; `None` while it is pending.
    pub(crate) failed: Option<Message>,
}

/// The text of a document without a source text, as read.
struct PendingText {
    text: Text,
    language: SyntaxLanguage,
    boundaries: Arc<Mutex<Boundaries>>,
    /// Held by the [`Scan`] of the text while there is one: no second one is started.
    scanning: Arc<AtomicBool>,
}

/// How much text a request for provisional colors scans for block starts itself, a few milliseconds' work; more is
/// left to a task ([`Scan`]).
const SCAN_INLINE: usize = 1024 * 1024;

/// Scans the text of a pending document for its block starts, all of them, so that requests for its provisional
/// colors find them; ends early once the text is no longer pending.
pub(crate) struct Scan {
    doc: DocId,
    generation: u64,
    text: Text,
    boundaries: Arc<Mutex<Boundaries>>,
    /// The text's flag that a scan is there; dropping the scan clears it, whether it ran, was cancelled or never
    /// ran, so that a request after one that did not finish starts another.
    scanning: Arc<AtomicBool>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.scanning.store(false, Ordering::Release);
    }
}

impl Scan {
    /// The document whose text it scans.
    pub(crate) fn doc(&self) -> DocId {
        self.doc
    }

    /// The scan as a task: `stop` says that the text is no longer pending, `done` that the starts are there.
    pub(crate) fn task(
        self,
        stop: Box<dyn Fn(DocId, u64) -> bool + Send>,
        done: Box<dyn Fn() + Send>,
    ) -> ScanTask {
        ScanTask {
            scan: self,
            stop,
            done,
        }
    }
}

/// A [`Scan`] with what tells it to stop and what it tells when done.
pub(crate) struct ScanTask {
    scan: Scan,
    stop: Box<dyn Fn(DocId, u64) -> bool + Send>,
    done: Box<dyn Fn() + Send>,
}

impl Task for ScanTask {
    type Output = ();

    fn title(&self) -> tasks::Words {
        msg!("task-find-blocks").into()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<()>) -> Result<(), TaskError> {
        ctx.indeterminate();
        let scan = &self.scan;
        // Requests meanwhile find the starts locked and answer without colors at once.
        let mut boundaries = scan
            .boundaries
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let stop = || ctx.is_cancelled() || (self.stop)(scan.doc, scan.generation);
        if boundaries.scan_all(&scan.text, &stop) {
            drop(boundaries);
            (self.done)();
        }
        Ok(())
    }
}

#[derive(Default)]
struct State {
    /// The pending documents, with their task once it is submitted.
    pending: HashMap<DocId, Option<TaskHandle<()>>>,
    /// The text as read, available to the source view until the writer has the mapped one, also after the mapping
    /// failed, with the block starts found in it for its provisional colors.
    texts: HashMap<DocId, PendingText>,
    /// Documents raised to high priority before their task was submitted.
    raised: HashSet<DocId>,
    /// Pending documents whose task is not submitted until they are raised: nobody needs their text yet.
    deferred: HashMap<DocId, MapSource>,
    /// Documents whose mapping failed, with the reason.
    failed: HashMap<DocId, Message>,
    /// The core is shutting down: mappings stop, waiting ends.
    closing: bool,
    /// Documents removed (closing a project, deleting files): their mappings stop, their texts are dropped, a late
    /// registration is refused, and whoever waited for them gets [`ApiError::NoProject`]. Ids are never issued again;
    /// an entry is one number per document removed in the core's life.
    forgotten: HashSet<DocId>,
    /// The latest mapping of each document, numbered by the writer revision that made it pending: a later load or
    /// reload starts a new one and the older ones stop, whichever registers first.
    generations: HashMap<DocId, u64>,
    /// Test holds that pause mappings before conversion.
    holds: usize,
    /// Test guards that let mappings fail.
    #[cfg(any(test, feature = "test-hooks"))]
    failures: usize,
}

impl Mapping {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The writer has a new version of `doc` from its revision `generation` on, whose source text is registered with
    /// [`register`](Self::register) next. Told by the writer with the step that made the version, so that nobody finds
    /// `doc` without a text and not pending, or hears that the writer refused the text of the version before: whoever
    /// waits goes on waiting, for the new text.
    pub(crate) fn expect(&self, doc: DocId, generation: u64) {
        let mut state = self.lock();
        if state.forgotten.contains(&doc) {
            return;
        }
        let Some(put_off) = take_over(&mut state, doc, generation) else {
            return;
        };
        state.pending.insert(doc, None);
        drop(state);
        drop(put_off);
        self.changed.notify_all();
    }

    /// Marks `doc` as pending with the mapping `generation`, the writer revision that made it pending, before its
    /// task is submitted: one still running for `doc` stops at its next stage, and its text is dropped. `false`, and
    /// nothing changes, if a mapping of a later revision is there or `doc` was removed: that one owns the text. Who
    /// asked for a text [expected](Self::expect) has asked for this one.
    pub(crate) fn register(
        &self,
        doc: DocId,
        generation: u64,
        text: (Text, SyntaxLanguage),
    ) -> bool {
        let mut state = self.lock();
        if state.forgotten.contains(&doc) {
            return false;
        }
        let mut put_off = None;
        if !is_expected(&state, doc, generation) {
            let Some(before) = take_over(&mut state, doc, generation) else {
                return false;
            };
            put_off = before;
            state.pending.insert(doc, None);
        }
        let (text, language) = text;
        state.texts.insert(
            doc,
            PendingText {
                text,
                language,
                boundaries: Arc::new(Mutex::new(Boundaries::new(language))),
                scanning: Arc::new(AtomicBool::new(false)),
            },
        );
        drop(state);
        drop(put_off);
        true
    }

    /// Sets what starts the mappings put off; the first call counts.
    pub(crate) fn set_start(&self, start: Start) {
        if self.start.set(start).is_err() {
            logging::warn!("the mapping already has its start");
        }
    }

    /// Sets what tells the writer of each mapping that failed; the first call counts.
    pub(crate) fn set_tell_failed(&self, tell: TellFailed) {
        if self.tell_failed.set(tell).is_err() {
            logging::warn!("the mapping already has whom to tell of failures");
        }
    }

    /// Puts off the task of the mapping registered for its document until someone raises or waits for the
    /// document; one raised since its registration starts at once. A newer mapping of the document drops it.
    pub(crate) fn defer(&self, task: MapSource) {
        let mut state = self.lock();
        if is_superseded(&state, task.doc, task.generation)
            || state.forgotten.contains(&task.doc)
            || !state.pending.contains_key(&task.doc)
        {
            return;
        }
        if state.raised.contains(&task.doc) {
            drop(state);
            self.start(vec![task]);
            return;
        }
        state.deferred.insert(task.doc, task);
        drop(state);
        // Whoever waits for the document starts it.
        self.changed.notify_all();
    }

    /// The text of `doc` as it was read, pending or with a mapping that failed; `None` once it is mapped or gone.
    pub(crate) fn unmapped_text(&self, doc: DocId) -> Option<UnmappedText> {
        let state = self.lock();
        state.texts.get(&doc).map(|t| UnmappedText {
            text: t.text.clone(),
            language: t.language,
            failed: state.failed.get(&doc).cloned(),
        })
    }

    /// The colors and folds of the editor range `from..to` of the unmapped `doc`, from the blocks around it parsed
    /// alone, with its text; `None` once it is mapped or gone. Runs on the caller's thread, not under the lock of the
    /// mapping, and never long: if more than [`SCAN_INLINE`] bytes before the range are not scanned for block starts
    /// yet, it answers without colors and gives the [`Scan`] to run as a task, once per text (`None` if one was given);
    /// a request while the scan runs gets no colors either.
    pub(crate) fn provisional(
        &self,
        doc: DocId,
        from: usize,
        to: usize,
    ) -> Option<(Text, Provisional, Option<Scan>)> {
        let (text, boundaries, generation) = {
            let state = self.lock();
            let pending = state.texts.get(&doc)?;
            (
                pending.text.clone(),
                Arc::clone(&pending.boundaries),
                state.generations.get(&doc).copied().unwrap_or_default(),
            )
        };
        let range = text.editor_range(from, to);
        let stop = || self.scan_stopped(doc, generation);
        let mut starts = match boundaries.try_lock() {
            Ok(starts) => starts,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                return Some((text, Provisional::default(), None));
            }
        };
        if starts.unscanned_before(range.end) > SCAN_INLINE {
            drop(starts);
            let scanning = self
                .lock()
                .texts
                .get(&doc)
                .map(|pending| Arc::clone(&pending.scanning));
            let scan = scanning
                .filter(|scanning| !scanning.swap(true, Ordering::AcqRel))
                .map(|scanning| Scan {
                    doc,
                    generation,
                    text: text.clone(),
                    boundaries: Arc::clone(&boundaries),
                    scanning,
                });
            return Some((text, Provisional::default(), scan));
        }
        let provisional = starts.decorations(&text, range, &stop);
        drop(starts);
        Some((text, provisional, None))
    }

    /// Whether the text the mapping `generation` of `doc` was read from is no longer pending: mapped, superseded or
    /// gone.
    pub(crate) fn scan_stopped(&self, doc: DocId, generation: u64) -> bool {
        !self.lock().texts.contains_key(&doc) || self.is_stopped(doc, generation)
    }

    /// The text of `doc` is not mapped any more: the writer revision `generation` read its file again without one.
    /// A mapping still running stops at its next stage; one of a later revision stays.
    pub(crate) fn supersede(&self, doc: DocId, generation: u64) {
        let mut state = self.lock();
        let Some(put_off) = take_over(&mut state, doc, generation) else {
            return;
        };
        drop(state);
        drop(put_off);
        self.changed.notify_all();
    }

    /// The task of the mapping `generation` of `doc`; raised at once if it was asked for. A newer mapping
    /// of `doc` ignores it.
    pub(crate) fn set_task(&self, doc: DocId, generation: u64, handle: TaskHandle<()>) {
        let mut state = self.lock();
        if is_superseded(&state, doc, generation) {
            return;
        }
        if state.raised.remove(&doc) {
            handle.set_priority(Priority::High);
        }
        if let Some(slot) = state.pending.get_mut(&doc) {
            *slot = Some(handle);
        }
    }

    /// Whether any of `docs` has no source text yet, also one whose mapping is put off: a command on it waits.
    pub(crate) fn any_pending(&self, docs: impl IntoIterator<Item = DocId>) -> bool {
        let state = self.lock();
        docs.into_iter().any(|doc| state.pending.contains_key(&doc))
    }

    /// Whether any of `docs` is being mapped now: a view that reads it fills in once it is there. A mapping put off
    /// does not count, as nothing would end it, nor one [expected](Self::expect) that nobody asked for, which may be
    /// put off.
    pub(crate) fn any_mapping(&self, docs: impl IntoIterator<Item = DocId>) -> bool {
        let state = self.lock();
        docs.into_iter().any(|doc| {
            state.pending.contains_key(&doc)
                && !state.deferred.contains_key(&doc)
                && (state.texts.contains_key(&doc) || state.raised.contains(&doc))
        })
    }

    /// Raises the mapping of `docs` to high priority: the user waits for them. A mapping put off starts.
    pub(crate) fn raise(&self, docs: &BTreeSet<DocId>) {
        let mut starting = Vec::new();
        let mut state = self.lock();
        for doc in docs {
            if let Some(task) = state.deferred.remove(doc) {
                state.raised.insert(*doc);
                starting.push(task);
                continue;
            }
            match state.pending.get(doc) {
                Some(Some(handle)) => {
                    handle.set_priority(Priority::High);
                }
                Some(None) => {
                    state.raised.insert(*doc);
                }
                None => {}
            }
        }
        drop(state);
        self.start(starting);
    }

    /// Starts the mappings `tasks` that were put off, raised; one removed or read again since is dropped.
    fn start(&self, tasks: Vec<MapSource>) {
        for task in tasks {
            let (doc, generation) = (task.doc, task.generation);
            // Removed or read again since: nothing to start.
            if self.is_dropped(doc, generation) {
                continue;
            }
            match self.start.get().and_then(|start| start(task)) {
                Some(handle) => self.set_task(doc, generation, handle),
                None => {
                    self.lock().raised.remove(&doc);
                    self.failed(doc, generation, msg!("error-core-shut-down"));
                }
            }
        }
    }

    /// Waits until none of `docs` is pending, raising their mapping, also one a reload puts off meanwhile. Fails if a mapping
    /// failed, the project of one it waited for was closed, or the core shuts down.
    pub(crate) fn wait(&self, docs: &BTreeSet<DocId>) -> Result<(), ApiError> {
        // The version of each document whose mapping was raised.
        let mut raised: HashMap<DocId, Option<u64>> = HashMap::new();
        let mut state = self.lock();
        let waiting: Vec<DocId> = docs
            .iter()
            .copied()
            .filter(|doc| state.pending.contains_key(doc))
            .collect();
        loop {
            if state.closing {
                return Err(ApiError::Stopped);
            }
            if waiting.iter().any(|doc| state.forgotten.contains(doc)) {
                return Err(ApiError::NoProject);
            }
            if let Some((doc, message)) = docs
                .iter()
                .find_map(|doc| state.failed.get(doc).map(|m| (*doc, m.clone())))
            {
                return Err(ApiError::SourceMapping { doc, message });
            }
            if !docs.iter().any(|doc| state.pending.contains_key(doc)) {
                return Ok(());
            }
            // At first, and for each version read again meanwhile, whose mapping may be put off for want of anyone who
            // waits.
            let raise: BTreeSet<DocId> = docs
                .iter()
                .copied()
                .filter(|doc| state.pending.contains_key(doc))
                .filter(|doc| {
                    let version = state.generations.get(doc).copied();
                    raised.insert(*doc, version) != Some(version)
                })
                .collect();
            if !raise.is_empty() {
                drop(state);
                self.raise(&raise);
                state = self.lock();
                continue;
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Waits until no document is pending; fails like [`wait`](Self::wait), also for a mapping that failed before.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn wait_all(&self) -> Result<(), ApiError> {
        let docs: BTreeSet<DocId> = {
            let state = self.lock();
            state
                .pending
                .keys()
                .chain(state.failed.keys())
                .copied()
                .collect()
        };
        self.wait(&docs)
    }

    /// The writer took the text of the mapping `generation` of `doc`; a newer mapping stays pending.
    pub(crate) fn done(&self, doc: DocId, generation: u64) {
        let mut state = self.lock();
        if is_superseded(&state, doc, generation) {
            return;
        }
        state.pending.remove(&doc);
        state.texts.remove(&doc);
        drop(state);
        self.changed.notify_all();
    }

    /// The mapping `generation` of `doc` failed; the document has no source text, only the text as read, and commands
    /// on it fail. The writer tells everyone who shows it. A newer mapping of `doc` is not touched: it decides for
    /// itself.
    pub(crate) fn failed(&self, doc: DocId, generation: u64, message: Message) {
        let mut state = self.lock();
        if state.forgotten.contains(&doc) || is_superseded(&state, doc, generation) {
            return;
        }
        state.pending.remove(&doc);
        state.failed.insert(doc, message);
        drop(state);
        self.changed.notify_all();
        if let Some(tell) = self.tell_failed.get() {
            tell(doc, generation);
        }
    }

    /// Whether the mapping `generation` of `doc` failed and none came since.
    pub(crate) fn has_failed(&self, doc: DocId, generation: u64) -> bool {
        let state = self.lock();
        state.failed.contains_key(&doc) && !is_superseded(&state, doc, generation)
    }

    /// The core shuts down: running mappings stop at their next stage, those put off are dropped, waiting ends.
    pub(crate) fn close(&self) {
        let deferred = {
            let mut state = self.lock();
            state.closing = true;
            std::mem::take(&mut state.deferred)
        };
        drop(deferred);
        self.changed.notify_all();
    }

    /// The documents `docs` were removed: their mappings stop at their next stage and their
    /// texts are dropped; commands waiting for them get [`ApiError::NoProject`]. Returns at once.
    pub(crate) fn forget(&self, docs: &BTreeSet<DocId>) {
        let mut put_off = Vec::new();
        let mut state = self.lock();
        for doc in docs {
            state.pending.remove(doc);
            state.texts.remove(doc);
            state.raised.remove(doc);
            put_off.extend(state.deferred.remove(doc));
            state.failed.remove(doc);
            // Kept out by `forgotten` from now on, whatever number a late mapping has.
            state.generations.remove(doc);
            state.forgotten.insert(*doc);
        }
        drop(state);
        drop(put_off);
        self.changed.notify_all();
    }

    /// Whether the mapping `generation` of `doc` is to stop: the core shuts down, the document was removed or is
    /// mapped anew.
    fn is_stopped(&self, doc: DocId, generation: u64) -> bool {
        let state = self.lock();
        state.closing || state.forgotten.contains(&doc) || is_superseded(&state, doc, generation)
    }

    /// Whether what the mapping `generation` of `doc` produces is to be dropped: the document was removed or is
    /// mapped anew.
    pub(crate) fn is_dropped(&self, doc: DocId, generation: u64) -> bool {
        let state = self.lock();
        state.forgotten.contains(&doc) || is_superseded(&state, doc, generation)
    }

    /// Keeps mapping tasks from starting until the hold is dropped.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn hold(self: &Arc<Self>) -> MappingHold {
        self.lock().holds += 1;
        MappingHold(Arc::clone(self))
    }

    /// Lets every mapping that runs fail until the guard is dropped.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn fail(self: &Arc<Self>) -> MappingFailure {
        self.lock().failures += 1;
        MappingFailure(Arc::clone(self))
    }

    fn until_released(&self, doc: DocId, generation: u64) {
        let mut state = self.lock();
        while state.holds > 0
            && !state.closing
            && !state.forgotten.contains(&doc)
            && !is_superseded(&state, doc, generation)
        {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Makes `generation` the latest mapping of `doc` in `state` if it is later than every one so far; the pending one,
/// if any, goes. A mapping put off comes back, to be dropped outside the lock. `None`, and nothing changes, for an
/// earlier or the same generation.
fn take_over(state: &mut State, doc: DocId, generation: u64) -> Option<Option<MapSource>> {
    if state
        .generations
        .get(&doc)
        .is_some_and(|latest| *latest >= generation)
    {
        return None;
    }
    state.generations.insert(doc, generation);
    state.pending.remove(&doc);
    state.texts.remove(&doc);
    state.raised.remove(&doc);
    state.failed.remove(&doc);
    Some(state.deferred.remove(&doc))
}

/// Whether the text of the mapping `generation` of `doc` is [expected](Mapping::expect) and not registered yet.
fn is_expected(state: &State, doc: DocId, generation: u64) -> bool {
    state.generations.get(&doc) == Some(&generation)
        && state.pending.contains_key(&doc)
        && !state.texts.contains_key(&doc)
}

fn is_superseded(state: &State, doc: DocId, generation: u64) -> bool {
    state
        .generations
        .get(&doc)
        .is_some_and(|latest| *latest != generation)
}

/// Keeps the source texts of the core from being mapped while it lives, so that tests see the documents pending.
/// See [`Core::hold_source_mapping`](crate::Core::hold_source_mapping).
#[cfg(any(test, feature = "test-hooks"))]
pub struct MappingHold(Arc<Mapping>);

#[cfg(any(test, feature = "test-hooks"))]
impl Drop for MappingHold {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.holds = state.holds.saturating_sub(1);
        drop(state);
        self.0.changed.notify_all();
    }
}

/// Lets the mappings of the core fail as if the texts did not parse while it lives.
/// See [`Core::fail_source_mapping`](crate::Core::fail_source_mapping).
#[cfg(any(test, feature = "test-hooks"))]
pub struct MappingFailure(Arc<Mapping>);

#[cfg(any(test, feature = "test-hooks"))]
impl Drop for MappingFailure {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.failures = state.failures.saturating_sub(1);
    }
}

/// Maps the source text of one document on its snapshot and hands it to the writer.
pub(crate) struct MapSource {
    pub(crate) title: Message,
    pub(crate) doc: DocId,
    pub(crate) source: PendingSource,
    /// The components as loaded; the store of `version` holds them.
    pub(crate) components: Vec<Arc<Comp>>,
    pub(crate) version: Arc<Document>,
    /// The mapping it belongs to; weak, since one put off lives in it.
    pub(crate) mapping: Weak<Mapping>,
    /// The number of this mapping of `doc` ([`Mapping::register`]).
    pub(crate) generation: u64,
    pub(crate) deliver: Deliver,
}

impl Task for MapSource {
    type Output = ();

    fn title(&self) -> tasks::Words {
        self.title.clone().into()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Load
    }

    /// Whoever waits for the text waits until the mapping ends: one cancelled in the queue never would.
    fn cancellable(&self) -> bool {
        false
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<()>) -> Result<(), TaskError> {
        let MapSource {
            doc,
            source,
            components,
            version,
            mapping,
            generation,
            deliver,
            ..
        } = *self;
        let Some(mapping) = mapping.upgrade() else {
            return Ok(());
        };
        mapping.until_released(doc, generation);
        ctx.indeterminate();
        let mapped = panic::catch_unwind(AssertUnwindSafe(|| {
            let _span = logging::span!("map_source").entered();
            let store = version.store();
            source.into_source_text(&components, |c| store.find(c), &|| {
                mapping.is_stopped(doc, generation)
            })
        }));
        #[cfg(any(test, feature = "test-hooks"))]
        let mapped = if mapping.lock().failures > 0 {
            Ok(None)
        } else {
            mapped
        };
        drop(components);
        // Closed or superseded documents must not publish this mapping.
        if mapping.is_dropped(doc, generation) {
            logging::debug!(
                "mapping ended after the document was removed or read again",
                doc = doc
            );
            return Ok(());
        }
        let file = version.path().to_owned();
        let failure = match mapped {
            Ok(Some(text)) => {
                if deliver(doc, generation, version, text) || mapping.is_dropped(doc, generation) {
                    return Ok(());
                }
                msg!("error-source-not-taken")
            }
            Ok(None) if mapping.is_stopped(doc, generation) => msg!("error-core-shut-down"),
            Ok(None) => msg!("error-source-unparsed"),
            Err(_) => msg!("error-mapping-panicked"),
        };
        if mapping.is_stopped(doc, generation) {
            logging::debug!("no source text", file = file, why = failure);
        } else {
            logging::warn!(
                "no source text; the file cannot be changed",
                file = file,
                why = failure
            );
        }
        mapping.failed(doc, generation, failure.clone());
        Err(TaskError::Failed(failure.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> (Text, SyntaxLanguage) {
        (Text::new(s), SyntaxLanguage::Turtle)
    }

    /// A document without its source text yet, and a mapping of it for each of `generations`.
    fn put_off(mapping: &Arc<Mapping>, generations: [u64; 2]) -> (DocId, [MapSource; 2]) {
        let mut writer = commands::Writer::new();
        let (parsed, source) = syntax::read_functional_pending("Ontology(<urn:test>)");
        let doc = writer.add_document_pending(
            "a.ofn".into(),
            model::Editable::default(),
            parsed,
            &source,
        );
        let version = writer.snapshot().document(doc).cloned().unwrap();
        let tasks = generations.map(|generation| {
            let (parsed, source) = syntax::read_functional_pending("Ontology(<urn:test>)");
            MapSource {
                title: crate::message::foreign("Map a.ofn"),
                doc,
                source,
                components: parsed.components,
                version: Arc::clone(&version),
                mapping: Arc::downgrade(mapping),
                generation,
                deliver: Box::new(|_, _, _, _| true),
            }
        });
        (doc, tasks)
    }

    #[test]
    fn raising_a_source_between_registration_and_deferral_starts_it() {
        let mapping = Arc::new(Mapping::default());
        let started = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&started);
        mapping.set_start(Box::new(move |_| {
            flag.store(true, Ordering::SeqCst);
            None
        }));
        let (doc, [task, _]) = put_off(&mapping, [1, 2]);
        assert!(mapping.register(doc, 1, text("source")));
        mapping.raise(&BTreeSet::from([doc]));
        mapping.defer(task);
        assert!(
            started.load(Ordering::SeqCst),
            "a prior request must start the deferred mapping"
        );
    }

    #[test]
    fn a_source_read_again_and_put_off_while_someone_waits_is_mapped() {
        let mapping = Arc::new(Mapping::default());
        let (sent, started) = std::sync::mpsc::channel();
        mapping.set_start(Box::new(move |task: MapSource| {
            let _ = sent.send(task.generation);
            None
        }));
        let (doc, [first, second]) = put_off(&mapping, [1, 2]);
        assert!(mapping.register(doc, 1, text("opened")));
        mapping.defer(first);
        // Its task runs, as far as the mapping knows, and a reload reads the file again.
        drop(mapping.lock().deferred.remove(&doc));
        let waiting = {
            let mapping = Arc::clone(&mapping);
            std::thread::spawn(move || mapping.wait(&BTreeSet::from([doc])))
        };
        while !mapping.lock().raised.contains(&doc) {
            std::thread::yield_now();
        }
        assert!(mapping.register(doc, 2, text("reloaded")));
        mapping.defer(second);
        let guard = std::time::Duration::from_secs(10);
        assert_eq!(started.recv_timeout(guard), Ok(2), "nobody maps it");
        mapping.close();
        assert!(waiting.join().is_ok());
    }

    #[test]
    fn a_source_asked_for_while_it_is_expected_is_mapped_once_it_is_registered() {
        let mapping = Arc::new(Mapping::default());
        let (sent, started) = std::sync::mpsc::channel();
        mapping.set_start(Box::new(move |task: MapSource| {
            let _ = sent.send(task.generation);
            None
        }));
        let (doc, [first, second]) = put_off(&mapping, [1, 2]);
        assert!(mapping.register(doc, 1, text("opened")));
        mapping.defer(first);
        mapping.expect(doc, 2);
        assert!(mapping.any_pending([doc]) && !mapping.any_mapping([doc]));
        assert!(
            mapping.unmapped_text(doc).is_none(),
            "the text before is gone"
        );
        mapping.raise(&BTreeSet::from([doc]));
        assert!(mapping.any_mapping([doc]), "it comes for who asked");
        assert!(started.try_recv().is_err(), "the one before is not mapped");
        assert!(mapping.register(doc, 2, text("reloaded")));
        assert!(!mapping.register(doc, 2, text("again")));
        mapping.defer(second);
        assert_eq!(started.try_recv(), Ok(2));
    }

    #[test]
    fn only_the_failure_of_an_expected_source_counts() {
        let mapping = Mapping::default();
        let doc = DocId::from_raw(1);
        let docs = BTreeSet::from([doc]);
        assert!(mapping.register(doc, 1, text("opened")));
        mapping.expect(doc, 2);
        mapping.failed(doc, 1, msg!("error-source-not-taken"));
        assert!(mapping.any_pending([doc]));
        assert!(mapping.register(doc, 2, text("reloaded")));
        mapping.failed(doc, 2, msg!("error-source-unparsed"));
        assert!(matches!(
            mapping.wait(&docs),
            Err(ApiError::SourceMapping { .. })
        ));
        // Read again, it has another chance; removed, nobody waits any longer, whatever the writer says late.
        mapping.expect(doc, 3);
        assert!(mapping.any_pending([doc]));
        mapping.forget(&docs);
        mapping.expect(doc, 4);
        assert!(mapping.wait(&docs).is_ok() && !mapping.any_pending([doc]));
    }

    #[test]
    fn late_registration_cannot_restore_a_forgotten_source() {
        let mapping = Mapping::default();
        let doc = DocId::from_raw(1);
        mapping.forget(&BTreeSet::from([doc]));
        assert!(!mapping.register(doc, 1, text("late")));
        assert!(
            !mapping.any_pending([doc]) && mapping.unmapped_text(doc).is_none(),
            "removed documents must stay absent"
        );
    }

    #[test]
    fn waiting_for_all_sources_reports_an_earlier_failure() {
        let mapping = Mapping::default();
        let doc = DocId::from_raw(1);
        let generation = 1;
        assert!(mapping.register(doc, generation, text("source")));
        mapping.failed(doc, generation, crate::message::foreign("failed"));
        assert!(matches!(
            mapping.wait(&BTreeSet::from([doc])),
            Err(ApiError::SourceMapping { .. })
        ));
        assert!(
            matches!(mapping.wait_all(), Err(ApiError::SourceMapping { .. })),
            "waiting must report an already failed mapping"
        );
    }

    #[test]
    fn old_mapping_failure_keeps_the_new_mapping() {
        let mapping = Mapping::default();
        let doc = DocId::from_raw(1);
        let (old, new) = (1, 2);
        assert!(mapping.register(doc, old, text("old")));
        // A reload registers the document again before the old mapping reports its failure.
        assert!(mapping.register(doc, new, text("new")));
        mapping.failed(doc, old, msg!("error-source-not-taken"));
        assert!(mapping.any_pending([doc]));
        assert_eq!(
            mapping
                .unmapped_text(doc)
                .map(|t| t.text.to_string())
                .as_deref(),
            Some("new")
        );
        // A late success of the old mapping does not end the new one either.
        mapping.done(doc, old);
        assert!(mapping.any_pending([doc]));
        mapping.done(doc, new);
        assert!(mapping.wait(&BTreeSet::from([doc])).is_ok());
    }

    #[test]
    fn an_earlier_load_registered_late_leaves_the_later_mapping() {
        let mapping = Mapping::default();
        let doc = DocId::from_raw(1);
        assert!(mapping.register(doc, 5, text("reloaded")));
        assert!(!mapping.register(doc, 3, text("opened")));
        mapping.supersede(doc, 4);
        assert_eq!(
            mapping
                .unmapped_text(doc)
                .map(|t| t.text.to_string())
                .as_deref(),
            Some("reloaded")
        );
    }

    #[test]
    fn a_scan_that_ends_unfinished_leaves_room_for_another() {
        let mapping = Mapping::default();
        let doc = DocId::from_raw(1);
        let big: String = (0..100_000).map(|i| format!(":C{i} :p :D .\n")).collect();
        assert!(mapping.register(doc, 1, text(&big)));
        let end = big.len();
        let scan = |m: &Mapping| {
            m.provisional(doc, end - 10, end)
                .and_then(|(_, _, scan)| scan)
        };
        let first = scan(&mapping);
        assert!(first.is_some());
        assert!(scan(&mapping).is_none(), "a second scan while one is there");
        // Cancelled, failed or never run: the task and its scan are dropped.
        drop(first);
        assert!(scan(&mapping).is_some());
    }
}
