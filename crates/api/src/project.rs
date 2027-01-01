//! An open project: its documents in the writer, import closure, settings and diagnostics.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use camino::{Utf8Path, Utf8PathBuf};
use commands::{Snapshots, Writer};
use model::{Comp, DocId, Document, Snapshot};
use resolver::{OpenError, ProjectOptions, WebOptions};
use syntax::{PendingSource, SourceText};
use tasks::{Priority, TaskGroup, TaskHandle, TaskKind, TaskManager};

use serde::Serialize;
use specta::Type;

use crate::app_settings::LanguageChoice;
use crate::diagnostic::Diagnostic;
use crate::dto::DocIdDto;
use crate::error::ApiError;
use crate::mapping::{Deliver, MapSource, Mapping};
use crate::message::msg;
use crate::task_docs::TaskDocs;
use crate::view::{Languages, Names, Rendering};

/// How to open a project.
#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    /// No network access whatever `cache.offline` says; web imports come from the cache only.
    pub offline: bool,
    /// The cache folder in place of `cache.folder`.
    pub cache: Option<Utf8PathBuf>,
    /// The timeout of one web request in place of `cache.timeout`.
    pub timeout: Option<Duration>,
    /// The ontology that was current when the project was last open.
    pub current: Option<crate::CurrentOntology>,
    /// Whether a project open in the core is closed first; without it, opening
    /// fails with [`ApiError::AlreadyOpen`].
    pub replace: bool,
    /// With `replace`: close even if documents have unsaved changes.
    pub discard_unsaved: bool,
    /// The languages of the system, as the UI reports them (`navigator.languages`, e.g. `de-DE`): the content
    /// languages when the project's settings give none.
    pub system_languages: Vec<String>,
    /// Whether the project's files are watched and reloaded when they change. The app turns
    /// it on; the CLI and tests mostly leave it off.
    pub watch: bool,
    /// Whether opening uses the web imports in the cache without waiting for their servers where the settings ask
    /// these every time (`cache.max_age_days` is 0): they are asked in the background once the project is open. The app
    /// turns it on; `noesis` asks before it checks.
    pub ask_later: bool,
}

/// How to close a project.
#[derive(Clone, Debug, Default)]
pub struct CloseOptions {
    /// Close even if documents have unsaved changes; else closing fails with [`ApiError::UnsavedChanges`].
    pub discard_unsaved: bool,
}

/// Where a document comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum Origin {
    /// A file of the project.
    Project,
    /// A file outside the project folder, reached through a catalog.
    External,
    /// The web, through the cache.
    Web {
        /// The IRI after redirects.
        iri: String,
        /// When it was fetched; in milliseconds since the Unix epoch for the UI.
        #[serde(serialize_with = "crate::dto::millis")]
        #[specta(type = u64)]
        fetched: SystemTime,
    },
}

/// A loaded document as the project keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentRecord {
    /// Its id.
    pub id: DocId,
    /// The absolute path (for a web import the file in the cache).
    pub path: Utf8PathBuf,
    /// Where it comes from.
    pub origin: Origin,
}

impl DocumentRecord {
    /// The record of the document `id` at `path`.
    pub(crate) fn new(id: DocId, path: Utf8PathBuf, origin: Origin) -> DocumentRecord {
        DocumentRecord { id, path, origin }
    }
}

/// A loaded document as the UI gets it, from the project and the document as they are at the answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DocumentInfo {
    /// Its id.
    #[serde(serialize_with = "crate::dto::doc_id")]
    #[specta(type = DocIdDto)]
    pub id: DocId,
    /// Its file (for a web import the file in the cache).
    pub path: crate::paths::ShownPath,
    /// The name under which saved state records its file: its [`FileKey`](settings::FileKey) in the project folder.
    /// The UI compares files by it, never by `path`.
    pub key: String,
    /// Where it comes from.
    pub origin: Origin,
    /// Its short name as views name it (`vann:preferredNamespacePrefix`, else the end of its ontology IRI, else the
    /// file name); empty for a document the snapshot does not have.
    pub name: String,
    /// The name of the format its file was read in (`Turtle`, `OWL/XML`); empty for a document the snapshot does not
    /// have. A file read again in another format is another document.
    pub format: String,
    /// Whether saving keeps the layout and the comments of its file; `false` for a format written anew.
    pub keeps_text: bool,
}

/// An open project.
pub struct Project {
    pub(crate) state: ProjectState,
    pub(crate) writer: Writer,
    // Owns the threads the project was loaded with.
    _tasks: TaskManager,
}

/// What loading found besides the documents: shared by [`Project`] (CLI) and [`Core`](crate::Core) (app).
#[derive(Clone, Debug, Default)]
pub(crate) struct ProjectState {
    pub(crate) web: Arc<crate::diagnostic::web::Probes>,
    pub(crate) root: Utf8PathBuf,
    pub(crate) documents: Vec<DocumentRecord>,
    pub(crate) problems: Vec<resolver::Problem>,
    /// The texts of the catalogs, for the columns of their problems.
    pub(crate) catalogs: HashMap<Utf8PathBuf, String>,
    /// Every import of every loaded document and how it resolved.
    pub(crate) imports: crate::imports::Resolutions,
    /// How the project was opened; reloading resolves with the same options.
    pub(crate) options: OpenOptions,
    /// The file a project opened as a single file was opened from: new files in its folder do not join it, the file
    /// comes back if it was gone; `None` for a project folder.
    pub(crate) single_file: Option<Utf8PathBuf>,
    /// The name without one in the settings: the folder's, or the file's for a single file.
    pub(crate) default_name: String,
    /// How entities are named: the rendering of the settings with the content languages of the project, the language
    /// of the interface and the system's.
    pub(crate) names: Arc<Names>,
    /// The content languages, first in the value type popover. Read when opening.
    pub(crate) languages: Arc<[String]>,
    /// The content languages the project's settings give, without the system's: the language of the label of a new
    /// entity. Read when opening.
    pub(crate) project_languages: Arc<[String]>,
    /// Set when the project is closed; shared by the states of one opening (reloads). Its tasks stop at their next
    /// check, so they hold nothing the next project waits for.
    pub(crate) closed: Arc<std::sync::atomic::AtomicBool>,
    /// The language findings; shared by the states of one opening, like `web`.
    pub(crate) language_findings: Arc<crate::diagnostic::language::LanguageFindings>,
    /// What else ends with this opening; shared by its states.
    pub(crate) session: Arc<crate::core::Session>,
    /// The paths shown so far by this state; a reload starts anew, so no answer outlives the files it was given for.
    pub(crate) shown: Arc<crate::paths::ShownPaths>,
}

impl ProjectState {
    /// Whether loading this state and `other`, two of one opening, found the same: views and diagnostics made from the
    /// one hold for the other, as far as the documents do not differ.
    pub(crate) fn finds_the_same(&self, other: &ProjectState) -> bool {
        let ProjectState {
            documents,
            problems,
            catalogs,
            imports,
            names,
            languages,
            project_languages,
            // The same for every state of an opening.
            root: _,
            options: _,
            single_file: _,
            default_name: _,
            web: _,
            closed: _,
            language_findings: _,
            session: _,
            // Fills with the questions of the UI.
            shown: _,
        } = self;
        *documents == other.documents
            && *problems == other.problems
            && *catalogs == other.catalogs
            && imports.iter().eq(other.imports.iter())
            && *names == other.names
            && *languages == other.languages
            && *project_languages == other.project_languages
    }
}

/// The settings of the project opened from `target` over the user's settings `user`: a folder's own, none for a
/// single file.
pub(crate) fn settings_of(
    user: Option<Arc<settings::LayerFile>>,
    target: &Utf8Path,
) -> settings::Settings {
    let target = resolver::absolute(target).unwrap_or_else(|_| target.to_owned());
    read_settings(user, target.is_dir().then_some(target.as_path()))
}

/// The settings of the project in the folder `root` (`None` for a single file, which has none) over the user's
/// settings `user`.
pub(crate) fn read_settings(
    user: Option<Arc<settings::LayerFile>>,
    root: Option<&Utf8Path>,
) -> settings::Settings {
    settings::Settings::new(
        user,
        root.map(|root| settings::ProjectLayers::read(root, crate::settings_checks::CHECKS)),
    )
}

/// `editable` of the document at `path` with [`ReadOnlyReason::LockedBySetting`](model::ReadOnlyReason) as the
/// option `project.locked` in `settings` says: only files in the project folder can be locked.
pub(crate) fn locked(
    settings: &settings::Settings,
    path: &Utf8Path,
    mut editable: model::Editable,
) -> model::Editable {
    let is_locked = settings.project().is_some_and(|project| {
        let key = settings::FileKey::of(project.root(), path);
        key.is_inside() && settings.is_locked(key.as_str())
    });
    if is_locked {
        editable.insert(model::ReadOnlyReason::LockedBySetting);
    } else {
        editable.remove(model::ReadOnlyReason::LockedBySetting);
    }
    editable
}

/// The content languages `settings` and the languages of the system `system` give.
fn languages_of(settings: &settings::Settings, system: &[String]) -> Languages {
    Languages::new(
        Some(settings.get(&settings::options::PROJECT_LANGUAGES)),
        system,
    )
}

/// How entities are named and the content languages, as `settings` and the languages of the system `system` make
/// them: what is derived again whenever the project is loaded or the interface speaks another language.
pub(crate) fn naming(
    settings: &settings::Settings,
    system: &[String],
) -> (Arc<Names>, Arc<[String]>, Arc<[String]>) {
    let choice = LanguageChoice::of(settings.get(&settings::options::APPEARANCE_LANGUAGE));
    let languages = languages_of(settings, system).with_interface(choice.shown(system));
    let rendering = Rendering::from_settings(settings);
    (
        Arc::new(Names::new(&rendering, &languages)),
        languages.content().into(),
        languages.project().into(),
    )
}

/// How entities of `state` are named whatever the interface speaks: for texts that go into an ontology.
pub(crate) fn names_for_content(state: &ProjectState) -> Names {
    let settings = state.settings();
    let languages = languages_of(&settings, &state.options.system_languages);
    Names::new(&Rendering::from_settings(&settings), &languages)
}

/// Loads the project in `target` with its import closure through the file tasks in `group`.
/// Call it outside the I/O pool: it waits for the file tasks there. A cancelled group gives
/// [`ApiError::Cancelled`].
pub(crate) fn load(
    target: &Utf8Path,
    options: &OpenOptions,
    settings: &settings::Settings,
    group: &TaskGroup,
) -> Result<resolver::Project, ApiError> {
    let mut resolving = resolver_options(options, settings);
    // Offline nobody asks later: a copy past its validity is one then.
    if options.ask_later && resolving.web.max_age.is_zero() && !resolving.web.offline {
        resolving.web.max_age = Duration::MAX;
    }
    let mut project = resolver::open(target, &resolving, group).map_err(open_error)?;
    for document in &mut project.documents {
        document.editable = locked(settings, &document.path, document.editable);
    }
    Ok(project)
}

/// The files `settings` leave out of the project.
pub(crate) fn excluded(settings: &settings::Settings) -> BTreeSet<Utf8PathBuf> {
    let Some(project) = settings.project() else {
        return BTreeSet::new();
    };
    let files = settings.excluded_files().into_iter();
    files.map(|file| file.path(project.root())).collect()
}

/// The options of the resolver for opening and reloading with `options`; the excluded files from `settings`.
pub(crate) fn resolver_options(
    options: &OpenOptions,
    settings: &settings::Settings,
) -> ProjectOptions {
    let WebAccess { web, cache } = web_options(options, settings);
    ProjectOptions {
        excluded: excluded(settings),
        web,
        cache,
    }
}

/// How web imports are fetched, and where they are cached.
pub(crate) struct WebAccess {
    pub(crate) web: WebOptions,
    /// `None` only if the user has no cache folder.
    pub(crate) cache: Option<Utf8PathBuf>,
}

/// The web access of opening with `options` under `settings`: what `options` sets overrides the settings; without a
/// folder in either, the user's cache folder. The folder is absolute, so that opening, probes and refreshes use the
/// same one whatever the current folder is later.
pub(crate) fn web_options(options: &OpenOptions, settings: &settings::Settings) -> WebAccess {
    use settings::options::{CACHE_FOLDER, CACHE_MAX_AGE_DAYS, CACHE_OFFLINE, CACHE_TIMEOUT};
    const DAY: u64 = 24 * 60 * 60;
    WebAccess {
        web: WebOptions {
            offline: options.offline || settings.get(&CACHE_OFFLINE),
            timeout: options
                .timeout
                .unwrap_or_else(|| settings.get(&CACHE_TIMEOUT)),
            max_age: Duration::from_secs(u64::from(settings.get(&CACHE_MAX_AGE_DAYS)) * DAY),
        },
        cache: options
            .cache
            .clone()
            .or_else(|| {
                settings
                    .get(&CACHE_FOLDER)
                    .as_deref()
                    .and_then(crate::settings_checks::cache_folder)
            })
            .or_else(resolver::Cache::default_dir)
            .map(|folder| resolver::absolute(&folder).unwrap_or(folder)),
    }
}

/// Ends `group` as `result` says: done, failed with the error, or, when the work stopped because it was cancelled or
/// its project closed, as a group left unfinished (cancelled if it was cancelled).
pub(crate) fn end_group<T>(group: TaskGroup, result: &Result<T, ApiError>) {
    match result {
        Ok(_) => group.finish(),
        Err(ApiError::Cancelled | ApiError::NoProject) => drop(group),
        Err(err) => group.fail(err.message()),
    }
}

/// The API error of `err`.
pub(crate) fn open_error(err: OpenError) -> ApiError {
    match err {
        OpenError::Cancelled => ApiError::Cancelled,
        err => ApiError::Open(err),
    }
}

/// A document whose source text is still to be mapped, on the version the writer step that made it pending left.
pub(crate) struct Pending {
    pub(crate) doc: DocId,
    /// The file name, for the title of the task.
    pub(crate) name: String,
    pub(crate) source: PendingSource,
    /// The components as loaded, which the store of the document holds.
    pub(crate) components: Vec<Arc<Comp>>,
    /// Whether the document can be edited.
    pub(crate) editable: bool,
    /// The document as that writer step left it: the text is mapped on it, and the writer takes the text only
    /// while the document is still in this version.
    pub(crate) version: Arc<Document>,
    /// The revision of that writer step: of two mappings of the document, the later step's owns the text.
    pub(crate) generation: u64,
}

impl Pending {
    /// The source text `source` of `doc` to map, as the writer step that ended in `snapshot` made it pending; `None`
    /// if the document is not in it.
    pub(crate) fn of(
        snapshot: &Snapshot,
        doc: DocId,
        name: String,
        source: PendingSource,
        components: Vec<Arc<Comp>>,
        editable: bool,
    ) -> Option<Pending> {
        Some(Pending {
            version: snapshot.document(doc)?.clone(),
            generation: snapshot.revision().raw(),
            doc,
            name,
            source,
            components,
            editable,
        })
    }
}

/// Adds the loaded documents to `writer`, those with a source text as pending; returns them in
/// the same order with their ids, and the source texts to map.
pub(crate) fn add_documents(
    writer: &mut Writer,
    documents: Vec<resolver::LoadedDocument>,
) -> (Vec<DocumentRecord>, Vec<Pending>) {
    let mut out = Vec::with_capacity(documents.len());
    let mut sources = Vec::new();
    for doc in documents {
        let path = doc.path.clone();
        let id = match doc.source {
            Some(source) => {
                let components = doc.parsed.components.clone();
                let editable = doc.editable.is_editable();
                let id =
                    writer.add_document_pending(path.clone(), doc.editable, doc.parsed, &source);
                let name = path.file_name().unwrap_or(path.as_str()).to_owned();
                sources.push((id, name, source, components, editable));
                id
            }
            None => writer.add_document(path.clone(), doc.editable, doc.parsed),
        };
        let origin = match doc.origin {
            resolver::Origin::Project => Origin::Project,
            resolver::Origin::External => Origin::External,
            resolver::Origin::Web(source) => Origin::Web {
                iri: source.iri,
                fetched: source.fetched,
            },
        };
        out.push(DocumentRecord::new(id, path, origin));
    }
    let snapshot = writer.snapshot();
    let pending = sources
        .into_iter()
        .filter_map(|(doc, name, source, components, editable)| {
            Pending::of(&snapshot, doc, name, source, components, editable)
        })
        .collect();
    (out, pending)
}

/// Maps the source texts of `pending` on their versions, as children of the group „Map Source Texts“: not
/// cancellable, medium priority, each weighted by its text. A text whose document a later writer step made pending
/// again, or that was forgotten, is left out; one removed but not forgotten yet runs, and the writer refuses it, as
/// its version is gone. With `read_only_on_demand`, the mapping of a
/// read-only document is put off until it is raised ([`Mapping::defer`]). `deliver` gives what hands a text to the
/// writer. The group and each task name their documents in `docs`.
pub(crate) fn map_sources(
    tasks: &TaskManager,
    docs: &TaskDocs,
    mapping: &Arc<Mapping>,
    pending: Vec<Pending>,
    read_only_on_demand: bool,
    deliver: impl Fn() -> Deliver,
) -> Vec<TaskHandle<()>> {
    let mut now = Vec::with_capacity(pending.len());
    for p in pending {
        let (doc, generation) = (p.doc, p.generation);
        if !mapping.register(
            doc,
            generation,
            (p.source.text().clone(), p.source.language()),
        ) {
            continue;
        }
        let task = MapSource {
            title: msg!("task-map-source", file = text(p.name)),
            doc,
            source: p.source,
            components: p.components,
            version: p.version,
            mapping: Arc::downgrade(mapping),
            generation,
            deliver: deliver(),
        };
        if read_only_on_demand && !p.editable {
            mapping.defer(task);
        } else {
            now.push(task);
        }
    }
    if now.is_empty() {
        return Vec::new();
    }
    let group = tasks.group(msg!("task-map-sources"), TaskKind::Load, false);
    docs.set(group.id(), now.iter().map(|t| t.doc).collect());
    group.set_priority(Priority::Medium);
    let mut handles = Vec::with_capacity(now.len());
    for task in now {
        let (doc, generation) = (task.doc, task.generation);
        let weight = u64::try_from(task.source.text().len())
            .unwrap_or(u64::MAX)
            .max(1);
        let handle = group.submit_with(
            task,
            weight,
            // Before the task can run: its end, which forgets its documents, cannot come first.
            |id| docs.set(id, vec![doc]),
        );
        tasks::pause::point("map_sources.submitted");
        mapping.set_task(doc, generation, handle.clone());
        handles.push(handle);
    }
    group.finish();
    handles
}

impl ProjectState {
    /// The settings in effect now.
    pub(crate) fn settings(&self) -> Arc<settings::Settings> {
        self.session.settings()
    }

    /// The order in which the views show rows, as the settings say now.
    pub(crate) fn order(&self) -> crate::view::Order {
        crate::view::Order::from_settings(&self.settings())
    }

    /// How new entities are named (IRI and label), as the settings say now.
    pub(crate) fn new_entities(&self) -> crate::refactor::NewEntityRules {
        crate::refactor::NewEntityRules::from_settings(&self.settings())
    }

    /// Whether the project was closed (its tasks stop).
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The state of `loaded` without its documents, which go to the writer; opened from `target` with `options`
    /// and `settings` ([`settings_of`]).
    pub(crate) fn new(
        loaded: &mut resolver::Project,
        target: &Utf8Path,
        options: &OpenOptions,
        settings: settings::Settings,
    ) -> ProjectState {
        let target = resolver::absolute(target).unwrap_or_else(|_| target.to_owned());
        let single_file = target.is_file().then(|| target.clone());
        let (names, languages, project_languages) = naming(&settings, &options.system_languages);
        let session = crate::core::Session::with_settings(settings);
        session.read_suppressions(single_file.is_none().then_some(loaded.root.as_path()));
        ProjectState {
            web: Arc::default(),
            closed: Arc::default(),
            language_findings: Arc::default(),
            session: Arc::new(session),
            shown: Arc::default(),
            options: options.clone(),
            single_file,
            names,
            languages,
            project_languages,
            default_name: crate::names::default_project_name(&target),
            root: loaded.root.clone(),
            documents: Vec::new(),
            problems: std::mem::take(&mut loaded.problems),
            catalogs: std::mem::take(&mut loaded.catalogs)
                .into_iter()
                .map(|c| (c.path, c.text))
                .collect(),
            imports: crate::imports::Resolutions::new(std::mem::take(&mut loaded.imports)),
        }
    }
}

impl Project {
    /// Opens the project in folder `target`, or the file `target` as a project of its own, with its import
    /// closure. Problems while loading do not fail; [`Project::check`] reports them.
    pub fn open(target: &Utf8Path, options: &OpenOptions) -> Result<Project, ApiError> {
        Project::open_with(target, options, &crate::UserSettings::none())
    }

    /// As [`Project::open`], with the user's settings `user` under the project's; they are read once.
    pub fn open_with(
        target: &Utf8Path,
        options: &OpenOptions,
        user: &crate::UserSettings,
    ) -> Result<Project, ApiError> {
        let tasks = TaskManager::new().map_err(ApiError::Tasks)?;
        let group = tasks.group(crate::names::open_task_title(target), TaskKind::Load, true);
        let settings = settings_of(user.layer(), target);
        let loaded = load(target, options, &settings, &group);
        end_group(group, &loaded);
        let mut loaded = loaded?;
        let mut state = ProjectState::new(&mut loaded, target, options, settings);
        let mut writer = Writer::new();
        let (documents, pending) = add_documents(&mut writer, loaded.documents);
        state.documents = documents;
        // The CLI waits for every source text.
        type Mapped = Vec<(DocId, Arc<Document>, SourceText)>;
        let mapped: Arc<Mutex<Mapped>> = Arc::default();
        let mapping = Arc::new(Mapping::default());
        let handles = map_sources(
            &tasks,
            &TaskDocs::default(),
            &mapping,
            pending,
            false,
            || {
                let mapped = Arc::clone(&mapped);
                Box::new(move |doc, _generation, version, text| {
                    mapped
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push((doc, version, text));
                    true
                })
            },
        );
        for handle in handles {
            handle.wait();
        }
        let mapped = std::mem::take(&mut *mapped.lock().unwrap_or_else(PoisonError::into_inner));
        for (doc, version, text) in mapped {
            writer.attach_source(doc, &version, text);
        }
        Ok(Project {
            state,
            writer,
            _tasks: tasks,
        })
    }

    /// The project folder.
    pub fn root(&self) -> &Utf8Path {
        &self.state.root
    }

    /// The loaded documents: the project's files first, then the rest of the closure.
    pub fn documents(&self) -> &[DocumentRecord] {
        &self.state.documents
    }

    /// The document loaded from `path` (absolute or relative to the current folder).
    pub fn document(&self, path: &Utf8Path) -> Option<&DocumentRecord> {
        self.state.document(path)
    }

    /// Snapshots of the project for readers.
    pub fn snapshots(&self) -> Snapshots {
        self.writer.snapshots()
    }

    /// Resolver, syntax, analysis and language diagnostics, with project settings and suppressions applied;
    /// sorted by file, line and column. Shared by the CLI and the UI.
    pub fn check(&self) -> Vec<Diagnostic> {
        let (snapshot, sources) = self.writer.snapshots().latest_with_sources();
        self._tasks
            .submit(crate::diagnostic::web::Checking {
                state: Arc::new(self.state.clone()),
                snapshot,
                sources,
                probes: true,
                residual: true,
            })
            .wait();
        // The language findings, on the same task as in the app, with languages of its own.
        let state = Arc::new(self.state.clone());
        let snapshots = self.writer.snapshots();
        let closure = {
            let (state, snapshots) = (Arc::clone(&state), snapshots.clone());
            move |doc: model::DocId| {
                let snapshot = snapshots.latest();
                snapshot.document(doc)?;
                let sources = syntax::Sources::new();
                Some(crate::view::Imports::new(&state, &snapshot, &sources).closure_documents(doc))
            }
        };
        let closure = Arc::new(closure);
        self._tasks
            .submit(crate::diagnostic::language::Checking {
                state: Arc::clone(&state),
                snapshot: {
                    let snapshots = snapshots.clone();
                    Box::new(move || snapshots.latest())
                },
                closure: {
                    let closure = Arc::clone(&closure);
                    Box::new(move |doc| closure(doc))
                },
                language: Box::new(move |doc, scope, f| {
                    use crate::language::Computed;
                    let Some(docs) = closure(doc) else {
                        return Computed::Gone;
                    };
                    let computed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let mut language = model::language::Language::build(scope, docs);
                        f(&mut language)
                    }));
                    match computed {
                        Ok(violations) => Computed::Done(violations),
                        Err(_) => {
                            // The panic itself is in the log.
                            logging::debug!("the language panicked", doc = doc);
                            Computed::Failed
                        }
                    }
                }),
                announce: Box::new(|| {}),
            })
            .wait();
        self.state.check(&snapshots)
    }
}

impl ProjectState {
    /// `path` as the UI shows it in this project.
    pub(crate) fn shown(&self, path: &Utf8Path) -> crate::paths::ShownPath {
        self.shown.get(&self.root, path)
    }

    /// The folder whose `.noesis/` holds the project's settings: the project folder. `None` for a project opened as a
    /// single file: the folder around it belongs to no project, so no settings are read from or written to it.
    pub(crate) fn settings_root(&self) -> Option<&Utf8Path> {
        self.single_file.is_none().then_some(self.root.as_path())
    }

    /// The settings file `name` (`settings::PROJECT_SETTINGS`, `settings::SUPPRESSIONS`) of the project, if it has
    /// settings.
    pub(crate) fn settings_file(&self, name: &str) -> Option<Utf8PathBuf> {
        self.settings_root().map(|root| root.join(name))
    }

    /// [`settings_root`](Self::settings_root) for a change; a single file has none ([`ApiError::NoProjectSettings`]).
    pub(crate) fn settings_to_change(&self) -> Result<&Utf8Path, ApiError> {
        self.settings_root().ok_or(ApiError::NoProjectSettings)
    }

    /// The document loaded from `path` (absolute or relative to the current folder).
    pub(crate) fn document(&self, path: &Utf8Path) -> Option<&DocumentRecord> {
        let path = resolver::absolute(path).ok()?;
        self.documents.iter().find(|d| d.path == path)
    }

    /// See [`Project::check`].
    pub(crate) fn check(&self, snapshots: &Snapshots) -> Vec<Diagnostic> {
        let (snapshot, sources) = snapshots.latest_with_sources();
        let analysis = analysis::Analysis::new(
            crate::diagnostic::context::context(self, &snapshot),
            &snapshot,
        );
        let mut out = self.check_with(&snapshot, &sources, &analysis);
        crate::diagnostic::fixes::Fixer::new(
            self,
            &snapshot,
            &sources,
            crate::diagnostic::fixes::Imports::Known(analysis.context()),
        )
        .fill(&mut out);
        out
    }

    /// The settings of the diagnostics.
    pub(crate) fn diagnostic_settings(&self) -> settings::DiagnosticSettings {
        self.settings().diagnostics()
    }
}

#[cfg(test)]
mod tests {
    use tasks::TaskEnd;

    use super::*;

    /// The settings with the user file `text`; the folder lives as long as the settings are read.
    fn user_settings(text: &str) -> (tempfile::TempDir, settings::Settings) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let file = Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        std::fs::write(&file, text).unwrap_or_else(|e| panic!("{e}"));
        let settings = settings::Settings::read(Some(&file), None, crate::settings_checks::CHECKS);
        (dir, settings)
    }

    #[test]
    fn max_age_and_timeout_follow_the_settings() {
        let (_dir, defaults) = user_settings("");
        let web = web_options(&OpenOptions::default(), &defaults).web;
        assert_eq!(web.max_age, resolver::DEFAULT_MAX_AGE);
        assert_eq!(web.timeout, resolver::DEFAULT_TIMEOUT);
        assert!(!web.offline);
        let (_dir, set) =
            user_settings("[cache]\nmax_age_days = 2\ntimeout = 2500\noffline = true\n");
        let web = web_options(&OpenOptions::default(), &set).web;
        assert_eq!(web.max_age, Duration::from_secs(2 * 24 * 60 * 60));
        assert_eq!(web.timeout, Duration::from_millis(2500));
        assert!(web.offline);
    }

    /// How a group ended by [`end_group`] with `result` finishes, after a cancel if `cancelled`.
    fn group_end(result: &Result<(), ApiError>, cancelled: bool) -> TaskEnd {
        let manager = tasks::TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
        let events = manager.subscribe();
        let group = manager.group("Reload p", TaskKind::Load, true);
        let id = group.id();
        if cancelled {
            assert!(group.cancel());
        }
        end_group(group, result);
        loop {
            match events.recv_timeout(Duration::from_secs(10)) {
                Ok(tasks::TaskEvent::Finished { id: ended, end }) if ended == id => return end,
                Ok(_) => {}
                Err(err) => panic!("no end of the group: {err}"),
            }
        }
    }

    #[test]
    fn a_group_ends_as_the_result_of_its_work_says() {
        let failure = || Err(ApiError::Open(resolver::OpenError::NoCacheFolder));
        let message = failure().map_err(|e: ApiError| e.to_string()).unwrap_err();
        for cancelled in [false, true] {
            // A result cancelled late is no result.
            let done = if cancelled {
                TaskEnd::Cancelled
            } else {
                TaskEnd::Done
            };
            assert_eq!(group_end(&Ok(()), cancelled), done);
            // Stopped work has no result: cancelled when it was cancelled, otherwise it did not succeed.
            for stopped in [ApiError::Cancelled, ApiError::NoProject] {
                let end = group_end(&Err(stopped), cancelled);
                if cancelled {
                    assert_eq!(end, TaskEnd::Cancelled);
                } else {
                    assert!(matches!(end, TaskEnd::Failed(_)), "{end:?}");
                }
            }
            // A failure stays one, also after a cancel, with its text.
            assert_eq!(
                group_end(&failure(), cancelled),
                TaskEnd::Failed(message.clone().into())
            );
        }
    }

    #[test]
    fn cache_folder_follows_the_setting() {
        let (dir, _) = user_settings("");
        let folder = Utf8PathBuf::from_path_buf(dir.path().join("web cache"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let (_dir, set) = user_settings(&format!("[cache]\nfolder = '{folder}'\n"));
        assert_eq!(
            web_options(&OpenOptions::default(), &set).cache,
            Some(folder)
        );
        // A relative folder would depend on where Noesis was started: the user's counts, and the file says why.
        let (_dir, relative) = user_settings("[cache]\nfolder = \"cache\"\n");
        assert_eq!(
            web_options(&OpenOptions::default(), &relative).cache,
            resolver::Cache::default_dir()
        );
        assert_eq!(relative.problems().count(), 1);
    }

    #[test]
    fn command_line_overrides_offline_cache_and_timeout() {
        let (_dir, set) =
            user_settings("[cache]\noffline = false\ntimeout = 2500\nfolder = '/settings'\n");
        let options = OpenOptions {
            offline: true,
            cache: Some(Utf8PathBuf::from("/flag")),
            timeout: Some(Duration::from_secs(3)),
            ..OpenOptions::default()
        };
        let web = web_options(&options, &set);
        assert!(web.web.offline);
        assert_eq!(web.web.timeout, Duration::from_secs(3));
        assert_eq!(web.cache, resolver::absolute(Utf8Path::new("/flag")).ok());
    }

    #[test]
    fn a_relative_cache_flag_names_one_folder_for_good() {
        let options = OpenOptions {
            cache: Some(Utf8PathBuf::from("web-cache")),
            ..OpenOptions::default()
        };
        let (_dir, defaults) = user_settings("");
        let cache = web_options(&options, &defaults).cache;
        let cwd = std::env::current_dir().unwrap_or_else(|e| panic!("{e}"));
        let expected = Utf8PathBuf::from_path_buf(cwd.join("web-cache"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        assert_eq!(cache, Some(expected));
    }
}
