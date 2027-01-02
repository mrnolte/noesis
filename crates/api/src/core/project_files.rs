//! The files of the project and the undoable steps on files.

use super::*;
use crate::literal::TextBlock;
use crate::markdown::{self, FileReading};
use crate::reference::{self, FileLink};

impl Core {
    /// The entries of `folder` of the project (relative with `/`, `""` for the project folder).
    pub fn project_files(&self, folder: &str) -> Result<FileList, ApiError> {
        let state = self.project()?;
        files::list(&state, &self.inner.snapshots.latest(), folder)
    }

    /// Where the file `path` (relative to the project folder, or absolute) is in the file tree, with the place of
    /// each folder on the way; `None` if it is not in the project or the tree does not list it.
    pub fn project_file_path(&self, path: &str) -> Result<Option<files::FilePath>, ApiError> {
        let state = self.project()?;
        files::locate(&state, &self.inner.snapshots.latest(), path)
    }

    /// What opening the file `path` (relative to the project folder, or absolute) shows: the loaded document at that
    /// place, else the path its text tab goes by. Whether two paths are one place is the core's to say.
    pub fn file_target(&self, path: &str) -> Result<files::FileTarget, ApiError> {
        let state = self.project()?;
        Ok(files::target(
            &state.root,
            &state.documents,
            Utf8Path::new(path),
        ))
    }

    /// For each of `paths` (relative to the project folder, or absolute) whether it lies in one of `roots` (likewise)
    /// or is one of them: what goes when these files or folders go.
    pub fn paths_below(&self, paths: &[String], roots: &[String]) -> Result<Vec<bool>, ApiError> {
        let state = self.project()?;
        // Roots that are gone, as after a deletion possibly thousands, are compared by key: the file system could say
        // nothing about them.
        let (there, gone): (Vec<_>, Vec<_>) = roots
            .iter()
            .map(|r| state.root.join(r))
            .partition(|root| root.exists());
        let gone: BTreeSet<String> = gone.iter().map(|r| crate::paths::location_key(r)).collect();
        Ok(paths
            .iter()
            .map(|p| {
                let path = state.root.join(p);
                (!gone.is_empty()
                    && path
                        .ancestors()
                        .any(|at| gone.contains(&crate::paths::location_key(at))))
                    || there
                        .iter()
                        .any(|root| crate::paths::below(root, &path).is_some())
            })
            .collect())
    }

    /// For each of `entries` of the option `key`, a list that names files, whether it names an ontology file of the
    /// project. One that does not is valid all the same: the file may come.
    pub fn entries_with_file(&self, key: &str, entries: &[String]) -> Result<Vec<bool>, ApiError> {
        let state = self.project()?;
        let cache = crate::project::web_options(&state.options, &state.settings()).cache;
        // A cache folder the user does not have leaves nothing out.
        let aside = cache.unwrap_or_else(|| state.root.join(".noesis"));
        let (files, _) =
            resolver::project_files(&state.root, &aside).map_err(|source| ApiError::Io {
                path: state.root.clone(),
                source,
            })?;
        // A document may be loaded by an import from a file that is no ontology by its name.
        let loaded = state.documents.iter().map(|info| info.path.as_path());
        let files: BTreeSet<_> = files
            .iter()
            .map(Utf8PathBuf::as_path)
            .chain(loaded)
            .map(|file| settings::FileKey::of(&state.root, file))
            .collect();
        Ok(settings::entries_with_file(
            key,
            &state.root,
            entries,
            &files,
        ))
    }

    /// The loaded files outside the project folder, on disk and from the web.
    pub fn project_external(&self) -> Result<files::ExternalFiles, ApiError> {
        let state = self.project()?;
        Ok(files::external(&state, &self.inner.snapshots.latest()))
    }

    /// The files of the project whose names contain `text`: at most `limit`, and how many in all.
    pub fn project_files_filter(&self, text: &str, limit: u32) -> Result<FileMatches, ApiError> {
        let state = self.project()?;
        Ok(files::filter(
            &state,
            &self.inner.snapshots.latest(),
            text,
            limit,
        ))
    }

    /// What the dropped `paths` are: folder, ontology, catalog or other file, inside the
    /// project folder or not, with the loaded document of an ontology file.
    pub fn inspect_paths(&self, paths: &[String]) -> Result<InspectedPaths, ApiError> {
        let state = self.project()?;
        Ok(files::inspect(
            &state,
            &self.inner.snapshots.latest(),
            paths,
        ))
    }

    /// The text of the file `path` for the text tab: relative to the project folder, or absolute. Refused
    /// if it is not there, binary, not UTF-8 or larger than [`files::TEXT_LIMIT`].
    pub fn read_file(&self, path: &str) -> Result<FileText, ApiError> {
        let state = self.project()?;
        files::read(&files::resolve(&state.root, path)?, path)
    }

    /// The blocks of `text`, the Markdown of the file `path` as its text tab holds it, saved or not. HTML shows as
    /// text, links stay as written. A long text is read on a task, which can be cancelled. `view` names who asks: what
    /// it asked before is cancelled.
    pub fn markdown_file(
        &self,
        view: &str,
        path: &str,
        text: String,
    ) -> Result<Vec<TextBlock>, ApiError> {
        let state = self.project()?;
        let file = files::resolve(&state.root, path)?;
        self.cancel_markdown(view);
        if text.len() > 512 * 1024 {
            return Err(ApiError::TaskFailed(msg!("error-markdown-too-large")));
        }
        let reading = MarkdownReading { file, text };
        if reading.text.len() < MARKDOWN_TASK {
            return markdown::read(&reading.text, &FileReading, preview_size)
                .map_err(ApiError::TaskFailed);
        }
        // Together: whoever cancels finds the task as soon as it runs.
        let mut tasks = self.markdown_tasks();
        let handle = self.inner.tasks.submit(reading);
        let before = tasks.insert(view.to_owned(), handle.id());
        drop(tasks);
        if let Some(before) = before {
            self.inner.tasks.cancel(before);
        }
        let outcome = handle.wait();
        let mut tasks = self.markdown_tasks();
        if tasks.get(view) == Some(&handle.id()) {
            tasks.remove(view);
        }
        drop(tasks);
        crate::task::done(outcome).map(Arc::unwrap_or_clone)
    }

    /// Where the link `href` in the Markdown of the file `path` leads. Refused if it names no file within the project
    /// folder.
    pub fn markdown_link(&self, path: &str, href: &str) -> Result<FileLink, ApiError> {
        let state = self.project()?;
        reference::link(&state.root, &files::resolve(&state.root, path)?, href)
    }

    /// The image `src` in the Markdown of the file `path` as a `data:` address. Refused if it names no file within the
    /// project folder, no image, or one larger than [`reference::IMAGE_LIMIT`].
    pub fn markdown_image(&self, path: &str, src: &str) -> Result<String, ApiError> {
        let state = self.project()?;
        reference::image(&state.root, &files::resolve(&state.root, path)?, src)
    }

    /// `view` no longer waits for the Markdown it asked for with [`markdown_file`](Core::markdown_file).
    pub fn cancel_markdown(&self, view: &str) {
        let task = self.markdown_tasks().remove(view);
        if let Some(task) = task {
            self.inner.tasks.cancel(task);
        }
    }

    fn markdown_tasks(&self) -> std::sync::MutexGuard<'_, HashMap<String, TaskId>> {
        self.inner
            .markdown_tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Writes the text tab's `text` to the file `path` atomically and returns its new hash. The file must be in the
    /// version `expected` (as read, as the user agreed to overwrite it, or gone), else it is not written:
    /// [`ApiError::ChangedOnDisk`] says what it holds. A loaded ontology file is reloaded by the watcher as a change
    /// on disk.
    pub fn write_file(
        &self,
        path: &str,
        text: &str,
        expected: &crate::save::FileVersionDto,
    ) -> Result<String, ApiError> {
        let state = self.project()?;
        let file = files::resolve(&state.root, path)?;
        let expected = expected.version()?;
        let _turn = self.inner.turns.take([file.as_path()]);
        files::write(&file, text, expected)
    }

    /// The names of `sources` that `folder` of the project (relative with `/`) has already, for the question
    /// before [`add_files`](Core::add_files).
    pub fn add_conflicts(
        &self,
        sources: &[String],
        folder: &str,
    ) -> Result<Vec<files::AddConflict>, ApiError> {
        let state = self.project()?;
        files::conflicts(&state.root, sources, folder)
    }

    /// Copies `sources` (files and folders with their content) into `folder` of the project, on a task „Copy n
    /// Files“ („Copy n Items“ with a folder among them) with progress that can be cancelled, also while it reads the
    /// folders (files copied until then stay). A name that is taken goes by
    /// the source's [`CopyPolicy`](files::CopyPolicy); a replaced ontology file reloads like a change on disk.
    /// Call it outside the task pools.
    pub fn add_files(
        &self,
        sources: &[AddSource],
        folder: &str,
    ) -> Result<Vec<AddedFile>, ApiError> {
        let state = self.project()?;
        let plan = AddPlan::new(&state.root, sources, folder)?;
        if plan.is_empty() {
            return Ok(plan.added);
        }
        let handle = self.inner.tasks.submit(Copying {
            plan,
            hold: Arc::clone(&self.inner.copy_hold),
            turns: Arc::clone(&self.inner.turns),
        });
        crate::task::done(handle.wait()).map(|added| added.as_ref().clone())
    }

    /// Fetches the web imports that were fetched at `address` ([`ImportSource::Web`](crate::view::ImportSource)) anew
    /// into the cache („Refresh“), on a task „Refresh <address>“, and reloads what they resolve to now. An import
    /// fetched at another address stays as it is, even if it has the same IRI. Call it outside the task pools.
    pub fn refresh_import(&self, address: &str) -> Result<ReloadReport, ApiError> {
        let state = self.project()?;
        if !state.imports.fetches(address) {
            return Err(ApiError::TaskFailed(msg!(
                "error-no-web-import",
                address = text(address.to_owned())
            )));
        }
        let options = project::web_options(&state.options, &state.settings());
        let cache = options
            .cache
            .clone()
            .ok_or_else(|| ApiError::TaskFailed(msg!("error-no-cache-folder")))?;
        let handle = self.inner.tasks.submit(Refreshing {
            address: address.to_owned(),
            web: resolver::Web::new(resolver::Cache::new(cache), &options.web),
        });
        let fetched = crate::task::done(handle.wait())?.as_ref().clone();
        self.reload_refreshed(Refreshed {
            session: Arc::clone(&state.session),
            fetched: BTreeMap::from([(address.to_owned(), fetched)]),
        })
    }

    /// Keeps copying files into the project waiting after its first file while the hold lives: for tests.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn hold_copying(&self) -> crate::save::SaveHold {
        self.inner.copy_hold.hold()
    }

    /// Undoes (`undo`) or redoes the step on files `token`.
    pub(super) fn file_step(
        &self,
        session: &Session,
        token: u64,
        undo: bool,
    ) -> Result<crate::fileops::Applied, ApiError> {
        // Out of the map while it works: the files take as long as they take, and the writer frees steps meanwhile.
        let mut step = session
            .file_steps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&token)
            .ok_or_else(|| ApiError::Invalid(msg!("error-file-step-gone")))?;
        let turn = self
            .inner
            .turns
            .take(step.changes.iter().map(|c| c.path.as_path()));
        let trash = self.trash();
        let done = self
            .leaves_open_ontologies(session, &step, undo)
            .and_then(|()| step.apply(undo, trash.as_deref(), true));
        drop(turn);
        session
            .file_steps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token, step);
        done
    }

    /// Whether `step` (`undo`: taken back) puts nothing at the place of an ontology that is still open although its
    /// file is gone; else an error, and the step stays to be done once the ontology is closed.
    fn leaves_open_ontologies(
        &self,
        session: &Session,
        step: &crate::fileops::FileStep,
        undo: bool,
    ) -> Result<(), ApiError> {
        let snapshot = self.inner.snapshots.latest();
        let tabs = session.lock_tabs().clone();
        for change in &step.changes {
            let put = if undo { &change.before } else { &change.after };
            if put.is_none() {
                continue;
            }
            // What comes back in a folder is what the step took from it.
            let inside = step
                .taken
                .iter()
                .filter(|path| path.starts_with(&change.path));
            for path in inside.chain([&change.path]) {
                if crate::fileops::still_open(&snapshot, &tabs, path) {
                    // Saved, its file would be in the way of the step for good.
                    return Err(ApiError::Invalid(msg!(
                        "error-still-open",
                        file = text(path.file_name().unwrap_or_default().to_owned())
                    )));
                }
            }
        }
        Ok(())
    }

    /// Reloads the paths of `done`, a step on files of the project opening `session`, and tells the windows; nothing
    /// once another project is open, whose files the step did not touch. Only the ontologies whose files the step took
    /// lose unsaved changes, as its preview said.
    pub(super) fn after_files(
        &self,
        session: &Arc<Session>,
        done: &crate::fileops::Applied,
    ) -> Result<(), ApiError> {
        let paths = &done.paths;
        let Ok(state) = self.project_of(session) else {
            return Ok(());
        };
        // The suppressions change what is shown, not what is loaded.
        let suppressions = state.settings_file(settings::SUPPRESSIONS);
        if paths.iter().all(|p| suppressions.as_ref() == Some(p)) {
            self.refresh_suppressions(&state);
            self.step_changed_files(done);
            return Ok(());
        }
        // The settings take effect as their options say; the other files load again.
        let settings_files = [settings::PROJECT_SETTINGS, settings::LOCAL_SETTINGS]
            .map(|name| state.settings_file(name));
        let (settings_paths, files): (Vec<Utf8PathBuf>, Vec<Utf8PathBuf>) = paths
            .iter()
            .filter(|p| suppressions.as_ref() != Some(*p))
            .cloned()
            .partition(|p| settings_files.contains(&Some(p.clone())));
        // The step is done on disk: settings, suppressions and the file tree follow it even if loading fails.
        let reloaded = if files.is_empty() {
            Ok(())
        } else {
            let taken: BTreeSet<String> = done
                .taken
                .iter()
                .map(|path| crate::paths::location_key(path))
                .collect();
            let discarded: Vec<Utf8PathBuf> = state
                .documents
                .iter()
                .filter(|info| taken.contains(&crate::paths::location_key(&info.path)))
                .map(|info| info.path.clone())
                .collect();
            // First those alone: what else lies below a folder the step took keeps its unsaved changes.
            let first = if discarded.is_empty() {
                Ok(())
            } else {
                let options = ReloadOptions {
                    discard_unsaved: true,
                };
                self.reload(&discarded, &options).map(drop)
            };
            first.and_then(|()| self.reload(&files, &ReloadOptions::default()).map(drop))
        };
        if !settings_paths.is_empty() {
            self.refresh_settings(true);
        }
        if paths.iter().any(|p| suppressions.as_ref() == Some(p)) {
            self.refresh_suppressions(&state);
        }
        self.step_changed_files(done);
        reloaded
    }

    /// Carries out `step`, planned for the project opening `session`, forwards, reloads and records it on the undo
    /// stack. Refused before anything happens if that project is not open any more; if it closes meanwhile, the files
    /// stay changed, the step goes into no history and the error says so.
    pub(super) fn run_file_step(
        &self,
        session: &Arc<Session>,
        step: crate::fileops::FileStep,
    ) -> Result<Message, ApiError> {
        self.run_promised_file_step(session, step, None)
    }

    /// [`run_file_step`](Core::run_file_step) for a step whose preview said it can (`Some(true)`) or cannot be undone:
    /// [`ApiError::PreviewChanged`] once undo was turned on or off since, before anything happens.
    fn run_promised_file_step(
        &self,
        session: &Arc<Session>,
        mut step: crate::fileops::FileStep,
        undoable: Option<bool>,
    ) -> Result<Message, ApiError> {
        let _one = session.history_turn();
        self.still_open(session)?;
        // With undo off, the step is dropped once recorded: what it takes is kept only to put it back on failure.
        let keep = self.undo_on()?;
        if undoable.is_some_and(|promised| promised != keep) {
            return Err(ApiError::PreviewChanged);
        }
        let trash = self.trash();
        let turn = self
            .inner
            .turns
            .take(step.changes.iter().map(|c| c.path.as_path()));
        self.leaves_open_ontologies(session, &step, false)?;
        let done = step.apply(false, trash.as_deref(), keep)?;
        drop(turn);
        let label = step.label.clone();
        // Unique beyond the session: a token the writer drops late never names a step of the next project.
        let token = NEXT_FILE_STEP.fetch_add(1, Ordering::Relaxed);
        session
            .file_steps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token, step);
        let recorded = self.request(|reply| Request::RecordExternal {
            session: Arc::clone(session),
            label: label.clone(),
            token,
            undoable: keep,
            reply,
        });
        if !matches!(recorded, Ok(true)) {
            session.forget_file_steps(&[token]);
        }
        // The step is done on disk: the project follows it either way.
        let reloaded = self.after_files(session, &done);
        // The step took the place of those to redo.
        self.let_go();
        if !recorded? {
            return Err(ApiError::TaskFailed(msg!(
                "error-done-not-undoable",
                step = message(label)
            )));
        }
        reloaded?;
        Ok(label)
    }

    /// What a new file `request` would be.
    pub fn preview_new_file(
        &self,
        request: &crate::fileops::NewFileDto,
    ) -> Result<crate::fileops::NewFilePreview, ApiError> {
        let state = self.project()?;
        Ok(crate::fileops::preview_new_file(
            &state,
            &self.inner.snapshots.latest(),
            request,
        ))
    }

    /// Makes the file `request` as one undo step and loads a new ontology; with `set_current` it becomes
    /// the current ontology. [`ApiError::PreviewChanged`], and nothing happens, if it no longer means the preview with
    /// `key` ([`preview_new_file`](Core::preview_new_file)).
    pub fn new_file(
        &self,
        request: &crate::fileops::NewFileDto,
        key: &str,
    ) -> Result<crate::fileops::NewFileApplied, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let (step, rel) =
            crate::fileops::plan_new_file(&state, &self.inner.snapshots.latest(), request, key)?;
        let path = step.changes.first().map(|c| c.path.clone());
        let session = Arc::clone(&state.session);
        drop(state);
        let label = self.run_file_step(&session, step)?;
        let doc = self
            .project()?
            .documents
            .iter()
            .find_map(|info| (Some(&info.path) == path.as_ref()).then_some(info.id));
        if let (Some(doc), true) = (doc, request.set_current) {
            self.execute(TransactionDto {
                label: msg!("undo-set-current"),
                commands: vec![crate::dto::CommandDto::SetCurrentOntology {
                    doc: Some(doc.into()),
                }],
                expected: self.inner.snapshots.latest().revision().into(),
            })?;
        }
        Ok(crate::fileops::NewFileApplied {
            path: rel,
            doc: doc.map(Into::into),
            label,
        })
    }

    /// What deleting `paths` (relative to the project folder with `/`) would mean.
    pub fn preview_delete_files(
        &self,
        paths: &[String],
    ) -> Result<crate::fileops::DeleteFilesPreview, ApiError> {
        let state = self.project()?;
        Ok(crate::fileops::preview_delete_files(
            &state,
            &self.inner.snapshots.latest(),
            paths,
            self.trash().is_some(),
            self.undo_on()?,
        ))
    }

    /// How many steps on files the session keeps for undo and redo, for tests: as many as the stacks hold.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn kept_file_steps(&self) -> Result<usize, ApiError> {
        // After a round trip the writer has handed over what it dropped before.
        self.request(|reply| Request::UndoState { reply })?;
        let session = Arc::clone(&self.project()?.session);
        let steps = session
            .file_steps
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Ok(steps.len())
    }

    /// Deletes `paths` as one undo step: they go to the trash, their documents leave the
    /// project, unsaved changes of them are lost; undo takes them back and loads them again. Only as the preview
    /// with `key` said: if what deleting means changed since (a document got unsaved changes, a folder more files),
    /// nothing is deleted ([`ApiError::PreviewChanged`]).
    pub fn delete_files(&self, paths: &[String], key: &str) -> Result<Message, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let undoable = self.undo_on()?;
        let step = crate::fileops::plan_delete_files(
            &state,
            &self.inner.snapshots.latest(),
            paths,
            self.trash().is_some(),
            undoable,
            key,
        )?;
        let session = Arc::clone(&state.session);
        drop(state);
        self.run_promised_file_step(&session, step, Some(undoable))
    }

    /// Whether undo is on: what a step on files keeps to undo it with, and what a preview promises.
    fn undo_on(&self) -> Result<bool, ApiError> {
        Ok(self.request(|reply| Request::UndoState { reply })?.0.depth > 0)
    }

    /// Copies the ontology of the web document `doc` into the project's `imports` folder and maps its IRI to the copy
    /// in the project's catalog, so that it loads from the project and can be edited: the quick fix of the lock. One
    /// undoable step on files.
    pub fn make_local_copy(&self, doc: DocId) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        let document = snapshot
            .document(doc)
            .ok_or(ApiError::UnknownDocument(doc))?;
        let import = state
            .imports
            .web_leading_to(document.path())
            .ok_or_else(|| ApiError::Invalid(msg!("error-copy-only-web")))?;
        let catalog = crate::diagnostic::external::mapping_catalog(&state, Some(import))
            .ok_or_else(|| ApiError::Invalid(msg!("error-catalog-outside")))?;
        let resolver::Resolution::Web { file, source, .. } = &import.resolution else {
            return Err(ApiError::NotFound(document.path().to_owned()));
        };
        let operation = crate::diagnostic::external::Operation::LocalCopy {
            catalog,
            iri: import.iri.clone(),
            address: source.iri.clone(),
            cached: file.clone(),
        };
        let title = msg!(
            "undo-copy-to-project",
            name = text(crate::view::document_name(document))
        );
        let step = crate::diagnostic::external::plan(&state, &operation, None, title)?;
        let label = self.run_file_step(&state.session, step)?;
        self.diagnostics_reset();
        Ok(AppliedDto {
            revision: self.inner.snapshots.latest().revision().into(),
            label: Some(label),
            effect: true,
            changed_docs: Vec::new(),
            created: Vec::new(),
            renamed: Vec::new(),
        })
    }
}

/// The source of the tokens of steps on files, those on the undo stack and settings entries that followed moved
/// files alike: unique for the process, so that no token of an earlier project names a step of the next.
pub(super) static NEXT_FILE_STEP: AtomicU64 = AtomicU64::new(1);

/// What refreshing web imports fetched, for the reload that takes it over.
pub(super) struct Refreshed {
    /// The opening of the project they were fetched for.
    pub(super) session: Arc<Session>,
    /// The cache entry each address fetched led to.
    pub(super) fetched: BTreeMap<String, (resolver::CacheEntry, resolver::WebSource)>,
}

impl Refreshed {
    /// What was fetched, without what `state` has loaded from the same address since: an answer that waited for others
    /// does not bring back an older version. Only times of this run of the program are compared; one in the cache may
    /// be from before the clock was set.
    pub(super) fn newest(
        mut self,
        state: &ProjectState,
    ) -> BTreeMap<String, (resolver::CacheEntry, resolver::WebSource)> {
        for import in state.imports.iter() {
            if let resolver::Resolution::Web { fetch, source, .. } = &import.resolution
                && !matches!(source.how, resolver::Obtained::Cached { .. })
                && let Some((_, fetched)) = self.fetched.get(fetch)
                && fetched.checked < source.checked
            {
                self.fetched.remove(fetch);
            }
        }
        self.fetched
    }
}

/// The title of a task that fetches the web import at `address`.
pub(super) fn refresh_title(address: &str) -> tasks::Words {
    msg!("task-refresh", address = text(address.to_owned())).into()
}

/// The address a task titled `title` ([`refresh_title`]) fetches a web import at; `None` if it does something else.
/// From the title, which a task has from its first event on.
pub(crate) fn fetched_address(title: &crate::message::Message) -> Option<&str> {
    match title.args.get("address") {
        Some(crate::message::Arg::Text(address)) if title.id == "task-refresh" => Some(address),
        _ => None,
    }
}

/// Fetching a web import anew into the cache.
struct Refreshing {
    address: String,
    web: resolver::Web,
}

impl Task for Refreshing {
    type Output = (resolver::CacheEntry, resolver::WebSource);

    fn title(&self) -> tasks::Words {
        refresh_title(&self.address)
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Load
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.indeterminate();
        let cancelled = || ctx.is_cancelled();
        let fetched = self.web.refresh(&self.address, &cancelled);
        ctx.checkpoint()?;
        fetched.map_err(|attempt| {
            TaskError::Failed(match attempt {
                resolver::Attempt::Offline => msg!("error-offline-cached").into(),
                other => crate::view::attempt(&other).into(),
            })
        })
    }
}

/// From how many bytes on a Markdown text is read on a task: shorter ones take a few milliseconds.
const MARKDOWN_TASK: usize = 256 * 1024;

/// A short source can still build a large view, for example a table with many empty cells.
fn preview_size(parts: usize) -> Result<(), Message> {
    if parts > 4000 {
        return Err(msg!("error-markdown-too-large"));
    }
    Ok(())
}

/// Reading the long Markdown text of a file.
struct MarkdownReading {
    file: Utf8PathBuf,
    text: String,
}

impl Task for MarkdownReading {
    type Output = Vec<TextBlock>;

    fn title(&self) -> tasks::Words {
        let name = self.file.file_name().unwrap_or(self.file.as_str());
        msg!("task-read", file = text(name.to_owned())).into()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }

    fn cancellable(&self) -> bool {
        true
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.indeterminate();
        tasks::pause::point("markdown.reading");
        markdown::read(&self.text, &FileReading, |parts| {
            ctx.checkpoint()?;
            preview_size(parts).map_err(|message| TaskError::Failed(message.into()))
        })
    }
}

/// Copying files and folders into the project.
struct Copying {
    plan: AddPlan,
    hold: Arc<Hold>,
    turns: Arc<crate::save::Turns>,
}

impl Task for Copying {
    type Output = Vec<AddedFile>;

    fn title(&self) -> tasks::Words {
        // Folders are read on the task: until then their files are not counted.
        let what = if self.plan.has_folders() {
            "Items"
        } else {
            "Files"
        };
        msg!(
            "task-copy",
            count = number(self.plan.source_count()),
            what = case(what)
        )
        .into()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Save
    }

    fn cancellable(&self) -> bool {
        true
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        let mut plan = self.plan;
        // Before anything is written: cancelled now, the project stays as it was.
        plan.collect(&mut || ctx.checkpoint())?;
        let failed = |path: &Utf8Path, err: &std::io::Error| {
            TaskError::Failed(crate::refusal::io(path, err).into())
        };
        let mut added = plan.added;
        let skip = |added: &mut Vec<AddedFile>,
                    file: &crate::files::CopyFile,
                    reason: crate::files::SkipReason| {
            if file.whole {
                added[file.source].path = None;
            }
            added[file.source].skipped.push(crate::files::SkippedEntry {
                path: file.from.to_string(),
                reason,
                detail: Some(crate::message::foreign(file.to.to_string())),
            });
        };
        // A folder behind a link in the project is not made: what it holds would land where the link leads.
        for folder in &plan.folders {
            ctx.checkpoint()?;
            if !crate::files::behind_link(&plan.root, folder) {
                std::fs::create_dir_all(folder).map_err(|err| failed(folder, &err))?;
            }
        }
        let total = plan.bytes.max(1) as f32;
        let mut done = 0u64;
        for (i, file) in plan.files.iter().enumerate() {
            ctx.checkpoint()?;
            ctx.step(file.from.file_name().unwrap_or_default());
            let size = if crate::files::behind_link(&plan.root, &file.to) {
                skip(&mut added, file, crate::files::SkipReason::LinkedTarget);
                0
            } else if let Some(version) = &file.replace {
                // Through a temporary file and a rename, as saving does: the watcher sees one change. Only over
                // the version planned; one changed since stays.
                let bytes = std::fs::read(&file.from).map_err(|err| failed(&file.from, &err))?;
                let _turn = self.turns.take([file.to.as_path()]);
                let replaces = commands::save::Replaces::OneOf(vec![*version]);
                match commands::save::write_bytes(&file.to, &bytes, &replaces) {
                    Ok(_) => bytes.len() as u64,
                    Err(err) if err.disk().is_some() => {
                        skip(&mut added, file, crate::files::SkipReason::TargetChanged);
                        0
                    }
                    Err(err) => return Err(TaskError::Failed(crate::refusal::save(&err).into())),
                }
            } else {
                match crate::files::copy_new(&file.from, &file.to) {
                    Ok(size) => size,
                    // Someone made the file meanwhile: theirs stays.
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        skip(&mut added, file, crate::files::SkipReason::TargetExists);
                        0
                    }
                    Err(err) => return Err(failed(&file.to, &err)),
                }
            };
            done += size;
            ctx.progress(done as f32 / total);
            if i == 0 {
                self.hold.pass();
            }
        }
        Ok(added)
    }
}
