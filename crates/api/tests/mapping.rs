//! Opening as a task group, and the source texts mapped after opening: cancelling, partial
//! views and their events, and commands that wait for the text of their document.

mod common;

use common::Folder;
use std::fs;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use api::dto::{
    CommandDto, DocIdDto, PriorityDto, TaskEventDto, TaskStateDto, TaskStatusDto, TransactionDto,
};
use api::source::{InputDto, TextEditDto};
use api::{
    ApiError, CloseOptions, Core, DocId, Event, MappingHold, ModelChanged, OpenOptions,
    ProjectInfo, ReloadOptions,
};
use camino::Utf8Path;
use testkit::http::{Reply, Server};

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

const A_TTL: &str = "@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/a> a owl:Ontology ;
    owl:imports <http://example.org/b> .

:A a owl:Class .

:B a owl:Class ;
    rdfs:subClassOf :A .
";

const B_TTL: &str = "@prefix : <http://example.org/b#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/b> a owl:Ontology .

:C a owl:Class .
";

fn project(files: &[(&str, &str)]) -> Folder {
    let made = common::folder();
    let path = made.path.clone();
    for (name, text) in files {
        fs::write(path.join(name), text).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    made
}

fn options(folder: &Utf8Path, offline: bool) -> OpenOptions {
    OpenOptions {
        offline,
        cache: Some(folder.join(".cache")),
        timeout: Some(Duration::from_secs(10)),
        ..OpenOptions::default()
    }
}

fn core() -> Core {
    Core::new().unwrap_or_else(|e| panic!("core: {e}"))
}

fn open(core: &Core, folder: &Utf8Path) -> ProjectInfo {
    core.open_project(folder, &options(folder, true))
        .unwrap_or_else(|e| panic!("{folder}: {e}"))
}

fn doc(info: &ProjectInfo, file: &str) -> DocId {
    info.documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded"))
}

/// The mapping task titled `title`, waiting up to [`GUARD`] for it to show `ready`. A finished task leaves the
/// list, so `_held`, taken before the mapping starts or is raised, keeps it from finishing.
fn mapping_task(
    core: &Core,
    _held: &MappingHold,
    title: &str,
    ready: impl Fn(&TaskStatusDto) -> bool,
) -> TaskStatusDto {
    task(core, title, ready)
}

/// The task titled `title`, waiting up to [`GUARD`] for it to show `ready`. Something must keep the task running
/// meanwhile, such as a slow server: a finished task leaves the list.
fn task(core: &Core, title: &str, ready: impl Fn(&TaskStatusDto) -> bool) -> TaskStatusDto {
    let start = Instant::now();
    loop {
        if let Some(status) = core
            .tasks()
            .tasks
            .into_iter()
            .find(|t| t.title.english() == title)
            && ready(&status)
        {
            return status;
        }
        assert!(start.elapsed() < GUARD, "no task `{title}` as expected");
        thread::sleep(Duration::from_millis(5));
    }
}

fn model_events(events: &Receiver<Event>) -> Vec<ModelChanged> {
    events
        .try_iter()
        .filter_map(|event| match event {
            Event::ModelChanged(changed) => Some(changed),
            Event::TaskProgress(_)
            | Event::ExternallyChanged(_)
            | Event::AutoSaveFailed(_)
            | Event::FilesChanged(_)
            | Event::ProjectRenamed(_)
            | Event::EntityIndexReady(_)
            | Event::NamesChanged(_)
            | Event::OrderChanged(_)
            | Event::ImportsAsked(_)
            | Event::DiagnosticsChanged(_)
            | Event::LanguageChanged(_)
            | Event::ProvisionalColors(_)
            | Event::SettingsChanged(_)
            | Event::EntriesFollowed(_) => None,
        })
        .collect()
}

/// A web server that answers every request with `body` as Turtle after `delay`.
fn slow_server(body: &'static str, delay: Duration) -> Server {
    Server::start(move |_| Reply {
        delay,
        ..Reply::ok("text/turtle", body)
    })
}

#[test]
fn cancelled_open_leaves_no_project() {
    let server = slow_server(B_TTL, Duration::from_millis(500));
    let url = server.url("/b");
    let a = A_TTL.replace("http://example.org/b>", &format!("{url}>"));
    let folder = project(&[("a.ttl", &a)]);
    let core = core();
    let events = core.subscribe();
    let result = thread::scope(|scope| {
        let core = &core;
        scope.spawn(move || {
            let mut group = None;
            while let Ok(event) = events.recv_timeout(GUARD) {
                match event {
                    Event::TaskProgress(TaskEventDto::Queued { status })
                        if status.title.english().starts_with("Open ") =>
                    {
                        group = Some(status.id);
                    }
                    Event::TaskProgress(TaskEventDto::Changed { status })
                        if status.title.english().starts_with("Fetch ")
                            && status.state == TaskStateDto::Running =>
                    {
                        let group = group.unwrap_or_else(|| panic!("no group before the fetch"));
                        assert_eq!(status.parent, Some(group));
                        core.cancel_task(group.into())
                            .unwrap_or_else(|e| panic!("{e}"));
                        return;
                    }
                    _ => {}
                }
            }
        });
        core.open_project(&folder.path, &options(&folder.path, false))
    });
    assert!(matches!(result, Err(ApiError::Cancelled)), "{result:?}");
    assert!(matches!(core.check(), Err(ApiError::NoProject)));
    // The project can be opened again.
    open(&core, &folder.path);
}

#[test]
fn views_are_partial_until_the_source_is_attached_text_shows_at_once() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let a = doc(&info, "a.ttl");

    // Usable: the model is there, the source texts are not mapped yet. The text shows as it was read, read-only
    // until then.
    let source = core.view_source(a).unwrap_or_else(|e| panic!("{e}"));
    assert!(source.partial);
    assert_eq!(source.text, A_TTL);
    assert_eq!(source.language.as_deref(), Some("turtle"));
    assert!(!source.editable);
    assert!(
        source
            .reason
            .is_some_and(|r| r.english().contains("being mapped"))
    );
    let ontology = core.view_ontology(a).unwrap_or_else(|e| panic!("{e}"));
    assert!(ontology.partial);
    let entity = core
        .view_entity("http://example.org/a#B")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(entity.partial);
    assert!(!entity.sections.is_empty(), "the rows come from the model");
    let reference = core
        .view_reference("http://example.org/a#B", None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(reference.partial);
    assert!(core.check().unwrap_or_else(|e| panic!("{e}")).partial);

    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let source = core.view_source(a).unwrap_or_else(|e| panic!("{e}"));
    assert!(!source.partial);
    assert_eq!(source.text, A_TTL);
    assert!(source.editable && source.reason.is_none());
    assert!(
        !core
            .view_ontology(a)
            .unwrap_or_else(|e| panic!("{e}"))
            .partial
    );
    let entity = core
        .view_entity("http://example.org/a#B")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!entity.partial);
    assert!(!core.check().unwrap_or_else(|e| panic!("{e}")).partial);
}

#[test]
fn attaching_a_source_sends_an_event() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let events = core.subscribe();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let loaded = model_events(&events);
    assert!(
        loaded.iter().all(|e| !e.documents_added.is_empty()),
        "{loaded:?}"
    );

    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let texts = model_events(&events);
    let mut docs: Vec<DocId> = texts
        .iter()
        .flat_map(|e| e.texts.iter().copied().map(DocId::from))
        .collect();
    docs.sort();
    let mut all: Vec<DocId> = info.documents.iter().map(|d| d.id).collect();
    all.sort();
    assert_eq!(docs, all, "one text per document: {texts:?}");
    for event in &texts {
        assert!(event.revision > info.revision);
        assert!(event.changed_iris.is_empty() && event.axioms.added.is_empty());
        // Partial views load anew.
        assert!(event.rerender);
    }
    // The view names the revision of the last text.
    let last = texts.iter().map(|e| e.revision).max();
    let a = core
        .view_source(doc(&info, "a.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(Some(a.version), last);
}

#[test]
fn source_view_raises_the_priority_of_its_mapping() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let group = mapping_task(&core, &hold, "Map Source Texts", |_| true);
    assert!(
        !group.cancellable,
        "mapping source texts cannot be cancelled"
    );
    assert_eq!(group.parent, None);
    let map_a = mapping_task(&core, &hold, "Map a.ttl", |_| true);
    assert_eq!(map_a.parent, Some(group.id));
    assert_eq!(map_a.priority, PriorityDto::Medium);

    core.view_source(doc(&info, "a.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    mapping_task(&core, &hold, "Map a.ttl", |t| {
        t.priority == PriorityDto::High
    });
    let map_b = mapping_task(&core, &hold, "Map b.ttl", |_| true);
    assert_eq!(map_b.priority, PriorityDto::Medium);
    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn command_waits_for_the_mapping_of_its_document() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let events = core.subscribe();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let a = doc(&info, "a.ttl");
    model_events(&events);

    let tx = TransactionDto {
        label: api::foreign("Set prefix"),
        commands: vec![CommandDto::SetPrefix {
            doc: a.into(),
            prefix: "ex".to_owned(),
            namespace: "http://example.org/ex#".to_owned(),
        }],
        expected: info.revision,
    };
    let applied = thread::scope(|scope| {
        let core = &core;
        let command = scope.spawn(move || core.execute(tx));
        // The command raises the mapping of its document and waits for it.
        mapping_task(core, &hold, "Map a.ttl", |t| {
            t.priority == PriorityDto::High
        });
        assert!(!command.is_finished());
        drop(hold);
        command
            .join()
            .unwrap_or_else(|_| panic!("the command panicked"))
    });
    let applied = applied.unwrap_or_else(|e| panic!("{e}"));
    assert!(applied.effect);
    // The text of the document came first; the command was written into it.
    let events = model_events(&events);
    let text = events
        .iter()
        .position(|e| e.label.english() == "Map Source Text" && e.texts.contains(&a.into()))
        .unwrap_or_else(|| panic!("no text event: {events:?}"));
    let command = events
        .iter()
        .position(|e| e.label.english() == "Set prefix")
        .unwrap_or_else(|| panic!("no command event: {events:?}"));
    assert!(text < command);
    let source = core.view_source(a).unwrap_or_else(|e| panic!("{e}"));
    assert!(source.text.contains("@prefix ex: <http://example.org/ex#>"));
}

#[test]
fn dropping_the_core_ends_held_mappings() {
    // Dropping the core while mappings are held ends them and returns.
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let hold = core.hold_source_mapping();
    open(&core, &folder.path);
    drop(core);
    drop(hold);
}

#[test]
fn task_events_name_the_mapping_group() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let events = core.subscribe();
    open(&core, &folder.path);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let mut group = None;
    let mut children = Vec::new();
    let start = Instant::now();
    while start.elapsed() < GUARD {
        let Ok(event) = events.recv_timeout(Duration::from_millis(200)) else {
            break;
        };
        if let Event::TaskProgress(TaskEventDto::Queued { status }) = event {
            if status.title.english() == "Map Source Texts" {
                group = Some(status.id);
            } else if status.title.english().starts_with("Map ") {
                children.push(status);
            }
        }
    }
    let group = group.unwrap_or_else(|| panic!("no group"));
    assert_eq!(children.len(), 2);
    assert!(children.iter().all(|c| c.parent == Some(group)));
    assert!(core.tasks().tasks.is_empty(), "nothing left running");
}

#[test]
fn task_names_its_documents() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let events = core.subscribe();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let a = DocIdDto::from(doc(&info, "a.ttl"));
    let b = DocIdDto::from(doc(&info, "b.ttl"));

    // The group names all documents it maps, each task its own. A task is listed a moment
    // before its documents are named (`TaskDocs::set`), so wait for them.
    let named = |t: &TaskStatusDto| !t.docs.is_empty();
    let group = mapping_task(&core, &hold, "Map Source Texts", named);
    let mut docs = group.docs.clone();
    docs.sort_by_key(|d| d.0);
    let mut all = vec![a, b];
    all.sort_by_key(|d| d.0);
    assert_eq!(docs, all);
    assert_eq!(mapping_task(&core, &hold, "Map a.ttl", named).docs, vec![a]);
    assert_eq!(mapping_task(&core, &hold, "Map b.ttl", named).docs, vec![b]);

    // The events say so too once the tasks run.
    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let mut named = false;
    while let Ok(event) = events.recv_timeout(Duration::from_millis(200)) {
        // A change may come before the task's documents are named (`TaskDocs::set`, as above); once named, it is
        // `a.ttl` alone.
        if let Event::TaskProgress(TaskEventDto::Changed { status }) = event
            && status.title.english() == "Map a.ttl"
            && !status.docs.is_empty()
        {
            assert_eq!(status.docs, vec![a]);
            named = true;
        }
    }
    assert!(named, "no change of `Map a.ttl`");
}

#[test]
fn index_kept_while_source_texts_arrive() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let events = core.subscribe();
    let hold = core.hold_source_mapping();
    open(&core, &folder.path);
    let before = core
        .entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    // The texts raised the revision but changed no document: the index is the same, for the newer revision.
    let after = core
        .entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(after.revision > before.revision);
    assert_eq!(after.kinds, before.kinds);
    assert!(core.wait_for_task_events(), "task events forwarded");
    let built = events
        .try_iter()
        .filter(|event| {
            matches!(event, Event::TaskProgress(TaskEventDto::Queued { status }) if status.title.english() == "Index Entities")
        })
        .count();
    assert_eq!(built, 1, "the index is built once");
}

/// The first event in `events` with label `label`, waiting up to [`GUARD`].
fn event_labeled(events: &Receiver<Event>, label: &str) -> ModelChanged {
    let start = Instant::now();
    while start.elapsed() < GUARD {
        if let Ok(Event::ModelChanged(changed)) = events.recv_timeout(Duration::from_millis(50))
            && changed.label.english() == label
        {
            return changed;
        }
    }
    panic!("no event `{label}`")
}

/// Waits up to [`GUARD`] until no task runs any more.
fn until_idle(core: &Core) {
    let start = Instant::now();
    while !core.tasks().tasks.is_empty() {
        assert!(start.elapsed() < GUARD, "tasks left: {:?}", core.tasks());
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn close_stops_mapping_and_releases_waiting_commands() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let a = doc(&info, "a.ttl");
    let tx = TransactionDto {
        label: api::foreign("Set prefix"),
        commands: vec![CommandDto::SetPrefix {
            doc: a.into(),
            prefix: "ex".to_owned(),
            namespace: "http://example.org/ex#".to_owned(),
        }],
        expected: info.revision,
    };
    let result = thread::scope(|scope| {
        let core = &core;
        let command = scope.spawn(move || core.execute(tx));
        mapping_task(core, &hold, "Map a.ttl", |t| {
            t.priority == PriorityDto::High
        });
        assert!(!command.is_finished());
        // The hold stays: closing waits neither for the mappings nor for what they wait for.
        core.close_project(&CloseOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
        command
            .join()
            .unwrap_or_else(|_| panic!("the command panicked"))
    });
    assert!(matches!(result, Err(ApiError::NoProject)), "{result:?}");
    // The mappings of the closed project stop at their next stage, also while held.
    until_idle(&core);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    drop(hold);
}

#[test]
fn mapping_finished_after_close_is_discarded() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let events = core.subscribe();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    mapping_task(&core, &hold, "Map a.ttl", |_| true);
    let closed = core
        .close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    drop(hold);
    until_idle(&core);
    let after = model_events(&events);
    let close = after
        .iter()
        .position(|e| e.label.english().starts_with("Close "))
        .unwrap_or_else(|| panic!("no close event: {after:?}"));
    assert!(
        after[close..].iter().all(|e| e.texts.is_empty()),
        "no text after closing: {after:?}"
    );
    assert_eq!(core.snapshots().latest().revision(), closed.into());
    assert!(core.snapshots().latest().documents().next().is_none());
    assert!(matches!(
        core.view_source(doc(&info, "a.ttl")),
        Err(ApiError::NoProject)
    ));
}

#[test]
fn close_releases_documents() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder.path);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let a = doc(&info, "a.ttl");
    // Fill the caches of the core: entity places, source bases, imports for input; and the undo stack.
    core.view_entity("http://example.org/a#B")
        .unwrap_or_else(|e| panic!("{e}"));
    let opened = core
        .open_source(a, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let source = &opened.view;
    let input = core
        .input_text(
            api::source::InputDto {
                editor: opened.editor,
                seq: 1,
                base: source.version,
                edits: vec![api::source::TextEditDto {
                    from: 0,
                    to: 0,
                    text: "# edited\n".to_owned(),
                }],
            },
            "main",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(input.applied, "{input:?}");
    let documents: Vec<std::sync::Weak<_>> = info
        .documents
        .iter()
        .filter_map(|d| {
            core.snapshots()
                .latest()
                .document(d.id)
                .map(std::sync::Arc::downgrade)
        })
        .collect();
    assert_eq!(documents.len(), info.documents.len());
    core.close_project(&CloseOptions {
        discard_unsaved: true,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    until_idle(&core);
    let alive: Vec<_> = documents.iter().map(|weak| weak.strong_count()).collect();
    assert!(
        documents.iter().all(|weak| weak.upgrade().is_none()),
        "the core holds no document of the closed project: {alive:?} {:?}",
        info.documents
    );
}

#[test]
fn close_during_open_returns_at_once_and_drops_the_project() {
    let server = slow_server(B_TTL, Duration::from_secs(3));
    let url = server.url("/b");
    let a = A_TTL.replace("http://example.org/b>", &format!("{url}>"));
    let slow = project(&[("a.ttl", &a)]);
    let other = project(&[("b.ttl", B_TTL)]);
    let core = core();
    let events = core.subscribe();
    thread::scope(|scope| {
        let core = &core;
        let path = slow.path.clone();
        let opening = scope.spawn(move || core.open_project(&path, &options(&path, false)));
        task(core, &format!("Fetch {url}"), |t| {
            t.state == TaskStateDto::Running
        });
        // Before it asks the server, a cancelled fetch ends at once.
        while server.requests().is_empty() {
            thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        core.close_project(&CloseOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "closing returns at once"
        );
        assert!(matches!(core.check(), Err(ApiError::NoProject)));
        // The next project opens while the old one winds down.
        let info = open(core, &other.path);
        assert!(!opening.is_finished(), "the fetch still runs");
        let result = opening
            .join()
            .unwrap_or_else(|_| panic!("the opening panicked"));
        assert!(matches!(result, Err(ApiError::Cancelled)), "{result:?}");
        // Only the other project is open.
        let ids: Vec<DocId> = core
            .snapshots()
            .latest()
            .documents()
            .map(|d| d.id())
            .collect();
        assert_eq!(ids, vec![doc(&info, "b.ttl")]);
        core.view_entity("http://example.org/b#C")
            .unwrap_or_else(|e| panic!("{e}"));
    });
    let added: Vec<ModelChanged> = model_events(&events)
        .into_iter()
        .filter(|e| !e.documents_added.is_empty())
        .collect();
    assert_eq!(
        added.len(),
        1,
        "the cancelled project never reached the writer: {added:?}"
    );
}

#[test]
fn opening_a_missing_file_reports_a_failed_task_group() {
    let folder = common::folder();
    let core = core();
    let events = core.subscribe();
    let missing = folder.path.join("missing.ttl");
    assert!(matches!(
        core.open_project(&missing, &options(&folder.path, true)),
        Err(ApiError::Open(_))
    ));
    assert!(core.wait_for_task_events());
    let mut events = events.try_iter();
    let group = events
        .find_map(|event| match event {
            Event::TaskProgress(TaskEventDto::Queued { status }) if status.parent.is_none() => {
                Some(status.id)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing open group"));
    let end = events
        .find_map(|event| match event {
            Event::TaskProgress(TaskEventDto::Finished { id, end }) if id == group => Some(end),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing group completion"));
    assert!(
        matches!(end, api::dto::TaskEndDto::Failed { .. }),
        "failed opening must end the group as failed: {end:?}"
    );
}

#[test]
fn open_replace_failure_leaves_no_project() {
    let first = project(&[("b.ttl", B_TTL)]);
    let server = slow_server(B_TTL, Duration::from_secs(3));
    let url = server.url("/b");
    let a = A_TTL.replace("http://example.org/b>", &format!("{url}>"));
    let slow = project(&[("a.ttl", &a)]);
    let core = core();
    let events = core.subscribe();
    open(&core, &first.path);
    let result = thread::scope(|scope| {
        let core = &core;
        let path = slow.path.clone();
        let opening = scope.spawn(move || {
            core.open_project(
                &path,
                &OpenOptions {
                    replace: true,
                    ..options(&path, false)
                },
            )
        });
        let fetch = task(core, &format!("Fetch {url}"), |t| {
            t.state == TaskStateDto::Running
        });
        let group = fetch
            .parent
            .unwrap_or_else(|| panic!("the fetch has no group"));
        core.cancel_task(group.into())
            .unwrap_or_else(|e| panic!("{e}"));
        opening
            .join()
            .unwrap_or_else(|_| panic!("the opening panicked"))
    });
    assert!(matches!(result, Err(ApiError::Cancelled)), "{result:?}");
    // The first project was closed before the other one loaded.
    let closed = event_labeled(
        &events,
        &format!("Close {}", first.path.file_name().unwrap_or("")),
    );
    assert!(!closed.documents_removed.is_empty());
    assert!(matches!(core.check(), Err(ApiError::NoProject)));
    assert!(core.snapshots().latest().documents().next().is_none());
}

#[test]
fn two_cores_are_independent() {
    let a = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let b = project(&[("b.ttl", B_TTL)]);
    let first = core();
    let second = core();
    let hold = first.hold_source_mapping();
    open(&first, &a.path);
    open(&second, &b.path);
    second.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    // Ending a core (closing its window) does not hang on its held mappings, nor touch the other core.
    let (done, ended) = std::sync::mpsc::channel();
    thread::spawn(move || {
        drop(first);
        let _ = done.send(());
    });
    ended
        .recv_timeout(GUARD)
        .unwrap_or_else(|_| panic!("the core does not end"));
    drop(hold);
    second
        .view_entity("http://example.org/b#C")
        .unwrap_or_else(|e| panic!("{e}"));
    second
        .close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(second.check(), Err(ApiError::NoProject)));
}

/// While its text is mapped, a document in view gets colors from the blocks around the part it shows, marked as
/// provisional; once mapped, the same colors come from the whole tree.
#[test]
fn pending_document_is_coloured_in_view() {
    let ofn = "Prefix(:=<http://example.org/f#>)
Ontology(<http://example.org/f>
Declaration(Class(:A))
               SubClassOf(:A
    ObjectSomeValuesFrom(:p :A))
)
";
    let rdf = "<?xml version=\"1.0\"?>
<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"                xmlns:owl=\"http://www.w3.org/2002/07/owl#\">
<owl:Ontology rdf:about=\"http://example.org/r\"/>
               <owl:Class rdf:about=\"http://example.org/r#A\"/>
</rdf:RDF>
";
    for (name, text) in [("a.ttl", A_TTL), ("f.ofn", ofn), ("r.owl", rdf)] {
        let folder = project(&[(name, text)]);
        let core = core();
        let hold = core.hold_source_mapping();
        let info = open(&core, &folder.path);
        let a = doc(&info, name);
        let len = text.encode_utf16().count();
        let provisional = core
            .source_decorations(a, 0, len)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(provisional.provisional);
        assert!(!provisional.highlights.is_empty());
        drop(hold);
        core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
        let mapped = core
            .source_decorations(a, 0, len)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!mapped.provisional);
        assert_eq!(provisional.highlights, mapped.highlights);
    }
}

/// A part in the middle of a text with CRLF and characters above U+FFFF gets the colors the mapped text has there;
/// once the project is closed, the pending text is gone with it.
#[test]
fn provisional_colours_of_a_part_equal_the_mapped_ones() {
    let mut text = String::from(
        "@prefix : <http://example.org/a#> .\r\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\r\n",
    );
    for i in 0..200 {
        text.push_str(&format!(
            ":C{i} rdfs:label \"\u{1F600} {i}\" ;\r\n    rdfs:comment \"x . y\" .\r\n"
        ));
    }
    let folder = project(&[("a.ttl", &text)]);
    let core = core();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let a = doc(&info, "a.ttl");
    let len = text.encode_utf16().count();
    let (from, to) = (len / 2, len / 2 + 300);
    let provisional = core
        .source_decorations(a, from, to)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(provisional.provisional);
    assert!(!provisional.highlights.is_empty());
    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let mapped = core
        .source_decorations(a, from, to)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!mapped.provisional);
    assert_eq!(provisional.highlights, mapped.highlights);

    let core = self::core();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let a = doc(&info, "a.ttl");
    core.close_project(&api::CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(core.source_decorations(a, 0, 10).is_err());
    drop(hold);
}

/// A part far into a large text being mapped is not colored at once: the request answers without colors at once and
/// a task finds the block starts; once it says so, the colors come, the mapped text's own. A request while it runs
/// answers at once too.
#[test]
fn provisional_colours_far_into_a_large_text_come_from_a_task() {
    let mut text = String::from("@prefix : <http://example.org/a#> .\n");
    let mut i = 0;
    while text.len() < 3 * 512 * 1024 {
        text.push_str(&format!(":C{i} :p \"x . y\" ; :q :D{i} .\n"));
        i += 1;
    }
    let folder = project(&[("a.ttl", &text)]);
    let core = core();
    let events = core.subscribe();
    let hold = core.hold_source_mapping();
    let info = open(&core, &folder.path);
    let a = doc(&info, "a.ttl");
    let len = text.encode_utf16().count();
    let (from, to) = (len - 400, len);
    let first = core
        .source_decorations(a, from, to)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(first.provisional);
    assert!(first.highlights.is_empty());
    let again = core
        .source_decorations(a, from, to)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(again.highlights.is_empty());
    let start = Instant::now();
    loop {
        let event = events
            .recv_timeout(Duration::from_secs(60))
            .unwrap_or_else(|e| panic!("no colors after {:?}: {e}", start.elapsed()));
        if let Event::ProvisionalColors(colors) = event
            && colors.doc == a.into()
        {
            break;
        }
    }
    let provisional = core
        .source_decorations(a, from, to)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(provisional.provisional);
    assert!(!provisional.highlights.is_empty());
    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let mapped = core
        .source_decorations(a, from, to)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!mapped.provisional);
    assert_eq!(provisional.highlights, mapped.highlights);
}

const CATALOG_B: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/b" uri="../lib/b.ttl"/>
</catalog>
"#;

/// A project with `a.ttl`, which imports `b.ttl` from a folder outside the project: read-only.
fn project_with_read_only_import() -> (Folder, camino::Utf8PathBuf) {
    let made = common::folder();
    let project = made.path.join("project");
    let lib = made.path.join("lib");
    for (dir, name, text) in [
        (&project, "a.ttl", A_TTL),
        (&project, "catalog-v001.xml", CATALOG_B),
        (&lib, "b.ttl", B_TTL),
    ] {
        fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{dir}: {e}"));
        fs::write(dir.join(name), text).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    (made, project)
}

/// The documents whose source text arrived in `events` so far.
fn mapped_docs(events: &Receiver<Event>) -> Vec<DocId> {
    model_events(events)
        .iter()
        .flat_map(|e| e.texts.iter().copied().map(DocId::from))
        .collect()
}

/// Waits up to [`GUARD`] until the source texts of all `docs` arrived in `events`, in any order; returns every
/// document whose text arrived meanwhile.
fn until_mapped(events: &Receiver<Event>, docs: &[DocId]) -> Vec<DocId> {
    let mut seen = Vec::new();
    let start = Instant::now();
    while start.elapsed() < GUARD {
        match events.recv_timeout(Duration::from_millis(50)) {
            Ok(Event::ModelChanged(changed)) => {
                seen.extend(changed.texts.iter().copied().map(DocId::from));
                if docs.iter().all(|doc| seen.contains(doc)) {
                    return seen;
                }
            }
            Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("the core is gone"),
        }
    }
    panic!("no source text for all of {docs:?}, only {seen:?}");
}

#[test]
fn read_only_import_is_mapped_once_shown() {
    let (_folder, project) = project_with_read_only_import();
    let core = core();
    let events = core.subscribe();
    let info = open(&core, &project);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    let mut seen = until_mapped(&events, &[a]);
    until_idle(&core);
    seen.extend(mapped_docs(&events));
    assert!(!seen.contains(&b), "the editable document only");
    // Not shown, not waited for: views that read it are complete.
    let view = core
        .view_entity("http://example.org/b#C")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!view.partial);
    assert!(
        !core
            .view_ontology(a)
            .unwrap_or_else(|e| panic!("{e}"))
            .partial
    );

    // Shown: mapped first.
    let hold = core.hold_source_mapping();
    core.view_ontology(b).unwrap_or_else(|e| panic!("{e}"));
    mapping_task(&core, &hold, "Map b.ttl", |t| {
        t.priority == PriorityDto::High
    });
    drop(hold);
    until_mapped(&events, &[b]);
    assert!(
        !core
            .view_source(b)
            .unwrap_or_else(|e| panic!("{e}"))
            .partial
    );
}

#[test]
fn read_only_import_is_mapped_when_a_command_or_the_caller_waits() {
    let (_folder, project) = project_with_read_only_import();
    let core = core();
    let info = open(&core, &project);
    let b = doc(&info, "b.ttl");
    until_idle(&core);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let source = core.view_source(b).unwrap_or_else(|e| panic!("{e}"));
    assert!(!source.partial && !source.text.is_empty());
}

#[test]
fn read_only_import_is_mapped_in_the_background_if_the_setting_says_so() {
    let (folder, project) = project_with_read_only_import();
    let user = folder.path.join("settings.toml");
    fs::write(&user, "[load]\nmap_read_only_on_demand = false\n").unwrap_or_else(|e| panic!("{e}"));
    let core = Core::with(api::CoreOptions {
        user_settings: api::UserSettings::at(user),
        ..api::CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    let info = open(&core, &project);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    // Nobody shows or waits for either.
    until_mapped(&events, &[a, b]);
}

#[test]
fn a_mapping_put_off_cannot_be_cancelled_once_someone_waits() {
    let (_folder, project) = project_with_read_only_import();
    let core = core();
    let info = open(&core, &project);
    let b = doc(&info, "b.ttl");
    until_idle(&core);
    let hold = core.hold_source_mapping();
    core.view_source(b).unwrap_or_else(|e| panic!("{e}"));
    let map = mapping_task(&core, &hold, "Map b.ttl", |_| true);
    assert!(!map.cancellable);
    assert!(
        core.cancel_task(map.id.into()).is_err(),
        "whoever waits for the text would wait forever"
    );
    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn closing_drops_a_mapping_put_off() {
    let (_folder, project) = project_with_read_only_import();
    let core = core();
    let events = core.subscribe();
    let info = open(&core, &project);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    until_mapped(&events, &[a]);
    until_idle(&core);
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    // Nothing waits for it, and its mapping never starts.
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert!(core.view_source(b).is_err());
    until_idle(&core);
    assert!(core.wait_for_task_events(), "task events forwarded");
    let started = events.try_iter().any(|event| {
        matches!(event, Event::TaskProgress(TaskEventDto::Queued { status }) if status.title.english() == "Map b.ttl")
    });
    assert!(!started);
}

/// The source text of `doc`, whose mapping failed, stays to be read: with its colors, its reason and no way to change it.
fn assert_kept_as_read(core: &Core, doc: DocId, text: &str) {
    let opened = core
        .open_source(doc, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let view = opened.view;
    assert_eq!(
        (view.text.as_str(), view.partial, view.editable),
        (text, false, false)
    );
    assert_eq!(view.language.as_deref(), Some("turtle"));
    let reason = view.reason.unwrap_or_else(|| panic!("no reason"));
    assert_eq!(
        reason.english(),
        "The source text could not be prepared: the source text does not parse; the document cannot be changed"
    );
    let colors = core
        .source_decorations(doc, 0, text.len())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(colors.version, view.version);
    assert!(!colors.highlights.is_empty());
    let typed = core.input_text(
        InputDto {
            editor: opened.editor,
            seq: 1,
            base: view.version,
            edits: vec![TextEditDto {
                from: 0,
                to: 0,
                text: "x".to_owned(),
            }],
        },
        "main",
    );
    assert!(!typed.is_ok_and(|typed| typed.applied));
}

#[test]
fn a_source_that_cannot_be_mapped_is_told_and_stays_as_read() {
    let (_folder, project) = project_with_read_only_import();
    let core = core();
    let windows = [core.subscribe(), core.subscribe()];
    let failing = core.fail_source_mapping();
    let info = open(&core, &project);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    for events in &windows {
        until_mapped(events, &[a]);
    }
    assert_kept_as_read(&core, a, A_TTL);

    // Read-only: mapped only once it shows, when nothing else goes on any more.
    until_idle(&core);
    for events in &windows {
        assert!(!mapped_docs(events).contains(&b));
    }
    core.open_source(b, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    for events in &windows {
        until_mapped(events, &[b]);
    }
    assert_kept_as_read(&core, b, B_TTL);

    // Read again, it has another chance; the text before is gone.
    drop(failing);
    let file = project.join("a.ttl");
    let text = format!("{A_TTL}\n:D a owl:Class .\n");
    assert_eq!(fs::read_to_string(&file).ok().as_deref(), Some(A_TTL));
    fs::write(&file, &text).unwrap_or_else(|e| panic!("{e}"));
    core.reload(&[file], &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    loop {
        let view = core.view_source(a).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(view.text, text);
        if view.editable {
            break;
        }
        assert!(view.partial && start.elapsed() < GUARD, "{view:?}");
        thread::sleep(Duration::from_millis(5));
    }
}
