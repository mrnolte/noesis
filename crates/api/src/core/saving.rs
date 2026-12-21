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
    /// the version the user was asked about, not in a later one. A document whose file the core knows in a later
    /// version is still to be decided ([`externally_changed`](Core::externally_changed)).
    pub fn keep_mine(&self, seen: &[DiskChange]) -> Result<(), ApiError> {
        let state = self.project()?;
        let mut kept = Vec::with_capacity(seen.len());
        for change in seen {
            let doc = DocId::from(change.doc);
            path_of(&state, doc)?;
            kept.push((doc, change.disk.version()?));
        }
        let session = &state.session;
        let mut changed = session
            .externally_changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut choices = session.lock_choices();
        for (doc, version) in kept {
            choices.overwrite.insert(doc, version);
            if changed.get(&doc) == Some(&version) {
                changed.remove(&doc);
            }
        }
        Ok(())
    }

    /// Merges the files of `docs`, changed on disk, into the documents with their unsaved changes
    /// („Merge“): three-way on components with the version last read or written as the base; where a document
    /// changed what its file changed, the document is kept. One undo step „Merge External Changes“ per document;
    /// afterwards the next save overwrites the file. The files are read on tasks of the group „Merge …“. Call it
    /// outside the task pools.
    ///
    /// Each document is merged or reported in [`MergeReport::failed`]: all are checked first (still there, in their
    /// format, read without errors), and one that fails later does not take back those merged before it. The bases
    /// are taken before the files are read, so that a file saved meanwhile is never merged as an older read.
    pub fn merge_external(&self, docs: &[DocId]) -> Result<MergeReport, ApiError> {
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
                Some(base) => targets.push((*doc, path, base)),
                None => failed.push(SaveErrorDto::other(
                    *doc,
                    &path,
                    &ApiError::Reload(format!(
                        "{path} has no version read or written to merge with"
                    )),
                )),
            }
        }
        let paths: BTreeSet<Utf8PathBuf> =
            targets.iter().map(|(_, path, _)| path.clone()).collect();
        let snapshot = self.inner.snapshots.latest();
        // The other documents kept from reloading stay as they are for the resolver too.
        let others = self.externally_changed();
        let keep = state
            .documents
            .iter()
            .filter(|info| others.contains(&info.id) && !wanted.contains(&info.id))
            .map(|info| info.path.clone())
            .collect();
        let previous = reload::previous(&state, &snapshot, paths.clone(), keep);
        let name = self.display_name(&state);
        let group = self
            .inner
            .tasks
            .group(format!("Merge {name}"), TaskKind::Reload, false);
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
        // What did not read would look removed on disk: each text is checked on a task, all before any is merged.
        let mut read: HashMap<Utf8PathBuf, (ParsedOntology, Option<usize>)> = HashMap::new();
        let mut checks = Vec::new();
        for loaded in found.changed {
            let mut parsed = loaded.parsed;
            if parsed.prefixes.is_none()
                && let Some(source) = &loaded.source
            {
                parsed.prefixes = Some(source.prefixes());
            }
            match loaded.source {
                Some(source) => {
                    let components = parsed.components.clone();
                    let file = crate::names::path_label(&loaded.path).to_owned();
                    let handle = group.submit(
                        Work {
                            title: format!("Check {file}"),
                            kind: TaskKind::Reload,
                            work: Box::new(move || source.first_unread_line(&components)),
                        },
                        1,
                    );
                    checks.push((loaded.path, parsed, handle));
                }
                None => {
                    read.insert(loaded.path, (parsed, None));
                }
            }
        }
        for (path, parsed, handle) in checks {
            // A check that did not end is a failure to read, not a clean text.
            let unread = crate::task::taken(&handle).unwrap_or(Some(1));
            read.insert(path, (parsed, unread));
        }
        let mut ready = Vec::with_capacity(targets.len());
        for (doc, path, base) in targets {
            let checked = match read.remove(&path) {
                None => Err(ApiError::Io {
                    path: path.clone(),
                    source: std::io::Error::from(std::io::ErrorKind::NotFound),
                }),
                // What did not read would look removed on disk.
                Some((_, Some(line))) => Err(ApiError::SyntaxError {
                    path: path.clone(),
                    line,
                }),
                Some((parsed, None))
                    if snapshot.document(doc).map(|d| d.format()) != Some(parsed.format) =>
                {
                    Err(ApiError::TaskFailed(format!(
                        "{path} holds another format now; take the file or keep mine"
                    )))
                }
                Some((parsed, None)) => Ok(parsed),
            };
            match checked {
                Ok(parsed) => ready.push((doc, path, base, parsed)),
                Err(err) => failed.push(SaveErrorDto::other(doc, &path, &err)),
            }
        }
        let mut merged = Vec::with_capacity(ready.len());
        for (doc, path, base, parsed) in ready {
            let file = crate::names::path_label(&path).to_owned();
            let handle = group.submit(
                Work {
                    title: format!("Compare {file}"),
                    kind: TaskKind::Reload,
                    work: Box::new(move || External::new(base, parsed)),
                },
                1,
            );
            let result = crate::task::taken(&handle).and_then(|external| {
                tasks::pause::point("merge.compared");
                // A new base means the file was saved or read again since the base was taken: what was read is older
                // than it, and merging it would take back what came since.
                match self.request(|reply| Request::Merge {
                    external: Box::new(external),
                    reply,
                })? {
                    Err(MergeRejection::Stale(_)) => Err(ApiError::Reload(format!(
                        "{file} was saved or read again while merging; merge again"
                    ))),
                    Err(MergeRejection::Rejected(rejection)) => Err(self.rejected(rejection, &[])),
                    Ok(done) => Ok(done),
                }
            });
            match result {
                Ok(done) => {
                    self.applied(&done.applied);
                    Self::forget_external(&state.session, doc);
                    merged.push(MergedDocument {
                        doc: doc.into(),
                        conflicts: u32::try_from(done.conflicts).unwrap_or(u32::MAX),
                    });
                }
                Err(err) => failed.push(SaveErrorDto::other(doc, &path, &err)),
            }
        }
        if failed.is_empty() {
            group.finish();
        } else {
            let names: Vec<&str> = failed.iter().map(|f| f.path.as_str()).collect();
            group.fail(format!("Not merged: {}", names.join(", ")));
        }
        Ok(MergeReport {
            revision: self.inner.snapshots.latest().revision().into(),
            merged,
            failed,
        })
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
                tracing::warn!(%err, "cannot start auto-save");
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

    /// One round of saving by itself for the project opening `session`: its documents with unsaved changes that need
    /// no question, not those whose files changed on disk, nor those that need a confirmation first. Reports other
    /// failures as an event, while the project is still open.
    fn save_round(&self, session: &Arc<Session>) {
        let Ok(state) = self.project_of(session) else {
            return;
        };
        let docs = unsaved_in(&state, &self.inner.snapshots.latest());
        let skip = state
            .session
            .externally_changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .copied()
            .collect::<BTreeSet<DocId>>();
        let docs: Vec<DocId> = docs.into_iter().filter(|doc| !skip.contains(doc)).collect();
        if docs.is_empty() {
            return;
        }
        tracing::debug!(?docs, "auto-save");
        let mut report = match self.save_documents(&state, &docs) {
            Ok(report) => report,
            Err(err) => {
                tracing::debug!(%err, "auto-save failed");
                return;
            }
        };
        let changed: Vec<DiskChange> = report
            .failed
            .iter()
            .filter_map(|e| e.disk.clone().map(|disk| DiskChange { doc: e.doc, disk }))
            .collect();
        // What it says is about a project that is no longer open.
        if self.project_of(session).is_err() {
            return;
        }
        if !changed.is_empty() {
            self.inner
                .events
                .send(&Event::ExternallyChanged(ExternallyChanged {
                    revision: report.revision,
                    changed,
                    resolved: Vec::new(),
                }));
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
                Err(err) => report.failed.push(SaveErrorDto::other(*doc, &path, &err)),
            }
        }
        if !ready.is_empty() {
            let title = match &ready[..] {
                [(_, path)] => format!("Save {}", crate::names::path_label(path)),
                _ => format!("Save {} Documents", ready.len()),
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
                            title: format!("Save {file}"),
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
            for (doc, path, handle, slot) in handles {
                match crate::task::settled(&handle, &slot) {
                    Ok(true) => report.saved.push(doc.into()),
                    Ok(false) => {}
                    Err(ApiError::Save(err)) => {
                        let failed = SaveErrorDto::new(doc, &path, &err);
                        if let Some(disk) = err.disk() {
                            state
                                .session
                                .externally_changed
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .insert(doc, disk);
                        }
                        report.failed.push(failed);
                    }
                    Err(err) => report.failed.push(SaveErrorDto::other(doc, &path, &err)),
                }
            }
        }
        report.revision = self.inner.snapshots.latest().revision().into();
        Ok(report)
    }

    /// Saves `doc` on a task: prepare, write, record; `false` if it had no unsaved
    /// changes.
    fn save_one(&self, session: &Arc<Session>, doc: DocId) -> Result<bool, ApiError> {
        let state = self.project_of(session)?;
        // Before the snapshot: a save of the file under way is recorded by then.
        let _turn = self.inner.turns.take([path_of(&state, doc)?]);
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        // Taken after the snapshot too: a project opened in between is not the one this save is for.
        let state = self.project_of(session)?;
        let (allow_rewrite, overwrite) = {
            let choices = state.session.lock_choices();
            (
                choices.rewrite.contains(&doc),
                choices.overwrite.get(&doc).copied(),
            )
        };
        let options = SaveOptions {
            allow_rewrite,
            overwrite,
            read_back: self.read_back_setting()?,
        };
        let imports = self.imports(&state, &snapshot, &sources, doc);
        let imports: Vec<&ParsedOntology> = imports.iter().map(|parsed| &**parsed).collect();
        let Some(job) = commands::save::prepare(&snapshot, &sources, doc, &options, &imports)?
        else {
            return Ok(false);
        };
        let path = job.path.clone();
        let hash = ContentHash::of(&job.bytes);
        self.inner.own_writes.insert(&path, hash);
        let result = commands::save::write(&job, &options)
            .map_err(ApiError::from)
            .and_then(|file| {
                self.inner.save_hold.pass();
                self.request(|reply| Request::MarkSaved {
                    job: Box::new(job),
                    file,
                    reply,
                })
            });
        self.inner.own_writes.remove(&path, hash);
        result?;
        Self::forget_external(&state.session, doc);
        Ok(true)
    }

    /// `doc` of the project opening `session` is not externally changed any more: saved, merged or reloaded.
    fn forget_external(session: &Session, doc: DocId) {
        session.lock_choices().overwrite.remove(&doc);
        session
            .externally_changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&doc);
    }

    /// The session of the open project; without one a fresh session, so that what is kept goes with it.
    pub(super) fn session(&self) -> Arc<Session> {
        self.project()
            .map(|state| Arc::clone(&state.session))
            .unwrap_or_default()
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
