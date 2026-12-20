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
    /// Without `options.discard_unsaved`, documents with unsaved changes whose files changed are kept as they are
    /// and reported ([`ReloadReport::externally_changed`], [`Event::ExternallyChanged`]). The watcher calls
    /// it for each bundle of changes ([`OpenOptions::watch`](crate::OpenOptions::watch)); call it outside the task
    /// pools.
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

    /// Tells the file tree which folders changed.
    pub(super) fn files_changed(&self, listed: &BTreeSet<Utf8PathBuf>) {
        if listed.is_empty() {
            return;
        }
        let Ok(state) = self.project() else {
            return;
        };
        let folders = files::changed_folders(&state.root, listed);
        if !folders.is_empty() {
            self.inner
                .events
                .send(&Event::FilesChanged(FilesChanged { folders }));
        }
    }

    /// The documents with unsaved changes whose files changed on disk and were not reloaded.
    pub fn externally_changed(&self) -> Vec<DocId> {
        self.session()
            .externally_changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .copied()
            .collect()
    }

    /// [`externally_changed`](Core::externally_changed) with what each file held when its change was seen: what a
    /// decision is for.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn disk_changes(&self) -> Vec<DiskChange> {
        self.session()
            .externally_changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(doc, disk)| DiskChange {
                doc: (*doc).into(),
                disk: (*disk).into(),
            })
            .collect()
    }

    /// Reloads after a refresh of web imports for the project of `refreshed`; refused if another is open by now.
    pub(super) fn reload_refreshed(&self, refreshed: Refreshed) -> Result<ReloadReport, ApiError> {
        self.reload_with(
            &[],
            BTreeSet::new(),
            Some(refreshed),
            &ReloadOptions::default(),
        )
    }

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
        let state = self.project()?;
        if refreshed
            .as_ref()
            .is_some_and(|r| !Arc::ptr_eq(&r.session, &state.session))
        {
            return Err(ApiError::NoProject);
        }
        let changed: BTreeSet<Utf8PathBuf> = paths
            .iter()
            .map(|path| resolver::absolute(path).unwrap_or_else(|_| path.clone()))
            .collect();
        let snapshot = self.inner.snapshots.latest();
        // Files that saving is writing are its own: kept as they are, not reported.
        let own: BTreeSet<Utf8PathBuf> = self
            .inner
            .own_writes
            .paths()
            .into_iter()
            .filter(|path| {
                !reread.contains(path)
                    && changed.iter().any(|c| path.starts_with(c))
                    && fs::read(path)
                        .is_ok_and(|bytes| self.inner.own_writes.contains(path, &bytes))
            })
            .collect();
        // Documents with unsaved changes whose files changed stay as they are, for the resolver too; also those whose
        // files cannot be read now, which decides nothing about them. A file back as last read or written leaves
        // nothing to decide.
        let mut kept = BTreeSet::new();
        let mut seen = BTreeMap::new();
        let mut resolved = BTreeSet::new();
        if !options.discard_unsaved {
            for info in &state.documents {
                let Some(document) = snapshot.document(info.id) else {
                    continue;
                };
                let affected = reread.contains(&info.path)
                    || changed.iter().any(|path| info.path.starts_with(path));
                if !affected || own.contains(&info.path) || !document.dirty() {
                    continue;
                }
                match FileVersion::read(&info.path) {
                    Ok(FileVersion::Content(hash)) if hash == document.file().hash => {
                        resolved.insert(info.id);
                    }
                    Ok(version) => {
                        kept.insert(info.id);
                        seen.insert(info.id, version);
                    }
                    Err(err) => {
                        tracing::warn!(path = %info.path, %err, "cannot read a changed file; kept");
                        kept.insert(info.id);
                    }
                }
            }
        }
        let keep = state
            .documents
            .iter()
            .filter(|info| kept.contains(&info.id))
            .map(|info| info.path.clone())
            .chain(own)
            .collect();
        let mut previous = reload::previous(&state, &snapshot, reread, keep);
        if let Some(refreshed) = refreshed {
            previous
                .refreshed
                .insert(refreshed.address, refreshed.fetched);
        }
        let name = self.display_name(&state);
        let group = self
            .inner
            .tasks
            .group(format!("Reload {name}"), TaskKind::Load, true);
        tasks::pause::point("reload.started");
        let found = resolver::reload(
            previous,
            &changed,
            &project::resolver_options(&state.options, &state.settings()),
            &group,
        )
        .map_err(project::open_error)?;
        let mut plan = reload::Plan::new(&state, found, &snapshot);
        let mut skipped = kept;
        // Catalogs and resolver problems can change without changing any OWL component.
        // Still install the freshly resolved project state in that case.
        let applied = {
            let mut tries = 0;
            loop {
                if !self.project().is_ok_and(|now| Arc::ptr_eq(&now, &state)) {
                    group.cancel();
                    return Err(ApiError::NoProject);
                }
                let snapshot = self.inner.snapshots.latest();
                let unsaved = if options.discard_unsaved {
                    Unsaved::Discard
                } else {
                    Unsaved::Keep
                };
                let mut attempt = plan.attempt(unsaved);
                if !options.discard_unsaved {
                    // Changed meanwhile: kept too.
                    let dirty: BTreeSet<DocId> = attempt
                        .touched()
                        .filter(|doc| snapshot.document(*doc).is_some_and(|d| d.dirty()))
                        .collect();
                    skipped.extend(&dirty);
                    attempt = attempt.without(&dirty);
                }
                let build: Box<dyn FnOnce(&model::Snapshot) -> ExternalChange + Send> =
                    if tries < STALE_TRIES {
                        let change = attempt.diffed(&snapshot, &group)?;
                        Box::new(move |_| change)
                    } else {
                        Box::new(move |snapshot| attempt.on(snapshot))
                    };
                match self.request(|reply| Request::External { build, reply })? {
                    Ok(applied) => break Some(applied),
                    Err(ExternalRejection::Stale(doc)) if tries <= STALE_TRIES => {
                        tracing::debug!(%doc, tries, "changed while reloading; again");
                        tries += 1;
                    }
                    Err(rejection) => {
                        group.fail(rejection.to_string());
                        return Err(ApiError::Reload(rejection.to_string()));
                    }
                }
            }
        };
        group.finish();
        if let Some((applied, after)) = applied {
            // Changed while the writer applied it: kept as well.
            skipped.extend(&applied.kept);
            self.reloaded(&state, &mut plan, &applied, &after)?;
        }
        let revision = self.inner.snapshots.latest().revision();
        self.report_external(&state, &skipped, seen, &resolved, revision);
        Ok(ReloadReport {
            revision: revision.into(),
            externally_changed: skipped.into_iter().collect(),
        })
    }

    /// Records and reports the documents `skipped` with unsaved changes whose files changed (`seen`: their versions as
    /// read, the others are read now), and those whose files are back as last read or written (`resolved`). A file
    /// that cannot be read is not reported (the next save finds it); one in the version the user decided about
    /// already is not asked about again.
    fn report_external(
        &self,
        state: &ProjectState,
        skipped: &BTreeSet<DocId>,
        mut seen: BTreeMap<DocId, FileVersion>,
        resolved: &BTreeSet<DocId>,
        revision: Revision,
    ) {
        for info in &state.documents {
            if skipped.contains(&info.id) && !seen.contains_key(&info.id) {
                match FileVersion::read(&info.path) {
                    Ok(version) => {
                        seen.insert(info.id, version);
                    }
                    Err(err) => {
                        tracing::warn!(path = %info.path, %err, "cannot read a changed file")
                    }
                }
            }
        }
        let session = &state.session;
        let mut changed = Vec::new();
        let mut cleared = Vec::new();
        {
            let mut externally = session
                .externally_changed
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let mut choices = session.lock_choices();
            for (doc, version) in seen {
                if choices.overwrite.get(&doc) == Some(&version) {
                    continue;
                }
                externally.insert(doc, version);
                changed.push(DiskChange {
                    doc: doc.into(),
                    disk: version.into(),
                });
            }
            for doc in resolved {
                choices.overwrite.remove(doc);
                if externally.remove(doc).is_some() {
                    cleared.push(DocIdDto::from(*doc));
                }
            }
        }
        if !changed.is_empty() || !cleared.is_empty() {
            self.inner
                .events
                .send(&Event::ExternallyChanged(ExternallyChanged {
                    revision: revision.into(),
                    changed,
                    resolved: cleared,
                }));
        }
    }

    /// Takes over what the writer applied of `plan` for the project `state`, leaving `snapshot`: the new project
    /// state, the source texts to map, caches and watched files.
    pub(super) fn reloaded(
        &self,
        state: &Arc<ProjectState>,
        plan: &mut reload::Plan,
        applied: &ExternalApplied,
        snapshot: &model::Snapshot,
    ) -> Result<(), ApiError> {
        let changed = &applied.changed;
        // Where moved files were and are, for the settings entries that name them.
        let moves: Vec<(settings::FileKey, settings::FileKey)> = match state.settings_root() {
            None => Vec::new(),
            Some(root) => state
                .documents
                .iter()
                .filter(|info| changed.moved.contains(&info.id))
                .filter_map(|info| {
                    let now = snapshot.document(info.id)?.path();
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
                        label: "Close".to_owned(),
                        new_history: false,
                        reply,
                    })?;
                }
                return Err(ApiError::NoProject);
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
        {
            let session = &state.session;
            session.lock_editors().forget(
                touched.iter().copied(),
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
        {
            let session = &state.session;
            let mut externally = session
                .externally_changed
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let mut choices = session.lock_choices();
            for doc in &touched {
                externally.remove(doc);
                choices.overwrite.remove(doc);
            }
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
        Ok(())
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
        let written = match settings::with_file_moved(root, moves) {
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
                tracing::warn!(%err, "the settings cannot follow moved files");
                let event = crate::event::EntriesFollowed {
                    id,
                    token: None,
                    moves,
                    error: Some(err.to_string()),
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
            label: "Settings Follow Moved Files".to_owned(),
            changes,
        };
        let paths = step.apply(false, None, true)?;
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
    /// file tree its files. Called inside a reload, so it never reloads.
    fn settings_written(&self, state: &ProjectState, paths: &[Utf8PathBuf]) {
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
        let gone = || ApiError::Invalid("The change of the settings is gone".to_owned());
        let last = followed
            .as_mut()
            .filter(|last| last.event.token == Some(token))
            .ok_or_else(gone)?;
        let paths = last
            .step
            .as_mut()
            .ok_or_else(gone)?
            .apply(true, None, true)?;
        *followed = None;
        drop(followed);
        self.settings_written(&state, &paths);
        self.diagnostics_reset();
        Ok(())
    }
}
