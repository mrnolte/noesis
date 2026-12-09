//! Where the UI state of a project lives and how it is written:
//! `.noesis/workspace.json` in the project folder, with a `.noesis/.gitignore` that keeps it out of Git; for a project
//! of a single file a file in the app's data folder. Only reading and writing: the format belongs to the app.

use std::fs;
use std::io;

use camino::{Utf8Path, Utf8PathBuf};

use crate::SettingsError;

/// The UI state, relative to the project folder.
pub const WORKSPACE_FILE: &str = ".noesis/workspace.json";

/// The `.gitignore` next to it, relative to the project folder.
const GITIGNORE: &str = ".noesis/.gitignore";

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

/// Puts a UI state that does not read aside as `<file>.bak`, in place of an older one.
pub fn set_aside(path: &Utf8Path) -> Result<Utf8PathBuf, SettingsError> {
    let backup = Utf8PathBuf::from(format!("{path}.bak"));
    fs::rename(path, &backup).map_err(|source| SettingsError::Io {
        path: path.to_owned(),
        source,
    })?;
    tracing::warn!(%backup, "the window layout did not read and was set aside");
    Ok(backup)
}

/// Writes the UI state `text` to `path` atomically. In a project folder (`path` is its [`WORKSPACE_FILE`]) a
/// `.noesis/.gitignore` with `workspace.json` comes along the first time, unless there is one; the user's own
/// `.gitignore` files stay as they are.
pub fn write_workspace(path: &Utf8Path, text: &str) -> Result<(), SettingsError> {
    let io = |source| SettingsError::Io {
        path: path.to_owned(),
        source,
    };
    atomic_file::write(path, text.as_bytes(), &atomic_file::Policy::PRIVATE).map_err(io)?;
    if let Some(root) = project_folder(path) {
        let ignore = root.join(GITIGNORE);
        if !ignore.exists() {
            atomic_file::write(
                &ignore,
                b"workspace.json\n",
                &atomic_file::Policy::PROJECT_SETTINGS,
            )
            .map_err(|source| SettingsError::Io {
                path: ignore.clone(),
                source,
            })?;
        }
    }
    Ok(())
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
            "workspace.json\n"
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
