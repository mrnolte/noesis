//! Paths as places: whether two paths name the same place, whether one lies in a folder, and how a path is shown.
//! The persisted name of a file is [`settings::FileKey`]; the UI never compares paths itself.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use camino::{Utf8Path, Utf8PathBuf};
use same_file::Handle;
use serde::Serialize;
use specta::Type;

pub use settings::FileKey;

/// Whether `a` and `b` name the same place. If both exist the file system decides (device and file index), which
/// covers case rules of the volume, links and short names; otherwise they are compared lexically after `.` and
/// `..`, without case on Windows.
pub fn same_location(a: &Utf8Path, b: &Utf8Path) -> bool {
    Located::of(a).same_as(b)
}

/// A place to compare many paths with by [`same_location`]: its file is opened at most once.
pub struct Located {
    path: Utf8PathBuf,
    spelt: String,
    handle: OnceLock<Option<Handle>>,
}

impl Located {
    /// The place `path` names; asks the file system only when a comparison needs it.
    pub fn of(path: &Utf8Path) -> Located {
        Located {
            path: path.to_owned(),
            spelt: spelt(path),
            handle: OnceLock::new(),
        }
    }

    /// Whether `other` is spelt as this place after `.` and `..` (on Windows without case): the same place without
    /// asking the file system, which may wait for a drive.
    pub fn spelt_as(&self, other: &Utf8Path) -> bool {
        folded(&self.spelt) == folded(&spelt(other))
    }

    /// Whether `other` names this place, as [`same_location`] says.
    pub fn same_as(&self, other: &Utf8Path) -> bool {
        // Spelt alike after `.` and `..`: the same place without asking the file system (and without waiting for a
        // drive that is gone).
        let other_spelt = spelt(other);
        if self.spelt == other_spelt {
            return true;
        }
        let own = self
            .handle
            .get_or_init(|| Handle::from_path(&self.path).ok());
        match (own, Handle::from_path(other)) {
            (Some(own), Ok(other)) => *own == other,
            _ => folded(&self.spelt) == folded(&other_spelt),
        }
    }
}

/// `path` relative to `folder` with `/` if it lies in it (`""` for the folder itself): the nearest ancestor of `path`
/// that is the same place as `folder` ([`same_location`]), so also through a link to the folder.
pub fn below(folder: &Utf8Path, path: &Utf8Path) -> Option<String> {
    let path = absolute(path);
    let folder = absolute(folder);
    let mut ancestor = path.as_path();
    let mut rest = Vec::new();
    loop {
        if same_location(ancestor, &folder) {
            rest.reverse();
            return Some(rest.join("/"));
        }
        rest.push(ancestor.file_name()?.to_owned());
        ancestor = ancestor.parent()?;
    }
}

/// A path as the UI gets it: absolute as the platform writes it, and relative to the project folder with `/` if it
/// lies in it ([`below`]). The UI shows `relative`, else `path`, and never decides itself whether a path lies in the
/// project.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Type)]
pub struct ShownPath {
    /// The path, absolute.
    path: Utf8PathBuf,
    /// The path relative to the project folder with `/`, if it lies in it; `""` for the folder itself.
    relative: Option<String>,
}

impl ShownPath {
    /// `path` as shown in the project with the folder `root`. Asks the file system ([`below`]); where many paths
    /// are shown again and again, [`ShownPaths`] keeps the answers.
    pub fn new(root: &Utf8Path, path: &Utf8Path) -> ShownPath {
        let path = absolute(path);
        let relative = below(root, &path);
        ShownPath { path, relative }
    }

    /// The path, absolute.
    pub fn path(&self) -> &Utf8Path {
        &self.path
    }

    /// The path relative to the project folder with `/`, if it lies in it.
    pub fn relative(&self) -> Option<&str> {
        self.relative.as_deref()
    }

    /// What the UI shows: the relative path in the project, else the absolute one.
    pub fn text(&self) -> &str {
        self.relative.as_deref().unwrap_or(self.path.as_str())
    }
}

/// The shown paths of one state of an opened project, kept: the documents of a project are shown in every view, and
/// each [`ShownPath::new`] may open files along the path. Owned by the state, so the answers end with it.
#[derive(Debug, Default)]
pub(crate) struct ShownPaths {
    known: Mutex<HashMap<(Utf8PathBuf, Utf8PathBuf), ShownPath>>,
}

impl ShownPaths {
    /// `path` as shown in the project with the folder `root`, as [`ShownPath::new`] gives it.
    pub(crate) fn get(&self, root: &Utf8Path, path: &Utf8Path) -> ShownPath {
        let key = (root.to_owned(), path.to_owned());
        if let Some(known) = self.lock().get(&key) {
            return known.clone();
        }
        // Outside the lock: the file system may wait for a drive.
        let shown = ShownPath::new(root, path);
        self.lock().insert(key, shown.clone());
        shown
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(Utf8PathBuf, Utf8PathBuf), ShownPath>> {
        self.known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// `path` as the UI shows it: the text of its [`ShownPath`] in the project with the folder `root`.
pub fn shown(root: &Utf8Path, path: &Utf8Path) -> String {
    ShownPath::new(root, path).text().to_owned()
}

/// `path` without separators at its end, except where they make its root: `C:\` and `/` keep theirs and do not
/// become a drive-relative path or nothing; `\\server\share` is the root of its share without one.
pub fn without_trailing_separators(path: &Utf8Path) -> &str {
    let text = path.as_str();
    let trimmed = text.trim_end_matches(std::path::is_separator);
    if Utf8Path::new(trimmed).has_root() == path.has_root() {
        trimmed
    } else {
        // The root with one separator.
        &text[..trimmed.len() + 1]
    }
}

/// `path` absolute, without `.` and `..`; as it is if the current folder is unknown.
fn absolute(path: &Utf8Path) -> Utf8PathBuf {
    resolver::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// The key of a place that may not exist yet: lexical, absolute, `/` as separator, no trailing one; on Windows
/// without case. Two paths with the same key are the same place wherever [`same_location`] cannot ask the file
/// system.
pub(crate) fn location_key(path: &Utf8Path) -> String {
    lexical(path)
}

/// `path` absolute with `/` as separator and no trailing one, as it is spelt.
fn spelt(path: &Utf8Path) -> String {
    let text = absolute(path).as_str().replace('\\', "/");
    match text.trim_end_matches('/') {
        "" => text,
        trimmed => trimmed.to_owned(),
    }
}

/// The lexical key of `path`: as [`spelt`], on Windows without case.
fn lexical(path: &Utf8Path) -> String {
    folded(&spelt(path))
}

/// `spelt` without case on Windows.
fn folded(spelt: &str) -> String {
    if cfg!(windows) {
        spelt.to_lowercase()
    } else {
        spelt.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn folder() -> (tempfile::TempDir, Utf8PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = Utf8PathBuf::from_path_buf(dir.path().to_path_buf())
            .unwrap_or_else(|_| panic!("UTF-8"));
        (dir, path)
    }

    #[test]
    fn same_location_follows_the_file_system() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join("a/b")).unwrap_or_else(|e| panic!("{e}"));
        assert!(same_location(&root.join("a"), &root.join("a/b/..")));
        assert!(same_location(&root.join("a/./b"), &root.join("a/b/")));
        assert!(!same_location(&root.join("a"), &root.join("a/b")));
        assert!(same_location(&root.join("gone"), &root.join("x/../gone")));
        assert!(!same_location(&root.join("gone"), &root.join("other")));
    }

    #[test]
    fn a_located_place_answers_as_same_location_each_time() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join("a/b")).unwrap_or_else(|e| panic!("{e}"));
        let place = Located::of(&root.join("a"));
        for other in ["a", "a/b/..", "a/b", "gone", "./a/"] {
            let other = root.join(other);
            for _ in 0..2 {
                assert_eq!(
                    place.same_as(&other),
                    same_location(&root.join("a"), &other),
                    "{other}"
                );
            }
        }
        assert!(place.spelt_as(&root.join("x/../a")));
        assert!(!place.spelt_as(&root.join("a/b")));
    }

    #[test]
    fn paths_differing_in_case_are_two_projects_where_the_file_system_says_so() {
        let (_dir, root) = folder();
        fs::create_dir(root.join("Alpha")).unwrap_or_else(|e| panic!("{e}"));
        let folds_case = root.join("alpha").exists();
        if !folds_case {
            fs::create_dir(root.join("alpha")).unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(
            same_location(&root.join("Alpha"), &root.join("alpha")),
            folds_case
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_names_the_place_it_points_to() {
        let (_dir, root) = folder();
        fs::create_dir(root.join("real")).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(root.join("real"), root.join("link"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(same_location(&root.join("real"), &root.join("link")));
        assert_eq!(
            below(&root.join("link"), &root.join("real/x.ttl")).as_deref(),
            Some("x.ttl")
        );
    }

    #[test]
    fn trailing_separators_go_but_roots_stay() {
        let trim = |p: &str| without_trailing_separators(Utf8Path::new(p)).to_owned();
        assert_eq!(trim("/p/q/"), "/p/q");
        assert_eq!(trim("/p/q//"), "/p/q");
        assert_eq!(trim("/p/q"), "/p/q");
        assert_eq!(trim("/"), "/");
        assert_eq!(trim("//"), "/");
        if cfg!(windows) {
            assert_eq!(trim("C:/"), "C:/");
            assert_eq!(trim(r"C:\"), r"C:\");
            assert_eq!(trim(r"C:\\"), r"C:\");
            assert_eq!(trim(r"C:\Work\"), r"C:\Work");
            assert_eq!(trim(r"\\server\share\"), r"\\server\share");
            assert_eq!(trim(r"\\server\share\dir\"), r"\\server\share\dir");
        } else {
            // A backslash is a character of a name there.
            assert_eq!(trim(r"/p/q\"), r"/p/q\");
        }
    }

    #[test]
    fn below_gives_the_rest_with_slashes() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join("p/a")).unwrap_or_else(|e| panic!("{e}"));
        let project = root.join("p");
        assert_eq!(
            below(&project, &project.join("a/new.ttl")).as_deref(),
            Some("a/new.ttl")
        );
        assert_eq!(below(&project, &project).as_deref(), Some(""));
        assert_eq!(below(&project, &root.join("q/x.ttl")), None);
        assert_eq!(below(&project, &root.join("p/../x.ttl")), None);
        assert_eq!(shown(&project, &project.join("a/new.ttl")), "a/new.ttl");
        assert_eq!(
            shown(&project, &root.join("x.ttl")),
            root.join("x.ttl").to_string()
        );
    }

    #[cfg(windows)]
    #[test]
    fn below_ignores_case_where_the_volume_does() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join("Project/a")).unwrap_or_else(|e| panic!("{e}"));
        let upper = Utf8PathBuf::from(root.as_str().to_uppercase());
        assert_eq!(
            below(&root.join("project"), &upper.join("PROJECT").join("a")).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn a_shown_path_is_relative_inside_and_absolute_outside() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join("p/a")).unwrap_or_else(|e| panic!("{e}"));
        let project = root.join("p");
        let inside = ShownPath::new(&project, &project.join("a/x.ttl"));
        assert_eq!(inside.relative(), Some("a/x.ttl"));
        assert_eq!(inside.text(), "a/x.ttl");
        assert_eq!(inside.path(), project.join("a/x.ttl"));
        let outside = ShownPath::new(&project, &root.join("q/x.ttl"));
        assert_eq!(outside.relative(), None);
        assert_eq!(outside.text(), absolute(&root.join("q/x.ttl")).as_str());
        assert_eq!(ShownPath::new(&project, &project).relative(), Some(""));
        for path in [project.join("a/x.ttl"), root.join("q/x.ttl")] {
            assert_eq!(
                shown(&project, &path),
                ShownPath::new(&project, &path).text()
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_shown_path_ignores_the_case_of_the_project_folder_where_the_volume_does() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join("Project/a")).unwrap_or_else(|e| panic!("{e}"));
        let spelt = Utf8PathBuf::from(root.as_str().to_uppercase()).join("PROJECT/a/x.ttl");
        let shown = ShownPath::new(&root.join("project"), &spelt);
        assert_eq!(shown.relative(), Some("a/x.ttl"));
    }

    #[cfg(unix)]
    #[test]
    fn a_shown_path_through_a_link_to_the_project_folder_is_inside() {
        let (_dir, root) = folder();
        fs::create_dir(root.join("real")).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(root.join("real"), root.join("link"))
            .unwrap_or_else(|e| panic!("{e}"));
        let shown = ShownPath::new(&root.join("real"), &root.join("link/x.ttl"));
        assert_eq!(shown.relative(), Some("x.ttl"));
    }

    #[cfg(windows)]
    #[test]
    fn a_shown_path_below_a_drive_or_share_root_is_relative_to_it() {
        let drive = ShownPath::new(Utf8Path::new(r"C:\"), Utf8Path::new(r"C:\onto\a.ttl"));
        assert_eq!(drive.relative(), Some("onto/a.ttl"));
        let share = ShownPath::new(
            Utf8Path::new(r"\\noesis-test-server\share"),
            Utf8Path::new(r"\\noesis-test-server\share\a.ttl"),
        );
        assert_eq!(share.relative(), Some("a.ttl"));
        let other = ShownPath::new(
            Utf8Path::new(r"\\noesis-test-server\share"),
            Utf8Path::new(r"\\noesis-test-server\other\a.ttl"),
        );
        assert_eq!(other.relative(), None);
    }

    #[test]
    fn kept_shown_paths_answer_for_the_folder_they_were_asked_with() {
        let (_dir, root) = folder();
        fs::create_dir_all(root.join("p/q")).unwrap_or_else(|e| panic!("{e}"));
        let kept = ShownPaths::default();
        let file = root.join("p/q/x.ttl");
        assert_eq!(kept.get(&root.join("p"), &file).relative(), Some("q/x.ttl"));
        assert_eq!(kept.get(&root.join("p/q"), &file).relative(), Some("x.ttl"));
        assert_eq!(kept.get(&root.join("p"), &file).relative(), Some("q/x.ttl"));
        assert_eq!(kept.get(&root.join("other"), &file).relative(), None);
    }
}
