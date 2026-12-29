//! Expressivity and OWL 2 profiles for the ontology view, cached per document and scope.
//!
//! Building a large closure takes seconds, so builds and incremental updates run on tasks. Until a
//! value fits the latest revision, the view shows the previous one (or a skeleton) and `LanguageChanged` tells it
//! when to ask again.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use model::language::{Language, Profile, Scope};
use model::{DocId, Document};
use serde::Serialize;
use specta::Type;
use tasks::{Task, TaskCtx, TaskError, TaskKind};

use crate::dto::DocIdDto;
use crate::message::msg;

pub(crate) mod key;

use key::Closure;

/// An OWL 2 profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, Serialize, Type)]
pub enum ProfileDto {
    /// OWL 2 DL.
    #[serde(rename = "DL")]
    Dl,
    /// OWL 2 EL.
    #[serde(rename = "EL")]
    El,
    /// OWL 2 QL.
    #[serde(rename = "QL")]
    Ql,
    /// OWL 2 RL.
    #[serde(rename = "RL")]
    Rl,
}

impl From<ProfileDto> for Profile {
    fn from(profile: ProfileDto) -> Profile {
        match profile {
            ProfileDto::Dl => Profile::OWL2DL,
            ProfileDto::El => Profile::EL,
            ProfileDto::Ql => Profile::QL,
            ProfileDto::Rl => Profile::RL,
        }
    }
}

impl From<Profile> for ProfileDto {
    fn from(profile: Profile) -> ProfileDto {
        match profile {
            Profile::OWL2DL => ProfileDto::Dl,
            Profile::EL => ProfileDto::El,
            Profile::QL => ProfileDto::Ql,
            Profile::RL => ProfileDto::Rl,
        }
    }
}

/// Whether a target applies to the ontology or its import closure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, Serialize, Type)]
pub enum TargetSide {
    /// Of the ontology itself.
    Ontology,
    /// Of its imports closure.
    Closure,
}

/// What setting the targets of an ontology or its closure came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum TargetsSet {
    /// The targets are set; `applied` has no effect if they were set already.
    Set {
        /// The step.
        applied: crate::dto::AppliedDto,
    },
    /// The targets changed since the choice was made; nothing is written.
    Changed {
        /// The targets now, as Noesis writes them.
        current: Vec<String>,
    },
}

/// A target and whether the computed value keeps within it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct TargetDto {
    /// The target as Noesis writes it: `EL`, `DL`, `ALC`, `SHIQ(D)`.
    pub text: String,
    /// Whether the value is beyond it; `None` while there is no value.
    pub exceeded: Option<bool>,
}

/// The expressivity and profiles of a set of components.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LanguageFigures {
    /// The description logic name as Protégé shows it, e.g. `SROIQ(D)`.
    pub expressivity: String,
    /// The profiles the components conform to, in the order DL, EL, QL, RL; empty if not even OWL 2 DL.
    pub profiles: Vec<ProfileDto>,
}

/// The expressivity and profiles of an ontology and of its import closure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LanguageDto {
    /// Why the project cannot store targets for this file, if it cannot.
    pub target_unavailable: Option<crate::message::Message>,
    /// Of the ontology's own axioms (entities declared in its imports count as declared); `None` until computed.
    pub document: Option<LanguageFigures>,
    /// Of the import closure; `None` until computed.
    pub closure: Option<LanguageFigures>,
    /// Whether imports of the closure are not resolved: then the closure figures are of the part that is there.
    pub incomplete: bool,
    /// Whether a value is of an older revision or missing and is being computed; `LanguageChanged` follows.
    pub pending: bool,
    /// Ontology targets: profiles in the order DL, EL, QL, RL, then a description logic name.
    pub document_targets: Vec<TargetDto>,
    /// The targets of the imports closure.
    pub closure_targets: Vec<TargetDto>,
}

/// Targets with whether `figures` keep within them.
pub(crate) fn target_dtos(
    targets: &[model::language::Target],
    figures: Option<&LanguageFigures>,
) -> Vec<TargetDto> {
    targets.iter().map(|t| target_dto(*t, figures)).collect()
}

/// `target` with whether `figures` keep within it.
fn target_dto(target: model::language::Target, figures: Option<&LanguageFigures>) -> TargetDto {
    use model::language::{Expressivity, Target};
    let exceeded = figures.map(|figures| match target {
        Target::Profile(profile) => !figures.profiles.contains(&profile.into()),
        Target::Name(name) => figures
            .expressivity
            .parse::<Expressivity>()
            .map_or(true, |e| !e.within(name)),
    });
    TargetDto {
        text: target.to_string(),
        exceeded,
    }
}

/// One value, kept between requests.
#[derive(Default)]
struct Entry {
    /// The language, unless a worker holds it.
    language: Option<Language>,
    /// The latest figures computed.
    figures: Option<LanguageFigures>,
    /// Who works on it.
    work: Work,
}

/// Who works on a value. Only a worker that computes is waited for: one that is merely queued may stand behind the
/// waiter in the same pool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Work {
    #[default]
    None,
    /// A task to compute it is queued; whoever needs it first computes it. That task is not cancellable, so it
    /// runs unless the task manager goes, and the cache goes with it.
    Queued,
    /// A worker holds the language and computes; its result counts only while the entry still names its ticket.
    /// Forgetting the entry (another project state, a gone document) makes a late result count for nothing.
    Computing(u64),
}

/// What computing a language gave.
pub(crate) enum Computed<T> {
    /// The value.
    Done(T),
    /// Nothing to compute any more: the documents or the project are gone, or `stop` ended the wait.
    Gone,
    /// The computation panicked: a fault, not a state of the model.
    Failed,
}

impl<T> Computed<T> {
    /// The value, if there is one.
    pub(crate) fn done(self) -> Option<T> {
        match self {
            Computed::Done(value) => Some(value),
            Computed::Gone | Computed::Failed => None,
        }
    }
}

/// The languages of the documents asked about.
#[derive(Default)]
pub(crate) struct LanguageCache {
    entries: Mutex<HashMap<(DocId, Scope), Entry>>,
    /// The ticket of the next computation.
    next: AtomicU64,
}

/// What to do for one value.
pub(crate) enum Need {
    /// It fits; nothing to do.
    Nothing,
    /// A task computes it already.
    Wait,
    /// A task must build or follow it.
    Task,
}

impl LanguageCache {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(DocId, Scope), Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets everything (another project state); computations under way count for nothing.
    pub(crate) fn clear(&self) {
        self.lock().clear();
    }

    /// Forgets the values of documents that are gone; computations of them under way count for nothing.
    pub(crate) fn retain(&self, keep: impl Fn(DocId) -> bool) {
        self.lock().retain(|(doc, _), _| keep(*doc));
    }

    /// The figures of `doc` in `scope` for `docs` (its closure, `doc` first), and whether a task must compute them
    /// (it is then marked busy: the caller starts one).
    pub(crate) fn get(
        &self,
        doc: DocId,
        scope: Scope,
        docs: &[(DocId, Arc<Document>)],
    ) -> (Option<LanguageFigures>, Need) {
        let mut entries = self.lock();
        let entry = entries.entry((doc, scope)).or_default();
        if entry.language.as_ref().is_some_and(|l| l.fits(docs)) {
            return (entry.figures.clone(), Need::Nothing);
        }
        if entry.work != Work::None {
            return (entry.figures.clone(), Need::Wait);
        }
        entry.work = Work::Queued;
        (entry.figures.clone(), Need::Task)
    }

    /// Takes the language of `doc` in `scope` to compute it (`None` inside: build it anew), with the ticket the
    /// result is put back under. Waits only while another worker computes it, which needs no further task; `stop`
    /// ends that wait with `None`.
    fn acquire(
        &self,
        doc: DocId,
        scope: Scope,
        stop: &dyn Fn() -> bool,
    ) -> Option<(Option<Language>, u64)> {
        loop {
            {
                let mut entries = self.lock();
                let entry = entries.entry((doc, scope)).or_default();
                if !matches!(entry.work, Work::Computing(_)) {
                    let ticket = self.next.fetch_add(1, Ordering::Relaxed);
                    entry.work = Work::Computing(ticket);
                    return Some((entry.language.take(), ticket));
                }
            }
            if stop() {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// Runs `f` on the language of `doc` in `scope`, followed to `docs` (its closure, `doc` first) or built anew, and
    /// keeps it. While another worker computes it, `stop` ends the wait ([`Computed::Gone`]); a panic of the
    /// computation is [`Computed::Failed`]. Gives what `f` gives and whether the figures changed.
    pub(crate) fn with<R>(
        &self,
        doc: DocId,
        scope: Scope,
        docs: Closure,
        stop: &dyn Fn() -> bool,
        f: impl FnOnce(&mut Language) -> R,
    ) -> Computed<(R, bool)> {
        let Some((taken, ticket)) = self.acquire(doc, scope, stop) else {
            return Computed::Gone;
        };
        let computed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut language = taken
                .and_then(|mut language| language.follow(&docs).then_some(language))
                .unwrap_or_else(|| Language::build(scope, docs));
            let result = f(&mut language);
            let figures = figures(&mut language);
            ((language, figures), result)
        }));
        match computed {
            Ok((value, result)) => {
                let changed = self.put(doc, scope, ticket, Some(value));
                Computed::Done((result, changed))
            }
            Err(_) => {
                // The panic itself is in the log.
                logging::debug!("the language panicked", doc = doc);
                self.failed(doc, scope, ticket);
                Computed::Failed
            }
        }
    }

    /// The computation with `ticket` ended without a value: the next request starts another.
    fn failed(&self, doc: DocId, scope: Scope, ticket: u64) {
        if let Some(entry) = self.lock().get_mut(&(doc, scope))
            && entry.work == Work::Computing(ticket)
        {
            entry.work = Work::None;
        }
    }

    /// Puts back what the computation with `ticket` gave, the language with its figures; `None` if the document is
    /// gone. Nothing if the entry was forgotten or another computation holds it now. Returns whether the figures
    /// changed.
    fn put(
        &self,
        doc: DocId,
        scope: Scope,
        ticket: u64,
        value: Option<(Language, LanguageFigures)>,
    ) -> bool {
        let mut entries = self.lock();
        let Some(entry) = entries
            .get_mut(&(doc, scope))
            .filter(|entry| entry.work == Work::Computing(ticket))
        else {
            return false;
        };
        let Some((language, figures)) = value else {
            entries.remove(&(doc, scope));
            return false;
        };
        let changed = entry.figures.as_ref() != Some(&figures);
        entry.figures = Some(figures);
        entry.language = Some(language);
        entry.work = Work::None;
        changed
    }
}

fn figures(language: &mut Language) -> LanguageFigures {
    LanguageFigures {
        expressivity: language.expressivity().to_string(),
        profiles: language.profiles().into_iter().map(Into::into).collect(),
    }
}

/// Builds or follows one language on a task: what it needs comes from `docs`, called on the task with
/// the latest snapshot, so a task that waited in the queue works on what is there when it runs.
pub(crate) struct Computing {
    /// The document's file name, for the title.
    pub(crate) name: String,
    pub(crate) doc: DocId,
    pub(crate) scope: Scope,
    pub(crate) cache: Arc<LanguageCache>,
    /// The closure of the document in the latest snapshot, the document first; `None` if it is gone.
    pub(crate) docs: Box<dyn Fn() -> Option<Closure> + Send>,
    /// Tells the views that the value changed.
    pub(crate) announce: Box<dyn Fn(DocIdDto) + Send>,
}

impl Task for Computing {
    type Output = ();

    fn title(&self) -> tasks::Words {
        match self.scope {
            Scope::Document => msg!("task-expressivity", name = text(self.name.clone())).into(),
            Scope::Closure => {
                msg!("task-expressivity-imports", name = text(self.name.clone())).into()
            }
        }
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }

    fn cancellable(&self) -> bool {
        false
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<()>) -> Result<(), TaskError> {
        ctx.indeterminate();
        // Another worker computing it needs no task of this pool; waiting for it cannot block.
        let Some((taken, ticket)) = self.cache.acquire(self.doc, self.scope, &|| false) else {
            return Ok(());
        };
        let computed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (self.docs)().map(|docs| {
                let mut language = taken
                    .and_then(|mut language| language.follow(&docs).then_some(language))
                    .unwrap_or_else(|| Language::build(self.scope, docs));
                let figures = figures(&mut language);
                (language, figures)
            })
        }));
        match computed {
            // Always, also if the figures stayed: a view waiting with `pending` asks again and finds them fitting.
            Ok(value) => {
                self.cache.put(self.doc, self.scope, ticket, value);
            }
            // Not busy for good: the next request tries again.
            Err(_) => {
                // The panic itself is in the log.
                logging::debug!("determining the expressivity panicked", doc = self.doc);
                self.cache.failed(self.doc, self.scope, ticket);
            }
        }
        (self.announce)(self.doc.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use model::{Editable, Format, LoadOptions, load};
    use tasks::{Config, Outcome, TaskManager};

    use super::*;

    const GUARD: Duration = Duration::from_secs(10);

    fn doc(text: &str) -> Arc<Document> {
        let src =
            format!("Prefix(:=<http://example.com/>)\nOntology(<http://example.com/o>\n{text}\n)");
        let options = LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        };
        let parsed = load(src.as_bytes(), &options).unwrap_or_else(|e| panic!("{e}"));
        Arc::new(Document::from_parsed(
            DocId::from_raw(1),
            "o.ofn".into(),
            Editable::default(),
            parsed,
        ))
    }

    /// A consumer of the language on the compute pool, like the details of the Language window.
    struct Consuming {
        cache: Arc<LanguageCache>,
        docs: Vec<(DocId, Arc<Document>)>,
    }

    impl Task for Consuming {
        type Output = Option<String>;

        fn title(&self) -> tasks::Words {
            "Consume".into()
        }

        fn kind(&self) -> TaskKind {
            TaskKind::Index
        }

        fn run(
            self: Box<Self>,
            _ctx: &TaskCtx<Option<String>>,
        ) -> Result<Option<String>, TaskError> {
            let until = Instant::now() + GUARD;
            let stop = move || Instant::now() > until;
            let doc = self.docs[0].0;
            Ok(self
                .cache
                .with(doc, Scope::Document, self.docs, &stop, |language| {
                    language.expressivity().to_string()
                })
                .done()
                .map(|(name, _)| name))
        }
    }

    #[test]
    fn language_figures_with_one_worker_finish() {
        let manager = TaskManager::with_config(Config {
            compute_threads: 1,
            ..Config::default()
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let cache = Arc::new(LanguageCache::default());
        let id = DocId::from_raw(1);
        let docs = vec![(id, doc("Declaration(Class(:A)) SubClassOf(:A :B)"))];
        // A request reserves the value; its task is submitted after a consumer already queued on the one worker.
        let (_, need) = cache.get(id, Scope::Document, &docs);
        assert!(matches!(need, Need::Task));
        let consumer = manager.submit(Consuming {
            cache: Arc::clone(&cache),
            docs: docs.clone(),
        });
        let source = docs.clone();
        let computing = manager.submit(Computing {
            name: "o.ofn".to_owned(),
            doc: id,
            scope: Scope::Document,
            cache: Arc::clone(&cache),
            docs: Box::new(move || Some(source.clone())),
            announce: Box::new(|_| {}),
        });
        let Outcome::Done(name) = consumer.wait() else {
            panic!("the consumer ended otherwise");
        };
        assert_eq!((*name).as_deref(), Some("AL"));
        assert!(matches!(computing.wait(), Outcome::Done(_)));
        let (figures, need) = cache.get(id, Scope::Document, &docs);
        assert!(matches!(need, Need::Nothing));
        assert_eq!(figures.map(|f| f.expressivity).as_deref(), Some("AL"));
    }

    #[test]
    fn cleared_language_cache_ignores_a_late_result() {
        let id = DocId::from_raw(1);
        let docs = vec![(id, doc("Declaration(Class(:A))"))];
        for clear in [true, false] {
            let cache = Arc::new(LanguageCache::default());
            let (entered, inside) = std::sync::mpsc::channel();
            let (go, wait) = std::sync::mpsc::channel::<()>();
            let worker = {
                let cache = Arc::clone(&cache);
                let docs = docs.clone();
                std::thread::spawn(move || {
                    cache.with(id, Scope::Document, docs, &|| false, |language| {
                        let _ = entered.send(());
                        let _ = wait.recv_timeout(GUARD);
                        language.expressivity().to_string()
                    })
                })
            };
            inside
                .recv_timeout(GUARD)
                .unwrap_or_else(|e| panic!("the worker computes: {e}"));
            if clear {
                // Another project state: a new request reserves the value anew while the old worker still runs.
                cache.clear();
                let (_, need) = cache.get(id, Scope::Document, &docs);
                assert!(matches!(need, Need::Task));
            } else {
                // The document is gone.
                cache.retain(|_| false);
            }
            let _ = go.send(());
            let _ = worker.join();
            if clear {
                let (_, need) = cache.get(id, Scope::Document, &docs);
                assert!(
                    matches!(need, Need::Wait),
                    "the new reservation stays, the late result does not count"
                );
            } else {
                assert!(
                    cache.lock().is_empty(),
                    "the late result does not bring back a gone document"
                );
            }
        }
    }
}
