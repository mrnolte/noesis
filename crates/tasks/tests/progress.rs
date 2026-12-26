//! Status, progress and results of tasks.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use tasks::{Outcome, Priority, Progress, TaskEnd, TaskEvent, TaskKind, TaskState};

mod common;

use common::*;

#[test]
fn status_reports_title_progress_step_and_eta() {
    let (manager, clock) = manager(1, 1);
    let (task, ctl) = scripted("Classify acme-mfg", TaskKind::Reasoning);
    let handle = manager.submit(task);
    ctl.started();

    ctl.act(Action::Step("Load bfo-2020.owl"));
    clock.advance(Duration::from_secs(2));
    ctl.act(Action::Progress(0.25));

    let status = handle.status().unwrap();
    assert_eq!(status.id, handle.id());
    assert_eq!(status.title, "Classify acme-mfg");
    assert_eq!(status.kind, TaskKind::Reasoning);
    assert_eq!(status.priority, Priority::Medium);
    assert!(status.cancellable);
    assert_eq!(status.state, TaskState::Running);
    assert_eq!(status.progress, Progress::Determinate(0.25));
    assert_eq!(status.step.as_deref(), Some("Load bfo-2020.owl"));
    // Two seconds for a quarter: six more for the rest.
    assert_eq!(status.eta, Some(Duration::from_secs(6)));
    assert_eq!(manager.tasks(), vec![status]);

    ctl.finish(1);
    handle.wait();
    assert_eq!(handle.status(), None);
    assert!(manager.tasks().is_empty());
}

#[test]
fn indeterminate_progress_has_no_eta() {
    let (manager, clock) = manager(1, 1);
    let (task, ctl) = scripted("Resolve imports", TaskKind::Load);
    let handle = manager.submit(task);
    ctl.started();
    assert_eq!(handle.status().unwrap().progress, Progress::Indeterminate);

    ctl.act(Action::Progress(0.5));
    ctl.act(Action::Indeterminate);
    clock.advance(Duration::from_secs(10));

    let status = handle.status().unwrap();
    assert_eq!(status.progress, Progress::Indeterminate);
    assert_eq!(status.eta, None);
    ctl.finish(1);
}

#[test]
fn eta_waits_for_five_percent_and_one_second() {
    let (manager, clock) = manager(1, 1);
    let (task, ctl) = scripted("Index", TaskKind::Reasoning);
    let (queued_task, _queued_ctl) = scripted("Queued", TaskKind::Reasoning);
    let handle = manager.submit(task);
    let queued = manager.submit(queued_task);
    ctl.started();

    clock.advance(Duration::from_millis(500));
    ctl.act(Action::Progress(0.5));
    assert_eq!(handle.status().unwrap().eta, None, "under one second");

    clock.advance(Duration::from_secs(2));
    ctl.act(Action::Progress(0.04));
    assert_eq!(handle.status().unwrap().eta, None, "under five percent");

    ctl.act(Action::Progress(0.05));
    assert!(handle.status().unwrap().eta.is_some());
    assert_eq!(queued.status().unwrap().eta, None, "not started");

    ctl.act(Action::Progress(1.5));
    let status = handle.status().unwrap();
    assert_eq!(status.progress, Progress::Determinate(1.0), "clamped");
    assert_eq!(status.eta, Some(Duration::ZERO));
    ctl.finish(1);
}

#[test]
fn progress_events_are_throttled() {
    let (manager, clock) = manager(1, 1);
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Index", TaskKind::Reasoning);
    let handle = manager.submit(task);
    ctl.started();

    ctl.act(Action::Progress(0.1));
    ctl.act(Action::Progress(0.2));
    clock.advance(Duration::from_millis(49));
    ctl.act(Action::Progress(0.3));
    clock.advance(Duration::from_millis(1));
    ctl.act(Action::Progress(0.4));
    ctl.act(Action::Step("Write index"));
    ctl.finish(1);
    handle.wait();

    let changes: Vec<(Progress, Option<tasks::Words>)> = events
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            TaskEvent::Changed(status) => Some((status.progress, status.step)),
            _ => None,
        })
        .collect();
    assert_eq!(
        changes,
        vec![
            (Progress::Indeterminate, None), // started
            (Progress::Determinate(0.1), None),
            (Progress::Determinate(0.4), None), // 50 ms after 0.1
            (Progress::Determinate(0.4), Some("Write index".into())), // steps are never throttled
        ]
    );
}

#[test]
fn status_between_throttled_events_is_current() {
    let (manager, _clock) = manager(1, 1);
    let (task, ctl) = scripted("Index", TaskKind::Reasoning);
    let handle = manager.submit(task);
    ctl.started();
    ctl.act(Action::Progress(0.1));
    ctl.act(Action::Progress(0.2));
    assert_eq!(
        handle.status().unwrap().progress,
        Progress::Determinate(0.2)
    );
    ctl.finish(1);
}

#[test]
fn partial_results_are_flagged_until_done() {
    let (manager, _clock) = manager(1, 1);
    let (task, ctl) = scripted("Index usages", TaskKind::Index);
    let handle = manager.submit(task);
    assert!(matches!(handle.outcome(), Outcome::Pending));
    ctl.started();
    assert!(matches!(handle.outcome(), Outcome::Pending));

    ctl.act(Action::Partial(1));
    assert!(matches!(handle.outcome(), Outcome::Partial(v) if *v == 1));
    ctl.act(Action::Partial(2));
    assert!(matches!(handle.outcome(), Outcome::Partial(v) if *v == 2));

    ctl.finish(3);
    assert!(matches!(handle.wait(), Outcome::Done(v) if *v == 3));
    assert!(matches!(handle.outcome(), Outcome::Done(v) if *v == 3));
}

#[test]
fn subscribers_are_notified_on_completion() {
    let (manager, _clock) = manager(1, 1);
    let first = Events::of(&manager);
    let second = Events::of(&manager);
    let (task, ctl) = scripted("Index usages", TaskKind::Index);
    let handle = manager.submit(task);
    let id = handle.id();
    ctl.started();
    ctl.act(Action::Partial(1));
    ctl.finish(2);

    for events in [&first, &second] {
        events.until(|event| *event == TaskEvent::Partial(id));
        let finished = events.until(|event| matches!(event, TaskEvent::Finished { .. }));
        assert_eq!(
            finished,
            TaskEvent::Finished {
                id,
                end: TaskEnd::Done
            }
        );
    }
    // Whoever reacts to `Finished` finds the result in place.
    assert!(matches!(handle.outcome(), Outcome::Done(v) if *v == 2));
}

#[test]
fn dropped_subscriber_does_not_disturb_others() {
    let (manager, _clock) = manager(1, 1);
    drop(manager.subscribe());
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Index", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.finish(1);
    let id = handle.id();
    events.until(|event| {
        *event
            == TaskEvent::Finished {
                id,
                end: TaskEnd::Done,
            }
    });
}

#[test]
fn events_sent_counts_what_a_subscriber_from_the_start_receives() {
    let (manager, _clock) = manager(1, 1);
    let events = manager.subscribe();
    assert_eq!(manager.events_sent(), 0);
    let (task, ctl) = scripted("Index Entities", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.started();
    ctl.act(Action::Step("Labels"));
    ctl.finish(1);
    handle.wait();
    // Events may still come from other threads; the count read first is what must have arrived.
    let sent = manager.events_sent();
    assert!(sent >= 2, "queued and finished at least");
    for n in 0..sent {
        if let Err(err) = events.recv_timeout(Duration::from_secs(10)) {
            panic!("event {n} of {sent} counted, not received: {err}");
        }
    }
}

/// A partial result that asks the manager for its tasks when it is freed.
struct Asks {
    manager: Arc<OnceLock<Weak<tasks::TaskManager>>>,
    freed: Sender<()>,
}

impl Drop for Asks {
    fn drop(&mut self) {
        if let Some(manager) = self.manager.get().and_then(Weak::upgrade) {
            let _ = manager.tasks();
        }
        let _ = self.freed.send(());
    }
}

struct Publishes(Asks, Asks);

impl tasks::Task for Publishes {
    type Output = Asks;
    fn title(&self) -> tasks::Words {
        "Index".into()
    }
    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }
    fn run(self: Box<Self>, ctx: &tasks::TaskCtx<Asks>) -> Result<Asks, tasks::TaskError> {
        let Publishes(first, last) = *self;
        ctx.publish_partial(first);
        // Replaces the first, which is freed.
        Ok(last)
    }
}

#[test]
fn a_replaced_partial_result_is_freed_outside_the_managers_locks() {
    let (manager, _clock) = manager(1, 1);
    let manager = Arc::new(manager);
    let slot = Arc::new(OnceLock::new());
    let _ = slot.set(Arc::downgrade(&manager));
    let (freed, was_freed) = mpsc::channel();
    let asks = || Asks {
        manager: Arc::clone(&slot),
        freed: freed.clone(),
    };
    let handle = manager.submit(Publishes(asks(), asks()));
    assert!(
        was_freed.recv_timeout(GUARD).is_ok(),
        "freeing the partial result waited for the manager"
    );
    assert!(matches!(handle.wait(), Outcome::Done(_)));
}
