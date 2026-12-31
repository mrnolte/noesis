//! Helpers shared by the integration tests of `api`.

#![allow(dead_code)]

use camino::Utf8PathBuf;

/// A temporary folder that lives as long as the value; `path` is absolute in the form the core uses.
pub struct Folder {
    _dir: tempfile::TempDir,
    pub path: Utf8PathBuf,
}

/// A new empty temporary folder.
pub fn folder() -> Folder {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let path = api::absolute_path(&path).unwrap_or_else(|e| panic!("{e}"));
    Folder { _dir: dir, path }
}

/// Each fix of a problem has a name of its own, by which the UI finds it again.
pub fn assert_own_names(problems: &[api::Diagnostic]) {
    for problem in problems {
        let names: std::collections::BTreeSet<&str> =
            problem.fixes.iter().map(|fix| fix.name.as_str()).collect();
        assert_eq!(names.len(), problem.fixes.len(), "{problem:#?}");
    }
}
