//! Opening a project in a task group: progress, step and cancellation.

mod common;

use std::sync::mpsc::Receiver;
use std::time::Duration;

use camino::Utf8Path;
use common::{Folder, ontology};
use resolver::{OpenError, ProjectOptions, WebOptions, open};
use tasks::{Progress, TaskEvent, TaskKind, TaskManager, TaskState};
use testkit::http::{Reply, Server};

fn options(cache: &Utf8Path, offline: bool) -> ProjectOptions {
    ProjectOptions {
        excluded: Default::default(),
        web: WebOptions {
            offline,
            timeout: Duration::from_secs(10),
            ..WebOptions::default()
        },
        cache: Some(cache.to_owned()),
    }
}

fn manager() -> TaskManager {
    TaskManager::new().unwrap_or_else(|e| panic!("task manager: {e}"))
}

fn drain(events: &Receiver<TaskEvent>) -> Vec<TaskEvent> {
    events.try_iter().collect()
}

#[test]
fn open_reports_progress_in_its_group() {
    let f = Folder::new();
    f.write("a.ttl", &ontology("http://e/a", &["http://e/b"]));
    f.write("lib/b.ttl", &ontology("http://e/b", &[]));
    let tasks = manager();
    let events = tasks.subscribe();
    let group = tasks.group("Open f", TaskKind::Load, true);
    let project = open(&f.path, &options(&f.path.join(".cache"), true), &group)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(project.documents.len(), 2);
    // Every file loads as a child of the group; the group's progress follows them, full only once the caller closes
    // the group.
    let status = group.status().unwrap_or_else(|| panic!("the group runs"));
    assert!(
        matches!(status.progress, Progress::Determinate(p) if p > 0.5 && p < 1.0),
        "{:?}",
        status.progress
    );
    let events = drain(&events);
    let children: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            TaskEvent::Queued(s) if s.parent == Some(group.id()) => Some(s.title.to_string()),
            _ => None,
        })
        .collect();
    assert!(children.contains(&"Load a.ttl".to_owned()), "{children:?}");
    assert!(children.contains(&"Load b.ttl".to_owned()), "{children:?}");
    let orphans = events
        .iter()
        .any(|e| matches!(e, TaskEvent::Queued(s) if s.parent.is_none() && s.id != group.id()));
    assert!(!orphans, "every task of opening is in the group");
    let steps = events.iter().any(|e| {
        matches!(e, TaskEvent::Changed(s) if s.id == group.id()
            && s.step.as_deref().is_some_and(|step| step.starts_with("Load ")))
    });
    assert!(steps, "the group shows the file it loads");
}

#[test]
fn cancelled_open_returns_cancelled() {
    let f = Folder::new();
    f.write("a.ttl", &ontology("http://e/a", &[]));
    let tasks = manager();
    let events = tasks.subscribe();
    let group = tasks.group("Open f", TaskKind::Load, true);
    assert!(group.cancel());
    let result = open(&f.path, &options(&f.path.join(".cache"), true), &group);
    assert!(matches!(result, Err(OpenError::Cancelled)), "{result:?}");
    let ran = drain(&events)
        .iter()
        .any(|e| matches!(e, TaskEvent::Changed(s) if s.id != group.id() && s.state == TaskState::Running));
    assert!(!ran, "no file loads in a cancelled group");
}

#[test]
fn open_cancelled_while_fetching_returns_cancelled() {
    let server = Server::start(|_| Reply {
        delay: Duration::from_millis(500),
        ..Reply::ok("text/turtle", &ontology("http://e/slow", &[]))
    });
    let f = Folder::new();
    f.write("a.ttl", &ontology("http://e/a", &[&server.url("/slow")]));
    let cache = Folder::new();
    let tasks = manager();
    let events = tasks.subscribe();
    let group = tasks.group("Open f", TaskKind::Load, true);
    let id = group.id();
    let result = std::thread::scope(|scope| {
        let tasks = &tasks;
        scope.spawn(move || {
            for event in events {
                if let TaskEvent::Changed(s) = event
                    && s.title.starts_with("Fetch ")
                    && s.state == TaskState::Running
                {
                    assert!(tasks.cancel(id));
                    return;
                }
            }
        });
        open(&f.path, &options(&cache.path, false), &group)
    });
    assert!(matches!(result, Err(OpenError::Cancelled)), "{result:?}");
}

#[test]
fn open_cancelled_while_a_body_comes_in_returns_before_its_end() {
    // The body takes a minute; a pause is far below the timeout.
    let (pause, pieces) = (Duration::from_millis(50), 1200);
    let body = ontology("http://e/slow", &[]) + &"# \n".repeat(pieces);
    let piece = body.len() / pieces;
    let server = Server::start(move |_| Reply {
        pieces: Some((piece, pause)),
        ..Reply::ok("text/turtle", &body)
    });
    let f = Folder::new();
    f.write("a.ttl", &ontology("http://e/a", &[&server.url("/slow")]));
    let cache = Folder::new();
    let tasks = manager();
    let group = tasks.group("Open f", TaskKind::Load, true);
    let id = group.id();
    let started = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        let (tasks, server) = (&tasks, &server);
        scope.spawn(move || {
            while server.requests().is_empty() {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(tasks.cancel(id));
        });
        open(&f.path, &options(&cache.path, false), &group)
    });
    assert!(matches!(result, Err(OpenError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(30));
}
