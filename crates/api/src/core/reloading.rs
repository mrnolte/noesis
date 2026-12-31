//! Reading changed files again: reloads, external changes and moved files.

use super::*;

/// Reload attempts diffed on tasks before falling back to the writer's latest snapshot.
const STALE_TRIES: usize = 3;

impl Core {
    /// Reloads the project after the files or folders `paths` changed on disk: reads them again
    /// in the task group „Reload <folder>“, resolves the imports anew and applies the result as one revision without
    /// an undo step („External Change“), whose `ModelChanged` lists the axioms that changed. Undo steps of
    /// the documents read again go (`ModelChanged::undo_forgotten`); their source texts are mapped anew as
    /// tasks. Files whose bytes are as the core knows them change nothing.
    ///
    /// Documents with unsaved changes whose files changed are kept as they are and reported
    /// ([`ReloadReport::externally_changed`], [`Event::ExternallyChanged`]), unless `options.discard_unsaved` and
    /// `paths` name them. The watcher calls it for each bundle of changes
    /// ([`OpenOptions::watch`](crate::OpenOptions::watch)); call it outside the task pools.
    pub fn reload(
        &self,
        paths: &[Utf8PathBuf],
        options: &ReloadOptions,
    ) -> Result<ReloadReport, ApiError> {
        self.reload_with(paths, BTreeSet::new(), None, options)
    }

    /// Reloads the documents `docs` from their files like [`reload`](Core::reload); with `discard_unsaved` also when
    /// their bytes are as the core knows them, which discards their unsaved changes („take the external
    /// changes and discard mine“).
    pub fn reload_documents(
        &self,
        docs: &[DocId],
        options: &ReloadOptions,
    ) -> Result<ReloadReport, ApiError> {
        let state = self.project()?;
        let paths = docs
            .iter()
            .map(|doc| {
                state
                    .documents
                    .iter()
                    .find(|info| info.id == *doc)
                    .map(|info| info.path.clone())
                    .ok_or(ApiError::UnknownDocument(*doc))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let reread = if options.discard_unsaved {
            paths.iter().cloned().collect()
        } else {
            BTreeSet::new()
        };
        self.reload_with(&paths, reread, None, options)
    }

    /// Tells the windows which folders changed.
    pub(super) fn files_changed(&self, listed: &BTreeSet<Utf8PathBuf>) {
        self.tell_files_changed(listed, &[]);
    }

    /// [`files_changed`](Core::files_changed) for a step of Noesis, with the files it took away.
    pub(super) fn step_changed_files(&self, done: &crate::fileops::Applied) {
        self.tell_files_changed(&done.paths.iter().cloned().collect(), &done.taken);
    }

    fn tell_files_changed(&self, listed: &BTreeSet<Utf8PathBuf>, taken: &[Utf8PathBuf]) {
        if listed.is_empty() {
            return;
        }
        let Ok(state) = self.project() else {
            return;
        };
        let folders = files::changed_folders(&state.root, listed);
        let removed = taken
            .iter()
            .map(|path| files::relative(&state.root, path))
            .collect();
        if !folders.is_empty() {
            self.inner
                .events
                .send(&Event::FilesChanged(FilesChanged { folders, removed }));
        }
    }

    /// The windows show the documents `docs` in tabs, for the open project: if another program deletes the file of one,
    /// the document stays, marked gone ([`DocRef::gone`](crate::view::DocRef::gone)), until its last tab closes; one
    /// with changes of its own stays as ever. So does one the settings leave out ([`InUse`]). `docs` is asked while the
    /// last answer is locked, so that of two calls at the same time the later answer counts.
    pub fn show_documents(&self, docs: impl FnOnce() -> BTreeSet<DocId>) -> Result<(), ApiError> {
        let state = self.project()?;
        {
            // Locked first: an assignment through the lock would ask before it.
            let mut tabs = state.session.lock_tabs();
            *tabs = docs();
        }
        let mut left = self.left_gone(&state);
        left.extend(self.leaving(&state));
        self.unload(left)
    }

    /// The documents whose files are gone and that nothing keeps: no tab shows them, no save is writing them and they
    /// have no changes of their own. With their files.
    fn left_gone(&self, state: &ProjectState) -> BTreeMap<DocId, Utf8PathBuf> {
        // Before the snapshot: a save that ended has recorded what it wrote.
        let saving = state.session.saved_now();
        let snapshot = self.inner.snapshots.latest();
        let shown = state.session.lock_tabs();
        snapshot
            .documents()
            .filter(|doc| doc.gone() && !doc.edited())
            .filter(|doc| !shown.contains(&doc.id()) && !saving.contains(&doc.id()))
            .map(|doc| (doc.id(), doc.path().to_owned()))
            .collect()
    }

    /// The documents of the project that leave it now, with their files: the settings leave out their files, and
    /// nothing keeps them ([`InUse`]). Those whose files are gone go by [`left_gone`](Core::left_gone).
    fn leaving(&self, state: &ProjectState) -> BTreeMap<DocId, Utf8PathBuf> {
        let excluded = project::excluded(&state.settings());
        let left_out: Vec<DocId> = state
            .documents
            .iter()
            .filter(|info| info.origin == project::Origin::Project && excluded.contains(&info.path))
            .map(|info| info.id)
            .collect();
        if left_out.is_empty() {
            return BTreeMap::new();
        }
        let used = self.in_use(&state.session);
        let snapshot = self.inner.snapshots.latest();
        left_out
            .into_iter()
            .filter_map(|doc| snapshot.document(doc))
            .filter(|document| !used.keeps(document) && !document.gone())
            .map(|document| (document.id(), document.path().to_owned()))
            .collect()
    }

    /// What is in use in `session`: take the snapshot to judge afterwards, for a save that ended by now has recorded
    /// what it wrote.
    fn in_use(&self, session: &Session) -> InUse {
        // Without a writer nothing is left to redo.
        let redo = self
            .request(|reply| Request::RedoDocuments { reply })
            .unwrap_or_default();
        session.in_use(redo)
    }

    /// Unloads the documents the settings leave out that nothing keeps any more ([`InUse`]): called after each step
    /// that can take away what kept them. Like any reload it tells their tabs and forgets their undo steps; one that
    /// another ontology imports stays, as an import.
    pub(super) fn let_go(&self) {
        let Ok(state) = self.project() else {
            return;
        };
        if let Err(err) = self.unload(self.leaving(&state)) {
            logging::warn!("cannot unload the files the settings leave out", why = err);
        }
    }

    /// Reads the files of `docs` again, so that those nothing keeps go.
    fn unload(&self, docs: BTreeMap<DocId, Utf8PathBuf>) -> Result<(), ApiError> {
        if docs.is_empty() {
            return Ok(());
        }
        let paths: Vec<Utf8PathBuf> = docs.into_values().collect();
        self.reload(&paths, &ReloadOptions::default())?;
        Ok(())
    }

    /// The documents with unsaved changes whose files changed on disk and were not reloaded.
    pub fn externally_changed(&self) -> Vec<DocId> {
        self.session()
            .disk_versions()
            .asked()
            .keys()
            .copied()
            .collect()
    }

    /// [`externally_changed`](Core::externally_changed) with what each file held when its change was seen: what a
    /// decision is for.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn disk_changes(&self) -> Vec<DiskChange> {
        self.session()
            .disk_versions()
            .asked()
            .iter()
            .map(|(doc, disk)| DiskChange {
                doc: (*doc).into(),
                disk: (*disk).into(),
            })
            .collect()
    }

    /// Reloads once after a refresh of web imports for the project of `refreshed`; refused if another is open by now.
    /// The views read the ages of the copies again once the project has them, also if no content changed.
    pub(super) fn reload_refreshed(&self, refreshed: Refreshed) -> Result<ReloadReport, ApiError> {
        let report = self.reload_with(
            &[],
            BTreeSet::new(),
            Some(refreshed),
            &ReloadOptions::default(),
        )?;
        self.tell_imports_asked();
        Ok(report)
    }

    /// [`reload`](Core::reload), with the files `reread` read again also if their bytes are as before, and the web
    /// imports `refreshed`.
    fn reload_with(
        &self,
        paths: &[Utf8PathBuf],
        reread: BTreeSet<Utf8PathBuf>,
        refreshed: Option<Refreshed>,
        options: &ReloadOptions,
    ) -> Result<ReloadReport, ApiError> {
        let _one = self
            .inner
            .reloading
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Ok(state) = self.project() {
            self.refresh_suppressions(&state);
        }
        let (mut report, mut again) = self.reload_once(paths, reread, refreshed, options)?;
        while !again.is_empty() {
            let paths: Vec<Utf8PathBuf> = again.values().cloned().collect();
            // Without discarding: what was typed since was not agreed to go.
            let next = self.reload_once(&paths, BTreeSet::new(), None, &ReloadOptions::default());
            let (next, more) = match next {
                Ok(next) => next,
                Err(err) => {
                    // What the passes before did stands.
                    logging::warn!("cannot read again what changed while reloading", why = err);
                    break;
                }
            };
            report.revision = next.revision;
            report
                .externally_changed
                .retain(|doc| !again.contains_key(doc));
            report.externally_changed.extend(next.externally_changed);
            again = more;
        }
        Ok(report)
    }

    /// One pass of [`reload_with`](Core::reload_with), which holds `reloading`: also the documents whose files it did
    /// not see as they are by now (a save was recorded or found a newer version meanwhile), and those that may leave the
    /// project only now or may not any more, with their files. They are read again; each further pass needs another save,
    /// step or closed tab during the one before, so this ends.
    fn reload_once(
        &self,
        paths: &[Utf8PathBuf],
        reread: BTreeSet<Utf8PathBuf>,
        refreshed: Option<Refreshed>,
        options: &ReloadOptions,
    ) -> Result<(ReloadReport, BTreeMap<DocId, Utf8PathBuf>), ApiError> {
        let state = self.project()?;
        if refreshed
            .as_ref()
            .is_some_and(|r| !Arc::ptr_eq(&r.session, &state.session))
        {
            return Err(ApiError::NoProject);
        }
        let mut changed: BTreeSet<Utf8PathBuf> = paths
            .iter()
            .map(|path| resolver::absolute(path).unwrap_or_else(|_| path.clone()))
            .collect();
        let settings = state.settings();
        let excluded = project::excluded(&settings);
        let used = self.in_use(&state.session);
        let snapshot = self.inner.snapshots.latest();
        // What a discard is about: the documents of the files it names, by these names: one by another spelling may be
        // another document. The others are held as ever.
        let discarded: BTreeSet<DocId> = state
            .documents
            .iter()
            .filter(|info| {
                options.discard_unsaved
                    && (reread.contains(&info.path) || resolver::covers(&changed, &info.path))
            })
            .map(|info| info.id)
            .collect();
        // A document may have its file's name from before it was renamed in case alone.
        let files = state.documents.iter().map(|info| info.path.as_path());
        let respelt = resolver::also_concerned(&state.root, files, &changed);
        changed.extend(respelt);
        // Files gone before are looked for each time: the new place of a renamed one may be reported later.
        changed.extend(
            snapshot
                .documents()
                .filter(|doc| doc.gone() && !doc.edited())
                .map(|doc| doc.path().to_owned()),
        );
        // One being saved gets its file back.
        let shown: BTreeSet<DocId> = used
            .shown
            .union(&used.saving)
            .filter(|doc| !discarded.contains(doc))
            .copied()
            .collect();
        // The documents of the project that stay in it whatever the settings leave out, and those that go.
        let (held, going): (Vec<&DocumentRecord>, Vec<&DocumentRecord>) = state
            .documents
            .iter()
            .filter(|info| info.origin == project::Origin::Project)
            .partition(|info| {
                let document = snapshot.document(info.id);
                !discarded.contains(&info.id) && document.is_some_and(|d| used.keeps(d))
            });
        let held: BTreeSet<Utf8PathBuf> = held.into_iter().map(|info| info.path.clone()).collect();
        let going: BTreeSet<DocId> = going
            .into_iter()
            .filter(|info| excluded.contains(&info.path))
            .map(|info| info.id)
            .collect();
        // Of these, those something keeps by the time the writer takes the change.
        let kept_back: Arc<Mutex<BTreeSet<DocId>>> = Arc::default();
        // Files that saving is writing are its own: kept as they are, not reported.
        let own: BTreeSet<Utf8PathBuf> = self
            .inner
            .own_writes
            .paths()
            .into_iter()
            .filter(|path| {
                !reread.contains(path)
                    && resolver::covers(&changed, path)
                    && fs::read(path)
                        .is_ok_and(|bytes| self.inner.own_writes.contains(path, &bytes))
            })
            .collect();
        // Documents with unsaved changes whose files changed stay as they are, for the resolver too; also those whose
        // files cannot be read now, which decides nothing about them. A file back as last read or written leaves
        // nothing to decide.
        let mut kept = BTreeSet::new();
        // Those whose files were not reported: one that got another name is asked about once it is.
        let mut unreported = Vec::new();
        let mut seen = BTreeMap::new();
        // What is asked about files that are taken: a version found later is not settled by it.
        let asked = state.session.disk_versions().asked().clone();
        for info in &state.documents {
            let Some(document) = snapshot.document(info.id) else {
                continue;
            };
            if !document.edited() || own.contains(&info.path) || discarded.contains(&info.id) {
                continue;
            }
            let affected = reread.contains(&info.path) || resolver::covers(&changed, &info.path);
            if !affected {
                unreported.push(info.path.clone());
                continue;
            }
            match Seen::read(&state.session, document) {
                Ok(found) => {
                    if !found.is_base() {
                        kept.insert(info.id);
                    }
                    seen.insert(info.id, found);
                }
                Err(err) => {
                    logging::warn!(
                        "cannot read a changed file; its document stays",
                        file = info.path,
                        why = err
                    );
                    kept.insert(info.id);
                }
            }
        }
        let keep = state
            .documents
            .iter()
            .filter(|info| kept.contains(&info.id))
            .map(|info| info.path.clone())
            .chain(unreported)
            .chain(own)
            .collect();
        let open = state
            .documents
            .iter()
            .filter(|info| shown.contains(&info.id))
            .map(|info| info.path.clone())
            .collect();
        let mut previous = reload::previous(&state, &snapshot, reread, keep, held, open);
        if let Some(refreshed) = refreshed {
            previous.refreshed = refreshed.newest(&state);
        }
        let name = self.display_name(&state);
        let group =
            self.inner
                .tasks
                .group(msg!("task-reload", name = text(name)), TaskKind::Load, true);
        tasks::pause::point("reload.started");
        let mut skipped = kept;
        let applied = (|| {
            let found = resolver::reload(
                previous,
                &changed,
                &project::resolver_options(&state.options, &settings),
                &group,
            )
            .map_err(project::open_error)?;
            let mut plan = reload::Plan::new(&state, found, &snapshot);
            plan.follow_files(&state, &snapshot, &shown, |path| {
                resolver::covers(&changed, path)
            });
            // Catalogs and resolver problems can change without changing any OWL component.
            // Still install the freshly resolved project state in that case.
            let mut tries = 0;
            loop {
                if !self.project().is_ok_and(|now| Arc::ptr_eq(&now, &state)) {
                    group.cancel();
                    return Err(ApiError::NoProject);
                }
                let snapshot = self.inner.snapshots.latest();
                let edited = |doc: &DocId| snapshot.document(*doc).is_some_and(|d| d.edited());
                let attempt = plan.attempt();
                // Changed meanwhile: kept too.
                let dirty: BTreeSet<DocId> = attempt
                    .touched()
                    .filter(|doc| edited(doc) && !discarded.contains(doc))
                    .collect();
                skipped.extend(&dirty);
                let attempt = attempt.without(&dirty);
                let make: Box<dyn FnOnce(&model::Snapshot) -> ExternalChange + Send> =
                    if tries < STALE_TRIES {
                        let change = attempt.diffed(&snapshot, &group)?;
                        Box::new(move |_| change)
                    } else {
                        Box::new(move |snapshot| attempt.on(snapshot))
                    };
                let agreed = discarded.clone();
                let session = Arc::clone(&state.session);
                let (tried, kept_back) = (going.clone(), Arc::clone(&kept_back));
                let build: BuildExternal = Box::new(move |snapshot, redo| {
                    let change = reload::discarding(make(snapshot), snapshot, &agreed);
                    let discards = change.unsaved == commands::Unsaved::Discard;
                    // A save that begins after this sees the document as it is here: without changes to write.
                    let used = session.in_use(redo);
                    let kept: BTreeSet<DocId> = tried
                        .into_iter()
                        .filter(|doc| !(discards && agreed.contains(doc)))
                        .filter(|doc| snapshot.document(*doc).is_some_and(|d| used.keeps(d)))
                        .collect();
                    let change = reload::holding(change, snapshot, &kept);
                    *kept_back.lock().unwrap_or_else(PoisonError::into_inner) = kept;
                    change
                });
                match self.request(|reply| Request::External { build, reply })? {
                    Ok(applied) => break Ok((plan, applied)),
                    Err(ExternalRejection::Stale(doc)) if tries <= STALE_TRIES => {
                        logging::debug!("changed while reloading; again", doc = doc, tries = tries);
                        tries += 1;
                    }
                    Err(rejection) => {
                        return Err(ApiError::Reload(crate::refusal::external(&rejection)));
                    }
                }
            }
        })();
        project::end_group(group, &applied);
        let (mut plan, (applied, after)) = applied?;
        // Changed while the writer applied it: kept as well.
        skipped.extend(&applied.kept);
        let kept_back =
            std::mem::take(&mut *kept_back.lock().unwrap_or_else(PoisonError::into_inner));
        plan.hold(&kept_back);
        let mut again = self.reloaded(&state, &mut plan, &applied, &after, &asked, &skipped)?;
        again.extend(self.report_external(&state, &skipped, seen));
        // Resolved without them: once more, now that they stay.
        let paths = kept_back.iter().filter_map(|doc| after.document(*doc));
        again.extend(paths.map(|document| (document.id(), document.path().to_owned())));
        // What kept these went meanwhile.
        again.extend(self.left_gone(&state));
        if let Ok(state) = self.project_of(&state.session) {
            // Not those this pass let go already: another would find nothing else.
            let left = self.leaving(&state);
            again.extend(left.into_iter().filter(|(doc, _)| !going.contains(doc)));
        }
        let report = ReloadReport {
            revision: self.inner.snapshots.latest().revision().into(),
            externally_changed: skipped.into_iter().collect(),
        };
        Ok((report, again))
    }

    /// Records and reports what the reload saw of the files of documents with unsaved changes ([`reload_saw`], which
    /// says what comes back): those `skipped`, whose files are read now unless `seen`, and the others `seen`. A file
    /// that cannot be read is not reported (the next save finds it).
    ///
    /// [`reload_saw`]: Core::reload_saw
    pub(super) fn report_external(
        &self,
        state: &ProjectState,
        skipped: &BTreeSet<DocId>,
        mut seen: BTreeMap<DocId, Seen>,
    ) -> BTreeMap<DocId, Utf8PathBuf> {
        let snapshot = self.inner.snapshots.latest();
        for doc in skipped {
            if seen.contains_key(doc) {
                continue;
            }
            let Some(document) = snapshot.document(*doc) else {
                continue;
            };
            match Seen::read(&state.session, document) {
                Ok(found) => {
                    seen.insert(*doc, found);
                }
                Err(err) => {
                    logging::warn!(
                        "cannot read a changed file",
                        file = document.path(),
                        why = err
                    )
                }
            }
        }
        self.reload_saw(&state.session, seen)
    }

    /// Takes over what the writer applied of `plan` for the project `state`, leaving `snapshot`: the new project
    /// state, the source texts to map, caches and watched files. `asked`: what was asked about the files before they
    /// were read. `kept`: the documents left with their own changes. If the reload found everything as it was, nothing
    /// is replaced, computed again or told: any deleted file leads here, for it might have been a folder. Returns the documents to read again, with their
    /// files: a newer version of theirs was found since.
    fn reloaded(
        &self,
        state: &Arc<ProjectState>,
        plan: &mut reload::Plan,
        applied: &ExternalApplied,
        snapshot: &model::Snapshot,
        asked: &BTreeMap<DocId, FileVersion>,
        kept: &BTreeSet<DocId>,
    ) -> Result<BTreeMap<DocId, Utf8PathBuf>, ApiError> {
        let changed = &applied.changed;
        // Where moved files were and are, for the settings entries that name them.
        let moves: Vec<(settings::FileKey, settings::FileKey)> = match state.settings_root() {
            None => Vec::new(),
            Some(root) => state
                .documents
                .iter()
                .filter(|info| changed.moved.contains(&info.id))
                .filter_map(|info| {
                    let now = match snapshot.document(info.id) {
                        Some(document) => document.path(),
                        None => plan.replaced_at(info.id)?,
                    };
                    (now != info.path).then(|| {
                        (
                            settings::FileKey::of(root, &info.path),
                            settings::FileKey::of(root, now),
                        )
                    })
                })
                .collect(),
        };
        let mut documents: Vec<DocumentRecord> = state
            .documents
            .iter()
            .filter(|info| !changed.documents_removed.contains(&info.id))
            .cloned()
            .collect();
        for info in &mut documents {
            if changed.moved.contains(&info.id)
                && let Some(document) = snapshot.document(info.id)
            {
                info.path = document.path().to_owned();
                if let Some(origin) = plan.moved_origin(info.id) {
                    info.origin = origin.clone();
                }
            }
        }
        for info in &mut documents {
            if matches!(info.origin, project::Origin::Web { .. })
                && let Some(origin) = plan.web_origin(&info.path)
            {
                info.origin = origin;
            }
        }
        documents.extend(plan.added_infos(&applied.added));
        documents.sort_by(|a, b| {
            let rank = |info: &DocumentRecord| info.origin != project::Origin::Project;
            (rank(a), &a.path).cmp(&(rank(b), &b.path))
        });
        let (names, languages, project_languages) =
            crate::project::naming(&state.settings(), &state.options.system_languages);
        let next = Arc::new(ProjectState {
            web: Arc::clone(&state.web),
            closed: Arc::clone(&state.closed),
            language_findings: Arc::clone(&state.language_findings),
            session: Arc::clone(&state.session),
            shown: Arc::default(),
            root: state.root.clone(),
            documents,
            problems: std::mem::take(&mut plan.problems),
            catalogs: std::mem::take(&mut plan.catalogs)
                .into_iter()
                .map(|c| (c.path, c.text))
                .collect(),
            imports: crate::imports::Resolutions::new(std::mem::take(&mut plan.imports)),
            options: state.options.clone(),
            single_file: state.single_file.clone(),
            default_name: state.default_name.clone(),
            names,
            languages,
            project_languages,
        });
        {
            let mut project = self
                .inner
                .project
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if !project.as_ref().is_some_and(|now| Arc::ptr_eq(now, state)) {
                drop(project);
                // Closed meanwhile: what the reload added goes again.
                let docs: BTreeSet<DocId> = applied.added.iter().flatten().copied().collect();
                if !docs.is_empty() {
                    self.request(|reply| Request::Remove {
                        docs,
                        label: msg!("undo-close"),
                        new_history: false,
                        reply,
                    })?;
                }
                return Err(ApiError::NoProject);
            }
            // The state stays, and with it all that was computed from it.
            if changed.is_empty() && next.finds_the_same(state) {
                return Ok(BTreeMap::new());
            }
            *project = Some(Arc::clone(&next));
        }
        let (pending, without) =
            plan.take_sources(snapshot, &changed.texts, &applied.kept, &applied.added);
        self.inner.mapping.forget(&changed.documents_removed);
        for doc in &without {
            self.inner
                .mapping
                .supersede(*doc, snapshot.revision().raw());
        }
        let touched: BTreeSet<DocId> = changed
            .documents()
            .into_iter()
            .chain(changed.moved.iter().copied())
            .collect();
        // One whose rights changed where it is, or one kept whose file is spelt otherwise now, still has the same text and
        // the same file to decide about.
        let settled: BTreeSet<DocId> = {
            let before: HashMap<DocId, &Utf8Path> = state
                .documents
                .iter()
                .map(|info| (info.id, info.path.as_path()))
                .collect();
            let content = changed.documents();
            touched
                .iter()
                .copied()
                .filter(|doc| !kept.contains(doc))
                .filter(|doc| {
                    content.contains(doc)
                        || before.get(doc).copied() != snapshot.document(*doc).map(|d| d.path())
                })
                .collect()
        };
        {
            let session = &state.session;
            session.lock_editors().forget(
                settled.iter().copied(),
                changed.documents_removed.iter().copied(),
            );
            let mut imports = session
                .import_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            for doc in &touched {
                imports.remove(doc);
            }
        }
        *state
            .session
            .places
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = PlaceCache::default();
        state.session.derived.clear();
        state.session.language.clear();
        state.session.language_details.clear();
        let mut again = BTreeMap::new();
        {
            let mut versions = state.session.disk_versions();
            let mut resolved = Vec::new();
            for doc in &settled {
                let now = versions.known(*doc).asked;
                resolved.extend(versions.settle(*doc, |_| true));
                if now.is_some()
                    && now != asked.get(doc).copied()
                    && let Some(document) = snapshot.document(*doc)
                    && now != Some(FileVersion::Content(document.file().hash))
                {
                    again.insert(*doc, document.path().to_owned());
                }
            }
            // A tab says that the file is gone, so a save asked for creates it without a question. One that is there
            // again is a file like any other.
            for doc in changed.moved.iter().filter(|doc| !settled.contains(doc)) {
                let Some(document) = snapshot.document(*doc) else {
                    continue;
                };
                if !document.gone() {
                    resolved.extend(versions.settle(*doc, |v| v == FileVersion::Missing));
                } else if !document.edited() {
                    versions.create(*doc);
                }
            }
            self.tell_disk_versions(&versions, Vec::new(), resolved);
        }
        if let Some(watcher) = state
            .session
            .watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            watcher.watch_files(outside(&next));
        }
        let requests = Arc::clone(&self.inner.requests);
        project::map_sources(
            &self.inner.tasks,
            &self.inner.task_docs,
            &self.inner.mapping,
            pending,
            self.map_read_only_on_demand(state),
            || deliver_to_writer(Arc::clone(&requests)),
        );
        if !moves.is_empty() {
            self.follow_moves(&next, &moves);
        }
        self.diagnostics_reset();
        if *next.names != *state.names {
            self.inner.events.send(&Event::NamesChanged(NamesChanged {
                revision: snapshot.revision().into(),
            }));
        }
        Ok(again)
    }

    /// Writes the settings entries that name the files of `moves` (from, to) to name their new places: one step on
    /// both settings files, all or nothing, without an undo step; [`Event::EntriesFollowed`] tells the UI, with
    /// the token that takes it back. Planned against the files as they are now, so entries a checkout brought
    /// along already change nothing. If writing fails, the entries stay and the event says why. The session keeps
    /// the last report for a window that missed it ([`Core::followed`]).
    fn follow_moves(&self, state: &ProjectState, moves: &[(settings::FileKey, settings::FileKey)]) {
        let Some(root) = state.settings_root() else {
            return;
        };
        let files: Vec<settings::FileKey> = state
            .documents
            .iter()
            .map(|info| settings::FileKey::of(&state.root, &info.path))
            .collect();
        let written = match settings::with_file_moved(root, moves, &files) {
            Ok(planned) if planned.is_empty() => return,
            Ok(planned) => Self::write_followed(state, planned),
            Err(err) => Err(err.into()),
        };
        let moves = moves
            .iter()
            .map(|(from, to)| crate::event::MovedFile {
                from: state.shown(&from.path(&state.root)),
                to: state.shown(&to.path(&state.root)),
            })
            .collect();
        let id = super::project_files::NEXT_FILE_STEP.fetch_add(1, Ordering::Relaxed);
        let (event, step) = match written {
            Ok((step, paths)) => {
                self.settings_written(state, &paths);
                let event = crate::event::EntriesFollowed {
                    id,
                    token: Some(id),
                    moves,
                    error: None,
                };
                (event, Some(step))
            }
            Err(err) => {
                logging::warn!("the settings cannot follow moved files", why = err);
                let event = crate::event::EntriesFollowed {
                    id,
                    token: None,
                    moves,
                    error: Some(err.message()),
                };
                (event, None)
            }
        };
        *state
            .session
            .followed
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(super::Followed {
            event: event.clone(),
            step,
        });
        self.inner.events.send(&Event::EntriesFollowed(event));
    }

    /// Writes the settings files as `planned`, in one step on files; the step and the paths it wrote.
    fn write_followed(
        state: &ProjectState,
        planned: settings::FollowedEntries,
    ) -> Result<(crate::fileops::FileStep, Vec<Utf8PathBuf>), ApiError> {
        let mut changes = Vec::new();
        for (file, after) in [
            (settings::PROJECT_SETTINGS, planned.settings),
            (settings::SUPPRESSIONS, planned.suppressions),
        ] {
            let Some(planned) = after else { continue };
            changes.push(crate::fileops::Change::planned(
                state.root.join(file),
                planned,
            ));
        }
        let mut step = crate::fileops::FileStep {
            label: msg!("undo-settings-follow"),
            changes,
            folders: Vec::new(),
            taken: Vec::new(),
        };
        let paths = step.apply(false, None, true)?.paths;
        Ok((step, paths))
    }

    /// The last report of settings entries that followed moved files in the open project, or could not, as the
    /// event gave it: for a window that missed the event. `None` once the change was taken back.
    pub fn followed(&self) -> Option<crate::event::EntriesFollowed> {
        let state = self.project().ok()?;
        let followed = state
            .session
            .followed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        followed.as_ref().map(|followed| followed.event.clone())
    }

    /// The settings files `paths` were written by the core itself: the language values follow the targets, the
    /// file tree its files, the suppressions theirs. Called inside a reload, so it never reloads; the caller has the
    /// problems built again.
    fn settings_written(&self, state: &ProjectState, paths: &[Utf8PathBuf]) {
        state.session.read_suppressions(state.settings_root());
        state.session.language.clear();
        state.session.language_details.clear();
        self.files_changed(&paths.iter().cloned().collect());
    }

    /// Takes back the settings entries that followed moved files ([`Event::EntriesFollowed`]): the settings files
    /// get the bytes they had before. A file changed since is not overwritten ([`ApiError::Conflict`]); the
    /// change can then not be taken back, and the step stays, so that the user may try again once the cause is gone.
    /// Only the last such change of the open project can be taken back: a token of an earlier one, or of another
    /// project, is refused.
    pub fn undo_followed(&self, token: u64) -> Result<(), ApiError> {
        let state = self.project()?;
        let mut followed = state
            .session
            .followed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let gone = || ApiError::Invalid(msg!("error-settings-change-gone"));
        let last = followed
            .as_mut()
            .filter(|last| last.event.token == Some(token))
            .ok_or_else(gone)?;
        let paths = last
            .step
            .as_mut()
            .ok_or_else(gone)?
            .apply(true, None, true)?
            .paths;
        *followed = None;
        drop(followed);
        self.settings_written(&state, &paths);
        self.diagnostics_reset();
        Ok(())
    }
}

/// What is still in use of the documents ([`Session::in_use`]). It decides alone which documents stay in the project
/// although the settings leave out their files: before a reload, when the writer applies it, and after each step that can
/// end a use. Only unsaved changes discarded on purpose count for nothing.
pub(super) struct InUse {
    /// Those a save is writing.
    saving: BTreeSet<DocId>,
    /// Those a tab shows. It holds input the core did not take and goes on from any state, also a saved one.
    shown: BTreeSet<DocId>,
    /// Those a step to redo changes.
    redo: BTreeSet<DocId>,
}

impl InUse {
    /// Whether the user could lose something with `document`: unsaved changes, or what is in use.
    fn keeps(&self, document: &model::Document) -> bool {
        let doc = document.id();
        let used = [&self.saving, &self.shown, &self.redo];
        document.edited() || used.iter().any(|docs| docs.contains(&doc))
    }
}

impl Session {
    /// What is in use now, with `redo`, the documents the steps to redo change.
    fn in_use(&self, redo: BTreeSet<DocId>) -> InUse {
        InUse {
            saving: self.saved_now(),
            shown: self.lock_tabs().clone(),
            redo,
        }
    }
}
