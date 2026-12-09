//! What the app keeps between starts in its data folder: the recent projects, the folder chosen last, the theme, and
//! from earlier versions the current ontology per project folder, which the UI state of the project takes over once.
//! JSON files; a missing or broken file is an empty one.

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

/// The file of the user-wide state in the app's data folder: recent projects, the folder chosen last, the
/// theme.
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
    #[serde(default)]
    theme: Theme,
    /// The answer kept with „Don't Ask Again“ for ontologies and catalogs from outside dropped on the editor; `None`
    /// asks.
    #[serde(default)]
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

/// The user-wide state: the recent projects, the folder chosen last in the open dialog, the theme. A JSON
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

    /// The color theme.
    pub fn theme(&self) -> Theme {
        self.read().theme
    }

    /// Keeps `theme` as the color theme.
    pub fn set_theme(&self, theme: Theme) {
        self.change(|state| state.theme = theme);
    }

    /// The answer kept for ontologies and catalogs from outside dropped on the editor; `None` asks.
    pub fn external_drop(&self) -> Option<ExternalDrop> {
        self.read().external_drop
    }

    /// Keeps the answer for ontologies and catalogs from outside dropped on the editor; `None` asks again.
    pub fn set_external_drop(&self, answer: Option<ExternalDrop>) {
        self.change(|state| state.external_drop = answer);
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
    fn external_drop_answer_is_kept() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let user = recent_in(&dir);
        assert_eq!(user.external_drop(), None);
        user.set_external_drop(Some(ExternalDrop::OpenAsProject));
        user.set_theme(Theme::Dark);
        // Read again from the file, beside the rest of the state.
        let again = recent_in(&dir);
        assert_eq!(again.external_drop(), Some(ExternalDrop::OpenAsProject));
        assert_eq!(again.theme(), Theme::Dark);
        again.set_external_drop(None);
        assert_eq!(recent_in(&dir).external_drop(), None);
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
                recent.set_theme(Theme::Dark);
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
        assert_eq!(recent.theme(), Theme::Dark);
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
    fn theme_is_kept_user_wide() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(recent_in(&dir).theme(), Theme::System);
        recent_in(&dir).set_theme(Theme::Light);
        recent_in(&dir).add(Utf8Path::new("/a"), true, 1);
        assert_eq!(recent_in(&dir).theme(), Theme::Light);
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
