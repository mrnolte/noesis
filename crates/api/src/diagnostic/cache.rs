//! Findings of the open project, kept up to date by the writer.
//!
//! The writer follows each change from its `ChangeSet` while the findings fit the revision before it; loading,
//! closing, changed imports or headers and a busy reader leave them stale, and the next request builds them on a task.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use analysis::{Analysis, Changes, Delta};
use commands::ChangeSet;
use model::{Revision, Snapshot};
use tasks::{Task, TaskCtx, TaskError, TaskKind};

use crate::message::msg;
use crate::project::ProjectState;

/// The findings and what they were computed for.
pub(crate) struct Cached {
    /// The immutable model behind the retained index, for scoped reconciliation after reload.
    pub(crate) snapshot: Snapshot,
    /// The revision they fit.
    pub(crate) revision: Revision,
    /// The findings.
    pub(crate) analysis: Analysis,
}

/// The cache.
#[derive(Default)]
pub(crate) struct AnalysisCache {
    pub(crate) state: Mutex<Option<Cached>>,
}

impl AnalysisCache {
    /// The writer changed `before` into `after` with `set`. Returns the changes of the findings if it could follow,
    /// `None` if the findings are stale now (or were).
    pub(crate) fn follow(
        &self,
        before: &Snapshot,
        after: &Snapshot,
        set: &ChangeSet,
    ) -> Option<Changes> {
        // A reader holds the findings (or a build is under way): they are stale once the revision moves.
        let Ok(mut state) = self.state.try_lock() else {
            return None;
        };
        let cached = state.as_mut()?;
        if cached.revision != before.revision() {
            return None;
        }
        if !set.documents_added.is_empty()
            || !set.documents_removed.is_empty()
            || !set.headers.is_empty()
        {
            return None;
        }
        let removed: Vec<model::AxiomId> =
            set.removed.iter().chain(&set.replaced).copied().collect();
        let added: Vec<model::AxiomId> = set.added.iter().chain(&set.replaced).copied().collect();
        // Imports change the context (closures): build again.
        let is_import = |snapshot: &Snapshot, id: &model::AxiomId| {
            snapshot
                .component(*id)
                .is_some_and(|c| matches!(c.component, model::Component::Import(_)))
        };
        if removed.iter().any(|id| is_import(before, id))
            || added.iter().any(|id| is_import(after, id))
        {
            return None;
        }
        let delta = Delta {
            removed,
            added,
            prefixes: set.prefixes.iter().map(|(doc, _)| *doc).collect(),
        };
        let start = Instant::now();
        let changes = cached.analysis.update(before, after, &delta);
        cached.revision = after.revision();
        cached.snapshot = after.clone();
        tracing::debug!(
            ms = start.elapsed().as_secs_f64() * 1000.0,
            added = changes.added.len(),
            removed = changes.removed.len(),
            "diagnostics followed"
        );
        Some(changes)
    }
}

/// Asks what the open tabs show, `Some` when it changed since the last call.
pub(crate) type WantedFn = Box<dyn FnMut() -> Option<analysis::Wanted> + Send>;
/// Called with the findings so far; returns how long to wait before the next call.
pub(crate) type EarlyFn = Box<dyn Fn(&Analysis) -> std::time::Duration + Send + Sync>;
/// Called with the whole findings at the end.
pub(crate) type CollectFn = Box<dyn FnOnce(&Analysis) + Send>;

/// Builds findings and collects view problems in one task with shared progress.
pub(crate) struct Checking {
    /// The project checked; closing it stops the check.
    pub(crate) project: Arc<ProjectState>,
    pub(crate) previous: Option<Cached>,
    pub(crate) snapshot: Snapshot,
    pub(crate) context: analysis::Context,
    /// What the open tabs show, checked first: asked at the start and from time to time (a tab opened meanwhile).
    pub(crate) wanted: WantedFn,
    /// Called with the findings of what was checked first, before the rest, and then from time to time.
    pub(crate) early: EarlyFn,
    /// Called with the whole findings at the end, to make the problems of them.
    pub(crate) collect: Option<CollectFn>,
}

/// Progress boundaries for indexing, rules and collection, weighted by measurements on the GO folder.
const INDEXED: f32 = 0.35;
const CHECKED: f32 = 0.8;

impl Task for Checking {
    type Output = Mutex<Option<Analysis>>;

    fn title(&self) -> tasks::Words {
        msg!("task-check-problems").into()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }

    fn cancellable(&self) -> bool {
        false
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        let Checking {
            project,
            previous,
            snapshot,
            context,
            mut wanted,
            early,
            collect,
        } = *self;
        let start = Instant::now();
        ctx.progress(0.0);
        let mut phase = None;
        let mut report = |now: analysis::Phase, done: usize, total: usize| {
            if phase != Some(now) {
                phase = Some(now);
                ctx.step(match now {
                    analysis::Phase::Index => msg!("task-index-model"),
                    analysis::Phase::Check => msg!("task-check-model"),
                });
            }
            let fraction = if total == 0 {
                1.0
            } else {
                done as f32 / total as f32
            };
            ctx.progress(match now {
                analysis::Phase::Index => fraction * INDEXED,
                analysis::Phase::Check => INDEXED + fraction * (CHECKED - INDEXED),
            });
        };
        let mut hooks = analysis::Hooks {
            progress: &mut report,
            wanted: &mut *wanted,
            early: &mut |found| early(found),
            stop: &mut || project.is_closed(),
        };
        let analysis = if let Some(mut previous) = previous {
            previous
                .analysis
                .reconcile_with(context, &previous.snapshot, &snapshot, &mut hooks);
            previous.analysis
        } else {
            Analysis::with_progress(context, &snapshot, &mut hooks)
        };
        // Incomplete then: dropped, the next request of this project (if reopened) builds anew.
        if project.is_closed() {
            return Err(TaskError::Cancelled);
        }
        tracing::info!(
            ms = start.elapsed().as_secs_f64() * 1000.0,
            findings = analysis.findings().count(),
            "diagnostics built"
        );
        if let Some(collect) = collect {
            ctx.step(msg!("task-collect-problems"));
            ctx.progress(CHECKED);
            collect(&analysis);
        }
        Ok(Mutex::new(Some(analysis)))
    }
}
