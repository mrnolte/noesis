//! Saving and the automatic-save policy.

use super::*;

impl Core {
    /// Saves `docs`: each on a task of the group „Save …“, which prepares the bytes on the latest snapshot,
    /// writes them atomically and has the writer record the new file state. Documents whose source texts are still
    /// being mapped are waited for first, so they are not rewritten. Documents without unsaved changes
    /// are left alone; one that fails does not stop the others. A file changed or deleted on disk is not
    /// overwritten unless the user chose „Keep Mine“ for it ([`keep_mine`](Core::keep_mine)); a document
    /// without format-preserving output needs `request.allow_rewrite` once. Call it outside the task pools.
    pub fn save(&self, docs: &[DocId], request: &SaveRequest) -> Result<SaveReport, ApiError> {
        let state = self.project()?;
        self.save_in(&state, docs, request)
    }

    /// Saves every document of the project with unsaved changes, like [`save`](Core::save) („Save All“).
    pub fn save_all(&self, request: &SaveRequest) -> Result<SaveReport, ApiError> {
        let state = self.project()?;
        let docs = unsaved_in(&state, &self.inner.snapshots.latest());
        self.save_in(&state, &docs, request)
    }

    /// [`save`](Core::save) for the project of `state`: the whole save stays with that opening, so a project opened
    /// meanwhile has none of its documents written by it.
    fn save_in(
        &self,
        state: &Arc<ProjectState>,
        docs: &[DocId],
        request: &SaveRequest,
    ) -> Result<SaveReport, ApiError> {
        if request.allow_rewrite {
            state
                .session
                .lock_choices()
                .rewrite
                .extend(docs.iter().copied());
        }
        self.save_documents(state, docs)
    }

    /// The documents the user agreed may be rewritten in a new layout, for the saved UI state.
    pub fn rewrite_allowed(&self) -> Vec<DocId> {
        self.session()
            .lock_choices()
            .rewrite
            .iter()
            .copied()
            .collect()
    }

    /// Agrees again, after opening, that `docs` may be rewritten in a new layout: the answer kept with the
    /// UI state of the project. Without an open project it is kept nowhere.
    pub fn allow_rewrite(&self, docs: &[DocId]) {
        self.session()
            .lock_choices()
            .rewrite
            .extend(docs.iter().copied());
    }

    /// „Keep Mine“ for the documents of `seen`, whose files changed on disk: the next save overwrites each file in
    /// the version the user was asked about, not in a later one. An answer about a version that is not the one to be
    /// decided about ([`externally_changed`](Core::externally_changed)) decides nothing; the one that is is asked
    /// about again ([`Event::ExternallyChanged`]).
    pub fn keep_mine(&self, seen: &[DiskChange]) -> Result<(), ApiError> {
        let state = self.project()?;
        let mut kept = Vec::with_capacity(seen.len());
        for change in seen {
            let doc = DocId::from(change.doc);
            path_of(&state, doc)?;
            kept.push((doc, change.disk.version()?));
        }
        let mut versions = state.session.disk_versions();
        let newer = kept
            .into_iter()
            .filter_map(|(doc, version)| versions.keep_mine(doc, version))
            .collect();
        self.tell_disk_versions(&versions, newer, Vec::new());
        Ok(())
    }

    /// Merges the files of `docs`, changed on disk, into the documents with their unsaved changes
    /// („Merge“): three-way on components with the version last read or written as the base; where a document
    /// changed what its file changed, the document is kept. The text is that of the file with the changes of the
    /// document written into it; what goes with that and is no component is not merged unless `agreed` names it
    /// ([`MergeReport::losses`]). One undo step „Merge External Changes“ per document;
    /// afterwards the next save overwrites the file. The files are read on tasks of the group „Merge …“. Call it
    /// outside the task pools.
    ///
    /// Each document is merged or reported in [`MergeReport::failed`]: all are checked first (still there, in their
    /// format, read without errors), and one that fails later does not take back those merged before it. The bases
    /// are taken before the files are read, so that a file saved meanwhile is never merged as an older read.
    pub fn merge_external(
        &self,
        docs: &[DocId],
        agreed: &[MergeLoss],
    ) -> Result<MergeReport, ApiError> {
        let report = self.merge(docs, agreed)?;
        self.let_go();
        Ok(report)
    }

    fn merge(&self, docs: &[DocId], agreed: &[MergeLoss]) -> Result<MergeReport, ApiError> {
        let _one = self
            .inner
            .reloading
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let state = self.project()?;
        let wanted: BTreeSet<DocId> = docs.iter().copied().collect();
        self.inner.mapping.wait(&wanted)?;
        let mut failed = Vec::new();
        let mut targets = Vec::with_capacity(wanted.len());
        for doc in &wanted {
            let path = path_of(&state, *doc)?.to_owned();
            match self.request(|reply| Request::SavedVersion { doc: *doc, reply })? {
                Some(base) => {
                    targets.push((*doc, path, base, state.session.disk_versions().known(*doc)));
                }
                None => {
                    let err =
                        ApiError::Reload(msg!("error-merge-no-base", file = file(path.clone())));
                    failed.push(SaveErrorDto::of(*doc, &path, &err));
                }
            }
        }
        let paths: BTreeSet<Utf8PathBuf> =
            targets.iter().map(|(_, path, ..)| path.clone()).collect();
        let snapshot = self.inner.snapshots.latest();
        // The other documents kept from reloading stay as they are for the resolver too.
        let others = self.externally_changed();
        let keep = state
            .documents
            .iter()
            .filter(|info| others.contains(&info.id) && !wanted.contains(&info.id))
            .map(|info| info.path.clone())
            .collect();
        // Merging makes nothing leave the project, also not what the settings leave out by now.
        let of_project = |info: &&DocumentRecord| info.origin == project::Origin::Project;
        let held = state.documents.iter().filter(of_project);
        let held = held.map(|info| info.path.clone()).collect();
        let open = snapshot
            .documents()
            .filter(|document| document.gone())
            .map(|document| document.path().to_owned())
            .collect();
        let previous = reload::previous(&state, &snapshot, paths.clone(), keep, held, open);
        let name = self.display_name(&state);
        let group = self.inner.tasks.group(
            msg!("task-merge", name = text(name)),
            TaskKind::Reload,
            false,
        );
        let found = match resolver::reload(
            previous,
            &paths,
            &project::resolver_options(&state.options, &state.settings()),
            &group,
        ) {
            Ok(found) => found,
            Err(err) => {
                let failed = Err(project::open_error(err));
                project::end_group(group, &failed);
                return failed;
            }
        };
        tasks::pause::point("merge.read");
        let mut read: HashMap<Utf8PathBuf, resolver::LoadedDocument> = found
            .changed
            .into_iter()
            .map(|loaded| (loaded.path.clone(), loaded))
            .collect();
        // Why a file that is there did not read.
        let unread: HashMap<Utf8PathBuf, Message> = found
            .problems
            .iter()
            .filter_map(|problem| match &problem.kind {
                resolver::ProblemKind::LoadFailed { why } => {
                    let why = crate::refusal::load_failure(why);
                    let why = match problem.line {
                        Some(line) => {
                            msg!("in-line", line = text(line.to_string()), why = message(why))
                        }
                        None => why,
                    };
                    Some((problem.file.clone(), why))
                }
                _ => None,
            })
            .collect();
        let mut failed_with = |doc: DocId, path: &Utf8Path, err: &ApiError| {
            failed.push(SaveErrorDto::of(doc, path, err));
        };
        // Each file is compared on a task, all before any is merged.
        let mut compared = Vec::with_capacity(targets.len());
        for (doc, path, base, known) in targets {
            let Some(loaded) = read.remove(&path) else {
                let err = match unread.get(&path) {
                    Some(why) => ApiError::Reload(msg!(
                        "error-unreadable",
                        file = file(path.clone()),
                        why = message(why.clone())
                    )),
                    None => ApiError::Io {
                        path: path.clone(),
                        source: std::io::Error::from(std::io::ErrorKind::NotFound),
                    },
                };
                failed_with(doc, &path, &err);
                continue;
            };
            let parsed = loaded.parsed;
            if snapshot.document(doc).map(|d| d.format()) != Some(parsed.format) {
                failed_with(doc, &path, &other_format(&path));
                continue;
            }
            let hash = parsed.file.hash;
            let text = match loaded.source {
                Some(source) => ReadText::Source(source),
                // The reader keeps no text of such a file: its comments come from the same bytes read once more.
                None => match std::fs::read(&path) {
                    Ok(bytes) if ContentHash::of(&bytes) == hash => {
                        ReadText::Plain(String::from_utf8_lossy(&bytes).into_owned())
                    }
                    Ok(_) => {
                        failed_with(doc, &path, &merge_stale(&path));
                        continue;
                    }
                    Err(source) => {
                        let err = ApiError::Io {
                            path: path.clone(),
                            source,
                        };
                        failed_with(doc, &path, &err);
                        continue;
                    }
                },
            };
            let name = crate::names::path_label(&path).to_owned();
            let handle = submit(&group, msg!("task-check", file = text(name)), move || {
                Arc::new(External::new(base, parsed, text))
            });
            compared.push((doc, path, known, hash, handle));
        }
        let mut ready = Vec::with_capacity(compared.len());
        for (doc, path, known, hash, handle) in compared {
            let external = crate::task::taken(&handle).and_then(|external| {
                // What did not read would look removed on disk.
                match external.unread_line() {
                    Some(line) => Err(ApiError::SyntaxError {
                        path: path.clone(),
                        line,
                    }),
                    None => Ok(external),
                }
            });
            match external {
                Ok(external) => ready.push((doc, path, known, hash, external)),
                Err(err) => failed_with(doc, &path, &err),
            }
        }
        let mut merged = Vec::with_capacity(ready.len());
        let mut losses = Vec::new();
        for (doc, path, known, hash, external) in ready {
            let agreed: BTreeSet<&str> = agreed
                .iter()
                .filter(|loss| DocId::from(loss.doc) == doc)
                .flat_map(|loss| loss.texts.iter().map(String::as_str))
                .collect();
            let mut tries = 0;
            let result = loop {
                tries += 1;
                let trial = self.request(Request::Trial)?;
                let external = Arc::clone(&external);
                let name = crate::names::path_label(&path).to_owned();
                let handle = submit(&group, msg!("task-compare", file = text(name)), move || {
                    external.plan(&trial)
                });
                let plan = match crate::task::taken(&handle) {
                    Ok(Ok(plan)) => plan,
                    Ok(Err(rejection)) => break Err(self.not_merged(&path, rejection)),
                    Err(err) => break Err(err),
                };
                tasks::pause::point("merge.compared");
                if plan.lost().iter().any(|text| !agreed.contains(&**text)) {
                    break Ok(Err(plan.lost().to_vec()));
                }
                match self.request(|reply| Request::Merge {
                    plan: Box::new(plan),
                    reply,
                })? {
                    Err(MergeRejection::Changed(_)) if tries < MERGE_TRIES => {}
                    Err(rejection) => break Err(self.not_merged(&path, rejection)),
                    Ok(done) => break Ok(Ok(done)),
                }
            };
            match result {
                Ok(Ok(done)) => {
                    self.applied(&done.applied);
                    let read = FileVersion::Content(hash);
                    self.settle_versions(&state.session, doc, known, Some(read));
                    let snapshot = self.inner.snapshots.latest();
                    let both = snapshot.document(doc).map(|document| {
                        let values = |replaced| BothValues::of(replaced, document.prefixes());
                        done.both.iter().map(values).collect()
                    });
                    merged.push(MergedDocument {
                        doc: doc.into(),
                        conflicts: u32::try_from(done.conflicts).unwrap_or(u32::MAX),
                        both: both.unwrap_or_default(),
                    });
                }
                Ok(Err(texts)) => losses.push(MergeLoss {
                    doc: doc.into(),
                    texts,
                }),
                Err(err) => failed_with(doc, &path, &err),
            }
        }
        if failed.is_empty() {
            group.finish();
        } else {
            let names: Vec<&str> = failed.iter().map(|f| f.path.as_str()).collect();
            group.fail(msg!("error-not-merged", files = text(names.join(", "))));
        }
        Ok(MergeReport {
            revision: self.inner.snapshots.latest().revision().into(),
            merged,
            failed,
            losses,
        })
    }

    /// Why the file `path` was not merged.
    fn not_merged(&self, path: &Utf8Path, rejection: MergeRejection) -> ApiError {
        let name = || crate::names::path_label(path).to_owned();
        match rejection {
            // A new base means the file was saved or read again since the base was taken: what was read is older than
            // it, and merging it would take back what came since.
            MergeRejection::Stale(_) | MergeRejection::Changed(_) => merge_stale(path),
            MergeRejection::NoText(_) => other_format(path),
            MergeRejection::Unread { line, .. } => ApiError::Reload(msg!(
                "error-merge-unread",
                file = text(name()),
                line = number(line)
            )),
            MergeRejection::Malformed { component, reason } => ApiError::Reload(msg!(
                "error-merge-malformed",
                file = text(name()),
                component = text(component),
                why = message(crate::refusal::malformed(&reason))
            )),
            MergeRejection::Rejected(rejection) => self.rejected(rejection, None, &[]),
        }
    }

    /// When the core saves by itself, as the settings in effect say.
    pub fn auto_save(&self) -> AutoSave {
        AutoSave::of(&self.settings())
    }

    /// The window lost the focus: with [`AutoSave::on_focus_loss`], the core saves the open project in the
    /// background; a request still waiting when that project closes saves nothing.
    pub fn focus_lost(&self) {
        let Ok(state) = self.project() else {
            return;
        };
        if self.auto_save().on_focus_loss {
            let core = self.clone();
            let session = Arc::clone(&state.session);
            let spawned = thread::Builder::new()
                .name("auto-save-now".to_owned())
                .spawn(move || core.save_by_itself(&session));
            if let Err(err) = spawned {
                logging::warn!("cannot start auto-save", why = err);
            }
        }
    }

    /// How many times saving by itself was requested; tests wait on it to know a request arrived.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn auto_saves_asked(&self) -> u64 {
        self.inner.auto_saves_asked.load(Ordering::SeqCst)
    }

    /// How many rounds of saving by itself ended, with their events sent; tests wait on it to know a round is over.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn auto_save_rounds(&self) -> u64 {
        self.inner.auto_save_rounds.load(Ordering::SeqCst)
    }

    /// Keeps saving from recording its writes while the hold lives: for tests of what happens in between.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn hold_saving(&self) -> crate::save::SaveHold {
        self.inner.save_hold.hold()
    }

    /// Saves the documents of the project opening `session` with unsaved changes that need no question, as often as
    /// asked: a request while a save runs leaves one more round for its session to it, which finds the documents
    /// unsaved by then. Rounds of a session that is no longer open save nothing.
    fn save_by_itself(&self, session: &Arc<Session>) {
        {
            let mut asked = self.lock_auto_save_asked();
            if !asked.iter().any(|s| Arc::ptr_eq(s, session)) {
                asked.push(Arc::clone(session));
            }
        }
        #[cfg(any(test, feature = "test-hooks"))]
        self.inner.auto_saves_asked.fetch_add(1, Ordering::SeqCst);
        let one = match self.inner.auto_saving.try_lock() {
            Ok(one) => one,
            // A round that panicked must not end saving by itself for good.
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            // The holder takes the request: it looks for one before it lets go.
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        loop {
            let mut asked = self.lock_auto_save_asked();
            if asked.is_empty() {
                // Let go while no request can come in between: a later one finds the lock free.
                drop(one);
                drop(asked);
                return;
            }
            let next = asked.remove(0);
            drop(asked);
            self.save_round(&next);
            #[cfg(any(test, feature = "test-hooks"))]
            self.inner.auto_save_rounds.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn lock_auto_save_asked(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Session>>> {
        self.inner
            .auto_save_asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The open project if it is the opening of `session`; [`ApiError::NoProject`] once another one is open.
    pub(super) fn project_of(&self, session: &Arc<Session>) -> Result<Arc<ProjectState>, ApiError> {
        let state = self.project()?;
        if Arc::ptr_eq(&state.session, session) {
            Ok(state)
        } else {
            Err(ApiError::NoProject)
        }
    }

    /// Refuses a step planned for the project opening `session` once that project is closed: with
    /// [`ApiError::NoProject`], or, while another one is open, with words that say so.
    pub(super) fn still_open(&self, session: &Arc<Session>) -> Result<(), ApiError> {
        if Arc::ptr_eq(&self.project()?.session, session) {
            Ok(())
        } else {
            Err(ApiError::Invalid(msg!("error-other-project")))
        }
    }

    /// One round of saving by itself for the project opening `session`: its documents with unsaved changes that need
    /// no question, not those whose files changed on disk, nor those that need a confirmation first. One whose file is
    /// gone waits for a save asked for: only that creates the file again. Reports other failures as an event, while the
    /// project is still open.
    fn save_round(&self, session: &Arc<Session>) {
        let Ok(state) = self.project_of(session) else {
            return;
        };
        let snapshot = self.inner.snapshots.latest();
        let docs: Vec<DocId> = {
            let versions = session.disk_versions();
            unsaved_in(&state, &snapshot)
                .into_iter()
                .filter(|doc| {
                    let known = versions.known(*doc);
                    known.asked.is_none()
                        && known.overwrite != Some(FileVersion::Missing)
                        && !snapshot.document(*doc).is_some_and(|d| d.gone())
                })
                .collect()
        };
        if docs.is_empty() {
            return;
        }
        logging::debug!("auto-save", docs = docs);
        let mut report = match self.save_documents(&state, &docs) {
            Ok(report) => report,
            Err(err) => {
                logging::warn!("auto-save failed", why = err);
                return;
            }
        };
        // What it says is about a project that is no longer open.
        if self.project_of(session).is_err() {
            return;
        }
        report.failed.retain(|e| {
            !matches!(
                e.code,
                SaveErrorCode::ExternallyChanged
                    | SaveErrorCode::ExternallyDeleted
                    | SaveErrorCode::RewriteNeedsConfirmation
            )
        });
        if !report.failed.is_empty() {
            self.inner.events.send(&Event::AutoSaveFailed(report));
        }
    }

    /// The documents of the open project with unsaved changes; none without a project.
    pub fn unsaved_documents(&self) -> Vec<DocId> {
        self.unsaved().unwrap_or_default()
    }

    /// Those of [`unsaved_documents`](Core::unsaved_documents) whose files are gone.
    pub fn gone_documents(&self) -> Vec<DocId> {
        let snapshot = self.inner.snapshots.latest();
        let mut docs = self.unsaved_documents();
        docs.retain(|doc| snapshot.document(*doc).is_some_and(|d| d.gone()));
        docs
    }

    /// The documents whose files are gone and that cannot be saved, as they are read-only: closing loses them.
    pub fn lost_documents(&self) -> Vec<DocId> {
        let snapshot = self.inner.snapshots.latest();
        snapshot
            .documents()
            .filter(|document| document.gone() && !document.dirty())
            .map(|document| document.id())
            .collect()
    }

    /// The documents of the project with unsaved changes.
    pub(super) fn unsaved(&self) -> Result<Vec<DocId>, ApiError> {
        let state = self.project()?;
        Ok(unsaved_in(&state, &self.inner.snapshots.latest()))
    }

    /// Saves `docs` of the project of `state`; each save ends with [`ApiError::NoProject`] once another project is
    /// open.
    fn save_documents(
        &self,
        state: &Arc<ProjectState>,
        docs: &[DocId],
    ) -> Result<SaveReport, ApiError> {
        let mut report = SaveReport {
            revision: self.inner.snapshots.latest().revision().into(),
            saved: Vec::new(),
            failed: Vec::new(),
        };
        let mut ready = Vec::with_capacity(docs.len());
        for doc in docs {
            let path = path_of(state, *doc)?.to_owned();
            tasks::pause::point("save.mapping");
            match self.inner.mapping.wait(&BTreeSet::from([*doc])) {
                Ok(()) => ready.push((*doc, path)),
                Err(err @ (ApiError::NoProject | ApiError::Stopped)) => return Err(err),
                Err(err) => report.failed.push(SaveErrorDto::of(*doc, &path, &err)),
            }
        }
        if !ready.is_empty() {
            let title = match &ready[..] {
                [(_, path)] => msg!(
                    "task-save",
                    file = text(crate::names::path_label(path).to_owned())
                ),
                _ => msg!("task-save-documents", count = number(ready.len())),
            };
            let group = self.inner.tasks.group(title, TaskKind::Save, false);
            let handles: Vec<_> = ready
                .into_iter()
                .map(|(doc, path)| {
                    let core = self.clone();
                    let session = Arc::clone(&state.session);
                    let file = crate::names::path_label(&path).to_owned();
                    let slot = Arc::new(Mutex::new(None));
                    // A save that fails ends its task as failed, so the task list says what the report says.
                    let handle = group.submit(
                        crate::reload::Fallible {
                            title: msg!("task-save", file = text(file)),
                            kind: TaskKind::Save,
                            work: Box::new(move || core.save_one(&session, doc)),
                            slot: Arc::clone(&slot),
                        },
                        1,
                    );
                    (doc, path, handle, slot)
                })
                .collect();
            group.finish();
            let mut changed_since = Vec::new();
            for (doc, path, handle, slot) in handles {
                match crate::task::settled(&handle, &slot) {
                    Ok(SaveEnd::Nothing) => {}
                    Ok(end) => {
                        if end == SaveEnd::Recorded {
                            report.saved.push(doc.into());
                        }
                        if !self.knows_disk(&state.session, doc) {
                            changed_since.push(path);
                        }
                    }
                    Err(err) => {
                        report.failed.push(SaveErrorDto::of(doc, &path, &err));
                        let found = matches!(&err, ApiError::Save(err) if err.disk().is_some());
                        if found && !self.knows_disk(&state.session, doc) {
                            changed_since.push(path);
                        }
                    }
                }
            }
            self.read_changed_since(state, &changed_since);
            // Also those a save that failed kept, and those whose tabs closed meanwhile.
            self.let_go();
            // The question is about the version known last, as every other window is told.
            let versions = state.session.disk_versions();
            let latest = self.inner.snapshots.latest();
            report.failed.retain_mut(|failed| {
                if failed.disk.is_none() {
                    return true;
                }
                let doc = failed.doc.into();
                match versions.asked().get(&doc) {
                    Some(asked) => {
                        failed.disk = Some((*asked).into());
                        true
                    }
                    // Taken meanwhile: nothing is left to save or to ask.
                    None => latest.document(doc).is_some_and(|d| d.dirty()),
                }
            });
        }
        report.revision = self.inner.snapshots.latest().revision().into();
        Ok(report)
    }

    /// Reads the files `paths` of documents just saved, or refused, that hold something else than the core
    /// knows: another program wrote one before its save was recorded, when a reload took it for settled or for the write
    /// under way. Reloading saves nothing, so this happens once per save.
    fn read_changed_since(&self, state: &ProjectState, paths: &[Utf8PathBuf]) {
        if paths.is_empty() || self.project_of(&state.session).is_err() {
            return;
        }
        if let Err(err) = self.reload(paths, &ReloadOptions::default()) {
            logging::warn!("cannot read again files changed while saving", why = err);
        }
    }

    /// Saves `doc` on a task: prepare, write, record. It counts as saved only once the writer recorded it: until then
    /// another version of the file may come, which the user decides about first, and the document stays unsaved.
    fn save_one(&self, session: &Arc<Session>, doc: DocId) -> Result<SaveEnd, ApiError> {
        let state = self.project_of(session)?;
        // Before the snapshot, until the save is recorded: nothing unloads the document meanwhile.
        let _saving = session.saving(doc);
        // Before the snapshot: a save of the file under way is recorded by then.
        let _turn = self.inner.turns.take([path_of(&state, doc)?]);
        // Again only after the user decided meanwhile („Keep Mine“, „Merge“): then nothing keeps the document as it is
        // now from its file.
        loop {
            if let Some(end) = self.write_and_record(session, doc)? {
                return Ok(end);
            }
        }
    }

    /// One pass of [`save_one`](Core::save_one); `None` if the document is still unsaved and nothing is left to decide
    /// about its file.
    fn write_and_record(
        &self,
        session: &Arc<Session>,
        doc: DocId,
    ) -> Result<Option<SaveEnd>, ApiError> {
        let start = Instant::now();
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        // Taken after the snapshot too: a project opened in between is not the one this save is for.
        let state = self.project_of(session)?;
        let allow_rewrite = state.session.lock_choices().rewrite.contains(&doc);
        let known = state.session.disk_versions().known(doc);
        // Without changes of its own there is nothing to decide about a file that is gone.
        let creates = snapshot
            .document(doc)
            .is_some_and(|d| d.gone() && !d.edited());
        let options = SaveOptions {
            allow_rewrite,
            overwrite: if creates {
                Some(FileVersion::Missing)
            } else {
                known.overwrite
            },
            read_back: self.read_back_setting()?,
        };
        let imports = self.imports(&state, &snapshot, &sources, doc);
        let imports: Vec<&ParsedOntology> = imports.iter().map(|parsed| &**parsed).collect();
        let Some(job) = commands::save::prepare(&snapshot, &sources, doc, &options, &imports)?
        else {
            return Ok(Some(SaveEnd::Nothing));
        };
        let path = job.path.clone();
        let revision = job.revision;
        let hash = ContentHash::of(&job.bytes);
        self.inner.own_writes.insert(&path, hash);
        tasks::pause::point("save.prepared");
        let result = commands::save::write(&job, &options)
            .map_err(ApiError::from)
            .and_then(|file| {
                tasks::pause::point("save.written");
                self.settle_versions(&state.session, doc, known, None);
                tasks::pause::point("save.settled");
                self.inner.save_hold.pass();
                let found = self.found_after_write(&state.session, &job, hash, known);
                tasks::pause::point("save.looked");
                if let Some(found) = found {
                    return Err(changed_on_disk(&job.path, found));
                }
                self.request(|reply| Request::MarkSaved {
                    session: Arc::clone(&state.session),
                    job: Box::new(job),
                    file,
                    reply,
                })
            });
        self.inner.own_writes.remove(&path, hash);
        if let Err(ApiError::Save(err)) = &result
            && let Some(found) = err.disk()
        {
            self.save_found(&state.session, doc, found, known);
        }
        match result? {
            SaveRecord::Recorded => {
                logging::info!(
                    "saved",
                    file = path,
                    revision = revision,
                    took = start.elapsed()
                );
                Ok(Some(SaveEnd::Recorded))
            }
            SaveRecord::Removed => Ok(Some(SaveEnd::Taken)),
            SaveRecord::Superseded => {
                let versions = state.session.disk_versions();
                let latest = self.inner.snapshots.latest();
                if !latest.document(doc).is_some_and(|d| d.edited()) {
                    return Ok(Some(SaveEnd::Taken));
                }
                match versions.known(doc).asked {
                    Some(asked) => Err(changed_on_disk(&path, asked)),
                    None => Ok(None),
                }
            }
        }
    }

    /// The session of the open project; without one a fresh session, so that what is kept goes with it.
    pub(super) fn session(&self) -> Arc<Session> {
        self.project()
            .map(|state| Arc::clone(&state.session))
            .unwrap_or_default()
    }
}

impl Session {
    /// Notes that `doc` is being saved, until the guard goes.
    fn saving(self: &Arc<Self>, doc: DocId) -> Saving {
        self.lock_saves().push(doc);
        Saving {
            session: Arc::clone(self),
            doc,
        }
    }

    /// The documents being saved.
    pub(super) fn saved_now(&self) -> BTreeSet<DocId> {
        self.lock_saves().iter().copied().collect()
    }

    fn lock_saves(&self) -> std::sync::MutexGuard<'_, Vec<DocId>> {
        self.saves.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How a save of a document ended that did not fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveEnd {
    /// The document had no unsaved changes.
    Nothing,
    /// The file holds the document, and the writer knows.
    Recorded,
    /// The document has no changes of its own any more: the user took the file while it was written, or closed the
    /// project.
    Taken,
}

/// What a save says that found `found` in the file `path`, which the user decides about first.
fn changed_on_disk(path: &Utf8Path, found: FileVersion) -> ApiError {
    let path = path.to_owned();
    ApiError::Save(match found {
        FileVersion::Content(found) => SaveError::ExternallyChanged { path, found },
        FileVersion::Missing => SaveError::ExternallyDeleted { path },
    })
}

/// A save under way ([`Session::saving`]).
struct Saving {
    session: Arc<Session>,
    doc: DocId,
}

impl Drop for Saving {
    fn drop(&mut self) {
        let mut saves = self.session.lock_saves();
        if let Some(at) = saves.iter().position(|doc| *doc == self.doc) {
            saves.swap_remove(at);
        }
    }
}

/// The documents of the project `state` with unsaved changes in `snapshot`.
fn unsaved_in(state: &ProjectState, snapshot: &model::Snapshot) -> Vec<DocId> {
    let dirty: BTreeSet<DocId> = commands::save::dirty_documents(snapshot)
        .into_iter()
        .collect();
    state
        .documents
        .iter()
        .map(|info| info.id)
        .filter(|doc| dirty.contains(doc))
        .collect()
}

/// How often a merge is planned anew because the document changed meanwhile.
const MERGE_TRIES: usize = 10;

/// Runs `work` as a task of `group`, which merges files.
fn submit<T: Send + 'static>(
    group: &tasks::TaskGroup,
    title: Message,
    work: impl FnOnce() -> T + Send + 'static,
) -> tasks::TaskHandle<Mutex<Option<T>>> {
    let work = Work {
        title,
        kind: TaskKind::Reload,
        work: Box::new(work),
    };
    group.submit(work, 1)
}

fn merge_stale(path: &Utf8Path) -> ApiError {
    let file = crate::names::path_label(path).to_owned();
    ApiError::Reload(msg!("error-merge-stale", file = text(file)))
}

fn other_format(path: &Utf8Path) -> ApiError {
    ApiError::TaskFailed(msg!(
        "error-merge-other-format",
        file = file(path.to_owned())
    ))
}

/// The file of `doc` in the project `state`.
fn path_of(state: &ProjectState, doc: DocId) -> Result<&Utf8Path, ApiError> {
    state
        .documents
        .iter()
        .find(|info| info.id == doc)
        .map(|info| info.path.as_path())
        .ok_or(ApiError::UnknownDocument(doc))
}

/// How long the auto-save thread waits when nothing is due.
const AUTO_SAVE_IDLE_WAIT: Duration = Duration::from_secs(3600);

/// Saves after the quiet time of [`AutoSave::after_idle`]: each change of a document restarts the clock with the
/// quiet time the settings give then, for the project open then, and the save is skipped if they no longer ask for
/// it. Ends with the core.
pub(super) fn run_auto_save(core: &Weak<Inner>, events: &Receiver<Event>) {
    let mut due: Option<(Instant, Weak<Session>)> = None;
    loop {
        let wait = due.as_ref().map_or(AUTO_SAVE_IDLE_WAIT, |(due, _)| {
            due.saturating_duration_since(Instant::now())
        });
        match events.recv_timeout(wait) {
            Ok(Event::ModelChanged(changed)) if !changed.changed_docs.is_empty() => {
                let Some(inner) = core.upgrade() else {
                    return;
                };
                let core = Core { inner };
                due = match (core.auto_save().idle(), core.project()) {
                    (Some(idle), Ok(state)) => {
                        Some((Instant::now() + idle, Arc::downgrade(&state.session)))
                    }
                    _ => None,
                };
            }
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        // Checked after every event too: task progress may never let the wait time out.
        if due.as_ref().is_some_and(|(due, _)| *due <= Instant::now()) {
            let Some((_, session)) = due.take() else {
                continue;
            };
            let Some(inner) = core.upgrade() else {
                return;
            };
            let core = Core { inner };
            // A session gone with its project has nothing left to save.
            if let Some(session) = session.upgrade()
                && core.auto_save().idle().is_some()
            {
                core.save_by_itself(&session);
            }
        }
    }
}
