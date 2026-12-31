//! Opening and closing the project, its name and the current ontology.

use super::*;

impl Core {
    /// Opens the project in `target` with its import closure and returns when it is usable: the
    /// files load as children of the task group „Open <folder>“ („Load bfo-core.owl“); then the writer
    /// takes the documents and sends `ModelChanged` with `documents_added`. Cancelling the group or closing the
    /// project before gives [`ApiError::Cancelled`] and leaves no project open. The source texts are mapped
    /// afterwards in the group „Map Source Texts“, which cannot be cancelled; each sends
    /// `ModelChanged` with its text. Call it outside the task pools, e.g. on a blocking thread of the app.
    ///
    /// With a project open, it fails with [`ApiError::AlreadyOpen`] unless `options.replace` is set: then it
    /// checks that `target` can be read, closes the open project like
    /// [`close_project`](Core::close_project) and opens `target`. If opening fails after that, no project is open.
    pub fn open_project(
        &self,
        target: &Utf8Path,
        options: &OpenOptions,
    ) -> Result<ProjectInfo, ApiError> {
        let start = Instant::now();
        let attempt = {
            let mut opening = self.lock_opening();
            if opening.current.is_some() {
                return Err(ApiError::AlreadyOpen);
            }
            if self.project().is_ok() {
                if !options.replace {
                    return Err(ApiError::AlreadyOpen);
                }
                readable(target)?;
                self.close_open(&CloseOptions {
                    discard_unsaved: options.discard_unsaved,
                })?;
            }
            opening.last += 1;
            opening.current = Some((opening.last, None));
            opening.last
        };
        let result = self.load(target, options, attempt);
        let mut opening = self.lock_opening();
        if opening.is_current(attempt) {
            opening.current = None;
        }
        if let Ok(info) = &result {
            logging::info!(
                "project opened",
                folder = info.root,
                documents = info.documents.len(),
                revision = Revision::from(info.revision),
                took = start.elapsed()
            );
        }
        result
    }

    /// Closes the open project: its documents leave the writer in one revision, which the reply names
    /// and `ModelChanged` with `documents_removed` reports („Close <folder>“). From then on views fail with
    /// [`ApiError::NoProject`], and so do commands waiting for a source text of the project. Without
    /// `discard_unsaved` it fails with [`ApiError::UnsavedChanges`] if a document is dirty, and nothing changes.
    ///
    /// It returns at once and waits for no task: mappings of the project stop at their next stage, and what
    /// they still produce is dropped. While a project is being opened, it cancels that instead; the opening then
    /// fails with [`ApiError::Cancelled`], also if the writer has taken the documents already.
    pub fn close_project(&self, options: &CloseOptions) -> Result<RevisionDto, ApiError> {
        let mut opening = self.lock_opening();
        if let Some((_, group)) = opening.current.take() {
            if let Some(group) = group {
                self.inner.tasks.cancel(group);
            }
            return Ok(self.inner.snapshots.latest().revision().into());
        }
        self.close_open(options)
    }

    /// Closes the open project; the caller holds the lock on `opening`.
    fn close_open(&self, options: &CloseOptions) -> Result<RevisionDto, ApiError> {
        let state = {
            let mut project = self
                .inner
                .project
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let state = project.clone().ok_or(ApiError::NoProject)?;
            if !options.discard_unsaved {
                let snapshot = self.inner.snapshots.latest();
                let unsaved: Vec<DocId> = state
                    .documents
                    .iter()
                    .map(|info| info.id)
                    .filter(|doc| snapshot.document(*doc).is_some_and(|d| d.dirty()))
                    .collect();
                if !unsaved.is_empty() {
                    return Err(ApiError::UnsavedChanges { docs: unsaved });
                }
            }
            *project = None;
            // Its tasks stop: a check of a large closure must not hold the next project up (the findings' lock).
            state.closed.store(true, Ordering::SeqCst);
            state
        };
        // Watching is work outside; it stops now, whoever still holds the session.
        state
            .session
            .watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let asking = state
            .session
            .asking
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(group) = asking {
            self.inner.tasks.cancel(group);
        }
        let docs: BTreeSet<DocId> = state.documents.iter().map(|info| info.id).collect();
        self.inner.mapping.forget(&docs);
        let label = msg!("undo-close-project", name = text(self.display_name(&state)));
        let revision = self.request(|reply| Request::Remove {
            docs,
            label,
            new_history: true,
            reply,
        });
        logging::info!(
            "project closed",
            folder = state.root,
            revision = revision.as_ref().ok()
        );
        // Without the project, the user's settings alone count, whether or not the writer still answers.
        self.refresh_settings(false);
        Ok(revision?.into())
    }

    fn lock_opening(&self) -> std::sync::MutexGuard<'_, Opening> {
        self.inner
            .opening
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn load(
        &self,
        target: &Utf8Path,
        options: &OpenOptions,
        attempt: u64,
    ) -> Result<ProjectInfo, ApiError> {
        let title = crate::names::open_task_title(target);
        let group = self.inner.tasks.group(title.clone(), TaskKind::Load, true);
        match &mut self.lock_opening().current {
            Some((id, slot)) if *id == attempt => *slot = Some(group.id()),
            // Closed before the group was there.
            _ => {
                group.cancel();
            }
        }
        // Before the cache is read: who is asked from here on may have something newer than what loads.
        let asked = self.inner.asked_servers.so_far();
        let added = self.load_into_writer(target, options, title, &group);
        project::end_group(group, &added);
        let (mut state, documents, revision, pending) = added?;
        state.documents = documents.clone();
        let state = Arc::new(state);
        {
            let mut opening = self.lock_opening();
            if !opening.is_current(attempt) {
                drop(opening);
                // Closed after the last place to cancel: the project goes again at once.
                let docs = documents.iter().map(|info| info.id).collect();
                self.request(|reply| Request::Remove {
                    docs,
                    label: msg!("undo-close-project", name = text(self.display_name(&state))),
                    new_history: false,
                    reply,
                })?;
                return Err(ApiError::Cancelled);
            }
            opening.current = None;
            if options.watch {
                self.watch(&state);
            }
            *self
                .inner
                .project
                .write()
                .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&state));
        }
        tasks::pause::point("load.published");
        let requests = Arc::clone(&self.inner.requests);
        project::map_sources(
            &self.inner.tasks,
            &self.inner.task_docs,
            &self.inner.mapping,
            pending,
            self.map_read_only_on_demand(&state),
            || deliver_to_writer(Arc::clone(&requests)),
        );
        // The settings were read before loading; what changed since, while no project could hear it, counts now,
        // once the source texts are on their way like after any other opening.
        self.refresh_settings(true);
        self.refresh_suppressions(&state);
        self.ask_later(&state, &asked);
        // The answer is of this opening alone, whatever opened since.
        let snapshot = self.inner.snapshots.latest();
        let current = snapshot
            .current_ontology()
            .filter(|doc| documents.iter().any(|info| info.id == *doc));
        Ok(ProjectInfo {
            revision: revision.into(),
            root: state.root.clone(),
            documents: described(&documents, &state, &snapshot),
            current: current.map(DocIdDto::from),
            name: self.display_name(&state),
            has_settings: state.settings_root().is_some(),
        })
    }

    /// Loads `target` within `group` and hands its documents to the writer: the part of opening the group stands for.
    fn load_into_writer(
        &self,
        target: &Utf8Path,
        options: &OpenOptions,
        title: Message,
        group: &tasks::TaskGroup,
    ) -> Result<(ProjectState, Vec<DocumentRecord>, Revision, Vec<Pending>), ApiError> {
        let settings = project::settings_of(self.inner.user_settings.layer(), target);
        tasks::pause::point("load.settings_read");
        let mut loaded = project::load(target, options, &settings, group)?;
        let state = ProjectState::new(&mut loaded, target, options, settings);
        let current = current_on_open(
            target,
            options.current.as_ref(),
            &loaded.documents,
            &state.imports,
        );
        // The last place to cancel: once the writer has the documents, the project is open.
        group.checkpoint().map_err(|_| ApiError::Cancelled)?;
        group.step(msg!("task-add-loaded"));
        let (documents, revision, pending) = self.request(|reply| Request::Load {
            documents: loaded.documents,
            current,
            label: title,
            reply,
        })?;
        Ok((state, documents, revision, pending))
    }

    /// Whether the open project is the one in `target` (a folder or a file in it): the same place on the file
    /// system as its folder. `false` without an open project.
    pub fn shows_project(&self, target: &Utf8Path) -> bool {
        let Ok(state) = self.project() else {
            return false;
        };
        let folder = if target.is_file() {
            target.parent().unwrap_or(target)
        } else {
            target
        };
        crate::paths::same_location(folder, &state.root)
    }

    /// The open project as it is now: its documents change when files are added, deleted or renamed, or imports
    /// change.
    pub fn project_info(&self) -> Result<ProjectInfo, ApiError> {
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        Ok(ProjectInfo {
            revision: snapshot.revision().into(),
            root: state.root.clone(),
            documents: described(&state.documents, &state, &snapshot),
            current: snapshot.current_ontology().map(DocIdDto::from),
            name: self.display_name(&state),
            has_settings: state.settings_root().is_some(),
        })
    }

    /// Names the project: sets `project.name` in its `.noesis/settings.toml` as an undoable step; `None` or an empty
    /// name removes it, and the folder's name shows again. Returns the display name; a changed one is told to the
    /// subscribers ([`Event::ProjectRenamed`]). A project opened as a single file has no settings of its own.
    pub fn rename_project(&self, name: Option<&str>) -> Result<String, ApiError> {
        let name = name.map(str::trim).filter(|name| !name.is_empty());
        self.set_setting(
            settings::Layer::Project,
            settings::options::PROJECT_NAME.key(),
            name.map(|name| crate::SettingValueDto::Text(name.to_owned())),
        )?;
        let state = self.project()?;
        Ok(self.display_name(&state))
    }

    /// The display name of the open project `state`.
    pub(super) fn display_name(&self, state: &ProjectState) -> String {
        state
            .settings()
            .get(&settings::options::PROJECT_NAME)
            .unwrap_or_else(|| state.default_name.clone())
    }

    /// Starts watching the files of `state`: each bundle of changes reloads.
    pub(super) fn watch(&self, state: &ProjectState) {
        let core = Arc::downgrade(&self.inner);
        let watcher = resolver::watch::Watcher::new(&state.root, outside(state), move |changes| {
            // The core may have ended meanwhile; the watcher keeps no core alive.
            let Some(inner) = core.upgrade() else {
                return;
            };
            let core = Core { inner };
            core.files_changed(&changes.listed);
            if !changes.noted.is_empty()
                && let Ok(state) = core.project()
            {
                core.refresh_settings(true);
                core.refresh_suppressions(&state);
            }
            if changes.paths.is_empty() {
                return;
            }
            let paths: Vec<Utf8PathBuf> = changes.paths.into_iter().collect();
            match core.reload(&paths, &ReloadOptions::default()) {
                Ok(_) | Err(ApiError::NoProject | ApiError::Cancelled | ApiError::Stopped) => {}
                Err(err) => logging::warn!("changed files are not read again", why = err),
            }
        });
        match watcher {
            Ok(mut watcher) => {
                if let Some(root) = state.settings_root() {
                    watcher.note([
                        root.join(settings::PROJECT_SETTINGS),
                        root.join(settings::LOCAL_SETTINGS),
                        root.join(settings::SUPPRESSIONS),
                    ]);
                }
                *state
                    .session
                    .watcher
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(watcher);
            }
            Err(err) => logging::warn!("the files of the project are not watched", why = err),
        }
    }

    /// The project folder and the current ontology as the app keeps it for the next start.
    pub fn current_ontology(&self) -> Result<(Utf8PathBuf, Option<CurrentOntology>), ApiError> {
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        let current = snapshot
            .current_ontology()
            .and_then(|doc| snapshot.document(doc))
            .map(|document| CurrentOntology {
                ontology_iri: document
                    .store()
                    .ontology_ids()
                    .next()
                    .and_then(|(_, id)| id.iri.as_ref().map(ToString::to_string)),
                path: Some(settings::FileKey::of(&state.root, document.path()))
                    .filter(settings::FileKey::is_inside)
                    .map(|key| Utf8PathBuf::from(key.as_str())),
            });
        Ok((state.root.clone(), current))
    }
}

/// The loaded files of `state` outside its folder: watched one by one. Web documents are
/// files in the cache, which is not watched.
pub(super) fn outside(state: &ProjectState) -> Vec<Utf8PathBuf> {
    state
        .documents
        .iter()
        .filter(|info| info.origin == project::Origin::External)
        .map(|info| info.path.clone())
        .collect()
}

/// Fails like opening if `target` cannot be read: checked before the open project is closed for it.
fn readable(target: &Utf8Path) -> Result<(), ApiError> {
    let io = |source| {
        ApiError::Open(resolver::OpenError::Io {
            path: target.to_owned(),
            source,
        })
    };
    if fs::metadata(target).map_err(io)?.is_dir() {
        fs::read_dir(target).map_err(io)?;
    } else {
        fs::File::open(target).map_err(io)?;
    }
    Ok(())
}

/// The file of the current ontology after opening `target`: the file itself if
/// `target` is a file; else the one that was current when the project was last open (`last`, found by ontology
/// IRI, then by path); else the root of the imports: the editable project document no other project document
/// imports, of several the one with the largest import closure, then the first by path; else the first editable
/// project document. Runs before the model has the documents, so the closure follows the files, not the graph of a
/// snapshot.
fn current_on_open(
    target: &Utf8Path,
    last: Option<&CurrentOntology>,
    documents: &[resolver::LoadedDocument],
    imports: &crate::imports::Resolutions,
) -> Option<Utf8PathBuf> {
    let target = resolver::absolute(target).ok()?;
    if documents.iter().any(|d| d.path == target) {
        return Some(target);
    }
    let in_project = |d: &&resolver::LoadedDocument| d.origin == resolver::Origin::Project;
    let mut project: Vec<&resolver::LoadedDocument> = documents
        .iter()
        .filter(in_project)
        .filter(|d| d.editable.is_editable())
        .collect();
    project.sort_by(|a, b| a.path.cmp(&b.path));
    if let Some(last) = last {
        let by_iri = last.ontology_iri.as_ref().and_then(|iri| {
            project
                .iter()
                .find(|d| d.parsed.ontology_id().0.as_deref() == Some(iri.as_str()))
        });
        let by_path = || {
            let path = settings::FileKey::of(&target, last.path.as_deref()?);
            project
                .iter()
                .find(|d| settings::FileKey::of(&target, &d.path) == path)
        };
        if let Some(doc) = by_iri.or_else(by_path) {
            return Some(doc.path.clone());
        }
    }
    let imported = |doc: &resolver::LoadedDocument| {
        imports.iter().any(|import| {
            import.from != doc.path
                && import.resolution.file() == Some(doc.path.as_path())
                && documents
                    .iter()
                    .filter(in_project)
                    .any(|d| d.path == import.from)
        })
    };
    // Of several roots, the one whose closure holds the most documents: the others are mostly loose files.
    let closure = |doc: &resolver::LoadedDocument| {
        let mut seen = vec![doc.path.as_path()];
        let mut i = 0;
        while let Some(path) = seen.get(i).copied() {
            for import in imports.iter().filter(|import| import.from == path) {
                if let Some(file) = import.resolution.file()
                    && !seen.contains(&file)
                {
                    seen.push(file);
                }
            }
            i += 1;
        }
        seen.len()
    };
    let mut roots: Vec<&&resolver::LoadedDocument> =
        project.iter().filter(|doc| !imported(doc)).collect();
    roots.sort_by_key(|doc| std::cmp::Reverse(closure(doc)));
    roots
        .first()
        .map(|doc| **doc)
        .or(project.first().copied())
        .map(|doc| doc.path.clone())
}

/// The session of the project open in `project`, if one is.
pub(super) fn open_session(project: &RwLock<Option<Arc<ProjectState>>>) -> Option<Arc<Session>> {
    project
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|state| Arc::clone(&state.session))
}
