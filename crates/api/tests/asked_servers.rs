//! With „At Every Start“, a project opens with the web imports of the cache at once, and the servers are asked
//! afterwards: each once per start, with one reload if there is something newer.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use api::dto::{CommandDto, DocIdDto, TransactionDto};
use api::logging::{self, Level};
use api::{AskedServers, CloseOptions, Core, CoreOptions, DocId, Event, OpenOptions, UserSettings};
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

/// Servers of web imports that answer only while they are open.
struct Web {
    server: Server,
    version: Arc<AtomicUsize>,
    broken: Arc<AtomicBool>,
    gate: Arc<(Mutex<bool>, Condvar)>,
}

impl Web {
    fn new() -> Web {
        let version = Arc::new(AtomicUsize::new(1));
        let broken = Arc::new(AtomicBool::new(false));
        let gate = Arc::new((Mutex::new(true), Condvar::new()));
        let (now, down, door) = (Arc::clone(&version), Arc::clone(&broken), Arc::clone(&gate));
        let server = Server::start(move |request| {
            let (open, changed) = &*door;
            let open = open.lock().unwrap_or_else(PoisonError::into_inner);
            drop(changed.wait_while(open, |open| !*open));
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
        *self.gate.0.lock().unwrap_or_else(PoisonError::into_inner) = open;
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
        self.answers(true);
    }
}

/// A project importing `/a` and `/b` of its servers, both in the cache in version 1, and the settings that ask the
/// servers at every start.
struct Case {
    web: Web,
    folder: Folder,
}

fn case(more: &str) -> Case {
    let web = Web::new();
    let folder = common::folder();
    let at = folder.path.clone();
    let write = |path: &str, text: &str| {
        std::fs::write(at.join(path), text).unwrap_or_else(|e| panic!("{path}: {e}"));
    };
    std::fs::create_dir_all(folder.path.join("project")).unwrap_or_else(|e| panic!("{e}"));
    write(
        "project/main.ttl",
        &format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/main> a owl:Ontology ;\n    \
             owl:imports <{}>, <{}> .\n",
            web.server.url("/a"),
            web.server.url("/b")
        ),
    );
    let case = Case { web, folder };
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

    /// Whether both web imports are loaded in `version`.
    fn has(&self, core: &Core, version: usize) -> bool {
        let snapshot = core.snapshots().latest();
        ["/a", "/b"].iter().all(|path| {
            let hash = ContentHash::of(ontology(path, version).as_bytes());
            snapshot.documents().any(|d| d.file().hash == hash)
        })
    }

    #[track_caller]
    fn shows(&self, core: &Core, version: usize) {
        assert!(self.has(core, version), "not version {version}");
    }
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
    let group = core
        .tasks()
        .tasks
        .into_iter()
        .find(|task| task.title.id == "task-ask-servers")
        .unwrap_or_else(|| panic!("no group"));
    assert!(group.cancellable);
    core.cancel_task(group.id.into())
        .unwrap_or_else(|e| panic!("{e}"));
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
