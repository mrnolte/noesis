//! Where the UI state of a project lives and how it is written:
//! `.noesis/workspace.json` in the project folder, with a `.noesis/.gitignore` that keeps it and the local settings out
//! of Git; for a project of a single file a file in the app's data folder. Only reading and writing: the format
//! belongs to the app.

use std::fs;
use std::io;

use camino::{Utf8Path, Utf8PathBuf};

use crate::SettingsError;

/// The UI state, relative to the project folder.
pub const WORKSPACE_FILE: &str = ".noesis/workspace.json";

/// The `.gitignore` next to it, relative to the project folder.
const GITIGNORE: &str = ".noesis/.gitignore";

/// What Noesis writes into [`GITIGNORE`]: the files of one machine.
const IGNORED: &str = "workspace.json\nsettings.local.toml\n";

/// What Noesis wrote into [`GITIGNORE`] before there were local settings; it grows to [`IGNORED`].
const IGNORED_BEFORE: &str = "workspace.json\n";

/// Where the UI state of the project opened from `target` lives: in the project folder, or for a single file in
/// `data/workspaces/` under the BLAKE3 hash of its path.
pub fn workspace_path(target: &Utf8Path, data: &Utf8Path) -> Utf8PathBuf {
    if target.is_dir() {
        target.join(WORKSPACE_FILE)
    } else {
        let hash = blake3::hash(target.as_str().as_bytes());
        data.join("workspaces")
            .join(format!("{}.json", hash.to_hex()))
    }
}

/// The text of the UI state at `path`; `None` if there is none yet.
pub fn read_workspace(path: &Utf8Path) -> Result<Option<String>, SettingsError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(SettingsError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Puts a state file that does not read aside as `<file>.bak`, in place of an older one.
pub fn set_aside(path: &Utf8Path) -> Result<Utf8PathBuf, SettingsError> {
    let backup = Utf8PathBuf::from(format!("{path}.bak"));
    fs::rename(path, &backup).map_err(|source| SettingsError::Io {
        path: path.to_owned(),
        source,
    })?;
    logging::warn!("a state file did not read and was set aside", file = backup);
    Ok(backup)
}

/// Writes the UI state `text` to `path` atomically. In a project folder (`path` is its [`WORKSPACE_FILE`]) the
/// `.noesis/.gitignore` comes along ([`ignore_local_settings`]).
pub fn write_workspace(path: &Utf8Path, text: &str) -> Result<(), SettingsError> {
    let io = |source| SettingsError::Io {
        path: path.to_owned(),
        source,
    };
    atomic_file::write(path, text.as_bytes(), &atomic_file::Policy::PRIVATE).map_err(io)?;
    if let Some(root) = project_folder(path) {
        ignore_local_settings(root)?;
    }
    Ok(())
}

/// Keeps the files of one machine in the project folder `root` (the UI state, the local settings) out of Git: a
/// `.noesis/.gitignore` that names them, made if there is none and grown if it is the one an earlier Noesis wrote.
/// One the user changed stays as it is.
pub fn ignore_local_settings(root: &Utf8Path) -> Result<(), SettingsError> {
    write_ignored(&root.join(GITIGNORE), written_by_noesis)
}

/// The content of the [`GITIGNORE`] is the user's: it stays.
struct Kept;

/// Whether the [`GITIGNORE`] holding `current` (`None`: no file) may be written: made, or grown from what an earlier
/// Noesis wrote.
fn written_by_noesis(current: Option<&[u8]>) -> Result<(), Kept> {
    match current {
        None => Ok(()),
        Some(bytes) if bytes == IGNORED_BEFORE.as_bytes() => Ok(()),
        Some(_) => Err(Kept),
    }
}

/// Writes [`IGNORED`] into `ignore` if `check` takes what the file holds, asked again right before the file is replaced
/// ([`atomic_file::write_checked`]); else it stays as it is, which is no error.
fn write_ignored(
    ignore: &Utf8Path,
    check: impl FnMut(Option<&[u8]>) -> Result<(), Kept>,
) -> Result<(), SettingsError> {
    let written = atomic_file::write_checked(
        ignore,
        IGNORED.as_bytes(),
        &atomic_file::Policy::PROJECT_SETTINGS,
        check,
    );
    match written {
        Ok(_) | Err(atomic_file::Error::Refused(Kept)) => Ok(()),
        Err(atomic_file::Error::Io(source)) => Err(SettingsError::Io {
            path: ignore.to_owned(),
            source,
        }),
    }
}

/// The project folder `path` is the UI state of, if it is one's `.noesis/workspace.json`.
fn project_folder(path: &Utf8Path) -> Option<&Utf8Path> {
    let noesis = path.parent()?;
    (path.file_name() == Some("workspace.json") && noesis.file_name() == Some(".noesis"))
        .then(|| noesis.parent())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Utf8PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        (dir, path)
    }

    fn entries(folder: &Utf8Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap_or_else(|e| panic!("{e}"))
            .map(|e| {
                e.unwrap_or_else(|e| panic!("{e}"))
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn workspace_written_atomically() {
        let (_dir, root) = folder();
        let path = workspace_path(&root, &root.join("data"));
        assert_eq!(path, root.join(WORKSPACE_FILE));
        assert_eq!(
            read_workspace(&path).unwrap_or_else(|e| panic!("{e}")),
            None
        );
        write_workspace(&path, "{\"version\":1}").unwrap_or_else(|e| panic!("{e}"));
        write_workspace(&path, "{\"version\":1,\"tabs\":[]}").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            read_workspace(&path)
                .unwrap_or_else(|e| panic!("{e}"))
                .as_deref(),
            Some("{\"version\":1,\"tabs\":[]}")
        );
        // No temporary file is left.
        assert_eq!(
            entries(&root.join(".noesis")),
            [".gitignore", "workspace.json"]
        );
    }

    #[test]
    fn gitignore_created_once() {
        let (_dir, root) = folder();
        let path = root.join(WORKSPACE_FILE);
        write_workspace(&path, "{}").unwrap_or_else(|e| panic!("{e}"));
        let ignore = root.join(".noesis/.gitignore");
        assert_eq!(
            fs::read_to_string(&ignore).unwrap_or_else(|e| panic!("{e}")),
            IGNORED
        );
        // The user changed it: it stays as it is.
        fs::write(&ignore, "# mine\n").unwrap_or_else(|e| panic!("{e}"));
        write_workspace(&path, "{}").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            fs::read_to_string(&ignore).unwrap_or_else(|e| panic!("{e}")),
            "# mine\n"
        );
        // The project's own .gitignore is never touched.
        assert!(!root.join(".gitignore").exists());
    }

    #[test]
    fn local_settings_join_the_gitignore_only_as_noesis_wrote_it() {
        let (_dir, root) = folder();
        let ignore = root.join(GITIGNORE);
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&ignore, IGNORED_BEFORE).unwrap_or_else(|e| panic!("{e}"));
        ignore_local_settings(&root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fs::read_to_string(&ignore).unwrap_or_default(), IGNORED);
        fs::write(&ignore, "workspace.json\r\n# mine\n").unwrap_or_else(|e| panic!("{e}"));
        ignore_local_settings(&root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            fs::read_to_string(&ignore).unwrap_or_default(),
            "workspace.json\r\n# mine\n"
        );
        fs::remove_file(&ignore).unwrap_or_else(|e| panic!("{e}"));
        ignore_local_settings(&root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fs::read_to_string(&ignore).unwrap_or_default(), IGNORED);
    }

    #[test]
    fn a_gitignore_changed_while_noesis_writes_it_stays() {
        // Made by another program where there was none, changed where Noesis wrote it.
        for before in [None, Some(IGNORED_BEFORE)] {
            let (_dir, root) = folder();
            let ignore = root.join(GITIGNORE);
            fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
            if let Some(text) = before {
                fs::write(&ignore, text).unwrap_or_else(|e| panic!("{e}"));
            }
            let mut asked = 0;
            write_ignored(&ignore, |current| {
                let answer = written_by_noesis(current);
                asked += 1;
                if asked == 1 {
                    assert!(answer.is_ok(), "{before:?}");
                    fs::write(&ignore, "# mine\n").unwrap_or_else(|e| panic!("{e}"));
                }
                answer
            })
            .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                fs::read_to_string(&ignore).unwrap_or_default(),
                "# mine\n",
                "the user's file was overwritten: {before:?}"
            );
            assert_eq!(entries(&root.join(".noesis")), [".gitignore"]);
        }
    }

    #[test]
    fn single_file_project_uses_data_folder() {
        let (_dir, root) = folder();
        let file = root.join("pizza.owl");
        fs::write(&file, "").unwrap_or_else(|e| panic!("{e}"));
        let data = root.join("data");
        let path = workspace_path(&file, &data);
        assert!(path.starts_with(data.join("workspaces")), "{path}");
        assert_eq!(
            path,
            workspace_path(&file, &data),
            "the same file, the same state"
        );
        assert_ne!(path, workspace_path(&root.join("other.owl"), &data));
        write_workspace(&path, "{}").unwrap_or_else(|e| panic!("{e}"));
        // Nothing next to the file.
        assert!(!root.join(".noesis").exists());
    }

    #[test]
    fn broken_workspace_set_aside() {
        let (_dir, root) = folder();
        let path = root.join(WORKSPACE_FILE);
        write_workspace(&path, "not json").unwrap_or_else(|e| panic!("{e}"));
        let backup = set_aside(&path).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            fs::read_to_string(&backup).unwrap_or_else(|e| panic!("{e}")),
            "not json"
        );
        assert_eq!(
            read_workspace(&path).unwrap_or_else(|e| panic!("{e}")),
            None
        );
        // A second one replaces the older backup.
        write_workspace(&path, "also broken").unwrap_or_else(|e| panic!("{e}"));
        set_aside(&path).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            fs::read_to_string(&backup).unwrap_or_else(|e| panic!("{e}")),
            "also broken"
        );
    }
}
