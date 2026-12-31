//! Asking the servers of the web imports again after the project opened, for those who want that at every start.

use std::collections::VecDeque;

use super::*;
use resolver::{CacheEntry, Resolution, WebSource};

/// How many servers are asked at once: the tasks that load and save files share the threads, and a server that does
/// not answer takes its time.
const AT_ONCE: usize = 2;

/// The addresses whose servers were asked since the program started: at every start each is asked once. A clone is the
/// same list, so that the cores of an app share it.
#[derive(Clone, Default)]
pub struct AskedServers(Arc<Mutex<BTreeSet<String>>>);

impl AskedServers {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Those asked by now.
    pub(super) fn so_far(&self) -> BTreeSet<String> {
        self.lock().clone()
    }

    fn insert(&self, address: String) {
        self.lock().insert(address);
    }
}

impl Core {
    /// Asks the servers of the web imports that `state`, just opened, took from the cache unasked
    /// ([`OpenOptions::ask_later`]), except those `asked` before it opened, and reloads once if they have something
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
        let (core, session) = (self.clone(), Arc::clone(&state.session));
        let spawned = thread::Builder::new()
            .name("ask-servers".to_owned())
            .spawn(move || core.ask_servers(&session, group, &web, addresses));
        if let Err(err) = spawned {
            logging::warn!("cannot ask the servers of the web imports", why = err);
        }
    }

    /// Asks the servers of `addresses` within `group` and reloads what they have newer than the project opening
    /// `session` has loaded. A server that does not answer leaves the copy in the cache.
    fn ask_servers(
        &self,
        session: &Arc<Session>,
        group: tasks::TaskGroup,
        web: &resolver::Web,
        addresses: BTreeSet<String>,
    ) {
        let start = Instant::now();
        let (mut asked, mut failed) = (0_usize, 0_usize);
        let mut newer = BTreeMap::new();
        let mut rest = addresses.into_iter();
        let mut waiting = VecDeque::new();
        loop {
            while waiting.len() < AT_ONCE
                && let Some(address) = rest.next()
            {
                let task = Asking {
                    address: address.clone(),
                    web: web.clone(),
                };
                waiting.push_back((address, group.submit(task, 1)));
            }
            let Some((address, handle)) = waiting.pop_front() else {
                break;
            };
            let answer = match crate::task::done(handle.wait()) {
                Ok(answer) => answer,
                // What came before counts all the same: the cache has it already.
                Err(ApiError::Cancelled) => break,
                Err(err) => Arc::new(Err(err.message())),
            };
            asked += 1;
            self.inner.asked_servers.insert(address.clone());
            match answer.as_ref() {
                Ok(fetched) => {
                    if self.is_newer(session, &address, &fetched.0) {
                        newer.insert(address, fetched.clone());
                    }
                }
                Err(why) => {
                    failed += 1;
                    logging::debug!(
                        "a server was not reached",
                        iri = logging::iri(&address),
                        why = why
                    );
                }
            }
        }
        let cancelled = group.is_cancelled();
        group.finish();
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
        if newer.is_empty() {
            return;
        }
        match self.reload_refreshed(Refreshed {
            session: Arc::clone(session),
            fetched: newer,
        }) {
            Ok(_) | Err(ApiError::NoProject | ApiError::Cancelled | ApiError::Stopped) => {}
            Err(err) => logging::warn!("newer web imports are not loaded", why = err),
        }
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

/// Asking the server of one web import. A server that does not answer is no failure of the task: nobody waits for it,
/// and the cached copy serves.
struct Asking {
    address: String,
    web: resolver::Web,
}

impl Task for Asking {
    type Output = Result<(CacheEntry, WebSource), Message>;

    fn title(&self) -> tasks::Words {
        refresh_title(&self.address)
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Network
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.indeterminate();
        let answer = self.web.refresh(&self.address, &|| ctx.is_cancelled());
        ctx.checkpoint()?;
        Ok(answer.map_err(|attempt| crate::view::attempt(&attempt)))
    }
}
