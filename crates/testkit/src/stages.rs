//! Time per stage of loading: the code marks each stage with a `tracing` span of the stage's name; [`record`]
//! sums the time from creation to close per name, over all threads, for every span, not only the stages. A span
//! counts once it closes. Stages that run in parallel add up, so a sum can exceed the wall time.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tracing::span;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{Layer, Registry};

/// The time and count per stage name, filled while [`record`]'s subscriber is the global one.
#[derive(Clone, Default)]
pub struct Stages(Arc<Mutex<BTreeMap<&'static str, (Duration, usize)>>>);

impl Stages {
    /// The stages so far as `name: total (count)`, one per line, sorted by name.
    pub fn report(&self) -> String {
        let stages = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        stages
            .iter()
            .map(|(name, (total, count))| format!("  {name}: {total:.2?} ({count}x)\n"))
            .collect()
    }

    /// The total time of `name` so far.
    pub fn total(&self, name: &str) -> Duration {
        let stages = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        stages.get(name).map_or(Duration::ZERO, |(total, _)| *total)
    }
}

/// Installs a global subscriber that records every span's time per name. Panics if a global subscriber is set
/// already: one per test process.
pub fn record() -> Stages {
    install(None)
}

/// When [`record_with`] calls its probe: at the creation of a span or at its close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// The span was created.
    Start,
    /// The span closed.
    End,
}

/// What [`record_with`] calls at each [`Moment`] of a span, with its name.
pub type Probe = dyn Fn(&'static str, Moment) + Send + Sync;

/// Like [`record`], calling `probe` with the name of each span when it is created and when it closes, on the thread
/// that does so: to measure something else per stage (memory).
pub fn record_with(probe: impl Fn(&'static str, Moment) + Send + Sync + 'static) -> Stages {
    install(Some(Arc::new(probe)))
}

fn install(probe: Option<Arc<Probe>>) -> Stages {
    let stages = Stages::default();
    let subscriber = Registry::default().with(Timer(stages.clone(), probe));
    tracing::subscriber::set_global_default(subscriber)
        .unwrap_or_else(|e| panic!("a global subscriber is set already: {e}"));
    stages
}

struct Timer(Stages, Option<Arc<Probe>>);

struct Started(Instant);

impl<S> Layer<S> for Timer
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, _: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            if let Some(probe) = &self.1 {
                probe(span.name(), Moment::Start);
            }
            span.extensions_mut().insert(Started(Instant::now()));
        }
    }

    fn on_close(&self, id: span::Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else {
            return;
        };
        let Some(elapsed) = span.extensions().get::<Started>().map(|s| s.0.elapsed()) else {
            return;
        };
        if let Some(probe) = &self.1 {
            probe(span.name(), Moment::End);
        }
        let mut stages = (self.0).0.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = stages.entry(span.name()).or_default();
        entry.0 += elapsed;
        entry.1 += 1;
    }
}
