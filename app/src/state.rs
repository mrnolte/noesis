//! What the app keeps between starts in its data folder: the recent projects, the folder chosen last, the projects
//! open at exit, and from earlier versions the current ontology per project folder, which the UI state of the project
//! takes over once. JSON files; a missing file is an empty one, a broken one too, and is set aside before a new one is
//! written. What the user chooses (theme, answers kept with „Don't Ask Again“) are settings, not state; earlier versions
//! kept them here, and [`move_preferences`] takes them over once.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use api::workspace::{SettingsError, read_workspace, set_aside, write_workspace};
use api::{CurrentOntology, ExternalDrop, Theme};
use camino::{Utf8Path, Utf8PathBuf};
use serde::{Deserialize, Serialize};
use specta::Type;

/// The file name in the app's data folder.
const FILE: &str = "current-ontologies.json";

/// The current ontologies by project folder, as earlier versions kept them; read only, to take them over.
pub struct Kept {
    file: Option<PathBuf>,
}

impl Kept {
    /// The store in `folder`; `None` keeps nothing (no data folder).
    pub fn new(folder: Option<PathBuf>) -> Kept {
        Kept {
            file: folder.map(|f| f.join(FILE)),
        }
    }

    fn read(file: &Path) -> BTreeMap<String, CurrentOntology> {
        fs::read_to_string(file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// The ontology that was current in `root`.
    pub fn get(&self, root: &Utf8Path) -> Option<CurrentOntology> {
        let file = self.file.as_ref()?;
        Kept::read(file).remove(root.as_str())
    }
}

/// The file of the user-wide state in the app's data folder: recent projects, the folder chosen last, the projects
/// open at exit.
const USER_FILE: &str = "user.json";

/// How long the next start waits for the places of the projects to open again; one that does not answer until then
/// counts as gone.
const REOPEN_WAIT: Duration = Duration::from_secs(5);

/// How many recent projects are kept.
pub const RECENT_MAX: usize = 30;

/// A project opened before, newest first in [`UserState::list`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RecentProject {
    /// The folder or file as it was opened last, absolute.
    pub path: String,
    /// The project's display name: from its `.noesis/settings.toml`, else the folder's or the file's.
    pub name: String,
    /// Whether it is a folder (else an ontology file).
    pub folder: bool,
    /// When it was opened last, in milliseconds since the Unix epoch.
    pub opened_ms: u64,
    /// Whether the path is gone (deleted, renamed, a drive offline): listed, but it does not open. Not until its drive
    /// answered.
    pub missing: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RecentEntry {
    path: String,
    folder: bool,
    opened_ms: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct UserFile {
    #[serde(default)]
    projects: Vec<RecentEntry>,
    /// The folder chosen last in the open dialog.
    #[serde(default)]
    last_folder: Option<String>,
    /// The theme as earlier versions kept it; read once to take it over into the settings, never written.
    #[serde(default, skip_serializing)]
    theme: Option<Theme>,
    /// The answer for dropped ontologies and catalogs as earlier versions kept it; as `theme`.
    #[serde(default, skip_serializing)]
    external_drop: Option<ExternalDrop>,
    /// The projects of the project windows, kept up to date while they open and close and left as they are when the
    /// app ends: the next start without a project on the command line opens them again.
    #[serde(default)]
    open_at_exit: Vec<String>,
}

/// Takes the preferences earlier versions kept in the user-wide state `kept` over into the user settings
/// `settings`, once: they leave the state, and a value the settings already have stays.
pub fn move_preferences(kept: &UserState, settings: &api::UserSettings) {
    let (theme, drop) = kept.preferences();
    // Taken over, or the settings have their own: only then does the state forget it.
    let moved = |key: &'static str, set: &dyn Fn() -> Result<(), api::ApiError>| {
        settings.is_set(key)
            || set()
                .inspect_err(|err| {
                    api::logging::warn!(
                        "cannot take a preference over into the user settings",
                        why = err,
                        key = key
                    );
                })
                .is_ok()
    };
    let theme_moved = theme.is_some_and(|theme| {
        moved(api::options::APPEARANCE_THEME.key(), &|| {
            settings.set(&api::options::APPEARANCE_THEME, Some(&theme.setting()))
        })
    });
    let drop_moved = drop.is_some_and(|drop| {
        moved(api::options::EDITOR_EXTERNAL_DROP.key(), &|| {
            settings.set(
                &api::options::EDITOR_EXTERNAL_DROP,
                Some(&ExternalDrop::setting(Some(drop))),
            )
        })
    });
    kept.forget_preferences(theme.filter(|_| theme_moved), drop.filter(|_| drop_moved));
}

/// The user-wide state: the recent projects, the folder chosen last in the open dialog, the projects open at exit. A JSON
/// file in the app's data folder; a missing file is an empty one, a broken one is set aside. The lock keeps two windows
/// of this process from writing at once; nothing that may wait for a drive (comparing and looking up the projects) runs
/// under it.
pub struct UserState {
    file: Option<Utf8PathBuf>,
    lock: Mutex<()>,
    /// The app ends: the projects to open at the next start are decided. Held while they are written.
    ended: Mutex<bool>,
    looked: Mutex<Looked>,
    /// A look-up ended.
    answered: Condvar,
    /// Holds each comparison of places until the test lets it go.
    #[cfg(test)]
    comparing: Mutex<Option<std::sync::Arc<std::sync::Barrier>>>,
    /// Runs before each look-up, with its path.
    #[cfg(test)]
    looking: Mutex<Option<Looking>>,
}

#[cfg(test)]
type Looking = Arc<dyn Fn(&str) + Send + Sync>;

/// What the file system said of the projects, by their path.
#[derive(Default)]
struct Looked {
    found: HashMap<String, Found>,
    /// The look-ups that run, each with what hears its answer if someone went on without it.
    running: HashMap<String, Option<Late>>,
}

/// Runs when a look-up nobody waited for changed what is known.
type Late = Arc<dyn Fn() + Send + Sync>;

/// What a look-up found.
#[derive(Clone, PartialEq, Eq)]
struct Found {
    name: String,
    missing: bool,
}

/// How often a file that cannot be read is tried again, and after how long: a virus scanner or a backup holds it only
/// for a moment.
const READ_AGAIN: (u32, Duration) = (3, Duration::from_millis(20));

/// Why the user-wide state did not read.
enum Unread {
    /// The file holds no state.
    Broken,
    /// It could not be read: nothing says what it holds.
    Failed(SettingsError),
}

/// The state in `file`; an empty one if there is no file.
fn load(file: &Utf8Path) -> Result<UserFile, Unread> {
    let (mut again, pause) = READ_AGAIN;
    loop {
        match read_workspace(file) {
            Ok(None) => return Ok(UserFile::default()),
            Ok(Some(text)) => return serde_json::from_str(&text).map_err(|_| Unread::Broken),
            Err(SettingsError::Io { source, .. }) if source.kind() == ErrorKind::InvalidData => {
                return Err(Unread::Broken);
            }
            Err(err) if again == 0 => return Err(Unread::Failed(err)),
            Err(_) => {
                again -= 1;
                std::thread::sleep(pause);
            }
        }
    }
}

impl UserState {
    /// The store in `folder`; `None` keeps nothing (no data folder).
    pub fn new(folder: Option<PathBuf>) -> UserState {
        UserState {
            file: folder.and_then(|f| Utf8PathBuf::from_path_buf(f.join(USER_FILE)).ok()),
            lock: Mutex::new(()),
            ended: Mutex::new(false),
            looked: Mutex::new(Looked::default()),
            answered: Condvar::new(),
            #[cfg(test)]
            comparing: Mutex::new(None),
            #[cfg(test)]
            looking: Mutex::new(None),
        }
    }

    /// What the file holds; nothing if it does not read.
    fn read(&self) -> UserFile {
        self.file
            .as_ref()
            .and_then(|file| load(file).ok())
            .unwrap_or_default()
    }

    /// Writes the file changed by `change`; not over one that cannot be read now or be set aside, as what it holds
    /// would be lost. Returns whether the new state reached the file.
    fn change(&self, change: impl FnOnce(&mut UserFile)) -> bool {
        let Some(file) = &self.file else {
            return false;
        };
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let loaded = match load(file) {
            Ok(state) => Ok(state),
            Err(Unread::Broken) => set_aside(file).map(|_| UserFile::default()),
            Err(Unread::Failed(err)) => Err(err),
        };
        let mut state = match loaded {
            Ok(state) => state,
            Err(err) => {
                api::logging::error!("cannot load the session to update it", why = err);
                return false;
            }
        };
        change(&mut state);
        let Ok(text) = serde_json::to_string_pretty(&state) else {
            api::logging::error!("cannot serialize the session", file = file);
            return false;
        };
        if let Err(err) = write_workspace(file, &text) {
            api::logging::error!("cannot save the session", why = err);
            return false;
        }
        true
    }

    fn looked(&self) -> MutexGuard<'_, Looked> {
        self.looked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The recent projects, newest first, with what [`UserState::look_up`] found last: this asks none of their drives.
    /// One not looked up yet has the name of its folder or file.
    pub fn list(&self) -> Vec<RecentProject> {
        let projects = self.read().projects;
        let looked = self.looked();
        projects
            .into_iter()
            .map(|entry| {
                let found = looked.found.get(&entry.path);
                RecentProject {
                    missing: found.is_some_and(|found| found.missing),
                    name: found.map_or_else(
                        || api::default_project_name(Utf8Path::new(&entry.path)),
                        |found| found.name.clone(),
                    ),
                    path: entry.path,
                    folder: entry.folder,
                    opened_ms: entry.opened_ms,
                }
            })
            .collect()
    }

    /// Asks the file system for the names of the recent projects and whether they are there, for [`UserState::list`].
    /// Waits at most `wait` for the answers; `late` runs for each one after that which changes the list.
    pub fn look_up_recent(
        self: &Arc<Self>,
        wait: Duration,
        late: impl Fn() + Send + Sync + 'static,
    ) {
        let paths: Vec<String> = self.read().projects.into_iter().map(|p| p.path).collect();
        self.look_up(&paths, wait, Some(Arc::new(late)));
    }

    /// Looks `paths` up, each on a thread of its own: one drive that does not answer holds up no other project. A path
    /// whose look-up still runs is not asked for again.
    fn look_up(self: &Arc<Self>, paths: &[String], wait: Duration, late: Option<Late>) {
        let mut looked = self.looked();
        for path in paths {
            if looked.running.contains_key(path) {
                continue;
            }
            let (state, asked) = (Arc::clone(self), path.clone());
            let spawned = std::thread::Builder::new()
                .name("recent-project".to_owned())
                .spawn(move || {
                    if let Some(late) = state.look(&asked) {
                        late();
                    }
                });
            match spawned {
                Ok(_) => {
                    looked.running.insert(path.clone(), None);
                }
                Err(err) => api::logging::warn!(
                    "cannot look a recent project up",
                    why = err,
                    path = Utf8Path::new(path)
                ),
            }
        }
        let until = Instant::now() + wait;
        while paths.iter().any(|path| looked.running.contains_key(path)) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                for path in paths {
                    if let Some(hears) = looked.running.get_mut(path)
                        && late.is_some()
                    {
                        hears.clone_from(&late);
                    }
                }
                return;
            }
            looked = self
                .answered
                .wait_timeout(looked, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Looks `path` up; what is to hear that this changed what is known, if someone stopped waiting for it.
    fn look(&self, path: &str) -> Option<Late> {
        #[cfg(test)]
        {
            let looking = self
                .looking
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if let Some(looking) = looking {
                looking(path);
            }
        }
        let missing = !Path::new(path).exists();
        let found = Found {
            missing,
            name: if missing {
                api::default_project_name(Utf8Path::new(path))
            } else {
                api::project_display_name(Utf8Path::new(path))
            },
        };
        let mut looked = self.looked();
        let before = looked.found.insert(path.to_owned(), found.clone());
        let late = looked.running.remove(path).flatten();
        self.answered.notify_all();
        late.filter(|_| before != Some(found))
    }

    /// The entries of the list as written now but `own`, and those of them that name the place `path`. Compared
    /// without the lock: asking the file system may wait for a drive.
    fn entries_at(&self, path: &Utf8Path, own: &str) -> (Vec<String>, Vec<String>) {
        let place = api::paths::Located::of(path);
        let seen: Vec<String> = self
            .read()
            .projects
            .into_iter()
            .map(|entry| entry.path)
            .filter(|entry| entry != own)
            .collect();
        let same = seen
            .iter()
            .filter(|entry| {
                #[cfg(test)]
                if let Some(barrier) = self
                    .comparing
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
                {
                    barrier.wait();
                    barrier.wait();
                }
                place.same_as(Utf8Path::new(entry))
            })
            .cloned()
            .collect();
        (seen, same)
    }

    /// Whether `entry` of the list names the place `path`, given what [`entries_at`](Self::entries_at) found: an
    /// entry another window wrote since is compared by its spelling only, as the lock is held now.
    fn names(path: &Utf8Path, (seen, same): &(Vec<String>, Vec<String>), entry: &str) -> bool {
        same.iter().any(|s| s == entry)
            || !seen.iter().any(|s| s == entry)
                && api::paths::Located::of(path).spelt_as(Utf8Path::new(entry))
    }

    /// Puts `path` on top, opened at `opened_ms`; an older entry for the same place goes.
    pub fn add(&self, path: &Utf8Path, folder: bool, opened_ms: u64) {
        let own = api::paths::without_trailing_separators(path).to_owned();
        // At once, as the app may end while a drive is asked; the same place in another spelling goes after that.
        let place = api::paths::Located::of(path);
        self.change(|state| {
            state
                .projects
                .retain(|entry| !place.spelt_as(Utf8Path::new(&entry.path)));
            let entry = RecentEntry {
                path: own.clone(),
                folder,
                opened_ms,
            };
            state.projects.insert(0, entry);
        });
        let found = self.entries_at(path, &own);
        self.change(|state| {
            state
                .projects
                .retain(|entry| entry.path == own || !Self::names(path, &found, &entry.path));
            state.projects.truncate(RECENT_MAX);
        });
    }

    /// Removes the entry `path` from the list.
    pub fn forget(&self, path: &Utf8Path) {
        let place = api::paths::Located::of(path);
        self.change(|state| {
            state
                .projects
                .retain(|entry| !place.spelt_as(Utf8Path::new(&entry.path)));
        });
    }

    /// The folder chosen last in the open dialog.
    pub fn last_folder(&self) -> Option<Utf8PathBuf> {
        self.read().last_folder.map(Utf8PathBuf::from)
    }

    /// Keeps `folder` as the one chosen last in the open dialog.
    pub fn set_last_folder(&self, folder: &Utf8Path) {
        self.change(|state| state.last_folder = Some(folder.to_string()));
    }

    /// The preferences earlier versions kept here: the theme and the answer for dropped files.
    fn preferences(&self) -> (Option<Theme>, Option<ExternalDrop>) {
        let kept = self.read();
        (kept.theme, kept.external_drop)
    }

    /// Removes the preferences earlier versions kept here if they are still `theme` and `drop`; `None` keeps one.
    fn forget_preferences(&self, theme: Option<Theme>, drop: Option<ExternalDrop>) {
        if theme.is_some() || drop.is_some() {
            self.change(|state| {
                if theme.is_some() && state.theme == theme {
                    state.theme = None;
                }
                if drop.is_some() && state.external_drop == drop {
                    state.external_drop = None;
                }
            });
        }
    }

    /// The projects open when the app ended last, in the order of their windows; gone ones left out. May wait for a
    /// drive, at most [`REOPEN_WAIT`].
    pub fn open_at_exit(self: &Arc<Self>) -> Vec<Utf8PathBuf> {
        let started = Instant::now();
        let projects = self.open_at_exit_within(REOPEN_WAIT);
        api::logging::info!(
            "session restored",
            projects = projects.len(),
            took = started.elapsed()
        );
        projects
    }

    fn open_at_exit_within(self: &Arc<Self>, wait: Duration) -> Vec<Utf8PathBuf> {
        let projects = self.read().open_at_exit;
        self.look_up(&projects, wait, None);
        let looked = self.looked();
        projects
            .into_iter()
            .filter(|path| {
                let found = looked.found.get(path);
                if found.is_none() {
                    api::logging::warn!(
                        "a project to open again does not answer",
                        path = Utf8Path::new(path)
                    );
                }
                found.is_some_and(|found| !found.missing)
            })
            .map(Utf8PathBuf::from)
            .collect()
    }

    /// Keeps `projects` as the projects of the open project windows; nothing once the app ends
    /// ([`UserState::set_open_at_exit`]). They are asked for under the lock of what is written, so that the last
    /// answer is the one kept.
    pub fn set_open(&self, projects: impl FnOnce() -> Vec<Utf8PathBuf>) {
        let ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        if !*ended {
            self.keep_open(&projects());
        }
    }

    /// The app ends: keeps `projects` for good, those of the last time with `None`.
    pub fn set_open_at_exit(&self, projects: impl FnOnce() -> Option<Vec<Utf8PathBuf>>) {
        let mut ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        *ended = true;
        if let Some(projects) = projects() {
            self.keep_open(&projects);
        }
    }

    fn keep_open(&self, projects: &[Utf8PathBuf]) {
        let started = Instant::now();
        let saved = self.change(|state| {
            state.open_at_exit = projects.iter().map(ToString::to_string).collect();
        });
        if saved {
            api::logging::info!(
                "session saved",
                projects = projects.len(),
                took = started.elapsed()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recent_in(dir: &tempfile::TempDir) -> Arc<UserState> {
        Arc::new(UserState::new(Some(dir.path().join("state"))))
    }

    #[test]
    fn session_restores_and_keeps_the_number_of_projects_in_the_log() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let text = crate::log_of(|| {
            let state = recent_in(&dir);
            state.set_open_at_exit(|| Some(vec![]));
            assert!(recent_in(&dir).open_at_exit().is_empty());
        });
        assert!(text.contains("session saved projects=0"), "{text}");
        assert!(text.contains("session restored projects=0"), "{text}");
    }

    /// Holds every look-up of a path with `offline` in it until the returned sender is dropped.
    fn hold_offline(state: &UserState) -> std::sync::mpsc::Sender<()> {
        let (let_go, held) = std::sync::mpsc::channel::<()>();
        let held = Mutex::new(held);
        *state.looking.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Arc::new(move |path| {
                if path.contains("offline") {
                    let _ = held.lock().unwrap_or_else(PoisonError::into_inner).recv();
                }
            }));
        let_go
    }

    #[test]
    fn preferences_stay_when_the_settings_cannot_take_them() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let folder = dir.path().join("state");
        fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
        fs::write(folder.join(USER_FILE), r#"{"theme":"Dark"}"#).unwrap_or_else(|e| panic!("{e}"));
        let user = UserState::new(Some(folder.clone()));
        move_preferences(&user, &api::UserSettings::none());
        assert_eq!(user.preferences().0, Some(Theme::Dark));
    }

    #[test]
    fn preferences_move_from_user_state_once() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let folder = dir.path().join("state");
        fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{e}"));
        fs::write(
            folder.join(USER_FILE),
            r#"{"projects":[],"last_folder":"/x","theme":"Dark","external_drop":"OpenAsProject"}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let path = Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let settings = api::UserSettings::at(path.clone());
        let user = UserState::new(Some(folder.clone()));
        move_preferences(&user, &settings);
        let now = settings.settings();
        assert_eq!(
            now.get(&api::options::APPEARANCE_THEME),
            api::options::Theme::Dark
        );
        assert_eq!(
            now.get(&api::options::EDITOR_EXTERNAL_DROP),
            api::options::ExternalDrop::OpenAsProject
        );
        let left = fs::read_to_string(folder.join(USER_FILE)).unwrap_or_default();
        assert!(
            !left.contains("theme") && !left.contains("external_drop"),
            "{left}"
        );
        assert!(left.contains("/x"), "the state stays: {left}");
        // Once: a later change stays, also when a file of an earlier version shows up with a theme again.
        settings
            .set(
                &api::options::APPEARANCE_THEME,
                Some(&api::options::Theme::Light),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        move_preferences(&user, &settings);
        fs::write(folder.join(USER_FILE), r#"{"theme":"Dark"}"#).unwrap_or_else(|e| panic!("{e}"));
        move_preferences(&user, &settings);
        assert_eq!(
            settings.settings().get(&api::options::APPEARANCE_THEME),
            api::options::Theme::Light,
            "a value the settings have stays"
        );
    }

    fn paths(recent: &UserState) -> Vec<String> {
        recent.list().into_iter().map(|p| p.path).collect()
    }

    #[test]
    fn the_projects_open_at_exit_stay_while_the_windows_go() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let a = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let state = recent_in(&dir);
        state.set_open_at_exit(|| Some(vec![a.clone()]));
        // A project that closes or fails to open while the app ends.
        state.set_open(Vec::new);
        assert_eq!(recent_in(&dir).open_at_exit(), vec![a.clone()]);
        // Ended without a window, the ones of the last time stay.
        let next = recent_in(&dir);
        next.set_open_at_exit(|| None);
        next.set_open(Vec::new);
        assert_eq!(recent_in(&dir).open_at_exit(), vec![a]);
    }

    /// The projects of the open windows are kept for the next start; gone ones drop.
    #[test]
    fn reopens_projects_open_at_exit() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let state = recent_in(&dir);
        assert!(state.open_at_exit().is_empty());
        let a = Utf8PathBuf::from_path_buf(dir.path().join("a"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let gone = a.with_file_name("gone");
        fs::create_dir_all(&a).unwrap_or_else(|e| panic!("{e}"));
        state.set_open(|| vec![a.clone(), gone]);
        assert_eq!(recent_in(&dir).open_at_exit(), vec![a]);
        state.set_open(Vec::new);
        assert!(recent_in(&dir).open_at_exit().is_empty());
    }

    #[test]
    fn recent_projects_compare_outside_the_lock() {
        use std::sync::{Barrier, mpsc};
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        recent.add(Utf8Path::new("/a"), true, 1);
        let barrier = Arc::new(Barrier::new(2));
        *recent
            .comparing
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&barrier));
        let adding = std::thread::spawn({
            let recent = Arc::clone(&recent);
            move || recent.add(Utf8Path::new("/b"), true, 2)
        });
        barrier.wait();
        // While a comparison waits, another window writes.
        let (done, written) = mpsc::channel();
        let writer = std::thread::spawn({
            let recent = Arc::clone(&recent);
            move || {
                recent.set_last_folder(Utf8Path::new("/work"));
                // The same place in another spelling, written while the comparison ran: it goes as well.
                recent.change(|state| {
                    state.projects.insert(
                        0,
                        RecentEntry {
                            path: "/b/".to_owned(),
                            folder: true,
                            opened_ms: 1,
                        },
                    );
                });
                let _ = done.send(());
            }
        });
        let unheld = written.recv_timeout(Duration::from_secs(10)).is_ok();
        barrier.wait();
        writer.join().unwrap_or_else(|_| panic!("writer"));
        adding.join().unwrap_or_else(|_| panic!("adding"));
        assert!(unheld, "a comparison held the lock");
        assert_eq!(
            recent.last_folder().as_deref(),
            Some(Utf8Path::new("/work"))
        );
        assert_eq!(paths(&recent), ["/b", "/a"]);
    }

    #[test]
    fn recent_moves_reopened_project_to_top() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        recent.add(Utf8Path::new("/a"), true, 1);
        recent.add(Utf8Path::new("/b/o.ttl"), false, 2);
        assert_eq!(paths(&recent), ["/b/o.ttl", "/a"]);
        recent.add(Utf8Path::new("/a"), true, 3);
        assert_eq!(paths(&recent), ["/a", "/b/o.ttl"]);
        let top = &recent.list()[0];
        assert!(top.folder);
        assert_eq!(top.opened_ms, 3);
        recent.forget(Utf8Path::new("/a"));
        assert_eq!(paths(&recent), ["/b/o.ttl"]);
    }

    #[test]
    fn recent_dedupes_normalized_paths() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        recent.add(Utf8Path::new("/p/q"), true, 1);
        recent.add(Utf8Path::new("/p/q/"), true, 2);
        assert_eq!(
            paths(&recent),
            ["/p/q"],
            "a trailing separator is the same folder"
        );
        if cfg!(windows) {
            recent.add(Utf8Path::new(r"C:\Work\Pizza"), true, 3);
            recent.add(Utf8Path::new("c:/work/pizza"), true, 4);
            assert_eq!(
                paths(&recent),
                ["c:/work/pizza", "/p/q"],
                "Windows paths compare without case and separator style; the last spelling wins"
            );
        }
    }

    #[test]
    fn recent_root_folder_stays_absolute() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        recent.add(Utf8Path::new("/"), true, 1);
        assert_eq!(paths(&recent)[0], "/");
        if cfg!(windows) {
            recent.add(Utf8Path::new("C:/"), true, 2);
            recent.add(Utf8Path::new(r"\\server\share\"), true, 3);
            assert_eq!(paths(&recent)[..2], [r"\\server\share", "C:/"]);
        }
    }

    #[test]
    fn recent_keeps_missing_paths_marked() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        let here = Utf8Path::from_path(dir.path()).unwrap_or_else(|| panic!("not UTF-8"));
        let gone = here.join("gone");
        recent.add(here, true, 1);
        recent.add(&gone, true, 2);
        recent.look_up_recent(Duration::from_secs(60), || {});
        let list = recent.list();
        assert_eq!(list.len(), 2, "a missing project stays in the list");
        assert!(list[0].missing, "{list:?}");
        assert!(!list[1].missing, "{list:?}");
    }

    #[test]
    fn recent_broken_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let state = dir.path().join("state");
        fs::create_dir_all(&state).unwrap_or_else(|e| panic!("{e}"));
        fs::write(state.join(USER_FILE), "{ not json").unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        assert!(recent.list().is_empty());
        recent.add(Utf8Path::new("/a"), true, 1);
        assert_eq!(paths(&recent), ["/a"], "the state starts anew");
        let aside = fs::read_to_string(state.join(format!("{USER_FILE}.bak")));
        assert_eq!(aside.unwrap_or_default(), "{ not json");
        assert!(
            UserState::new(None).list().is_empty(),
            "no data folder keeps nothing"
        );
    }

    /// A file that cannot be read for a moment says nothing about what it holds: it is not written over.
    #[test]
    fn an_unreadable_user_file_is_not_written_over() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        recent.add(Utf8Path::new("/a"), true, 1);
        recent.add(Utf8Path::new("/b"), true, 2);
        let file = dir.path().join("state").join(USER_FILE);
        // Another program lets it be written, but not read.
        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_SHARE_WRITE: u32 = 2;
            fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_WRITE)
                .open(&file)
                .unwrap_or_else(|e| panic!("{e}"))
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o200))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        recent.set_last_folder(Utf8Path::new("/c"));
        #[cfg(windows)]
        drop(held);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // The file as it is by now: one written anew has permissions of its own.
            let _ = fs::set_permissions(&file, fs::Permissions::from_mode(0o600));
        }
        assert_eq!(paths(&recent), ["/b", "/a"]);
    }

    #[test]
    fn recent_is_capped() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        for n in 0..(RECENT_MAX as u64 + 5) {
            recent.add(Utf8Path::new(&format!("/p{n}")), true, n);
        }
        let list = paths(&recent);
        assert_eq!(list.len(), RECENT_MAX);
        assert_eq!(list[0], format!("/p{}", RECENT_MAX + 4));
    }

    #[test]
    fn recent_keeps_last_chosen_folder() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        assert_eq!(recent.last_folder(), None);
        recent.set_last_folder(Utf8Path::new("/work"));
        recent.add(Utf8Path::new("/a"), true, 1);
        assert_eq!(
            recent_in(&dir).last_folder().as_deref(),
            Some(Utf8Path::new("/work"))
        );
    }

    #[test]
    fn current_ontology_of_earlier_versions_is_read() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let state = dir.path().join("state");
        fs::create_dir_all(&state).unwrap_or_else(|e| panic!("{e}"));
        fs::write(
            state.join(FILE),
            r#"{"/p": {"ontology_iri": "http://e/o", "path": "o.ttl"}}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let kept = Kept::new(Some(state));
        let current = CurrentOntology {
            ontology_iri: Some("http://e/o".to_owned()),
            path: Some("o.ttl".into()),
        };
        assert_eq!(kept.get(Utf8Path::new("/p")), Some(current));
        assert_eq!(kept.get(Utf8Path::new("/q")), None);
        assert_eq!(Kept::new(None).get(Utf8Path::new("/p")), None);
    }

    /// The list comes with what is known without a drive that does not answer; its answer follows.
    #[test]
    fn recent_projects_do_not_wait_for_a_drive() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        let here = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let gone = here.join("gone");
        recent.add(&here, true, 1);
        recent.add(&gone, true, 2);
        recent.add(Utf8Path::new("/offline/share"), true, 3);
        let let_go = hold_offline(&recent);
        let (late, heard) = std::sync::mpsc::channel();
        let late = move || {
            let _ = late.send(());
        };
        let missing = || {
            let list = recent.list();
            list.into_iter().map(|p| p.missing).collect::<Vec<_>>()
        };
        recent.look_up_recent(Duration::from_secs(1), late.clone());
        assert_eq!(recent.list()[0].name, "share");
        assert_eq!(
            missing(),
            [false, true, false],
            "one drive is not known yet"
        );
        assert!(heard.try_recv().is_err());
        // Asked again, the drive that does not answer is not asked twice, and holds up nothing else.
        recent.look_up_recent(Duration::ZERO, late);
        drop(let_go);
        assert_eq!(heard.recv_timeout(Duration::from_secs(60)), Ok(()));
        assert_eq!(missing(), [true, true, false]);
        assert!(
            heard.recv_timeout(Duration::from_millis(50)).is_err(),
            "said once"
        );
    }

    #[test]
    fn projects_open_again_without_waiting_long_for_a_drive() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let state = recent_in(&dir);
        let here = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        state.set_open(|| vec!["/offline/share".into(), here.clone()]);
        let let_go = hold_offline(&state);
        assert_eq!(state.open_at_exit_within(Duration::from_secs(1)), [here]);
        // The list of recent projects still hears the drive the start gave up on.
        state.add(Utf8Path::new("/offline/share"), true, 1);
        let (late, heard) = std::sync::mpsc::channel();
        state.look_up_recent(Duration::ZERO, move || {
            let _ = late.send(());
        });
        drop(let_go);
        assert_eq!(heard.recv_timeout(Duration::from_secs(60)), Ok(()));
        assert!(state.list()[0].missing);
    }
}
