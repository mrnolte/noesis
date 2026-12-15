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
        if request.allow_rewrite {
            self.session()
                .lock_choices()
                .rewrite
                .extend(docs.iter().copied());
        }
        self.save_documents(docs)
    }

    /// Saves every document of the project with unsaved changes, like [`save`](Core::save) („Save All“).
    pub fn save_all(&self, request: &SaveRequest) -> Result<SaveReport, ApiError> {
        let docs = self.unsaved()?;
        self.save(&docs, request)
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

    /// „Keep Mine“ for the documents `docs`, whose files changed on disk: the next save overwrites their
    /// files as they are now. A file that changes again is asked about again.
    pub fn keep_mine(&self, docs: &[DocId]) -> Result<(), ApiError> {
        let state = self.project()?;
        let mut kept = Vec::with_capacity(docs.len());
        for doc in docs {
            let path = path_of(&state, *doc)?;
            let hash = fs::read(path).ok().map(|bytes| ContentHash::of(&bytes));
            kept.push((*doc, hash));
        }
        state.session.lock_choices().overwrite.extend(kept);
        let session = &state.session;
        let mut changed = session
            .externally_changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for doc in docs {
            changed.remove(doc);
        }
        Ok(())
    }

    /// Merges the files of `docs`, changed on disk, into the documents with their unsaved changes
    /// („Merge“): three-way on components with the version last read or written as the
    /// base; where a document changed what its file changed, the document is kept. One undo step „Merge External
    /// Changes“ per document; afterwards the next save overwrites the file. The files are read on tasks of the group
    /// „Merge …“. Call it outside the task pools.
    pub fn merge_external(&self, docs: &[DocId]) -> Result<MergeReport, ApiError> {
        let _one = self
            .inner
            .reloading
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let state = self.project()?;
        let wanted: BTreeSet<DocId> = docs.iter().copied().collect();
        self.inner.mapping.wait(&wanted)?;
        let mut paths = BTreeSet::new();
        for doc in &wanted {
            paths.insert(path_of(&state, *doc)?.to_owned());
        }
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
        let found = resolver::reload(
            previous,
            &paths,
            &project::resolver_options(&state.options, &state.settings()),
            &group,
        )
        .map_err(project::open_error)?;
        let mut read: HashMap<Utf8PathBuf, ParsedOntology> = found
            .changed
            .into_iter()
            .map(|loaded| {
                let mut parsed = loaded.parsed;
                if parsed.prefixes.is_none()
                    && let Some(source) = &loaded.source
                {
                    parsed.prefixes = Some(source.prefixes());
                }
                (loaded.path, parsed)
            })
            .collect();
        let mut merged = Vec::with_capacity(wanted.len());
        for doc in &wanted {
            let path = path_of(&state, *doc)?;
            let gone = || ApiError::Io {
                path: path.to_owned(),
                source: std::io::Error::from(std::io::ErrorKind::NotFound),
            };
            let parsed = read.remove(path).ok_or_else(gone)?;
            let format = snapshot.document(*doc).map(|d| d.format());
            if format != Some(parsed.format) {
                return Err(ApiError::TaskFailed(format!(
                    "{path} holds another format now; take the file or keep mine"
                )));
            }
            let base = self
                .request(|reply| Request::SavedVersion { doc: *doc, reply })?
                .ok_or(ApiError::UnknownDocument(*doc))?;
            let file = crate::names::path_label(path).to_owned();
            let handle = group.submit(
                Work {
                    title: format!("Compare {file}"),
                    kind: TaskKind::Reload,
                    work: Box::new(move || External::new(base, parsed)),
                },
                1,
            );
            let external = Box::new(crate::task::taken(&handle)?);
            tasks::pause::point("merge.compared");
            // A new base means the file was saved or read again meanwhile: what was read here is older than it, and
            // merging it would take back what came since.
            let result = match self.request(|reply| Request::Merge { external, reply })? {
                Err(MergeRejection::Stale(_)) => Err(ApiError::Reload(format!(
                    "{file} was saved or read again while merging; merge again"
                ))),
                Err(MergeRejection::Rejected(rejection)) => Err(self.rejected(rejection, &[])),
                Ok(done) => Ok(done),
            };
            let done = match result {
                Ok(done) => done,
                Err(err) => {
                    group.fail(err.to_string());
                    return Err(err);
                }
            };
            self.applied(&done.applied);
            self.forget_external(*doc);
            merged.push(MergedDocument {
                doc: (*doc).into(),
                conflicts: u32::try_from(done.conflicts).unwrap_or(u32::MAX),
            });
        }
        group.finish();
        Ok(MergeReport {
            revision: self.inner.snapshots.latest().revision().into(),
            merged,
        })
    }

    /// When the core saves by itself, as the settings in effect say.
    pub fn auto_save(&self) -> AutoSave {
        AutoSave::of(&self.settings())
    }

    /// The window lost the focus: with [`AutoSave::on_focus_loss`], the core saves in the background.
    pub fn focus_lost(&self) {
        if self.auto_save().on_focus_loss {
            let core = self.clone();
            let spawned = thread::Builder::new()
                .name("auto-save-now".to_owned())
                .spawn(move || core.save_by_itself());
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

    /// Keeps saving from recording its writes while the hold lives: for tests of what happens in between.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn hold_saving(&self) -> crate::save::SaveHold {
        self.inner.save_hold.hold()
    }

    /// Saves the documents with unsaved changes that need no question, as often as asked: a request while a save
    /// runs leaves one more round to it, which finds the documents unsaved by then.
    fn save_by_itself(&self) {
        let again = &self.inner.auto_save_again;
        // Sequentially consistent: a request that finds the lock taken, and the holder that unlocks and then looks for
        // requests, cannot both miss each other.
        again.store(true, Ordering::SeqCst);
        #[cfg(any(test, feature = "test-hooks"))]
        self.inner.auto_saves_asked.fetch_add(1, Ordering::SeqCst);
        while again.load(Ordering::SeqCst) {
            let one = match self.inner.auto_saving.try_lock() {
                Ok(one) => one,
                // A round that panicked must not end saving by itself for good.
                Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => return,
            };
            while again.swap(false, Ordering::SeqCst) {
                self.save_round();
            }
            drop(one);
        }
    }

    /// One round of saving by itself: the documents with unsaved changes that need no question, not those whose
    /// files changed on disk, nor those that need a confirmation first. Reports other failures as an event.
    fn save_round(&self) {
        let Ok(docs) = self.unsaved() else {
            return;
        };
        let skip = self.externally_changed();
        let docs: Vec<DocId> = docs.into_iter().filter(|doc| !skip.contains(doc)).collect();
        if docs.is_empty() {
            return;
        }
        tracing::debug!(?docs, "auto-save");
        let mut report = match self.save_documents(&docs) {
            Ok(report) => report,
            Err(err) => {
                tracing::debug!(%err, "auto-save failed");
                return;
            }
        };
        let changed: Vec<DocIdDto> = report
            .failed
            .iter()
            .filter(|e| {
                matches!(
                    e.code,
                    SaveErrorCode::ExternallyChanged | SaveErrorCode::ExternallyDeleted
                )
            })
            .map(|e| e.doc)
            .collect();
        let deleted = report
            .failed
            .iter()
            .filter(|e| e.code == SaveErrorCode::ExternallyDeleted)
            .map(|e| e.doc)
            .collect();
        if !changed.is_empty() {
            self.inner
                .events
                .send(&Event::ExternallyChanged(ExternallyChanged {
                    revision: report.revision,
                    docs: changed,
                    deleted,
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
        let snapshot = self.inner.snapshots.latest();
        let dirty: BTreeSet<DocId> = commands::save::dirty_documents(&snapshot)
            .into_iter()
            .collect();
        Ok(state
            .documents
            .iter()
            .map(|info| info.id)
            .filter(|doc| dirty.contains(doc))
            .collect())
    }

    fn save_documents(&self, docs: &[DocId]) -> Result<SaveReport, ApiError> {
        let state = self.project()?;
        let mut report = SaveReport {
            revision: self.inner.snapshots.latest().revision().into(),
            saved: Vec::new(),
            failed: Vec::new(),
        };
        let mut ready = Vec::with_capacity(docs.len());
        for doc in docs {
            let path = path_of(&state, *doc)?.to_owned();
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
                    let file = crate::names::path_label(&path).to_owned();
                    let handle = group.submit(
                        Work {
                            title: format!("Save {file}"),
                            kind: TaskKind::Save,
                            work: Box::new(move || core.save_one(doc)),
                        },
                        1,
                    );
                    (doc, path, handle)
                })
                .collect();
            group.finish();
            for (doc, path, handle) in handles {
                match crate::task::taken(&handle).and_then(|saved| saved) {
                    Ok(true) => report.saved.push(doc.into()),
                    Ok(false) => {}
                    Err(ApiError::Save(err)) => {
                        let failed = SaveErrorDto::new(doc, &path, &err);
                        if matches!(
                            failed.code,
                            SaveErrorCode::ExternallyChanged | SaveErrorCode::ExternallyDeleted
                        ) {
                            state
                                .session
                                .externally_changed
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .insert(doc);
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
    fn save_one(&self, doc: DocId) -> Result<bool, ApiError> {
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let document = snapshot
            .document(doc)
            .ok_or(ApiError::UnknownDocument(doc))?;
        let (allow_rewrite, kept) = {
            let session = self.session();
            let choices = session.lock_choices();
            (
                choices.rewrite.contains(&doc),
                choices.overwrite.get(&doc).copied(),
            )
        };
        // „Keep Mine“ overwrites the file the user saw, not one changed again since.
        let overwrite_external = kept.is_some_and(|seen| {
            let now = fs::read(document.path()).ok().map(|b| ContentHash::of(&b));
            now == seen
        });
        let options = SaveOptions {
            allow_rewrite,
            overwrite_external,
            read_back: self.read_back_setting()?,
        };
        let state = self.project()?;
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
        self.forget_external(doc);
        Ok(true)
    }

    /// `doc` is not externally changed any more: saved, merged or reloaded.
    fn forget_external(&self, doc: DocId) {
        let session = self.session();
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
/// quiet time the settings give then, and the save is skipped if they no longer ask for it. Ends with the core.
pub(super) fn run_auto_save(core: &Weak<Inner>, events: &Receiver<Event>) {
    let mut due: Option<Instant> = None;
    loop {
        let wait = due.map_or(AUTO_SAVE_IDLE_WAIT, |due| {
            due.saturating_duration_since(Instant::now())
        });
        match events.recv_timeout(wait) {
            Ok(Event::ModelChanged(changed)) if !changed.changed_docs.is_empty() => {
                let Some(inner) = core.upgrade() else {
                    return;
                };
                let idle = Core { inner }.auto_save().idle();
                due = idle.map(|idle| Instant::now() + idle);
            }
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        // Checked after every event too: task progress may never let the wait time out.
        if due.is_some_and(|due| due <= Instant::now()) {
            due = None;
            let Some(inner) = core.upgrade() else {
                return;
            };
            let core = Core { inner };
            if core.auto_save().idle().is_some() {
                core.save_by_itself();
            }
        }
    }
}
