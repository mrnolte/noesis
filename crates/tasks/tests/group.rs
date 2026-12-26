//! Task groups: caller-led work with weighted children.

use tasks::{Children, Outcome, Priority, Progress, TaskEnd, TaskEvent, TaskKind, TaskState};

mod common;

use common::*;

#[test]
fn group_reports_weighted_progress_and_step() {
    let (manager, _clock) = manager(1, 2);
    let events = Events::of(&manager);
    let group = manager.group("Open go", TaskKind::Load, true);
    let (small, small_ctl) = scripted("Load ro.owl", TaskKind::Load);
    let (large, large_ctl) = scripted("Load go-base.owl", TaskKind::Load);
    let small = group.submit(small, 1);
    let large = group.submit(large, 3);
    small_ctl.started();
    large_ctl.started();

    let status = group.status().unwrap();
    assert_eq!(status.title, "Open go");
    assert_eq!(status.parent, None);
    assert_eq!(status.state, TaskState::Running);
    assert_eq!(status.progress, Progress::Determinate(0.0));
    // The largest running child supplies the step.
    assert_eq!(status.step.as_deref(), Some("Load go-base.owl"));
    assert_eq!(status.children, Some(Children { ended: 0, count: 2 }));
    assert_eq!(small.status().unwrap().parent, Some(group.id()));
    assert_eq!(large.status().unwrap().parent, Some(group.id()));

    small_ctl.finish(1);
    small.wait();
    let status = group.status().unwrap();
    assert_eq!(status.progress, Progress::Determinate(0.25));
    assert_eq!(status.step.as_deref(), Some("Load go-base.owl"));
    assert_eq!(status.children, Some(Children { ended: 1, count: 2 }));

    large_ctl.finish(2);
    large.wait();
    // More children may still join until the caller closes the group: the last one does not fill it.
    let Progress::Determinate(after) = group.status().unwrap().progress else {
        panic!("determinate");
    };
    assert!(after > 0.25 && after < 1.0, "{after}");

    // The caller ends the group; its own steps come first.
    group.step("Resolve imports");
    assert_eq!(
        group.status().unwrap().step.as_deref(),
        Some("Resolve imports")
    );
    let id = group.id();
    group.finish();
    events.until(|e| matches!(e, TaskEvent::Finished { id: i, end: TaskEnd::Done } if *i == id));
    assert!(manager.tasks().is_empty());
}

#[test]
fn group_progress_never_decreases() {
    // As when opening acme-mfg: a file loads, then the imports found in it join, then theirs.
    let (manager, _clock) = manager(1, 4);
    let group = manager.group("Open acme-mfg", TaskKind::Load, true);
    let fraction = || match group.status().unwrap().progress {
        Progress::Determinate(f) => f,
        Progress::Indeterminate => 0.0,
    };
    let mut seen = vec![fraction()];
    let mut run = |weights: &[u64]| {
        let started: Vec<_> = weights
            .iter()
            .map(|w| {
                let (task, ctl) = scripted("Load", TaskKind::Load);
                (group.submit(task, *w), ctl)
            })
            .collect();
        for (handle, ctl) in started {
            ctl.started();
            ctl.finish(0);
            handle.wait();
            seen.push(fraction());
        }
    };
    run(&[5]);
    run(&[3, 1, 8]);
    run(&[2]);
    for pair in seen.windows(2) {
        assert!(pair[1] >= pair[0], "goes back: {seen:?}");
    }
    assert!(
        seen.iter().all(|f| *f < 1.0),
        "full before the end: {seen:?}"
    );
    assert!(*seen.last().unwrap() > 0.5, "{seen:?}");
    group.finish();
}

#[test]
fn group_step_names_the_largest_running_child() {
    let (manager, _clock) = manager(1, 4);
    let group = manager.group("Open go", TaskKind::Load, true);
    let mut handles = Vec::new();
    for (name, weight) in [("a.owl", 1), ("b.owl", 4), ("c.owl", 2), ("d.owl", 3)] {
        let (task, ctl) = scripted(&format!("Load {name}"), TaskKind::Load);
        handles.push((group.submit(task, weight), ctl));
    }
    for (_, ctl) in &handles {
        ctl.started();
    }
    let status = group.status().unwrap();
    assert_eq!(status.step.as_deref(), Some("Load b.owl"));
    assert_eq!(status.children, Some(Children { ended: 0, count: 4 }));
    for (handle, ctl) in handles {
        ctl.finish(0);
        handle.wait();
    }
    group.finish();
}

#[test]
fn cancelling_a_closed_group_before_its_last_child_finishes() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let group = manager.group("Open", TaskKind::Load, true);
    let id = group.id();
    let (task, ctl) = scripted("Load", TaskKind::Load);
    let child = group.submit(task, 1);
    ctl.started();
    group.finish();

    assert!(manager.cancel(id));
    assert!(!ctl.checkpoint());
    assert!(matches!(child.wait(), Outcome::Cancelled));
    let event = events.until(|e| matches!(e, TaskEvent::Finished { id: i, .. } if *i == id));
    assert_eq!(
        event,
        TaskEvent::Finished {
            id,
            end: TaskEnd::Cancelled
        },
        "the group must report the accepted cancellation"
    );
}

#[test]
fn a_cancelled_group_dropped_unfinished_ends_as_cancelled() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let group = manager.group("Open", TaskKind::Load, true);
    let id = group.id();
    let (task, ctl) = scripted("Load", TaskKind::Load);
    let child = group.submit(task, 1);
    ctl.started();
    assert!(group.cancel());
    // An early return on the cancellation, with the child still running.
    drop(group);
    assert!(!ctl.checkpoint());
    assert!(matches!(child.wait(), Outcome::Cancelled));
    let event = events.until(|e| matches!(e, TaskEvent::Finished { id: i, .. } if *i == id));
    assert_eq!(
        event,
        TaskEvent::Finished {
            id,
            end: TaskEnd::Cancelled
        }
    );
}

#[test]
fn a_failure_stands_when_the_group_is_cancelled_before_its_last_child_ends() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let group = manager.group("Save", TaskKind::Load, true);
    let id = group.id();
    let (task, ctl) = scripted("Write", TaskKind::Load);
    let child = group.submit(task, 1);
    ctl.started();
    group.fail("disk full");
    assert!(manager.cancel(id));
    assert!(!ctl.checkpoint());
    assert!(matches!(child.wait(), Outcome::Cancelled));
    let event = events.until(|e| matches!(e, TaskEvent::Finished { id: i, .. } if *i == id));
    assert_eq!(
        event,
        TaskEvent::Finished {
            id,
            end: TaskEnd::Failed("disk full".into())
        }
    );
}

#[test]
fn progress_leaves_room_for_later_imports_after_many_single_files() {
    let (manager, _clock) = manager(1, 1);
    let group = manager.group("Open", TaskKind::Load, true);
    // Each file reveals one more import of the same size.
    for _ in 0..30 {
        let (task, ctl) = scripted("Load", TaskKind::Load);
        let child = group.submit(task, 1);
        ctl.started();
        ctl.finish(1);
        assert!(matches!(child.wait(), Outcome::Done(_)));
    }
    let Progress::Determinate(done) = group.status().unwrap().progress else {
        panic!("missing progress");
    };
    assert!(done < 1.0, "an open group must not show full progress");
}

#[test]
fn group_ends_after_its_last_child() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let group = manager.group("Map source texts", TaskKind::Load, false);
    let id = group.id();
    let (task, ctl) = scripted("Map go-base.owl", TaskKind::Load);
    let child = group.submit(task, 10);
    ctl.started();
    group.finish();
    assert!(manager.tasks().iter().any(|s| s.id == id));

    ctl.finish(7);
    assert!(matches!(child.wait(), Outcome::Done(v) if *v == 7));
    events.until(|e| matches!(e, TaskEvent::Finished { id: i, end: TaskEnd::Done } if *i == id));
    assert!(manager.tasks().is_empty());
}

#[test]
fn cancelling_a_group_cancels_its_children() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let group = manager.group("Open go", TaskKind::Load, true);
    let (running, running_ctl) = scripted("Load go-base.owl", TaskKind::Load);
    let (queued, queued_ctl) = scripted("Load ro.owl", TaskKind::Load);
    let running = group.submit(running, 3);
    running_ctl.started();
    // One I/O thread: the second child waits.
    let queued = group.submit(queued, 1);

    assert!(manager.cancel(group.id()));
    assert!(group.is_cancelled());
    assert_eq!(group.checkpoint(), Err(tasks::TaskError::Cancelled));
    // The waiting child at once, the running one at its checkpoint.
    assert!(matches!(queued.wait(), Outcome::Cancelled));
    assert!(queued_ctl.never_started());
    assert!(!running_ctl.checkpoint());
    assert!(matches!(running.wait(), Outcome::Cancelled));

    // A child submitted after the cancellation never runs.
    let (late, late_ctl) = scripted("Load so.owl", TaskKind::Load);
    let late = group.submit(late, 1);
    assert!(matches!(late.wait(), Outcome::Cancelled));
    assert!(late_ctl.never_started());

    let id = group.id();
    group.finish();
    events
        .until(|e| matches!(e, TaskEvent::Finished { id: i, end: TaskEnd::Cancelled } if *i == id));
}

#[test]
fn group_priority_applies_to_children() {
    let (manager, _clock) = manager(1, 1);
    let group = manager.group("Map source texts", TaskKind::Load, false);
    group.set_priority(Priority::Medium);
    let (blocker, blocker_ctl) = scripted("Fetch", TaskKind::Network);
    let blocker = manager.submit(blocker);
    blocker_ctl.started();
    let (a, a_ctl) = scripted("Map a.ttl", TaskKind::Load);
    let (b, b_ctl) = scripted("Map b.ttl", TaskKind::Load);
    let a = group.submit(a, 1);
    let b = group.submit(b, 1);
    // Children take the group's priority.
    assert_eq!(a.status().unwrap().priority, Priority::Medium);

    group.set_priority(Priority::Low);
    assert_eq!(group.status().unwrap().priority, Priority::Low);
    assert_eq!(a.status().unwrap().priority, Priority::Low);
    assert_eq!(b.status().unwrap().priority, Priority::Low);

    // One child raised on its own runs first.
    assert!(b.set_priority(Priority::High));
    blocker_ctl.finish(0);
    blocker.wait();
    b_ctl.started();
    b_ctl.finish(2);
    b.wait();
    a_ctl.started();
    a_ctl.finish(1);
    a.wait();
}

#[test]
fn group_that_is_not_cancellable_refuses() {
    let (manager, _clock) = manager(1, 1);
    let group = manager.group("Map source texts", TaskKind::Load, false);
    let (task, ctl) = scripted("Map go-base.owl", TaskKind::Load);
    let child = group.submit(task, 1);
    ctl.started();

    let status = group.status().unwrap();
    assert!(!status.cancellable);
    assert!(!manager.cancel(group.id()));
    // Its children are not cancellable either.
    assert!(!child.status().unwrap().cancellable);
    assert!(!child.cancel());
    assert!(ctl.checkpoint());
    ctl.finish(1);
    assert!(matches!(child.wait(), Outcome::Done(_)));
}

#[test]
fn dropped_group_ends() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let group = manager.group("Open go", TaskKind::Load, true);
    let id = group.id();
    assert!(
        matches!(events.next(), TaskEvent::Queued(s) if s.id == id && s.state == TaskState::Running)
    );
    // Unfinished, as on an early return on an error: it did not succeed.
    drop(group);
    events
        .until(|e| matches!(e, TaskEvent::Finished { id: i, end: TaskEnd::Failed(_) } if *i == id));
    assert!(manager.tasks().is_empty());
}

#[test]
fn submit_after_shutdown_ends_cancelled() {
    for cancellable in [false, true] {
        let (manager, _clock) = manager(1, 1);
        let events = Events::of(&manager);
        let group = manager.group("Open go", TaskKind::Load, cancellable);
        drop(manager);
        let (task, control) = scripted("Load ro.owl", TaskKind::Load);
        let child = group.submit(task, 1);
        assert!(
            matches!(child.outcome(), Outcome::Cancelled),
            "cancellable: {cancellable}"
        );
        assert!(control.never_started());
        let id = child.id();
        events.until(
            |e| matches!(e, TaskEvent::Finished { id: i, end: TaskEnd::Cancelled } if *i == id),
        );
        let group_id = group.id();
        group.finish();
        events.until(|e| matches!(e, TaskEvent::Finished { id: i, .. } if *i == group_id));
    }
}
