//! Asking the servers of the web imports again after the project opened, for those who want that at every start.

use std::sync::Weak;

use super::*;
use crate::event::ImportsAsked;
use resolver::{CacheEntry, Resolution, WebSource};

/// How many servers are asked at once: the tasks that load and save files share the threads, and a server that does
/// not answer takes its time.
const AT_ONCE: usize = 2;

/// The addresses whose servers answered since the program started: at every start each is asked until it does, once per
/// opening of a project. A clone is the same list, so that the cores of an app share it.
#[derive(Clone, Default)]
pub struct AskedServers(Arc<Mutex<BTreeSet<String>>>);

impl AskedServers {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Those that answered by now.
    pub(super) fn so_far(&self) -> BTreeSet<String> {
        self.lock().clone()
    }

    fn insert(&self, address: String) {
        self.lock().insert(address);
    }
}

/// What the server of a web import answered about the copy loaded.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WebAnswer {
    /// When it was asked.
    pub(crate) at: SystemTime,
    /// Whether it confirmed the copy; else it was not reached.
    pub(crate) confirmed: bool,
}

/// What the servers asked answered.
#[derive(Default)]
struct Answers {
    asked: usize,
    failed: usize,
    newer: BTreeMap<String, (CacheEntry, WebSource)>,
}

impl Core {
    /// Asks the servers of the web imports that `state`, just opened, took from the cache unasked
    /// ([`OpenOptions::ask_later`]), except those that had answered (`asked`) before it opened, and reloads once if they have something
    /// newer. Returns at once: the group „Ask for Newer Web Imports“ does the work, and closing the project ends it.
    pub(super) fn ask_later(&self, state: &Arc<ProjectState>, asked: &BTreeSet<String>) {
        let access = project::web_options(&state.options, &state.settings());
        if !state.options.ask_later || !access.web.max_age.is_zero() || access.web.offline {
            return;
        }
        let Some(cache) = access.cache else {
            return;
        };
        let mut addresses = BTreeSet::new();
        for import in state.imports.iter() {
            if let Resolution::Web { fetch, source, .. } = &import.resolution {
                if !matches!(source.how, resolver::Obtained::Cached { .. }) {
                    // Its server answered while the project opened.
                    self.inner.asked_servers.insert(fetch.clone());
                } else if !asked.contains(fetch) {
                    addresses.insert(fetch.clone());
                }
            }
        }
        if addresses.is_empty() {
            return;
        }
        let group = self.inner.tasks.group(
            msg!("task-ask-servers", count = number(addresses.len())),
            TaskKind::Network,
            true,
        );
        *state
            .session
            .asking
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(group.id());
        if state.closed.load(Ordering::SeqCst) {
            // Closed before the group could be found.
            group.cancel();
        }
        let web = resolver::Web::new(resolver::Cache::new(cache), &access.web);
        // Not the core itself: one whose window is gone ends, and with it the questions.
        let (core, session) = (Arc::downgrade(&self.inner), Arc::clone(&state.session));
        let spawned = thread::Builder::new()
            .name("ask-servers".to_owned())
            .spawn(move || ask_servers(&core, &session, group, &web, addresses));
        if let Err(err) = spawned {
            logging::warn!("cannot ask the servers of the web imports", why = err);
        }
    }

    /// Takes the `answer` of the server at `address` for the project opening `session` into `answers`.
    fn answered(
        &self,
        session: &Arc<Session>,
        address: String,
        answer: Answer,
        answers: &Mutex<Answers>,
    ) {
        let mut answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
        answers.asked += 1;
        let answer = match answer {
            Ok(fetched) => {
                self.inner.asked_servers.insert(address.clone());
                if self.is_newer(session, &address, &fetched.0) {
                    answers.newer.insert(address, fetched);
                    return;
                }
                WebAnswer {
                    at: fetched.0.checked,
                    confirmed: true,
                }
            }
            Err(why) => {
                answers.failed += 1;
                logging::debug!(
                    "a server was not reached",
                    iri = logging::iri(&address),
                    why = why
                );
                WebAnswer {
                    at: SystemTime::now(),
                    confirmed: false,
                }
            }
        };
        session
            .web_answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(address, answer);
    }

    /// Has the views read again how old the copies of web imports are.
    pub(super) fn tell_imports_asked(&self) {
        self.inner.events.send(&Event::ImportsAsked(ImportsAsked {
            revision: self.inner.snapshots.latest().revision().into(),
        }));
    }

    /// Whether `entry`, the answer for `address`, is another version than the project opening `session` has loaded;
    /// `false` once nothing there is fetched at `address`.
    fn is_newer(&self, session: &Arc<Session>, address: &str, entry: &CacheEntry) -> bool {
        let Ok(state) = self.project_of(session) else {
            return false;
        };
        let snapshot = self.inner.snapshots.latest();
        state
            .imports
            .iter()
            .filter_map(|import| match &import.resolution {
                Resolution::Web { fetch, file, .. } if fetch == address => Some(file),
                _ => None,
            })
            .any(|file| {
                *file != entry.content
                    || snapshot
                        .documents()
                        .find(|document| document.path() == file)
                        .is_none_or(|document| document.file().hash.to_string() != entry.hash)
            })
    }
}

/// Asks the servers of `addresses` within `group`, tells the views of `core` what they say about the copies the project
/// opening `session` has loaded, and reloads what they have newer. A server that does not answer leaves its copy. If the
/// user cancels, what came before counts all the same: the cache has it already.
fn ask_servers(
    core: &Weak<Inner>,
    session: &Arc<Session>,
    group: tasks::TaskGroup,
    web: &resolver::Web,
    addresses: BTreeSet<String>,
) {
    let start = Instant::now();
    let core = || core.upgrade().map(|inner| Core { inner });
    let rest = Mutex::new(addresses.into_iter());
    let answers = Mutex::new(Answers::default());
    let next = || rest.lock().unwrap_or_else(PoisonError::into_inner).next();
    // Each asks one server after the other, so that a slow one holds up no more than its own turn.
    let ask = || {
        while !group.is_cancelled()
            && let Some(address) = next()
        {
            let answer = Arc::default();
            let task = Asking {
                address: address.clone(),
                web: web.clone(),
                answer: Arc::clone(&answer),
            };
            let answer = match crate::task::settled(&group.submit(task, 1), &answer) {
                Ok(answer) => answer,
                Err(ApiError::Cancelled) => continue,
                Err(err) => Err(err.message()),
            };
            let Some(core) = core() else { return };
            core.answered(session, address, answer, &answers);
        }
    };
    thread::scope(|scope| {
        for _ in 1..AT_ONCE {
            let spawned = thread::Builder::new()
                .name("ask-servers".to_owned())
                .spawn_scoped(scope, ask);
            if let Err(err) = spawned {
                logging::warn!("fewer servers of web imports are asked at once", why = err);
            }
        }
        ask();
    });
    let cancelled = group.is_cancelled();
    group.finish();
    let Answers {
        asked,
        failed,
        newer,
    } = answers.into_inner().unwrap_or_else(PoisonError::into_inner);
    let renewed = newer.len();
    if failed > 0 {
        logging::warn!(
            "servers of web imports did not answer; the cached copies stay",
            asked = asked,
            renewed = renewed,
            failed = failed,
            took = start.elapsed()
        );
    } else {
        logging::info!(
            "servers of web imports asked",
            asked = asked,
            renewed = renewed,
            failed = failed,
            cancelled = cancelled,
            took = start.elapsed()
        );
    }
    let Some(core) = core() else { return };
    // What is reloaded tells for itself.
    if asked > renewed && core.project_of(session).is_ok() {
        core.tell_imports_asked();
    }
    if newer.is_empty() {
        return;
    }
    match core.reload_refreshed(Refreshed {
        session: Arc::clone(session),
        fetched: newer,
    }) {
        Ok(_) | Err(ApiError::NoProject | ApiError::Cancelled | ApiError::Stopped) => {}
        Err(err) => logging::warn!("newer web imports are not loaded", why = err),
    }
}

/// Asking the server of one web import. A server that does not answer is no failure of the task: nobody waits for it,
/// and the cached copy serves.
struct Asking {
    address: String,
    web: resolver::Web,
    /// Takes the answer, also of a question cancelled once the cache had it.
    answer: Arc<Mutex<Option<Result<Answer, ApiError>>>>,
}

/// What the server has, or why it did not say.
type Answer = Result<(CacheEntry, WebSource), Message>;

impl Task for Asking {
    type Output = ();

    fn title(&self) -> tasks::Words {
        refresh_title(&self.address)
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Network
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.indeterminate();
        let answer = self.web.refresh(&self.address, &|| ctx.is_cancelled());
        tasks::pause::point("asking.answered");
        if answer.is_err() {
            ctx.checkpoint()?;
        }
        let answer = answer.map_err(|attempt| crate::view::attempt(&attempt));
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(Ok(answer));
        Ok(())
    }
}
