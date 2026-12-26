//! Queue, pools, cancellation and failures.

use tasks::{Outcome, Pool, Priority, TaskEnd, TaskEvent, TaskKind, TaskState};

mod common;

use common::*;

#[test]
fn tsk_kinds_follow_spec_table() {
    use Pool::{Compute, Io};
    use Priority::{High, Low, Medium};
    let table = [
        (TaskKind::Load, High, true, Io),
        (TaskKind::Reload, High, false, Io),
        (TaskKind::Save, High, false, Io),
        (TaskKind::Index, Low, true, Compute),
        (TaskKind::Reasoning, Medium, true, Compute),
        (TaskKind::Refactoring, High, true, Compute),
        (TaskKind::Network, Medium, true, Io),
    ];
    for (kind, priority, cancellable, pool) in table {
        assert_eq!(kind.priority(), priority, "{kind:?}");
        assert_eq!(kind.cancellable(), cancellable, "{kind:?}");
        assert_eq!(kind.pool(), pool, "{kind:?}");
    }
}

#[test]
fn command_cancels_only_stale_tasks() {
    let (manager, _clock) = manager(2, 1);
    let (task, stale_running_ctl) = scripted("Classify", TaskKind::Reasoning);
    let stale_running = manager.submit(task);
    let (task, fresh_running_ctl) = scripted("Index", TaskKind::Index);
    let fresh_running = manager.submit(task);
    stale_running_ctl.started();
    fresh_running_ctl.started();
    let (task, stale_queued_ctl) = scripted("Classify again", TaskKind::Reasoning);
    let stale_queued = manager.submit(task);
    let (task, fresh_queued_ctl) = scripted("Spell check", TaskKind::Index);
    let fresh_queued = manager.submit(task);

    let mut cancelled = manager.command_applied(|status| status.title.starts_with("Classify"));
    cancelled.sort();
    assert_eq!(cancelled, vec![stale_running.id(), stale_queued.id()]);

    // Queued and stale: gone at once, never runs.
    assert!(matches!(stale_queued.outcome(), Outcome::Cancelled));
    assert!(stale_queued_ctl.never_started());
    // Running and stale: stops at its next checkpoint.
    assert!(!stale_running_ctl.checkpoint());
    assert!(matches!(stale_running.wait(), Outcome::Cancelled));
    // The others carry on.
    assert!(fresh_running_ctl.checkpoint());
    fresh_running_ctl.finish(1);
    assert!(matches!(fresh_running.wait(), Outcome::Done(v) if *v == 1));
    fresh_queued_ctl.started();
    fresh_queued_ctl.finish(2);
    assert!(matches!(fresh_queued.wait(), Outcome::Done(v) if *v == 2));
}

#[test]
fn queue_runs_high_before_low() {
    let (manager, _clock) = manager(1, 1);
    let (task, blocker_ctl) = scripted("Blocker", TaskKind::Reasoning);
    manager.submit(task);
    blocker_ctl.started();
    let (task, low_ctl) = scripted("Low", TaskKind::Index);
    let low = manager.submit(task);
    let (task, medium_ctl) = scripted("Medium", TaskKind::Reasoning);
    let medium = manager.submit(task);
    let (task, high_ctl) = scripted("High", TaskKind::Refactoring);
    manager.submit(task);

    blocker_ctl.finish(0);
    high_ctl.started();
    assert_eq!(medium.status().unwrap().state, TaskState::Queued);
    assert_eq!(low.status().unwrap().state, TaskState::Queued);
    high_ctl.finish(0);
    medium_ctl.started();
    assert_eq!(low.status().unwrap().state, TaskState::Queued);
    medium_ctl.finish(0);
    low_ctl.started();
    low_ctl.finish(0);
}

#[test]
fn same_priority_runs_in_submission_order() {
    let (manager, _clock) = manager(1, 1);
    let (task, blocker_ctl) = scripted("Blocker", TaskKind::Reasoning);
    manager.submit(task);
    blocker_ctl.started();
    let (task, first_ctl) = scripted("First", TaskKind::Reasoning);
    manager.submit(task);
    let (task, second_ctl) = scripted("Second", TaskKind::Reasoning);
    let second = manager.submit(task);

    blocker_ctl.finish(0);
    first_ctl.started();
    assert_eq!(second.status().unwrap().state, TaskState::Queued);
    first_ctl.finish(0);
    second_ctl.started();
    second_ctl.finish(0);
}

#[test]
fn raised_priority_reorders_queue() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let (task, blocker_ctl) = scripted("Blocker", TaskKind::Reasoning);
    manager.submit(task);
    blocker_ctl.started();
    let (task, medium_ctl) = scripted("Medium", TaskKind::Reasoning);
    let medium = manager.submit(task);
    let (task, raised_ctl) = scripted("Raised", TaskKind::Index);
    let raised = manager.submit(task);

    assert!(raised.set_priority(Priority::High));
    let id = raised.id();
    events.until(|event| {
        matches!(event, TaskEvent::Changed(s) if s.id == id && s.priority == Priority::High)
    });
    assert_eq!(raised.status().unwrap().priority, Priority::High);

    blocker_ctl.finish(0);
    raised_ctl.started();
    assert_eq!(medium.status().unwrap().state, TaskState::Queued);
    raised_ctl.finish(0);
    medium_ctl.started();
    medium_ctl.finish(0);
}

#[test]
fn tasks_are_listed_most_important_first() {
    let (manager, _clock) = manager(1, 1);
    let (task, blocker_ctl) = scripted("Blocker", TaskKind::Reasoning);
    manager.submit(task);
    blocker_ctl.started();
    let (task, _low_ctl) = scripted("Low", TaskKind::Index);
    manager.submit(task);
    let (task, _high_ctl) = scripted("High", TaskKind::Refactoring);
    manager.submit(task);

    let titles: Vec<tasks::Words> = manager.tasks().into_iter().map(|s| s.title).collect();
    assert_eq!(titles, ["High", "Blocker", "Low"]);
    blocker_ctl.finish(0);
}

#[test]
fn submit_does_not_block_when_pool_is_busy() {
    let (manager, _clock) = manager(1, 1);
    let (task, blocker_ctl) = scripted("Blocker", TaskKind::Reasoning);
    manager.submit(task);
    blocker_ctl.started();

    let mut queued = Vec::new();
    for i in 0..100 {
        let (task, ctl) = scripted(&format!("Task {i}"), TaskKind::Reasoning);
        let handle = manager.submit(task);
        assert_eq!(handle.status().unwrap().state, TaskState::Queued);
        assert!(matches!(handle.outcome(), Outcome::Pending));
        queued.push((handle, ctl));
    }
    assert_eq!(manager.tasks().len(), 101);
    blocker_ctl.finish(0);
}

#[test]
fn panicking_task_reports_failure() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let (task, ctl) = scripted("Panics", TaskKind::Reasoning);
    let handle = manager.submit(task);
    ctl.send(Action::Panic("boom"));
    assert!(matches!(handle.wait(), Outcome::Failed(message) if message.contains("boom")));
    let id = handle.id();
    events.until(|event| {
        matches!(event, TaskEvent::Finished { id: i, end: TaskEnd::Failed(m) } if *i == id && m.contains("boom"))
    });

    // The worker survives and takes the next task.
    let (task, ctl) = scripted("Next", TaskKind::Reasoning);
    let next = manager.submit(task);
    ctl.finish(7);
    assert!(matches!(next.wait(), Outcome::Done(v) if *v == 7));
}

#[test]
fn failing_task_reports_failure() {
    let (manager, _clock) = manager(1, 1);
    let (task, ctl) = scripted("Fails", TaskKind::Network);
    let handle = manager.submit(task);
    ctl.send(Action::Fail("offline"));
    assert!(matches!(handle.wait(), Outcome::Failed(message) if message.contains("offline")));
}

#[test]
fn io_and_compute_pools_are_separate() {
    let (manager, _clock) = manager(1, 1);
    let (task, compute_ctl) = scripted("Classify", TaskKind::Reasoning);
    manager.submit(task);
    compute_ctl.started();
    let (task, io_ctl) = scripted("Load", TaskKind::Load);
    manager.submit(task);
    io_ctl.started();
    io_ctl.finish(0);
    compute_ctl.finish(0);
}

#[test]
fn tsk_cancel_respects_non_cancellable_tasks() {
    let (manager, _clock) = manager(1, 2);
    let (task, fixed_ctl) = scripted("Reload", TaskKind::Reload);
    let fixed = manager.submit(task);
    let (task, override_ctl) = scripted("Reload closure", TaskKind::Reload);
    let overridden = manager.submit(task.cancellable(true));
    fixed_ctl.started();
    override_ctl.started();
    assert!(!fixed.status().unwrap().cancellable);
    assert!(overridden.status().unwrap().cancellable);

    assert!(!fixed.cancel());
    assert!(
        manager
            .command_applied(|status| status.id == fixed.id())
            .is_empty()
    );
    assert!(fixed_ctl.checkpoint());
    fixed_ctl.finish(1);
    assert!(matches!(fixed.wait(), Outcome::Done(v) if *v == 1));

    assert!(overridden.cancel());
    assert!(!override_ctl.checkpoint());
    assert!(matches!(overridden.wait(), Outcome::Cancelled));
}

#[test]
fn tsk_cancel_queued_task_never_runs() {
    let (manager, _clock) = manager(1, 1);
    let (task, blocker_ctl) = scripted("Blocker", TaskKind::Reasoning);
    manager.submit(task);
    blocker_ctl.started();
    let (task, queued_ctl) = scripted("Queued", TaskKind::Reasoning);
    let queued = manager.submit(task);

    assert!(queued.cancel());
    assert!(matches!(queued.outcome(), Outcome::Cancelled));
    assert_eq!(queued.status(), None);
    assert!(queued_ctl.never_started());
    assert!(!queued.cancel(), "already finished");
    blocker_ctl.finish(0);
}

#[test]
fn tsk_cancelled_task_returning_a_value_counts_as_cancelled() {
    let (manager, _clock) = manager(1, 1);
    let (task, ctl) = scripted("Ignores cancel", TaskKind::Reasoning);
    let handle = manager.submit(task);
    ctl.started();
    assert!(handle.cancel());
    ctl.finish(1);
    assert!(matches!(handle.wait(), Outcome::Cancelled));
}

#[test]
fn tsk_drop_cancels_and_joins() {
    let (manager, _clock) = manager(1, 1);
    let events = Events::of(&manager);
    let (task, running_ctl) = scripted("Index", TaskKind::Index);
    let running = manager.submit(task);
    running_ctl.started();
    // Low priority as well: it stays queued while the running one pauses.
    let (task, queued_ctl) = scripted("Queued", TaskKind::Index);
    let queued = manager.submit(task);
    // Park the running task in a pause so that only the manager can end it.
    manager.user_input();
    running_ctl.send(Action::Checkpoint);
    events.until_state(running.id(), TaskState::Paused);

    drop(manager);

    assert_eq!(running_ctl.next(), Ack::Cancelled);
    assert!(matches!(running.outcome(), Outcome::Cancelled));
    assert!(matches!(queued.outcome(), Outcome::Cancelled));
    assert!(queued_ctl.never_started());
}

#[test]
fn manager_cancels_a_task_by_id() {
    let (manager, _clock) = manager(1, 1);
    let (task, ctl) = scripted("Classify", TaskKind::Reasoning);
    let handle = manager.submit(task);
    ctl.started();
    let id = tasks::TaskId::from_raw(handle.id().get());
    assert_eq!(id, handle.id());
    assert!(manager.cancel(id));
    assert!(!manager.cancel(id), "cancelled already");
    assert!(!ctl.checkpoint());
    assert!(matches!(handle.wait(), Outcome::Cancelled));
    assert!(
        !manager.cancel(tasks::TaskId::from_raw(999)),
        "never issued"
    );
}
