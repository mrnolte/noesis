//! With „At Every Start“, a project opens with the web imports of the cache at once, and the servers are asked
//! afterwards: each once per start, with one reload if there is something newer.

mod common;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use api::dto::{CommandDto, DocIdDto, TaskStatusDto, TransactionDto};
use api::logging::{self, Level};
use api::view::CachedCopy;
use api::{
    AskedServers, CloseOptions, Core, CoreOptions, DocId, Event, OpenOptions, ReloadOptions,
    UserSettings,
};
use common::Folder;
use model::ContentHash;
use testkit::LogText;
use testkit::http::{Reply, Server};

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

/// The ontology a server has for `path` in its version `version`.
fn ontology(path: &str, version: usize) -> String {
    format!(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e{path}> a owl:Ontology .\n\
         <http://e{path}#V{version}> a owl:Class .\n"
    )
}

/// Servers of web imports that answer only while they are open, and no address held back.
struct Web {
    server: Server,
    version: Arc<AtomicUsize>,
    broken: Arc<AtomicBool>,
    gate: Arc<(Mutex<Gate>, Condvar)>,
}

struct Gate {
    open: bool,
    held: BTreeSet<String>,
}

impl Web {
    fn new() -> Web {
        let version = Arc::new(AtomicUsize::new(1));
        let broken = Arc::new(AtomicBool::new(false));
        let gate = Arc::new((
            Mutex::new(Gate {
                open: true,
                held: BTreeSet::new(),
            }),
            Condvar::new(),
        ));
        let (now, down, door) = (Arc::clone(&version), Arc::clone(&broken), Arc::clone(&gate));
        let server = Server::start(move |request| {
            let (open, changed) = &*door;
            let gate = open.lock().unwrap_or_else(PoisonError::into_inner);
            drop(changed.wait_while(gate, |gate| !gate.open || gate.held.contains(&request.path)));
            if down.load(Ordering::SeqCst) {
                return Reply::status(503);
            }
            Reply::ok(
                "text/turtle",
                &ontology(&request.path, now.load(Ordering::SeqCst)),
            )
        });
        Web {
            server,
            version,
            broken,
            gate,
        }
    }

    /// Whether the servers answer; else they keep whoever asks waiting.
    fn answers(&self, open: bool) {
        self.change(|gate| gate.open = open);
    }

    /// Keeps whoever asks for one of `paths` waiting, and nobody else.
    fn hold(&self, paths: &[&str]) {
        self.change(|gate| gate.held = paths.iter().map(|path| (*path).to_owned()).collect());
    }

    fn change(&self, change: impl FnOnce(&mut Gate)) {
        change(&mut self.gate.0.lock().unwrap_or_else(PoisonError::into_inner));
        self.gate.1.notify_all();
    }

    /// How often `path` was asked for.
    fn asked(&self, path: &str) -> usize {
        let requests = self.server.requests();
        requests.iter().filter(|r| r.path == path).count()
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        self.hold(&[]);
        self.answers(true);
    }
}

/// A project importing `paths` of its servers, all in the cache in version 1, and the settings that ask the servers at
/// every start.
struct Case {
    web: Web,
    folder: Folder,
    paths: Vec<&'static str>,
}

fn case(more: &str) -> Case {
    importing(&["/a", "/b"], more)
}

fn importing(paths: &[&'static str], more: &str) -> Case {
    let web = Web::new();
    let folder = common::folder();
    let at = folder.path.clone();
    let write = |path: &str, text: &str| {
        std::fs::write(at.join(path), text).unwrap_or_else(|e| panic!("{path}: {e}"));
    };
    std::fs::create_dir_all(folder.path.join("project")).unwrap_or_else(|e| panic!("{e}"));
    let imports: Vec<String> = paths
        .iter()
        .map(|path| format!("<{}>", web.server.url(path)))
        .collect();
    write(
        "project/main.ttl",
        &format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/main> a owl:Ontology ;\n    \
             owl:imports {} .\n",
            imports.join(", ")
        ),
    );
    let case = Case {
        web,
        folder,
        paths: paths.to_vec(),
    };
    // The first start fills the cache.
    write("settings.toml", "[cache]\nmax_age_days = 0\n");
    let (core, _events) = case.start(&AskedServers::default());
    case.shows(&core, 1);
    assert_eq!((case.web.asked("/a"), case.web.asked("/b")), (1, 1));
    write(
        "settings.toml",
        &format!("[cache]\nmax_age_days = 0\n{more}"),
    );
    case
}

impl Case {
    /// Opens the project in a core of the app that asked `asked` since it started.
    fn start(&self, asked: &AskedServers) -> (Core, Receiver<Event>) {
        let core = Core::with(CoreOptions {
            user_settings: UserSettings::at(self.folder.path.join("settings.toml")),
            asked_servers: asked.clone(),
            ..CoreOptions::default()
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let events = core.subscribe();
        self.open(&core);
        (core, events)
    }

    fn open(&self, core: &Core) {
        core.open_project(
            &self.folder.path.join("project"),
            &OpenOptions {
                cache: Some(self.folder.path.join("cache")),
                ask_later: true,
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
        core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    }

    /// Whether all web imports are loaded in `version`.
    fn has(&self, core: &Core, version: usize) -> bool {
        self.paths.iter().all(|path| loaded(core, path, version))
    }

    #[track_caller]
    fn shows(&self, core: &Core, version: usize) {
        assert!(self.has(core, version), "not version {version}");
    }
}

/// Whether the web import at `path` is loaded in `version`.
fn loaded(core: &Core, path: &str, version: usize) -> bool {
    let hash = ContentHash::of(ontology(path, version).as_bytes());
    let snapshot = core.snapshots().latest();
    snapshot.documents().any(|d| d.file().hash == hash)
}

#[track_caller]
fn until(what: &str, mut is: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is() {
        assert!(start.elapsed() < GUARD, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The addresses fetched now.
fn fetching(core: &Core) -> Vec<String> {
    let tasks = core.tasks().tasks;
    tasks.into_iter().filter_map(|task| task.fetches).collect()
}

/// Cancels the task `is` finds.
#[track_caller]
fn cancel(core: &Core, is: impl Fn(&TaskStatusDto) -> bool) {
    let task = core.tasks().tasks.into_iter().find(is);
    let task = task.unwrap_or_else(|| panic!("no such task"));
    assert!(task.cancellable);
    core.cancel_task(task.id.into())
        .unwrap_or_else(|e| panic!("{e}"));
}

fn is_group(task: &TaskStatusDto) -> bool {
    task.title.id == "task-ask-servers"
}

/// The copy of the import at `path`, as the ontology view of the project shows it.
#[track_caller]
fn copy(core: &Core, path: &str) -> CachedCopy {
    let view = core
        .view_ontology(main_document(core))
        .unwrap_or_else(|e| panic!("{e}"));
    let import = view
        .imports
        .iter()
        .find(|import| import.iri.ends_with(path));
    import
        .and_then(|import| import.info.cached)
        .unwrap_or_else(|| panic!("{path} is not from the cache"))
}

/// When that copy was last checked.
#[track_caller]
fn checked(core: &Core, path: &str) -> u64 {
    copy(core, path).checked_ms
}

fn main_document(core: &Core) -> DocId {
    core.project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents
        .iter()
        .find(|d| d.key.ends_with("main.ttl"))
        .unwrap_or_else(|| panic!("no main.ttl"))
        .id
}

#[test]
fn opening_does_not_wait_for_the_servers_it_asks_again() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.answers(false);
    let app = AskedServers::default();
    // Open although no server answers.
    let (core, events) = case.start(&app);
    case.shows(&core, 1);
    until("both are asked", || fetching(&core).len() == 2);
    while events.try_recv().is_ok() {}
    case.web.answers(true);
    until("the newer versions", || case.has(&core, 2));
    until("no task is left", || core.tasks().tasks.is_empty());
    let changes = events
        .try_iter()
        .filter(|event| matches!(event, Event::ModelChanged(_)))
        .count();
    assert_eq!(changes, 1, "one reload for all");
    assert_eq!((case.web.asked("/a"), case.web.asked("/b")), (2, 2));
    // Once per start of the app, whatever opens again.
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    case.open(&core);
    let (second, _events) = case.start(&app);
    case.shows(&second, 2);
    assert!(fetching(&core).is_empty() && fetching(&second).is_empty());
    assert_eq!(case.web.asked("/a"), 2);
    let (_next, _events) = case.start(&AskedServers::default());
    until("the next start asks", || case.web.asked("/a") == 3);
}

#[test]
fn servers_without_anything_newer_change_nothing() {
    let case = case("");
    case.web.answers(false);
    let (core, events) = case.start(&AskedServers::default());
    until("both are asked", || fetching(&core).len() == 2);
    let before = core.snapshots().latest().revision();
    while events.try_recv().is_ok() {}
    case.web.answers(true);
    until("both answered", || core.tasks().tasks.is_empty());
    assert_eq!((case.web.asked("/a"), case.web.asked("/b")), (2, 2));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(core.snapshots().latest().revision(), before);
}

#[test]
fn offline_asks_no_server_at_the_start() {
    let case = case("offline = true\n");
    let (core, _events) = case.start(&AskedServers::default());
    case.shows(&core, 1);
    assert!(fetching(&core).is_empty());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!((case.web.asked("/a"), case.web.asked("/b")), (1, 1));
}

#[test]
fn editing_while_imports_are_asked_keeps_the_edit() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.answers(false);
    let (core, _events) = case.start(&AskedServers::default());
    until("both are asked", || fetching(&core).len() == 2);
    let main = main_document(&core);
    core.execute(TransactionDto {
        label: api::foreign("Add prefix"),
        expected: core.snapshots().latest().revision().into(),
        commands: vec![CommandDto::SetPrefix {
            doc: DocIdDto::from(main),
            prefix: "mine".to_owned(),
            namespace: "http://mine/".to_owned(),
        }],
    })
    .unwrap_or_else(|e| panic!("{e}"));
    case.web.answers(true);
    until("the newer versions", || case.has(&core, 2));
    until("no task is left", || core.tasks().tasks.is_empty());
    let has_prefix = || {
        let snapshot = core.snapshots().latest();
        let document = snapshot
            .document(main)
            .unwrap_or_else(|| panic!("main.ttl is gone"));
        let found = document
            .prefixes()
            .iter()
            .any(|(_, namespace)| namespace == "http://mine/");
        (found, document.dirty())
    };
    assert_eq!(has_prefix(), (true, true));
    // Its undo step is still there too.
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(has_prefix(), (false, false));
    case.shows(&core, 2);
}

#[test]
fn closing_the_project_ends_the_questions_to_servers() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.answers(false);
    let app = AskedServers::default();
    let (core, _events) = case.start(&app);
    until("both are asked", || fetching(&core).len() == 2);
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let next = common::folder();
    std::fs::write(next.path.join("next.ttl"), ontology("/next", 1))
        .unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&next.path, &OpenOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let before = core.snapshots().latest().revision();
    case.web.answers(true);
    until("no task is left", || core.tasks().tasks.is_empty());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(core.snapshots().latest().revision(), before);
    // Whoever was not answered is asked when the project opens again.
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    case.open(&core);
    until("the newer versions", || case.has(&core, 2));
}

#[test]
fn cancelling_a_refresh_keeps_the_cached_copy() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.answers(false);
    let (core, _events) = case.start(&AskedServers::default());
    until("both are asked", || fetching(&core).len() == 2);
    cancel(&core, is_group);
    case.web.answers(true);
    until("nothing is fetched any more", || {
        core.tasks().tasks.is_empty()
    });
    case.shows(&core, 1);
    // The cache serves the next start as before.
    case.web.answers(false);
    let (next, _events) = case.start(&AskedServers::default());
    case.shows(&next, 1);
}

#[test]
fn a_failed_question_at_the_start_keeps_the_cache_and_is_logged() {
    let case = case("");
    let log = LogText::default();
    logging::install(logging::subscriber(
        logging::own_at(Level::INFO),
        log.clone(),
    ))
    .unwrap_or_else(|e| panic!("{e}"));
    case.web.broken.store(true, Ordering::SeqCst);
    let (core, _events) = case.start(&AskedServers::default());
    until("the log tells", || {
        !log.lines_with("servers of web imports").is_empty()
    });
    case.shows(&core, 1);
    let lines = log.lines_with("servers of web imports");
    assert_eq!(lines.len(), 1, "one line for all: {lines:?}");
    for part in ["WARN", "asked=2", "renewed=0", "failed=2"] {
        assert!(lines[0].contains(part), "{part}: {lines:?}");
    }
    assert!(!log.text().contains("127.0.0.1"), "{}", log.text());
}

#[test]
fn what_came_before_a_cancel_is_loaded_and_only_that_counts_as_checked() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.answers(false);
    let (core, _events) = case.start(&AskedServers::default());
    until("both are asked", || fetching(&core).len() == 2);
    let (a, b) = (checked(&core, "/a"), checked(&core, "/b"));
    case.web.hold(&["/a"]);
    case.web.answers(true);
    until("only one server is left", || fetching(&core).len() == 1);
    // What shows is the version loaded, whatever the cache has by now.
    assert!(loaded(&core, "/b", 1));
    assert_eq!((checked(&core, "/a"), checked(&core, "/b")), (a, b));
    cancel(&core, is_group);
    case.web.hold(&[]);
    until("the newer version that came", || loaded(&core, "/b", 2));
    until("no task is left", || core.tasks().tasks.is_empty());
    assert!(loaded(&core, "/a", 1));
    assert!(checked(&core, "/b") > b);
    assert_eq!(checked(&core, "/a"), a);
}

#[test]
fn an_answer_in_the_cache_is_loaded_though_its_question_was_cancelled() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.hold(&["/b"]);
    let answered = tasks::pause::hold("asking.answered");
    let (core, _events) = case.start(&AskedServers::default());
    assert!(answered.reached(GUARD));
    cancel(&core, is_group);
    answered.release();
    case.web.hold(&[]);
    until("the newer version", || loaded(&core, "/a", 2));
}

#[test]
fn cancelling_one_address_leaves_the_others_asked() {
    let case = importing(&["/a", "/b", "/c"], "");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.answers(false);
    let (core, _events) = case.start(&AskedServers::default());
    until("two are asked", || fetching(&core).len() == 2);
    cancel(&core, |task| {
        task.fetches.as_ref().is_some_and(|at| at.ends_with("/a"))
    });
    case.web.answers(true);
    until("the newer versions of the others", || {
        loaded(&core, "/b", 2) && loaded(&core, "/c", 2)
    });
    assert!(loaded(&core, "/a", 1));
}

#[test]
fn a_slow_server_does_not_hold_up_the_questions_to_others() {
    let case = importing(&["/a", "/b", "/c", "/d"], "");
    case.web.hold(&["/a"]);
    let (core, _events) = case.start(&AskedServers::default());
    until("all others are asked", || {
        ["/b", "/c", "/d"]
            .iter()
            .all(|path| case.web.asked(path) == 2)
    });
    assert!(
        fetching(&core).iter().any(|at| at.ends_with("/a")),
        "only after it gave up"
    );
}

#[test]
fn a_server_not_reached_is_asked_again_when_the_project_opens_next() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.broken.store(true, Ordering::SeqCst);
    let (core, _events) = case.start(&AskedServers::default());
    until("both failed", || {
        case.web.asked("/a") == 2 && case.web.asked("/b") == 2 && core.tasks().tasks.is_empty()
    });
    // Not over and over: the next opening asks.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!((case.web.asked("/a"), case.web.asked("/b")), (2, 2));
    case.web.broken.store(false, Ordering::SeqCst);
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    case.open(&core);
    until("the newer versions", || case.has(&core, 2));
}

#[test]
fn a_window_that_ends_without_closing_its_project_ends_the_questions() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.answers(false);
    let (core, events) = case.start(&AskedServers::default());
    until("both are asked", || fetching(&core).len() == 2);
    while events.try_recv().is_ok() {}
    // As the app ends the core of a closed window: on a thread of its own, which waits for its tasks.
    let ended = std::thread::spawn(move || drop(core));
    std::thread::sleep(Duration::from_millis(300));
    case.web.answers(true);
    let changes = events
        .iter()
        .filter(|event| matches!(event, Event::ModelChanged(_)))
        .count();
    assert_eq!(changes, 0, "a core without a window loads nothing");
    assert!(ended.join().is_ok());
}

#[test]
fn a_view_learns_what_the_servers_said_about_what_it_shows() {
    let case = case("");
    case.web.answers(false);
    let (core, events) = case.start(&AskedServers::default());
    until("both are asked", || fetching(&core).len() == 2);
    let before = copy(&core, "/a");
    assert!(!before.stale);
    while events.try_recv().is_ok() {}
    let asked = || {
        events
            .try_iter()
            .any(|event| matches!(event, Event::ImportsAsked(_)))
    };
    // Unchanged: as old as the answer.
    case.web.answers(true);
    until("the views are told", asked);
    let confirmed = copy(&core, "/a");
    assert!(confirmed.checked_ms > before.checked_ms && !confirmed.stale);
    // Not reached: as old as before, and it may be out of date.
    case.web.broken.store(true, Ordering::SeqCst);
    let (core, events) = case.start(&AskedServers::default());
    let asked = || {
        events
            .try_iter()
            .any(|event| matches!(event, Event::ImportsAsked(_)))
    };
    until("the views are told", asked);
    let unreached = CachedCopy {
        stale: true,
        ..confirmed
    };
    assert_eq!(copy(&core, "/a"), unreached);
    // Reading files again asks nobody and knows no more.
    core.reload(
        &[case.folder.path.join("project")],
        &ReloadOptions::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(copy(&core, "/a"), unreached);
    // The user asks for it: it is confirmed.
    case.web.broken.store(false, Ordering::SeqCst);
    core.refresh_import(&case.web.server.url("/a"))
        .unwrap_or_else(|e| panic!("{e}"));
    let refreshed = copy(&core, "/a");
    assert!(refreshed.checked_ms > confirmed.checked_ms && !refreshed.stale);
    assert!(copy(&core, "/b").stale);
}

#[test]
fn a_copy_nobody_can_ask_about_may_be_out_of_date() {
    let case = case("offline = true\n");
    let (core, _events) = case.start(&AskedServers::default());
    assert!(copy(&core, "/a").stale);
    // A reload of files leaves it so.
    std::fs::write(
        case.folder.path.join("project/new.ttl"),
        ontology("/new", 1),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    core.reload(
        &[case.folder.path.join("project")],
        &ReloadOptions::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(copy(&core, "/a").stale);
}

/// Whether the views were told since the last look, and that the ages they read then are `now`.
fn told(events: &Receiver<Event>, now: impl Fn() -> bool) -> bool {
    let told = events
        .try_iter()
        .any(|event| matches!(event, Event::ImportsAsked(_)));
    assert!(!told || now(), "told before the project has it");
    told
}

#[test]
fn a_view_learns_the_age_of_what_a_reload_loaded() {
    // Every server has something newer: nothing is told before it is loaded.
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.answers(false);
    let (core, events) = case.start(&AskedServers::default());
    until("both are asked", || fetching(&core).len() == 2);
    let before = checked(&core, "/a");
    while events.try_recv().is_ok() {}
    case.web.answers(true);
    until("the views are told of the newer versions", || {
        told(&events, || {
            case.has(&core, 2) && checked(&core, "/a") > before
        })
    });
    // The user asks one server again, which has nothing newer.
    until("no task is left", || core.tasks().tasks.is_empty());
    while events.try_recv().is_ok() {}
    let before = checked(&core, "/a");
    core.refresh_import(&case.web.server.url("/a"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(told(&events, || checked(&core, "/a") > before));
}

#[test]
fn an_answer_that_waited_does_not_replace_what_was_fetched_since() {
    let case = case("");
    case.web.version.store(2, Ordering::SeqCst);
    case.web.hold(&["/b"]);
    let (core, _events) = case.start(&AskedServers::default());
    until("one answered, and the other is asked", || {
        case.web.asked("/a") == 2 && fetching(&core).len() == 1
    });
    case.web.version.store(3, Ordering::SeqCst);
    core.refresh_import(&case.web.server.url("/a"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(loaded(&core, "/a", 3));
    let fetched = checked(&core, "/a");
    case.web.hold(&[]);
    until("the other server's version", || loaded(&core, "/b", 3));
    until("no task is left", || core.tasks().tasks.is_empty());
    assert!(loaded(&core, "/a", 3), "the older answer came over it");
    assert_eq!(checked(&core, "/a"), fetched);
}
