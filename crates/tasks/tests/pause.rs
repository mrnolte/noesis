//! Low-priority tasks pause while the user works.

use std::time::Duration;

use tasks::{DEFAULT_IDLE, Outcome, TaskKind, TaskState};

mod common;

use common::*;

#[test]
fn low_priority_tasks_pause_on_input_and_resume() {
    assert_eq!(DEFAULT_IDLE, Duration::from_millis(500));
    let (manager, clock) = manager(1, 1);
    assert_eq!(manager.idle(), DEFAULT_IDLE);
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Index", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.started();

    manager.user_input();
    ctl.send(Action::Checkpoint);
    events.until_state(handle.id(), TaskState::Paused);
    assert_eq!(handle.status().unwrap().state, TaskState::Paused);

    clock.advance(Duration::from_millis(499));
    assert_eq!(handle.status().unwrap().state, TaskState::Paused);

    clock.advance(Duration::from_millis(1));
    assert_eq!(ctl.next(), Ack::Done);
    events.until_state(handle.id(), TaskState::Running);
    assert_eq!(handle.status().unwrap().state, TaskState::Running);
    ctl.finish(1);
    assert!(matches!(handle.wait(), Outcome::Done(v) if *v == 1));
}

#[test]
fn no_pause_once_idle() {
    let (manager, clock) = manager(1, 1);
    let (task, ctl) = scripted("Index", TaskKind::Index);
    manager.submit(task);
    ctl.started();
    manager.user_input();
    clock.advance(DEFAULT_IDLE);
    assert!(ctl.checkpoint());
    ctl.finish(0);
}

#[test]
fn new_input_extends_pause() {
    let (manager, clock) = manager(1, 1);
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Index", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.started();

    manager.user_input();
    ctl.send(Action::Checkpoint);
    events.until_state(handle.id(), TaskState::Paused);
    clock.advance(Duration::from_millis(300));
    manager.user_input();
    clock.advance(Duration::from_millis(300));
    assert_eq!(handle.status().unwrap().state, TaskState::Paused);
    clock.advance(Duration::from_millis(200));
    assert_eq!(ctl.next(), Ack::Done);
    ctl.finish(0);
}

#[test]
fn idle_is_configurable() {
    let (manager, clock) = manager(1, 1);
    manager.set_idle(Duration::from_secs(2));
    assert_eq!(manager.idle(), Duration::from_secs(2));
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Index", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.started();

    manager.user_input();
    ctl.send(Action::Checkpoint);
    events.until_state(handle.id(), TaskState::Paused);
    clock.advance(DEFAULT_IDLE);
    assert_eq!(handle.status().unwrap().state, TaskState::Paused);
    clock.advance(Duration::from_millis(1500));
    assert_eq!(ctl.next(), Ack::Done);
    ctl.finish(0);
}

#[test]
fn higher_priorities_do_not_pause() {
    let (manager, _clock) = manager(2, 1);
    let (task, medium_ctl) = scripted("Classify", TaskKind::Reasoning);
    manager.submit(task);
    let (task, high_ctl) = scripted("Rename", TaskKind::Refactoring);
    manager.submit(task);
    medium_ctl.started();
    high_ctl.started();

    manager.user_input();
    assert!(medium_ctl.checkpoint());
    assert!(high_ctl.checkpoint());
    medium_ctl.finish(0);
    high_ctl.finish(0);
}

#[test]
fn raised_priority_resumes_paused_task() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Index", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.started();
    manager.user_input();
    ctl.send(Action::Checkpoint);
    events.until_state(handle.id(), TaskState::Paused);

    assert!(handle.set_priority(tasks::Priority::Medium));
    assert_eq!(ctl.next(), Ack::Done);
    ctl.finish(0);
}

#[test]
fn cancel_wakes_paused_task() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Index", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.started();
    manager.user_input();
    ctl.send(Action::Checkpoint);
    events.until_state(handle.id(), TaskState::Paused);

    assert!(handle.cancel());
    assert_eq!(ctl.next(), Ack::Cancelled);
    assert!(matches!(handle.wait(), Outcome::Cancelled));
}

#[test]
fn paused_time_excluded_from_eta() {
    let (manager, clock) = manager(1, 1);
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Index", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.started();

    clock.advance(Duration::from_secs(1));
    manager.user_input();
    ctl.send(Action::Checkpoint);
    events.until_state(handle.id(), TaskState::Paused);
    clock.advance(Duration::from_secs(3));
    assert_eq!(ctl.next(), Ack::Done);

    // Four seconds since start, three of them paused: one active second for half the work.
    ctl.act(Action::Progress(0.5));
    assert_eq!(handle.status().unwrap().eta, Some(Duration::from_secs(1)));
    ctl.finish(0);
}

#[test]
fn system_clock_resumes_on_its_own() {
    let manager = tasks::TaskManager::with_config(tasks::Config {
        compute_threads: 1,
        io_threads: 1,
        idle: Duration::from_millis(20),
        ..tasks::Config::default()
    })
    .unwrap();
    let (task, ctl) = scripted("Index", TaskKind::Index);
    let handle = manager.submit(task);
    ctl.started();
    manager.user_input();
    assert!(ctl.checkpoint());
    ctl.finish(0);
    assert!(matches!(handle.wait(), Outcome::Done(_)));
}

#[test]
fn a_paused_task_leaves_its_thread_to_more_important_work() {
    for threads in [1, 3] {
        let (manager, clock) = manager(threads, 1);
        let events = Events::of(&manager);
        // Every thread of the pool runs an index, which pauses on input.
        let indexes: Vec<_> = (0..threads)
            .map(|_| {
                let (task, ctl) = scripted("Index", TaskKind::Index);
                let handle = manager.submit(task);
                ctl.started();
                (handle, ctl)
            })
            .collect();
        manager.user_input();
        for (handle, ctl) in &indexes {
            ctl.send(Action::Checkpoint);
            events.until_state(handle.id(), TaskState::Paused);
        }
        // Without the clock moving on: the pause does not hold up what the user waits for.
        let (task, ctl) = scripted("Rename", TaskKind::Refactoring);
        let urgent = manager.submit(task);
        ctl.started();
        ctl.finish(7);
        assert!(matches!(urgent.wait(), Outcome::Done(v) if *v == 7));
        // Another index waits until a thread of the pool is free of pausing work.
        let (task, later) = scripted("Index", TaskKind::Index);
        let queued = manager.submit(task);
        assert_eq!(queued.status().unwrap().state, TaskState::Queued);
        clock.advance(DEFAULT_IDLE);
        for (handle, ctl) in indexes {
            assert_eq!(ctl.next(), Ack::Done);
            ctl.finish(1);
            assert!(matches!(handle.wait(), Outcome::Done(_)));
        }
        later.started();
        later.finish(2);
        assert!(matches!(queued.wait(), Outcome::Done(v) if *v == 2));
    }
}
