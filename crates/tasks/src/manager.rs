//! The task manager: two pools, one queue per pool ordered by priority, cancellation and pauses.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::clock::{Clock, SystemClock};
use crate::context::TaskCtx;
use crate::event::{Children, Progress, TaskEnd, TaskEvent, TaskState, TaskStatus};
use crate::group::TaskGroup;
use crate::handle::{Outcome, Slot, TaskHandle};
use crate::task::{Pool, Priority, Task, TaskError, TaskId, TaskKind};
use crate::words::Words;

/// How long after the last user input low-priority tasks stay paused, unless configured otherwise.
pub const DEFAULT_IDLE: Duration = Duration::from_millis(500);

/// How many tasks of the I/O pool work at once unless configured otherwise ([`Config::io_threads`]).
pub const DEFAULT_IO_THREADS: usize = 4;

/// Progress alone is reported to subscribers at most once per interval and task.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

/// The remaining time is estimated only from this fraction done on.
const ETA_MIN_PROGRESS: f32 = 0.05;

/// The remaining time is estimated only after this much active time.
const ETA_MIN_ACTIVE: Duration = Duration::from_secs(1);

/// The most a group shows while it has not ended: the largest `f32` below 1, which the fraction of a group that
/// keeps gaining children would otherwise round up to.
const GROUP_CEILING: f32 = 1.0 - f32::EPSILON / 2.0;

/// Settings of a [`TaskManager`].
pub struct Config {
    /// How many tasks of the compute pool work at once, paused ones not counted; at least one. Default: cores − 1,
    /// leaving one to the writer. The pool has twice as many threads: the spare ones take more important work while
    /// low-priority tasks pause on theirs.
    pub compute_threads: usize,
    /// How many tasks of the I/O pool work at once, as for the compute pool. Default:
    /// [`DEFAULT_IO_THREADS`].
    pub io_threads: usize,
    /// Pause of low-priority tasks after user input. Default: [`DEFAULT_IDLE`].
    pub idle: Duration,
    /// Source of time. Default: [`SystemClock`].
    pub clock: Arc<dyn Clock>,
}

impl Default for Config {
    fn default() -> Self {
        let cores = thread::available_parallelism().map_or(1, usize::from);
        Self {
            compute_threads: cores.saturating_sub(1),
            io_threads: DEFAULT_IO_THREADS,
            idle: DEFAULT_IDLE,
            clock: Arc::new(SystemClock),
        }
    }
}

/// Runs tasks in the background.
///
/// Dropping the manager cancels every queued task and every running cancellable one, lets the others finish
/// and waits for its threads.
pub struct TaskManager {
    inner: Arc<Inner>,
    workers: Vec<JoinHandle<()>>,
}

impl TaskManager {
    /// A manager with the default [`Config`].
    pub fn new() -> io::Result<Self> {
        Self::with_config(Config::default())
    }

    /// A manager with `config`. Fails only if the operating system refuses to start a thread.
    pub fn with_config(config: Config) -> io::Result<Self> {
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                next_id: 0,
                records: BTreeMap::new(),
                queues: [Vec::new(), Vec::new()],
                last_input: None,
                idle: config.idle,
                shutdown: false,
                subscribers: Vec::new(),
                emitted: 0,
                capacity: [config.compute_threads.max(1), config.io_threads.max(1)],
                working: [0, 0],
                paused: [0, 0],
            }),
            work: [Condvar::new(), Condvar::new()],
            pause: Condvar::new(),
            clock: config.clock,
        });
        let weak = Arc::downgrade(&inner);
        inner.clock.on_advance(Box::new(move || {
            if let Some(inner) = weak.upgrade() {
                // Taking the lock first: a task that read the old time is already waiting.
                let _state = lock(&inner.state);
                inner.pause.notify_all();
            }
        }));

        let mut manager = Self {
            inner,
            workers: Vec::new(),
        };
        for pool in Pool::ALL {
            // As many threads again for more important work while low-priority tasks pause on theirs.
            let threads = 2 * lock(&manager.inner.state).capacity[pool.index()];
            for n in 0..threads {
                let inner = Arc::clone(&manager.inner);
                let name = format!("task-{}-{n}", pool_name(pool));
                let worker = thread::Builder::new()
                    .name(name)
                    .spawn(move || inner.work(pool))?;
                manager.workers.push(worker);
            }
        }
        Ok(manager)
    }

    /// Queues `task` and returns at once, however busy the pools are. After the manager is gone (a
    /// [`TaskGroup`] outlives it) a task ends as cancelled at once.
    pub fn submit<T: Task>(&self, task: T) -> TaskHandle<T::Output> {
        Inner::submit(&self.inner, task, None, |_| {})
    }

    /// Like [`submit`](Self::submit), but calls `before` with the task's id before the task can run or end, e.g. to
    /// record what the task works on before its first event can be handled. The manager does not know the task yet
    /// while `before` runs.
    pub fn submit_with<T: Task>(
        &self,
        task: T,
        before: impl FnOnce(TaskId),
    ) -> TaskHandle<T::Output> {
        Inner::submit(&self.inner, task, None, before)
    }

    /// Starts a group titled `title`: a task without a thread of its own that the caller leads and that the tasks
    /// submitted into it belong to, e.g. "Open go" with one child per file. Its progress follows the
    /// weights of its ended children, its step names the largest running one, with how many ended
    /// ([`Children`]). Cancelling it cancels its children; its priority, `kind`'s at first, applies to them. A group that is not `cancellable` has children
    /// that are not either.
    pub fn group(&self, title: impl Into<Words>, kind: TaskKind, cancellable: bool) -> TaskGroup {
        let title = title.into();
        let mut state = lock(&self.inner.state);
        let id = TaskId(state.next_id);
        state.next_id += 1;
        tracing::debug!(%id, %title, ?kind, "group started");
        let now = self.inner.clock.now();
        let mut record = Record::new(title, kind, kind.priority(), cancellable, None);
        record.state = TaskState::Running;
        record.started = Some(now);
        record.group = Some(Group::default());
        let status = record.status(id, now);
        state.records.insert(id, record);
        state.emit(TaskEvent::Queued(status));
        drop(state);
        TaskGroup::new(Arc::clone(&self.inner), id)
    }

    /// All queued, running and paused tasks, most important first.
    pub fn tasks(&self) -> Vec<TaskStatus> {
        let state = lock(&self.inner.state);
        let now = self.inner.clock.now();
        let mut tasks: Vec<TaskStatus> = state
            .records
            .iter()
            .map(|(id, record)| record.status(*id, now))
            .collect();
        tasks.sort_by_key(|status| (Reverse(status.priority), status.id));
        tasks
    }

    /// Cancels the task `id` like [`TaskHandle::cancel`], for callers that know only its id (the task list of the
    /// UI). Returns `false` if the task is not cancellable, already cancelled, has ended or never existed.
    pub fn cancel(&self, id: TaskId) -> bool {
        self.inner.cancel(id)
    }

    /// How many events the manager sent so far; a subscriber from the start receives them all, in this order, as long
    /// as it lives.
    pub fn events_sent(&self) -> u64 {
        lock(&self.inner.state).emitted
    }

    /// Subscribes to the events of all tasks. Dropping the receiver ends the subscription.
    pub fn subscribe(&self) -> Receiver<TaskEvent> {
        let (sender, receiver) = mpsc::channel();
        lock(&self.inner.state).subscribers.push(sender);
        receiver
    }

    /// Tells the manager that a command changed the model. Cancels the tasks `is_stale` marks, queued
    /// or running, as far as they are cancellable; all others carry on and the queue stays ordered by priority.
    /// Returns the cancelled tasks.
    ///
    /// Not every change comes from the user; whoever applied a user's command also calls
    /// [`user_input`](Self::user_input).
    pub fn command_applied(&self, mut is_stale: impl FnMut(&TaskStatus) -> bool) -> Vec<TaskId> {
        // Decide outside the lock: `is_stale` is the caller's code.
        self.tasks()
            .iter()
            .filter(|status| is_stale(status))
            .map(|status| status.id)
            .filter(|id| self.inner.cancel(*id))
            .collect()
    }

    /// Tells the manager that the user typed or clicked: low-priority tasks pause at their next checkpoint until
    /// the last input lies [`idle`](Self::idle) back.
    pub fn user_input(&self) {
        let mut state = lock(&self.inner.state);
        state.last_input = Some(self.inner.clock.now());
        drop(state);
        self.inner.pause.notify_all();
    }

    /// Pause of low-priority tasks after user input.
    pub fn idle(&self) -> Duration {
        lock(&self.inner.state).idle
    }

    /// Changes the pause of low-priority tasks after user input; applies to running pauses too.
    pub fn set_idle(&self, idle: Duration) {
        lock(&self.inner.state).idle = idle;
        self.inner.pause.notify_all();
    }
}

impl Drop for TaskManager {
    fn drop(&mut self) {
        let jobs: Vec<Box<dyn Job>> = {
            let mut guard = lock(&self.inner.state);
            let state = &mut *guard;
            state.shutdown = true;
            for record in state.records.values_mut() {
                record.cancelled |= record.cancellable;
            }
            state
                .queues
                .iter_mut()
                .flat_map(|queue| queue.drain(..))
                .map(|(_, job)| job)
                .collect()
        };
        for work in &self.inner.work {
            work.notify_all();
        }
        self.inner.pause.notify_all();
        for job in jobs {
            job.cancel();
        }
        for worker in self.workers.drain(..) {
            if worker.join().is_err() {
                tracing::warn!("task worker ended with a panic");
            }
        }
    }
}

fn pool_name(pool: Pool) -> &'static str {
    match pool {
        Pool::Compute => "compute",
        Pool::Io => "io",
    }
}

/// Recovers a poisoned lock. Task bodies run outside manager locks and their panics are caught;
/// user-provided clocks and result destructors can still run while these locks are held.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// State shared by the manager, its workers, handles and contexts.
pub(crate) struct Inner {
    state: Mutex<State>,
    /// Signals queued work, per pool.
    work: [Condvar; 2],
    /// Wakes paused tasks to look again.
    pause: Condvar,
    clock: Arc<dyn Clock>,
}

struct State {
    next_id: u64,
    /// Every task that has not ended.
    records: BTreeMap<TaskId, Record>,
    /// Queued jobs per pool, in submission order; the worker picks the most important.
    queues: [Vec<(TaskId, Box<dyn Job>)>; 2],
    last_input: Option<Instant>,
    idle: Duration,
    shutdown: bool,
    subscribers: Vec<Sender<TaskEvent>>,
    /// The events sent so far.
    emitted: u64,
    /// Per pool, how many of its tasks may start while others work; a paused task does not count. A start limit,
    /// not a ceiling: a paused task that resumes works beside those that started meanwhile, on the pool's spare threads.
    capacity: [usize; 2],
    /// Per pool, its tasks that run and do not pause (groups do not count: they have no thread).
    working: [usize; 2],
    /// Per pool, its tasks that pause at a checkpoint.
    paused: [usize; 2],
}

struct Record {
    title: Words,
    kind: TaskKind,
    /// The group the task belongs to, and its weight there.
    parent: Option<(TaskId, u64)>,
    /// For a group: its children.
    group: Option<Group>,
    priority: Priority,
    cancellable: bool,
    state: TaskState,
    progress: Progress,
    step: Option<Words>,
    children: Option<Children>,
    started: Option<Instant>,
    paused_since: Option<Instant>,
    paused_total: Duration,
    last_progress_event: Option<Instant>,
    cancelled: bool,
}

/// What a group knows of its children.
#[derive(Default)]
struct Group {
    /// The weights of all children so far.
    total: u64,
    /// The weights of the ended children.
    done: u64,
    /// The fraction shown, which never goes back when children join.
    shown: f64,
    /// The running children with weight and title.
    running: BTreeMap<TaskId, (u64, Words)>,
    /// The number of children so far.
    count: usize,
    /// The number of ended children.
    ended: usize,
    /// Children that have not ended.
    live: usize,
    /// The step the caller reported.
    own_step: Option<Words>,
    /// Set once the caller is done with the group; it ends with its last child.
    closed: Option<Closing>,
}

/// How the caller closed a group. The group's end follows from it only when the group ends, so that a cancellation
/// accepted in between still counts.
#[derive(Clone, Debug)]
pub(crate) enum Closing {
    /// With all its work done.
    Finished,
    /// With an error that stands whether or not the group was cancelled.
    Failed(Words),
    /// Dropped without being finished, e.g. by an early return on an error.
    Abandoned,
}

impl Closing {
    fn end(self, cancelled: bool) -> TaskEnd {
        match self {
            Closing::Failed(message) => TaskEnd::Failed(message),
            _ if cancelled => TaskEnd::Cancelled,
            Closing::Finished => TaskEnd::Done,
            Closing::Abandoned => TaskEnd::Failed("stopped before it was finished".into()),
        }
    }
}

impl Group {
    /// A child of `weight` ended: the fraction shown moves on by its share of the work still open.
    /// Children joining later slow it down but never set it back. Until the group is closed more children may
    /// come, so the last open child does not fill it: the work still to come counts as one child of average weight.
    fn advance(&mut self, weight: u64) {
        #[allow(clippy::cast_precision_loss)]
        let mut open = self.total.saturating_sub(self.done) as f64;
        if self.closed.is_none() && self.live <= 1 && self.count > 0 {
            #[allow(clippy::cast_precision_loss)]
            let average = self.total as f64 / self.count as f64;
            open += average;
        }
        if open > 0.0 {
            #[allow(clippy::cast_precision_loss)]
            let share = (weight as f64 / open).min(1.0);
            self.shown += (1.0 - self.shown) * share;
        }
        self.done += weight;
    }
}

/// The title of the largest running child, and the counts if there are several children. `None` when no child runs,
/// allowing the caller's step to show.
fn running_step(group: &Group) -> Option<(Words, Option<Children>)> {
    let (_, title) = group.running.values().max_by_key(|(weight, _)| *weight)?;
    let children = (group.count > 1).then_some(Children {
        ended: group.ended,
        count: group.count,
    });
    Some((title.clone(), children))
}

impl Record {
    fn new(
        title: Words,
        kind: TaskKind,
        priority: Priority,
        cancellable: bool,
        parent: Option<(TaskId, u64)>,
    ) -> Record {
        Record {
            title,
            kind,
            parent,
            group: None,
            priority,
            cancellable,
            state: TaskState::Queued,
            progress: Progress::Indeterminate,
            step: None,
            children: None,
            started: None,
            paused_since: None,
            paused_total: Duration::ZERO,
            last_progress_event: None,
            cancelled: false,
        }
    }

    fn status(&self, id: TaskId, now: Instant) -> TaskStatus {
        TaskStatus {
            id,
            parent: self.parent.map(|(parent, _)| parent),
            title: self.title.clone(),
            kind: self.kind,
            priority: self.priority,
            cancellable: self.cancellable,
            state: self.state,
            progress: self.progress,
            step: self.step.clone(),
            children: self.children,
            eta: self.eta(now),
        }
    }

    /// For a group: its progress and step from its children.
    fn follow_children(&mut self) {
        let Some(group) = &self.group else {
            return;
        };
        if group.total > 0 {
            #[allow(clippy::cast_possible_truncation)]
            let shown = group.shown as f32;
            self.progress = Progress::Determinate(shown.clamp(0.0, GROUP_CEILING));
        }
        (self.step, self.children) = match running_step(group) {
            Some((step, children)) => (Some(step), children),
            None => (group.own_step.clone(), None),
        };
    }

    /// Linear estimate from the active time so far.
    fn eta(&self, now: Instant) -> Option<Duration> {
        let Progress::Determinate(done) = self.progress else {
            return None;
        };
        let started = self.started?;
        let paused = self.paused_total
            + self
                .paused_since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        let active = now
            .saturating_duration_since(started)
            .saturating_sub(paused);
        if done < ETA_MIN_PROGRESS || active < ETA_MIN_ACTIVE {
            return None;
        }
        let done = f64::from(done);
        Some(active.mul_f64((1.0 - done) / done))
    }
}

impl State {
    /// Ends the group `id` as `closing` and its cancellation say: the one place a group's end is decided.
    fn end_group(&mut self, id: TaskId, closing: Closing) {
        let Some(record) = self.records.remove(&id) else {
            return;
        };
        let end = closing.end(record.cancelled);
        match &end {
            TaskEnd::Failed(message) => {
                tracing::warn!(%id, title = %record.title, %message, "group failed");
            }
            _ => tracing::debug!(%id, title = %record.title, ?end, "group finished"),
        }
        self.emit(TaskEvent::Finished { id, end });
    }

    fn emit(&mut self, event: TaskEvent) {
        self.emitted += 1;
        self.subscribers
            .retain(|subscriber| subscriber.send(event.clone()).is_ok());
    }

    fn changed(&mut self, id: TaskId, now: Instant) {
        if let Some(record) = self.records.get(&id) {
            let status = record.status(id, now);
            self.emit(TaskEvent::Changed(status));
        }
    }

    /// Until when the task must pause, if it must.
    fn pause_until(&self, record: &Record, now: Instant) -> Option<Instant> {
        if self.shutdown || record.cancelled || record.priority != Priority::Low {
            return None;
        }
        let until = self.last_input?.checked_add(self.idle)?;
        (now < until).then_some(until)
    }

    /// Removes the most important queued job of `pool` that may start: highest priority, then earliest submitted.
    /// A job starts while fewer than the pool's capacity work; a low-priority one only while that many do not even
    /// with the paused ones, which keeps threads for the work the user waits for while paused tasks hold theirs.
    fn take_next(&mut self, pool: Pool) -> Option<(TaskId, Box<dyn Job>)> {
        let working = self.working[pool.index()];
        let paused = self.paused[pool.index()];
        let capacity = self.capacity[pool.index()];
        if working >= capacity {
            return None;
        }
        let low_may_start = working + paused < capacity;
        let records = &self.records;
        let queue = &mut self.queues[pool.index()];
        let (position, _) = queue
            .iter()
            .enumerate()
            .filter_map(|(position, (id, _))| {
                let priority = records.get(id).map(|record| record.priority);
                (low_may_start || priority > Some(Priority::Low))
                    .then_some((position, (priority, Reverse(*id))))
            })
            .max_by_key(|(_, key)| *key)?;
        Some(queue.remove(position))
    }
}

impl Inner {
    /// Queues `task`, into the group `parent` with its weight if given; `before` gets its id first, outside the
    /// lock. Once the manager shut down, the task is cancelled at once.
    pub(crate) fn submit<T: Task>(
        inner: &Arc<Inner>,
        task: T,
        parent: Option<(TaskId, u64)>,
        before: impl FnOnce(TaskId),
    ) -> TaskHandle<T::Output> {
        let title = task.title();
        let kind = task.kind();
        let mut cancellable = task.cancellable();
        let mut priority = kind.priority();
        let slot = Arc::new(Slot::new());

        let id = {
            let mut state = lock(&inner.state);
            let id = TaskId(state.next_id);
            state.next_id += 1;
            id
        };
        before(id);
        let mut state = lock(&inner.state);
        // A group's children take its priority and are cancellable only if it is; a child of a cancelled or ended
        // group is cancelled at once.
        let mut stillborn = parent.is_some();
        if let Some((group, weight)) = parent
            && let Some(record) = state.records.get_mut(&group)
            && let Some(info) = &mut record.group
        {
            info.total += weight;
            info.count += 1;
            info.live += 1;
            priority = record.priority;
            cancellable &= record.cancellable;
            stillborn = record.cancelled;
            record.follow_children();
        }
        // Shutdown and acceptance are decided under the same lock: no worker would ever take the task.
        stillborn |= state.shutdown;
        tracing::debug!(%id, %title, ?kind, "task queued");
        let mut record = Record::new(title, kind, priority, cancellable, parent);
        record.cancelled = stillborn;
        let status = record.status(id, inner.clock.now());
        state.records.insert(id, record);
        let job = Box::new(Run {
            task: Box::new(task),
            ctx: TaskCtx {
                inner: Arc::clone(inner),
                id,
                slot: Arc::clone(&slot),
            },
        });
        state.emit(TaskEvent::Queued(status));
        if stillborn {
            drop(state);
            Job::cancel(job);
        } else {
            state.queues[kind.pool().index()].push((id, job));
            drop(state);
            inner.work[kind.pool().index()].notify_one();
        }

        TaskHandle {
            inner: Arc::clone(inner),
            id,
            slot,
        }
    }

    /// Loop of a worker thread of `pool`.
    fn work(&self, pool: Pool) {
        loop {
            let job = {
                let mut state = lock(&self.state);
                loop {
                    if let Some((id, job)) = state.take_next(pool) {
                        state.working[pool.index()] += 1;
                        let now = self.clock.now();
                        let mut parent = None;
                        if let Some(record) = state.records.get_mut(&id) {
                            record.state = TaskState::Running;
                            record.started = Some(now);
                            tracing::debug!(%id, title = %record.title, "task started");
                            parent = record
                                .parent
                                .map(|(group, weight)| (group, weight, record.title.clone()));
                        }
                        state.changed(id, now);
                        if let Some((group, weight, title)) = parent
                            && let Some(record) = state.records.get_mut(&group)
                            && let Some(info) = &mut record.group
                        {
                            info.running.insert(id, (weight, title));
                            record.follow_children();
                            state.changed(group, now);
                        }
                        break job;
                    }
                    if state.shutdown {
                        return;
                    }
                    state = self.work[pool.index()]
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            };
            job.run();
            // Room for a job that waited for capacity.
            if !lock(&self.state).queues[pool.index()].is_empty() {
                self.work[pool.index()].notify_all();
            }
        }
    }

    pub(crate) fn status(&self, id: TaskId) -> Option<TaskStatus> {
        let state = lock(&self.state);
        let now = self.clock.now();
        state.records.get(&id).map(|record| record.status(id, now))
    }

    pub(crate) fn cancel(&self, id: TaskId) -> bool {
        let jobs = {
            let mut guard = lock(&self.state);
            let state = &mut *guard;
            let Some(record) = state.records.get(&id) else {
                return false;
            };
            if !record.cancellable || record.cancelled {
                return false;
            }
            // A group with its children.
            let mut ids = vec![id];
            if record.group.is_some() {
                ids.extend(
                    state
                        .records
                        .iter()
                        .filter(|(_, child)| child.parent.is_some_and(|(group, _)| group == id))
                        .map(|(child, _)| *child),
                );
            }
            let mut jobs = Vec::new();
            for id in ids {
                let Some(record) = state.records.get_mut(&id) else {
                    continue;
                };
                if !record.cancellable || record.cancelled {
                    continue;
                }
                record.cancelled = true;
                tracing::debug!(%id, title = %record.title, "task cancelled");
                if record.state == TaskState::Queued {
                    let queue = &mut state.queues[record.kind.pool().index()];
                    if let Some(position) = queue.iter().position(|(queued, _)| *queued == id) {
                        jobs.push(queue.remove(position).1);
                    }
                }
            }
            jobs
        };
        self.pause.notify_all();
        for job in jobs {
            job.cancel();
        }
        true
    }

    pub(crate) fn set_priority(&self, id: TaskId, priority: Priority) -> bool {
        let mut state = lock(&self.state);
        let Some(record) = state.records.get_mut(&id) else {
            return false;
        };
        record.priority = priority;
        let mut ids = vec![id];
        if record.group.is_some() {
            for (child, record) in &mut state.records {
                if record.parent.is_some_and(|(group, _)| group == id) {
                    record.priority = priority;
                    ids.push(*child);
                }
            }
        }
        let now = self.clock.now();
        for id in ids {
            state.changed(id, now);
        }
        drop(state);
        self.pause.notify_all();
        // A raised job may start where a low-priority one may not.
        for work in &self.work {
            work.notify_all();
        }
        true
    }

    pub(crate) fn is_cancelled(&self, id: TaskId) -> bool {
        lock(&self.state)
            .records
            .get(&id)
            .is_some_and(|record| record.cancelled)
    }

    pub(crate) fn checkpoint(&self, id: TaskId) -> Result<(), TaskError> {
        let mut state = lock(&self.state);
        loop {
            let now = self.clock.now();
            let Some(record) = state.records.get(&id) else {
                return Ok(());
            };
            if record.cancelled {
                return Err(TaskError::Cancelled);
            }
            let until = state.pause_until(record, now);
            let Some(record) = state.records.get_mut(&id) else {
                return Ok(());
            };
            match until {
                Some(until) => {
                    if record.state != TaskState::Paused {
                        record.state = TaskState::Paused;
                        record.paused_since = Some(now);
                        let pool = record.kind.pool();
                        state.working[pool.index()] -= 1;
                        state.paused[pool.index()] += 1;
                        tracing::debug!(%id, "task paused");
                        state.changed(id, now);
                        // Its thread waits here: another may take more important work meanwhile.
                        self.work[pool.index()].notify_all();
                    }
                    // A real clock gets there by itself; a manual one wakes us when it advances.
                    state = self
                        .pause
                        .wait_timeout(state, until.saturating_duration_since(now))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
                None => {
                    if record.state == TaskState::Paused {
                        record.state = TaskState::Running;
                        if let Some(since) = record.paused_since.take() {
                            record.paused_total += now.saturating_duration_since(since);
                        }
                        let pool = record.kind.pool().index();
                        state.paused[pool] -= 1;
                        state.working[pool] += 1;
                        tracing::debug!(%id, "task resumed");
                        state.changed(id, now);
                    }
                    return Ok(());
                }
            }
        }
    }

    pub(crate) fn progress(&self, id: TaskId, progress: Progress) {
        let mut state = lock(&self.state);
        let now = self.clock.now();
        let Some(record) = state.records.get_mut(&id) else {
            return;
        };
        record.progress = progress;
        let due = record
            .last_progress_event
            .is_none_or(|last| now.saturating_duration_since(last) >= PROGRESS_INTERVAL);
        if due {
            record.last_progress_event = Some(now);
            state.changed(id, now);
        }
    }

    pub(crate) fn step(&self, id: TaskId, step: Words) {
        let mut state = lock(&self.state);
        let now = self.clock.now();
        let Some(record) = state.records.get_mut(&id) else {
            return;
        };
        if let Some(group) = &mut record.group {
            group.own_step = Some(step);
            record.follow_children();
        } else {
            record.step = Some(step);
        }
        record.last_progress_event = Some(now);
        state.changed(id, now);
    }

    /// Stores a partial result through `store` and tells subscribers, in one step so that they find it. Returns what
    /// `store` returns, to be freed after the lock.
    pub(crate) fn partial<R>(&self, id: TaskId, store: impl FnOnce() -> R) -> Option<R> {
        let mut state = lock(&self.state);
        if !state.records.contains_key(&id) {
            return None;
        }
        let stored = store();
        state.emit(TaskEvent::Partial(id));
        Some(stored)
    }

    /// Retires the task, stores its outcome through `store` and tells subscribers, in one step: whoever sees the
    /// outcome no longer finds the task among the running ones, and whoever gets `Finished` finds the outcome. Returns
    /// what `store` returns, to be freed after the lock.
    pub(crate) fn finish<R>(&self, id: TaskId, end: TaskEnd, store: impl FnOnce() -> R) -> R {
        let mut state = lock(&self.state);
        let parent = state.records.remove(&id).and_then(|record| {
            let pool = record.kind.pool().index();
            if record.group.is_none() {
                match record.state {
                    TaskState::Running => state.working[pool] -= 1,
                    TaskState::Paused => state.paused[pool] -= 1,
                    TaskState::Queued => {}
                }
            }
            match &end {
                TaskEnd::Failed(message) => {
                    tracing::warn!(%id, title = %record.title, %message, "task failed");
                }
                _ => tracing::debug!(%id, title = %record.title, ?end, "task finished"),
            }
            record.parent
        });
        let stored = store();
        state.emit(TaskEvent::Finished { id, end });
        // The group follows its child, and ends with its last one once it is closed.
        let Some((group, weight)) = parent else {
            return stored;
        };
        let mut ended = None;
        if let Some(record) = state.records.get_mut(&group)
            && let Some(info) = &mut record.group
        {
            info.advance(weight);
            info.ended += 1;
            info.live = info.live.saturating_sub(1);
            info.running.remove(&id);
            if info.live == 0 {
                ended = info.closed.clone();
            }
            record.follow_children();
        }
        match ended {
            Some(end) => state.end_group(group, end),
            None => state.changed(group, self.clock.now()),
        }
        stored
    }

    /// Closes the group `id`: it ends as `closing` says once its last child has ended, at once if none is left.
    pub(crate) fn close_group(&self, id: TaskId, closing: Closing) {
        let mut state = lock(&self.state);
        let Some(info) = state
            .records
            .get_mut(&id)
            .and_then(|record| record.group.as_mut())
        else {
            return;
        };
        if info.live > 0 {
            info.closed = Some(closing);
        } else {
            state.end_group(id, closing);
        }
    }
}

/// A queued task with its context, type-erased for the queue.
trait Job: Send {
    /// Runs the task on the current thread and records its outcome.
    fn run(self: Box<Self>);
    /// Records the task as cancelled without running it.
    fn cancel(self: Box<Self>);
}

struct Run<T: Task> {
    task: Box<T>,
    ctx: TaskCtx<T::Output>,
}

impl<T: Task> Job for Run<T> {
    fn run(self: Box<Self>) {
        let Run { task, ctx } = *self;
        let result = panic::catch_unwind(AssertUnwindSafe(|| task.run(&ctx)));
        let outcome = match result {
            // A cancelled task that still returns a value had no say: its submitter no longer wants it.
            Ok(Ok(_)) if ctx.is_cancelled() => Outcome::Cancelled,
            Ok(Ok(value)) => Outcome::Done(Arc::new(value)),
            Ok(Err(TaskError::Cancelled)) => Outcome::Cancelled,
            Ok(Err(TaskError::Failed(message))) => Outcome::Failed(message),
            Err(payload) => Outcome::Failed(panic_message(payload.as_ref()).into()),
        };
        ctx.finish(outcome);
    }

    fn cancel(self: Box<Self>) {
        self.ctx.finish(Outcome::Cancelled);
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned());
    match message {
        Some(message) => format!("panicked: {message}"),
        None => "panicked".to_owned(),
    }
}
