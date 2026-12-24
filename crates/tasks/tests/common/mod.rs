//! Helpers shared by the integration tests of `tasks`: a dummy task the test drives step by step, and helpers
//! for events. Tests synchronize over acknowledgements and events, never over sleeps; `GUARD` only turns a hang
//! into a failure.

#![allow(dead_code)]

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use tasks::{
    Config, ManualClock, Task, TaskCtx, TaskError, TaskEvent, TaskKind, TaskManager, TaskState,
    Words,
};

/// Upper bound for every blocking receive; reached only if a test hangs.
pub const GUARD: Duration = Duration::from_secs(10);

/// A manager with `compute` and `io` threads, the default idle time and a manual clock.
pub fn manager(compute: usize, io: usize) -> (TaskManager, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new());
    let config = Config {
        compute_threads: compute,
        io_threads: io,
        clock: clock.clone(),
        ..Config::default()
    };
    match TaskManager::with_config(config) {
        Ok(manager) => (manager, clock),
        Err(error) => panic!("cannot start the manager: {error}"),
    }
}

/// One step the dummy task performs when the test sends it.
#[derive(Debug)]
pub enum Action {
    Progress(f32),
    Indeterminate,
    Step(&'static str),
    Partial(u32),
    Checkpoint,
    Panic(&'static str),
    Fail(&'static str),
    Return(u32),
}

/// What the dummy task reports back to the test.
#[derive(Debug, PartialEq, Eq)]
pub enum Ack {
    /// `run` was entered.
    Started,
    /// The action was performed; for a checkpoint: the task may continue.
    Done,
    /// The checkpoint reported cancellation; the task returns `Err(Cancelled)`.
    Cancelled,
}

/// A dummy task that performs the actions the test sends it, one at a time. If the test drops its [`Control`],
/// the task ends with a failure.
pub struct Scripted {
    title: String,
    kind: TaskKind,
    cancellable: Option<bool>,
    actions: Receiver<Action>,
    acks: Sender<Ack>,
}

impl Scripted {
    /// Overrides the cancellability given by the kind.
    pub fn cancellable(mut self, cancellable: bool) -> Self {
        self.cancellable = Some(cancellable);
        self
    }
}

impl Task for Scripted {
    type Output = u32;

    fn title(&self) -> Words {
        self.title.as_str().into()
    }

    fn kind(&self) -> TaskKind {
        self.kind
    }

    fn cancellable(&self) -> bool {
        self.cancellable.unwrap_or(self.kind.cancellable())
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<u32>) -> Result<u32, TaskError> {
        let _ = self.acks.send(Ack::Started);
        loop {
            let Ok(action) = self.actions.recv() else {
                return Err(TaskError::Failed("script ended".into()));
            };
            match action {
                Action::Progress(fraction) => ctx.progress(fraction),
                Action::Indeterminate => ctx.indeterminate(),
                Action::Step(step) => ctx.step(step),
                Action::Partial(value) => ctx.publish_partial(value),
                Action::Checkpoint => {
                    if let Err(error) = ctx.checkpoint() {
                        let _ = self.acks.send(Ack::Cancelled);
                        return Err(error);
                    }
                }
                Action::Panic(message) => panic!("{message}"),
                Action::Fail(message) => return Err(TaskError::Failed(message.into())),
                Action::Return(value) => return Ok(value),
            }
            let _ = self.acks.send(Ack::Done);
        }
    }
}

/// The test's side of a [`Scripted`] task.
pub struct Control {
    actions: Sender<Action>,
    acks: Receiver<Ack>,
}

impl Control {
    /// Waits until the task has entered `run`.
    pub fn started(&self) {
        assert_eq!(self.next(), Ack::Started);
    }

    /// Sends `action` without waiting.
    pub fn send(&self, action: Action) {
        if self.actions.send(action).is_err() {
            panic!("the task has already ended");
        }
    }

    /// Sends `action` and waits until the task has performed it.
    pub fn act(&self, action: Action) {
        self.send(action);
        assert_eq!(self.next(), Ack::Done);
    }

    /// Lets the task pass a checkpoint; `true` if it may continue, `false` if it was cancelled.
    pub fn checkpoint(&self) -> bool {
        self.send(Action::Checkpoint);
        self.next() == Ack::Done
    }

    /// Lets the task return `value`.
    pub fn finish(&self, value: u32) {
        self.send(Action::Return(value));
    }

    /// The next acknowledgement.
    pub fn next(&self) -> Ack {
        match self.acks.recv_timeout(GUARD) {
            Ok(ack) => ack,
            Err(error) => panic!("no acknowledgement from the task: {error}"),
        }
    }

    /// Whether the task was dropped without ever entering `run`.
    pub fn never_started(&self) -> bool {
        matches!(
            self.acks.recv_timeout(GUARD),
            Err(RecvTimeoutError::Disconnected)
        )
    }
}

/// A dummy task titled `title` and its control.
pub fn scripted(title: &str, kind: TaskKind) -> (Scripted, Control) {
    let (action_tx, action_rx) = mpsc::channel();
    let (ack_tx, ack_rx) = mpsc::channel();
    let task = Scripted {
        title: title.to_owned(),
        kind,
        cancellable: None,
        actions: action_rx,
        acks: ack_tx,
    };
    let control = Control {
        actions: action_tx,
        acks: ack_rx,
    };
    (task, control)
}

/// A subscription to the events of a manager.
pub struct Events(pub Receiver<TaskEvent>);

impl Events {
    /// Subscribes to `manager`.
    pub fn of(manager: &TaskManager) -> Self {
        Self(manager.subscribe())
    }

    /// The next event.
    pub fn next(&self) -> TaskEvent {
        match self.0.recv_timeout(GUARD) {
            Ok(event) => event,
            Err(error) => panic!("no event: {error}"),
        }
    }

    /// Skips events until one matches `wanted` and returns it.
    pub fn until(&self, wanted: impl Fn(&TaskEvent) -> bool) -> TaskEvent {
        loop {
            let event = self.next();
            if wanted(&event) {
                return event;
            }
        }
    }

    /// Waits until task `id` reports `state`.
    pub fn until_state(&self, id: tasks::TaskId, state: TaskState) {
        self.until(
            |event| matches!(event, TaskEvent::Changed(s) if s.id == id && s.state == state),
        );
    }

    /// All events received so far, without waiting.
    pub fn drain(&self) -> Vec<TaskEvent> {
        self.0.try_iter().collect()
    }
}
