//! What the app keeps between starts in its data folder: the recent projects, the folder chosen last, the projects
//! open at exit, and from earlier versions the current ontology per project folder, which the UI state of the project
//! takes over once. JSON files; a missing or broken file is an empty one. What the user chooses (theme, answers kept
//! with „Don't Ask Again“) are settings, not state; earlier versions kept them here, and [`move_preferences`] takes
//! them over once.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use api::CurrentOntology;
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
    /// Whether the path is gone now (deleted, renamed, a drive offline): listed, but it does not open.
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

/// What an ontology or catalog from outside the project does when dropped on the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ExternalDrop {
    /// Copy it into the project folder and open it there.
    CopyIntoProject,
    /// Open it as a project of its own.
    OpenAsProject,
}

impl ExternalDrop {
    /// The answer the setting `editor.external_drop` keeps; `None`: it asks.
    pub fn of(setting: api::options::ExternalDrop) -> Option<ExternalDrop> {
        match setting {
            api::options::ExternalDrop::Ask => None,
            api::options::ExternalDrop::CopyIntoProject => Some(ExternalDrop::CopyIntoProject),
            api::options::ExternalDrop::OpenAsProject => Some(ExternalDrop::OpenAsProject),
        }
    }

    /// The setting that keeps `answer`; `None`: ask.
    pub fn setting(answer: Option<ExternalDrop>) -> api::options::ExternalDrop {
        match answer {
            None => api::options::ExternalDrop::Ask,
            Some(ExternalDrop::CopyIntoProject) => api::options::ExternalDrop::CopyIntoProject,
            Some(ExternalDrop::OpenAsProject) => api::options::ExternalDrop::OpenAsProject,
        }
    }
}

/// The color theme of every window (user-wide).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Theme {
    /// As the system says.
    #[default]
    System,
    /// Islands Dark.
    Dark,
    /// Islands Light.
    Light,
}

impl Theme {
    /// The theme the setting `appearance.theme` names.
    pub fn of(setting: api::options::Theme) -> Theme {
        match setting {
            api::options::Theme::System => Theme::System,
            api::options::Theme::Dark => Theme::Dark,
            api::options::Theme::Light => Theme::Light,
        }
    }

    /// The setting that names this theme.
    pub fn setting(self) -> api::options::Theme {
        match self {
            Theme::System => api::options::Theme::System,
            Theme::Dark => api::options::Theme::Dark,
            Theme::Light => api::options::Theme::Light,
        }
    }
}

/// Takes the preferences earlier versions kept in the user-wide state `kept` over into the user settings
/// `settings`, once: they leave the state, and a value the settings already have stays.
pub fn move_preferences(kept: &UserState, settings: &api::UserSettings) {
    let (theme, drop) = kept.preferences();
    // Taken over, or the settings have their own: only then does the state forget it.
    let moved = |key: &str, set: &dyn Fn() -> Result<(), api::ApiError>| {
        settings.is_set(key)
            || set()
                .inspect_err(|err| {
                    tracing::warn!(%err, key, "cannot take a preference over into the user settings");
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
/// file in the app's data folder; a missing or broken file is an empty one. The lock keeps two windows of this
/// process from writing at once; nothing that may wait for the file system (comparing places) runs under it.
pub struct UserState {
    file: Option<PathBuf>,
    lock: Mutex<()>,
    /// Holds each comparison of places until the test lets it go.
    #[cfg(test)]
    comparing: Mutex<Option<std::sync::Arc<std::sync::Barrier>>>,
}

impl UserState {
    /// The store in `folder`; `None` keeps nothing (no data folder).
    pub fn new(folder: Option<PathBuf>) -> UserState {
        UserState {
            file: folder.map(|f| f.join(USER_FILE)),
            lock: Mutex::new(()),
            #[cfg(test)]
            comparing: Mutex::new(None),
        }
    }

    fn read(&self) -> UserFile {
        self.file
            .as_ref()
            .and_then(|file| fs::read_to_string(file).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn change(&self, change: impl FnOnce(&mut UserFile)) {
        let Some(file) = &self.file else {
            return;
        };
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.read();
        change(&mut state);
        let written = file
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| {
                let text = serde_json::to_string_pretty(&state).map_err(std::io::Error::other)?;
                fs::write(file, text)
            });
        if let Err(err) = written {
            tracing::warn!(%err, file = %file.display(), "cannot keep the recent projects");
        }
    }

    /// The recent projects, newest first.
    pub fn list(&self) -> Vec<RecentProject> {
        self.read()
            .projects
            .into_iter()
            .map(|entry| RecentProject {
                missing: !Path::new(&entry.path).exists(),
                name: api::project_display_name(Utf8Path::new(&entry.path)),
                path: entry.path,
                folder: entry.folder,
                opened_ms: entry.opened_ms,
            })
            .collect()
    }

    /// The entries of the list as written now, and those of them that name the place `path`. Compared without the
    /// lock: asking the file system may wait for a drive.
    fn entries_at(&self, path: &Utf8Path) -> (Vec<String>, Vec<String>) {
        let place = api::paths::Located::of(path);
        let seen: Vec<String> = self
            .read()
            .projects
            .into_iter()
            .map(|entry| entry.path)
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

    /// Puts `path` on top, opened at `opened_ms`; an older entry for the same path goes.
    pub fn add(&self, path: &Utf8Path, folder: bool, opened_ms: u64) {
        let found = self.entries_at(path);
        self.change(|state| {
            state
                .projects
                .retain(|entry| !Self::names(path, &found, &entry.path));
            state.projects.insert(
                0,
                RecentEntry {
                    path: api::paths::without_trailing_separators(path).to_owned(),
                    folder,
                    opened_ms,
                },
            );
            state.projects.truncate(RECENT_MAX);
        });
    }

    /// Removes `path` from the list.
    pub fn forget(&self, path: &Utf8Path) {
        let found = self.entries_at(path);
        self.change(|state| {
            state
                .projects
                .retain(|entry| !Self::names(path, &found, &entry.path));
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

    /// The projects open when the app ended last, in the order of their windows; gone ones left out.
    pub fn open_at_exit(&self) -> Vec<Utf8PathBuf> {
        self.read()
            .open_at_exit
            .into_iter()
            .filter(|path| Path::new(path).exists())
            .map(Utf8PathBuf::from)
            .collect()
    }

    /// Keeps `projects` as the projects of the open project windows.
    pub fn set_open(&self, projects: &[Utf8PathBuf]) {
        let projects: Vec<String> = projects.iter().map(ToString::to_string).collect();
        self.change(|state| state.open_at_exit = projects);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recent_in(dir: &tempfile::TempDir) -> UserState {
        UserState::new(Some(dir.path().join("state")))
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
        state.set_open(&[a.clone(), gone]);
        assert_eq!(recent_in(&dir).open_at_exit(), vec![a]);
        state.set_open(&[]);
        assert!(recent_in(&dir).open_at_exit().is_empty());
    }

    #[test]
    fn recent_projects_compare_outside_the_lock() {
        use std::sync::{Arc, Barrier, mpsc};
        use std::time::Duration;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let recent = Arc::new(recent_in(&dir));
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
        let list = recent.list();
        assert_eq!(list.len(), 2, "a missing project stays in the list");
        assert!(list[0].missing, "{list:?}");
        assert!(!list[1].missing, "{list:?}");
    }

    #[test]
    fn recent_broken_file_is_empty() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let state = dir.path().join("state");
        fs::create_dir_all(&state).unwrap_or_else(|e| panic!("{e}"));
        fs::write(state.join(USER_FILE), "{ not json").unwrap_or_else(|e| panic!("{e}"));
        let recent = recent_in(&dir);
        assert!(recent.list().is_empty());
        recent.add(Utf8Path::new("/a"), true, 1);
        assert_eq!(paths(&recent), ["/a"], "a broken file is overwritten");
        assert!(
            UserState::new(None).list().is_empty(),
            "no data folder keeps nothing"
        );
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
}
