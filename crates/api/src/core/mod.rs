//! A shared handle to the task manager and writer thread. Transactions, undo and redo go to the writer over a
//! channel; readers take the latest snapshot. Subscribers get [`Event`]s. The app wraps it in
//! Tauri commands; the CLI keeps the
//! synchronous [`Project`](crate::Project).
//!
//! Opening returns once the project is usable; the source texts are mapped afterwards as tasks.
//! Commands wait for the documents they change, and views that read a pending document are partial.
//!
//! Closing removes a project's documents in a new revision; revisions keep rising
//! and document ids are never issued again, so answers about a closed project are older than any about the next one.
//! Closing returns at once; tasks of the old project that do not stop at once end in the background, and
//! their results are dropped.
//!
//! The watcher hands bundles of changed paths to
//! [`Core::reload`], which reads them on tasks and has the writer apply them as one external change.
//!
//! [`Core::save`] prepares and writes each document on a task and has the
//! writer record the new file state; [`Core::merge_external`] merges files changed on disk into documents with
//! unsaved changes. The core saves by itself as [`AutoSave`] says.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use camino::{Utf8Path, Utf8PathBuf};
use commands::merge::{External, MergeRejection, Merged, ReadText};
use commands::save::{FileVersion, SaveError, SaveJob, SaveOptions, SaveRecord};
use commands::{
    Applied, ChangeSet, Coalesce, Command, ExternalApplied, ExternalChange, ExternalRejection,
    PlannedInput, Rejection, Snapshots, Transaction, UndoState, Writer,
};
use model::{AxiomId, ContentHash, DocId, Document, FileState, ParsedOntology, Revision};
use serde::Serialize;
use specta::Type;
use syntax::{SourceText, Sources};
use tasks::{Task, TaskCtx, TaskError, TaskId, TaskKind, TaskManager};

use crate::keys::{self, KeyCache};
use crate::mapping::{Deliver, MapSource, Mapping};
#[cfg(any(test, feature = "test-hooks"))]
use crate::mapping::{MappingFailure, MappingHold};
use crate::message::{Message, msg};
use crate::task_docs::TaskDocs;

use crate::diagnostic::Diagnostic;
use crate::diagnostic::view::{
    DiagnosticIndex, ProblemFilter, ProblemGroupKey, ProblemGroups, ProblemMark, ProblemOrder,
    ProblemPage, ProblemPlace, ProblemSource, ProblemSummary, SourcePlace, StripeMark,
    ViewProblems,
};
use crate::dto::{
    AppliedDto, AxiomIdDto, DocIdDto, RevisionDto, TaskStatusDto, TransactionDto, UndoStateDto,
};
use crate::edit::{
    FieldEditDto, TextItemDto, ValueTypes, plan_copy, plan_edit, plan_move, plan_value_types,
    value_types,
};
use crate::error::ApiError;
use crate::event::{
    DiagnosticsChanged, EntityIndexReady, Event, ExternallyChanged, FilesChanged, LanguageChanged,
    ModelChanged, NamesChanged, ProvisionalColors,
};
use crate::files::{
    self, AddPlan, AddSource, AddedFile, FileList, FileMatches, FileText, InspectedPaths,
};
use crate::project::{
    self, CloseOptions, DocumentInfo, DocumentRecord, OpenOptions, Pending, ProjectState,
};
use crate::reload::{self, ReloadOptions, ReloadReport, Work};
use crate::save::{
    AutoSave, BothValues, Choices, DiskChange, Hold, MergeLoss, MergeReport, MergedDocument,
    OwnWrites, SaveErrorCode, SaveErrorDto, SaveReport, SaveRequest,
};
use crate::source::{
    DraftDto, EditorId, EntitySourceView, InputDto, InputRef, InputResult, LineOrigin,
    OpenedSource, SourceDecorations, SourceView, decorations, input_blocked, view_source,
    whole_text,
};
use crate::view::{
    DerivedCache, DocRef, DocumentView, EntityIndex, EntityKindDto, EntityKinds, EntityMatches,
    EntityNames, EntityPage, EntityPatch, EntityPath, EntityScope, EntityView, Focus, Follow,
    ImportPathsView, Imports, LinkTarget, NameDto, NamespaceView, Naming, OntologyPatch,
    OntologyView, PlaceCache, ReferenceView, RowsView, ScopeMode, ViewRef, entity_patch,
    entity_rows, entity_scope_of, general_class_axiom_rows, link_target, ontology_patch,
    view_document, view_entity, view_entity_paged, view_entity_rows, view_import_paths,
    view_namespace, view_ontology, view_reference,
};

mod asking;
pub use asking::AskedServers;
mod diagnostics;
mod disk_versions;
mod entities;
mod language;
mod lifecycle;
mod project_files;
pub(crate) use project_files::fetched_address;
mod quick_fix;
mod reloading;
mod saving;
mod settings_flow;
mod source_editors;
mod steps;
mod task_list;
mod views;
mod writer;

use diagnostics::{IndexKey, Shown};
use disk_versions::{Known, Seen};
use entities::EntityIndexCache;
use lifecycle::{open_session, outside};
use project_files::{Refreshed, refresh_title};
use saving::run_auto_save;
use steps::Waiting;
use writer::{deliver_to_writer, run_writer};

/// The opened project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProjectInfo {
    /// The revision after loading, or the latest one for [`Core::project_info`].
    pub revision: RevisionDto,
    /// The project folder.
    pub root: Utf8PathBuf,
    /// The loaded documents: the project's files first, then the rest of the closure.
    pub documents: Vec<DocumentInfo>,
    /// The current ontology.
    pub current: Option<DocIdDto>,
    /// The display name: from `.noesis/settings.toml`, else the folder's; the file's for a single file.
    pub name: String,
    /// Whether it has settings of its own: its name ([`Core::rename_project`]), rules, suppressions, targets and
    /// excluded files. Not a project opened as a single file.
    pub has_settings: bool,
}

/// Which ontology was current, to make it current again when the project opens next time. Found by ontology IRI first,
/// so a renamed file is found again, then by path.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize, Type)]
pub struct CurrentOntology {
    /// Its ontology IRI.
    pub ontology_iri: Option<String>,
    /// Its file, relative to the project folder.
    pub path: Option<Utf8PathBuf>,
}

/// The problems of the project at one revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Diagnostics {
    /// The revision checked.
    pub revision: RevisionDto,
    /// Whether source texts are still being mapped after opening: their syntax errors are not listed yet.
    pub partial: bool,
    /// The problems, sorted by file, line and column.
    pub diagnostics: Vec<Diagnostic>,
}

/// The running tasks.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct TaskList {
    /// The latest revision when asked.
    pub revision: RevisionDto,
    /// The tasks, most important first.
    pub tasks: Vec<TaskStatusDto>,
}

/// The core: cheap to clone, usable from any thread.
#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

struct Inner {
    // Dropped first: the writer thread ends when the channel closes. Shared with the mapping tasks, which take a
    // sender only while they send.
    requests: Arc<Mutex<Option<Sender<Request>>>>,
    writer: Mutex<Option<JoinHandle<()>>>,
    snapshots: Snapshots,
    /// Shared with the writer, which resolves imports through it.
    project: Arc<RwLock<Option<Arc<ProjectState>>>>,
    /// Serializes opening attempts and closing; cancelled attempts can still wind down.
    opening: Mutex<Opening>,
    events: Broadcast,
    tasks: TaskManager,
    /// The documents of the tasks.
    task_docs: Arc<TaskDocs>,
    /// How many task events reached the subscribers of the core.
    #[cfg(any(test, feature = "test-hooks"))]
    task_events: Arc<(Mutex<u64>, Condvar)>,
    /// The source texts still being mapped after opening.
    mapping: Arc<Mapping>,
    /// One reload at a time.
    reloading: Mutex<()>,
    /// The files being written by saving.
    own_writes: OwnWrites,
    /// One write per file at a time.
    turns: Arc<crate::save::Turns>,
    /// The user's settings.
    user_settings: crate::UserSettings,
    /// The servers of web imports asked since the program started.
    asked_servers: AskedServers,
    /// Hears changes of the user's settings while the core lives.
    _user_listener: Arc<dyn Fn() + Send + Sync>,
    /// The settings whose pushed values the parts have, and which count without a project; `None` until the core
    /// has pushed them first. Held while the settings are read again, so that an older read never replaces a newer
    /// one.
    in_effect: Mutex<Option<Arc<settings::Settings>>>,
    /// One auto-save at a time.
    auto_saving: Mutex<()>,
    /// The project openings a save by itself was asked for, each once: the round running, or the next, saves each
    /// again with the documents unsaved then.
    auto_save_asked: Mutex<Vec<Arc<Session>>>,
    /// How often a save by itself was asked for, for tests.
    #[cfg(any(test, feature = "test-hooks"))]
    auto_saves_asked: AtomicU64,
    /// How many rounds of saving by itself ended, reports sent, for tests.
    #[cfg(any(test, feature = "test-hooks"))]
    auto_save_rounds: AtomicU64,
    /// Holds on saving, for tests.
    save_hold: Arc<Hold>,
    /// Holds on copying files into the project after its first file, for tests.
    copy_hold: Arc<Hold>,
    /// The long Markdown texts being read, by the view that waits for each.
    markdown_tasks: Mutex<HashMap<String, TaskId>>,
    /// The views of the open tabs, which the check looks at first.
    open_views: Mutex<Vec<ViewRef>>,
    /// Changes of `open_views`, so a running check can update its priorities.
    open_views_generation: AtomicU64,
    /// Counts the resets of all diagnostics (settings, files), so the index is built again.
    diagnostic_generation: AtomicU64,
    /// Where steps on files put what they remove; `None`: into memory.
    trash: Option<Arc<dyn crate::trash::Trash>>,
}

/// What a core is made with, fixed for its life. The default has neither a trash nor user settings, so that tests and
/// `noesis` never touch the user's.
#[derive(Clone, Default)]
pub struct CoreOptions {
    /// Where steps on files put what they remove; `None` keeps it in memory for undo.
    pub trash: Option<Arc<dyn crate::trash::Trash>>,
    /// The user's settings; the default has none, so only the defaults and the project's settings count.
    pub user_settings: crate::UserSettings,
    /// The servers asked since the program started: the cores of an app share it. The default is a list of its own.
    pub asked_servers: AskedServers,
}

/// What belongs to one opening of a project and ends with it: dropped when the last holder lets go, so a late
/// task of a closed project writes only into its own session, never into the next project's.
#[derive(Default)]
pub(crate) struct Session {
    /// Watches the files of the project, if asked to.
    watcher: Mutex<Option<resolver::watch::Watcher>>,
    /// The group that asks the servers of its web imports after it opened, to cancel.
    asking: Mutex<Option<tasks::TaskId>>,
    /// What the servers of its web imports last answered about the copies loaded, by the address asked.
    web_answers: Mutex<BTreeMap<String, asking::WebAnswer>>,
    /// The settings in effect: the user's and the project's, as last read.
    settings: RwLock<Arc<settings::Settings>>,
    /// The suppressions in effect, as last read ([`Core::refresh_suppressions`]): what the check hides, and what a
    /// changed file is compared with.
    suppressions: RwLock<Arc<Vec<settings::Suppression>>>,
    /// Whether the file of the suppressions did not read last time: the log told so.
    suppressions_unread: AtomicBool,
    /// Documents with unsaved changes whose files changed on disk and were not reloaded, with what the files held
    /// when the change was seen. Read and changed through [`Session::disk_versions`].
    externally_changed: Mutex<disk_versions::Asked>,
    /// The documents the windows show in tabs ([`Core::show_documents`]).
    tabs: Mutex<BTreeSet<DocId>>,
    /// The documents being saved, each as often as a save of it is under way ([`Session::saving`]).
    saves: Mutex<Vec<DocId>>,
    /// What the user decided about saving documents.
    choices: Mutex<Choices>,
    /// The last transaction refused for something the user decides about, until they do
    /// ([`Core::add_declarations`], [`Core::accept_read_back`]).
    pending: Mutex<Option<Waiting>>,
    /// The source editors, each with the base of its next input.
    editors: Mutex<source_editors::SourceEditors>,
    /// The declarations of each document as an import for reading input, by document version.
    import_cache: Mutex<HashMap<DocId, CachedImport>>,
    /// The places of the components of recent entity views, for patches.
    places: Mutex<PlaceCache>,
    /// The entity index; the writer carries it over changes that leave its contents untouched.
    entities: Arc<EntityIndexCache>,
    /// Requested document figures, general class axiom order and prefix usages, followed by the writer.
    derived: Arc<DerivedCache>,
    /// Analysis findings, followed by the writer when their model is current.
    analysis: Arc<crate::diagnostic::cache::AnalysisCache>,
    /// The problems the views show: one place, so that what a check found early never outlives or displaces its
    /// whole result.
    shown: Mutex<Option<Shown>>,
    /// Why the last background build failed, and for what; it is not started again for the same until a retry.
    index_failed: Mutex<Option<(IndexKey, Message)>>,
    /// Whether a background build of the diagnostic index is under way, so that the views start at most one (the
    /// Problems window does not wait for it); the builds themselves take turns on `index_build`.
    index_building: AtomicBool,
    /// Held while the diagnostic index is built.
    index_build: Mutex<()>,
    /// How often the problems were built, for tests.
    #[cfg(test)]
    index_builds: std::sync::atomic::AtomicUsize,
    /// Requested expressivity and profile results.
    language: Arc<crate::language::LanguageCache>,
    /// Construct and violation details requested by the Language window.
    language_details: Arc<crate::language_details::DetailsCache>,
    /// The keyed components of documents, for finding saved axioms.
    keys: KeyCache,
    /// The steps on files of the undo and redo stacks, by token; freed when the writer drops their entries.
    file_steps: Mutex<HashMap<u64, crate::fileops::FileStep>>,
    /// Held while a new entity is planned and made, so that two at once never get the same IRI.
    new_entity: Mutex<()>,
    /// Held while undo or redo moves through the history, or a step on files is made: one at a time.
    history: Mutex<()>,
    /// The settings entries that followed moved files last, or could not, until taken back: a later move replaces
    /// it, as its own step was planned on the files the earlier one wrote.
    followed: Mutex<Option<Followed>>,
}

/// The last report of settings entries that followed moved files, with what takes them back.
pub(crate) struct Followed {
    /// The report as sent, for a window that missed it; its token names `step`.
    event: crate::event::EntriesFollowed,
    /// `None` if the entries could not follow.
    step: Option<crate::fileops::FileStep>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

impl Session {
    /// Lets go of the steps on files `tokens`, whose entries the writer dropped.
    pub(crate) fn forget_file_steps(&self, tokens: &[u64]) {
        let mut steps = self
            .file_steps
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for token in tokens {
            steps.remove(token);
        }
    }

    /// What the server at `address` last answered about the copy loaded, if it was asked since the project opened.
    pub(crate) fn web_answer(&self, address: &str) -> Option<asking::WebAnswer> {
        self.web_answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(address)
            .copied()
    }

    /// A session whose settings are `settings`.
    pub(crate) fn with_settings(settings: settings::Settings) -> Session {
        Session {
            settings: RwLock::new(Arc::new(settings)),
            ..Session::default()
        }
    }

    /// The settings in effect now.
    pub(crate) fn settings(&self) -> Arc<settings::Settings> {
        Arc::clone(&self.settings.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// The suppressions in effect now.
    pub(crate) fn suppressions(&self) -> Arc<Vec<settings::Suppression>> {
        Arc::clone(
            &self
                .suppressions
                .read()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// Reads the suppressions of the project in `root` again, none without one; whether they changed. A file that does
    /// not read hides nothing.
    pub(crate) fn read_suppressions(&self, root: Option<&Utf8Path>) -> bool {
        // Read under the lock: of two at once, the later one has read the later file.
        let mut in_effect = self
            .suppressions
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let now = root.map_or_else(Vec::new, |root| {
            let read = settings::read_suppressions(root);
            let told = self
                .suppressions_unread
                .swap(read.is_err(), Ordering::Relaxed);
            read.unwrap_or_else(|err| {
                if !told {
                    logging::warn!("cannot read the suppressions", why = err);
                }
                Vec::new()
            })
        });
        let changed = **in_effect != now;
        if changed {
            *in_effect = Arc::new(now);
        }
        changed
    }

    fn lock_editors(&self) -> std::sync::MutexGuard<'_, source_editors::SourceEditors> {
        self.editors.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn lock_tabs(&self) -> std::sync::MutexGuard<'_, BTreeSet<DocId>> {
        self.tabs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_choices(&self) -> std::sync::MutexGuard<'_, Choices> {
        self.choices.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Which attempt to open a project is under way. An attempt is cancelled once it is no longer the current one:
/// closing during the opening ends it at once, and the next project can open while it winds down.
#[derive(Default)]
struct Opening {
    /// The number of the latest attempt.
    last: u64,
    /// The attempt under way, with its task group once there is one.
    current: Option<(u64, Option<TaskId>)>,
}

impl Opening {
    fn is_current(&self, attempt: u64) -> bool {
        self.current.is_some_and(|(id, _)| id == attempt)
    }
}

/// A document version and its declarations as an import.
type CachedImport = (Arc<model::Document>, Arc<ParsedOntology>);

/// The writer's answer to input: the result and the text of the document after it.
type InputReply = (Result<Applied, Rejection>, Option<Arc<SourceText>>);

/// Makes the change of a [`Request::External`].
type BuildExternal = Box<dyn FnOnce(&model::Snapshot, BTreeSet<DocId>) -> ExternalChange + Send>;

/// What the writer thread does for the other threads.
enum Request {
    Load {
        documents: Vec<resolver::LoadedDocument>,
        /// The file of the document that becomes the current ontology.
        current: Option<Utf8PathBuf>,
        label: Message,
        reply: Sender<(Vec<DocumentRecord>, Revision, Vec<Pending>)>,
    },
    /// The source text of a pending document, mapped on its snapshot `version`; the reply says whether
    /// the writer took it.
    AttachSource {
        doc: DocId,
        /// The number of the mapping ([`Mapping::register`]).
        generation: u64,
        version: Arc<Document>,
        text: Box<SourceText>,
        reply: Sender<bool>,
    },
    /// The mapping `generation` of `doc` failed: everyone who shows the document is told.
    SourceFailed { doc: DocId, generation: u64 },
    Apply {
        tx: Transaction,
        /// What it takes of what RDF reads back.
        take: commands::Accept,
        reply: Sender<Result<Applied, Rejection>>,
    },
    /// Input in the source view: coalesced into one undo step per line; the reply has the text
    /// of the document after it.
    Input {
        planned: Box<PlannedInput>,
        coalesce: Coalesce,
        doc: DocId,
        input: InputRef,
        reply: Sender<InputReply>,
    },
    Undo {
        reply: Sender<(Result<Option<Applied>, Rejection>, Revision)>,
    },
    Redo {
        reply: Sender<(Result<Option<Applied>, Rejection>, Revision)>,
    },
    UndoState {
        reply: Sender<(UndoState, Revision)>,
    },
    /// Records an external step in the history of `session`, while it is the open project's; `false` if not.
    RecordExternal {
        session: Arc<Session>,
        label: Message,
        token: u64,
        undoable: bool,
        reply: Sender<bool>,
    },
    /// Reserves the external step on top of a stack: its token and label.
    ReserveExternal {
        side: commands::Side,
        reply: Sender<Option<(u64, commands::Label)>>,
    },
    /// Ends the reservation of an external step; `done` if the core did its work.
    FinishExternal {
        side: commands::Side,
        token: u64,
        label: commands::Label,
        done: bool,
        reply: Sender<()>,
    },
    /// The documents the steps to redo change.
    RedoDocuments { reply: Sender<BTreeSet<DocId>> },
    /// Applies files changed on disk: `build` makes the change on the writer's latest snapshot, knowing the documents
    /// the steps to redo change.
    External {
        build: BuildExternal,
        /// With what the writer applied, the snapshot it left.
        reply: Sender<Result<(ExternalApplied, model::Snapshot), ExternalRejection>>,
    },
    /// Records that a document of the project opening `session` was written, unless its file changed again since;
    /// answered with what became of it once that is decided.
    MarkSaved {
        session: Arc<Session>,
        job: Box<SaveJob>,
        file: FileState,
        reply: Sender<SaveRecord>,
    },
    /// The version of a document as last read or written: the base of a merge.
    SavedVersion {
        doc: DocId,
        reply: Sender<Option<commands::merge::Base>>,
    },
    /// A writer of its own on the latest state, to plan a merge on.
    Trial(Sender<Writer>),
    /// Applies a merge of a file changed on disk into its document.
    Merge {
        plan: Box<commands::merge::Plan>,
        reply: Sender<Result<Merged, MergeRejection>>,
    },
    /// Sets how many steps undo reaches back.
    SetUndoDepth(usize),
    /// Removes the documents of a closed project; the reply is the revision after it.
    Remove {
        docs: BTreeSet<DocId>,
        label: Message,
        /// The project closes: its undo history goes with it.
        new_history: bool,
        reply: Sender<Revision>,
    },
}

/// The subscribers of the core's events.
#[derive(Clone, Default)]
struct Broadcast(Arc<Mutex<Vec<Sender<Event>>>>);

impl Broadcast {
    fn subscribe(&self) -> Receiver<Event> {
        let (sender, receiver) = mpsc::channel();
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(sender);
        receiver
    }

    /// Sends `event` to every subscriber and forgets those that have gone.
    fn send(&self, event: &Event) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|subscriber| subscriber.send(event.clone()).is_ok());
    }
}

/// `documents` with their names as views give them now, the formats they were read in and their keys in the project
/// folder `root`: the UI tells every document apart by name, also those no view named yet (a web import's file is
/// called `content`).
fn described(
    documents: &[DocumentRecord],
    state: &ProjectState,
    snapshot: &model::Snapshot,
) -> Vec<DocumentInfo> {
    documents
        .iter()
        .map(|record| {
            let document = snapshot.document(record.id);
            DocumentInfo {
                id: record.id,
                path: state.shown(&record.path),
                key: settings::FileKey::of(&state.root, &record.path).to_string(),
                origin: record.origin.clone(),
                name: document
                    .map(|document| crate::view::document_name(document))
                    .unwrap_or_default(),
                format: document
                    .map(|document| document.format().name().to_owned())
                    .unwrap_or_default(),
                keeps_text: document.is_some_and(|document| {
                    syntax::SyntaxLanguage::for_format(document.format()).is_some()
                }),
            }
        })
        .collect()
}

impl Core {
    /// A core with the default [`CoreOptions`], as the command line and tests use it: no trash, no user settings.
    pub fn new() -> Result<Core, ApiError> {
        Core::with(CoreOptions::default())
    }

    /// A core without a project: starts the task manager, the writer thread and the thread that forwards task
    /// events.
    pub fn with(options: CoreOptions) -> Result<Core, ApiError> {
        let tasks = TaskManager::new().map_err(ApiError::Tasks)?;
        let events = Broadcast::default();
        let project: Arc<RwLock<Option<Arc<ProjectState>>>> = Arc::default();
        let mut writer = Writer::new();
        let writer_project = Arc::clone(&project);
        writer.set_import_closure(Arc::new(move |snapshot, doc| {
            let state = writer_project
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            match state {
                Some(state) => Imports::new(&state, snapshot, &Sources::new()).closure(doc),
                None => vec![doc],
            }
        }));
        let snapshots = writer.snapshots();
        let (sender, receiver) = mpsc::channel();
        let thread_events = events.clone();
        let mapping = Arc::new(Mapping::default());
        let thread_mapping = Arc::clone(&mapping);
        let thread_project = Arc::clone(&project);
        let writer = thread::Builder::new()
            .name("writer".to_owned())
            .spawn(move || {
                run_writer(
                    writer,
                    &receiver,
                    &thread_events,
                    &thread_mapping,
                    &thread_project,
                );
            })
            .map_err(ApiError::Tasks)?;
        let auto_events = events.subscribe();
        let task_events = tasks.subscribe();
        let forward = events.clone();
        let task_docs = Arc::new(TaskDocs::default());
        let thread_docs = Arc::clone(&task_docs);
        #[cfg(any(test, feature = "test-hooks"))]
        let task_events_forwarded = Arc::new((Mutex::new(0_u64), Condvar::new()));
        #[cfg(any(test, feature = "test-hooks"))]
        let forwarded = Arc::clone(&task_events_forwarded);
        let listened: Arc<Mutex<Weak<Inner>>> = Arc::new(Mutex::new(Weak::new()));
        let user_listener: Arc<dyn Fn() + Send + Sync> = {
            let listened = Arc::clone(&listened);
            Arc::new(move || {
                let inner = listened
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .upgrade();
                if let Some(inner) = inner {
                    Core { inner }.refresh_settings(false);
                }
            })
        };
        thread::Builder::new()
            .name("task-events".to_owned())
            .spawn(move || {
                for event in task_events {
                    forward.send(&Event::TaskProgress(thread_docs.event(&event)));
                    #[cfg(any(test, feature = "test-hooks"))]
                    {
                        let (count, reached) = &*forwarded;
                        *count.lock().unwrap_or_else(PoisonError::into_inner) += 1;
                        reached.notify_all();
                    }
                }
            })
            .map_err(ApiError::Tasks)?;
        let core = Core {
            inner: Arc::new(Inner {
                requests: Arc::new(Mutex::new(Some(sender))),
                writer: Mutex::new(Some(writer)),
                snapshots,
                project,
                opening: Mutex::new(Opening::default()),
                events,
                tasks,
                task_docs,
                #[cfg(any(test, feature = "test-hooks"))]
                task_events: task_events_forwarded,
                mapping,
                reloading: Mutex::new(()),
                own_writes: OwnWrites::default(),
                turns: Arc::default(),
                user_settings: options.user_settings.clone(),
                asked_servers: options.asked_servers,
                _user_listener: Arc::clone(&user_listener),
                in_effect: Mutex::new(None),
                auto_saving: Mutex::new(()),
                auto_save_asked: Mutex::new(Vec::new()),
                #[cfg(any(test, feature = "test-hooks"))]
                auto_saves_asked: AtomicU64::new(0),
                #[cfg(any(test, feature = "test-hooks"))]
                auto_save_rounds: AtomicU64::new(0),
                save_hold: Arc::default(),
                copy_hold: Arc::default(),
                markdown_tasks: Mutex::default(),
                diagnostic_generation: AtomicU64::new(0),
                open_views: Mutex::new(Vec::new()),
                open_views_generation: AtomicU64::new(0),
                trash: options.trash,
            }),
        };
        let weak = Arc::downgrade(&core.inner);
        *listened.lock().unwrap_or_else(PoisonError::into_inner) = Weak::clone(&weak);
        core.inner.user_settings.listen(&core.inner._user_listener);
        core.refresh_settings(false);
        let start_from = Weak::clone(&weak);
        core.inner
            .mapping
            .set_start(Box::new(move |task: MapSource| {
                let inner = start_from.upgrade()?;
                let doc = task.doc;
                Some(inner.tasks.submit_with(task, |id| {
                    inner.task_docs.set(id, vec![doc]);
                }))
            }));
        let requests = Arc::clone(&core.inner.requests);
        core.inner
            .mapping
            .set_tell_failed(Box::new(move |doc, generation| {
                let requests = requests.lock().unwrap_or_else(PoisonError::into_inner);
                // Without a writer the core shuts down: nobody is left to tell.
                if let Some(sender) = requests.as_ref() {
                    let _ = sender.send(Request::SourceFailed { doc, generation });
                }
            }));
        thread::Builder::new()
            .name("auto-save".to_owned())
            .spawn(move || run_auto_save(&weak, &auto_events))
            .map_err(ApiError::Tasks)?;
        Ok(core)
    }

    /// Subscribes to the events of the core; dropping the receiver ends the subscription.
    pub fn subscribe(&self) -> Receiver<Event> {
        self.inner.events.subscribe()
    }

    /// Snapshots for readers on any thread.
    pub fn snapshots(&self) -> Snapshots {
        self.inner.snapshots.clone()
    }

    /// The trash of the steps on files.
    fn trash(&self) -> Option<Arc<dyn crate::trash::Trash>> {
        self.inner.trash.clone()
    }

    /// Waits until the subscribers got every task event sent so far, which reach them through a thread of their own:
    /// for tests that look at the task events after a call. `false` if they did not within ten seconds.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn wait_for_task_events(&self) -> bool {
        let sent = self.inner.tasks.events_sent();
        let (count, reached) = &*self.inner.task_events;
        let count = count.lock().unwrap_or_else(PoisonError::into_inner);
        let (_forwarded, waited) = reached
            .wait_timeout_while(count, Duration::from_secs(10), |forwarded| {
                *forwarded < sent
            })
            .unwrap_or_else(PoisonError::into_inner);
        !waited.timed_out()
    }

    /// How long low-priority tasks pause after input, for tests.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn task_idle(&self) -> Duration {
        self.inner.tasks.idle()
    }

    /// The user's settings.
    pub(crate) fn user_settings(&self) -> &crate::UserSettings {
        &self.inner.user_settings
    }

    /// `load.map_read_only_on_demand` for the project of `state`.
    fn map_read_only_on_demand(&self, state: &ProjectState) -> bool {
        state
            .settings()
            .get(&settings::options::LOAD_MAP_READ_ONLY_ON_DEMAND)
    }

    /// `write.read_back` for the open project.
    fn read_back_setting(&self) -> Result<model::ReadBack, ApiError> {
        Ok(crate::format::read_back_setting(
            &self.project()?.settings(),
        ))
    }

    /// `write.missing_declarations` for the open project.
    fn missing_declarations_setting(&self) -> Result<settings::MissingDeclarations, ApiError> {
        Ok(self
            .project()?
            .settings()
            .get(&settings::options::WRITE_MISSING_DECLARATIONS))
    }

    /// `write.reads_differently` for the open project.
    fn reads_differently_setting(&self) -> Result<settings::ReadsDifferently, ApiError> {
        Ok(self
            .project()?
            .settings()
            .get(&settings::options::WRITE_READS_DIFFERENTLY))
    }

    /// The state of the open project; [`ApiError::NoProject`] without one.
    pub(crate) fn project(&self) -> Result<Arc<ProjectState>, ApiError> {
        self.inner
            .project
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(ApiError::NoProject)
    }

    /// Sends a request to the writer thread without waiting; later requests find it done.
    fn send(&self, request: Request) -> Result<(), ApiError> {
        let sender = self
            .inner
            .requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(ApiError::Stopped)?;
        sender.send(request).map_err(|_| ApiError::Stopped)
    }

    /// Sends a request to the writer thread and waits for the reply.
    fn request<T>(&self, request: impl FnOnce(Sender<T>) -> Request) -> Result<T, ApiError> {
        let (reply, answer) = mpsc::channel();
        let sender = self
            .inner
            .requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(ApiError::Stopped)?;
        sender.send(request(reply)).map_err(|_| ApiError::Stopped)?;
        answer.recv().map_err(|_| ApiError::Stopped)
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // Mappings stop, commands waiting for them return.
        self.mapping.close();
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let writer = self
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(writer) = writer
            && writer.join().is_err()
        {
            // The panic itself is in the log.
            logging::debug!("the writer thread panicked");
        }
    }
}

#[cfg(test)]
mod tests;
