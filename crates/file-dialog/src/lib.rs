//! The native dialog that chooses a file, or a file or folder in one dialog: on Windows the system's open
//! dialog with a button „Select Folder“ for folders, on macOS an
//! `NSOpenPanel`, on Linux a GTK file chooser with the same button.
//!
//! On macOS also the trash with the path of the item in it, which `api` cannot reach there.
//!
//! Only `app` uses this crate. The caller gives the title, the start folder and
//! the file filters. `unsafe` is allowed in the module `windows` only (COM).

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_trash;
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::choose;
#[cfg(target_os = "macos")]
pub use macos::choose;
/// macOS: moves a file or folder to the trash and says where it went.
#[cfg(target_os = "macos")]
pub use macos_trash::trash;
#[cfg(windows)]
pub use windows::choose;

/// The labels of the buttons a dialog does not name itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Buttons {
    /// Takes what is selected (Linux).
    pub open: String,
    /// Closes the dialog without a choice (Linux).
    pub cancel: String,
    /// Takes the folder the dialog shows (Windows, Linux).
    pub select_folder: String,
}

/// A file filter of the dialog: a name and the file extensions it lets through, without dots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// What the files are, such as „Ontologies“.
    pub name: String,
    /// The extensions, such as `ttl`; empty lets every file through.
    pub extensions: Vec<String>,
}

impl Filter {
    /// The name with the patterns, as the dialog lists it: „Ontologies (*.ttl, *.owl)“.
    pub fn label(&self) -> String {
        if self.extensions.is_empty() {
            return self.name.clone();
        }
        let patterns: Vec<String> = self.extensions.iter().map(|e| format!("*.{e}")).collect();
        format!("{} ({})", self.name, patterns.join(", "))
    }

    /// The patterns for the Windows dialog: `*.ttl;*.owl`, or `*.*` for every file.
    pub fn windows_spec(&self) -> String {
        if self.extensions.is_empty() {
            return "*.*".to_owned();
        }
        let patterns: Vec<String> = self.extensions.iter().map(|e| format!("*.{e}")).collect();
        patterns.join(";")
    }

    /// The glob patterns for GTK, which compares case-sensitively: `*.[tT][tT][lL]`, or `*` for every file.
    pub fn gtk_patterns(&self) -> Vec<String> {
        if self.extensions.is_empty() {
            return vec!["*".to_owned()];
        }
        self.extensions
            .iter()
            .map(|extension| {
                let letters: String = extension
                    .chars()
                    .map(|c| {
                        let (lower, upper) = (c.to_ascii_lowercase(), c.to_ascii_uppercase());
                        if lower == upper {
                            c.to_string()
                        } else {
                            format!("[{lower}{upper}]")
                        }
                    })
                    .collect();
                format!("*.{letters}")
            })
            .collect()
    }
}

/// What the dialog shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// The labels of its buttons.
    pub buttons: Buttons,
    /// The title of the dialog (on macOS the message above the list).
    pub title: String,
    /// The folder it starts in; see [`start_folder`].
    pub folder: Option<PathBuf>,
    /// The file filters, the first one chosen. macOS has no filter list: with a filter for all files among them it
    /// lets every file through, so that nothing the other systems let choose is out of reach there; see
    /// [`Request::panel_extensions`].
    pub filters: Vec<Filter>,
    /// Whether a folder may be chosen too: the button „Select Folder“ on Windows and Linux, folders in the panel on
    /// macOS. Without it only a file can be.
    pub folders: bool,
}

impl Request {
    /// macOS, whose panel has no filter list: the extensions it lets through, those of the first filter; `None`, all
    /// files, if another filter lets everything through, so that what the other systems offer under „All Files“ can
    /// be chosen there as well.
    pub fn panel_extensions(&self) -> Option<&[String]> {
        let first = self.filters.first()?;
        let all = self.filters.iter().any(|f| f.extensions.is_empty());
        (!all).then_some(first.extensions.as_slice())
    }
}

/// Why the dialog could not be shown.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The system refused to show the dialog.
    #[error("cannot show the open dialog: {0}")]
    Native(String),
    /// The dialog was asked for on another thread than the main one (macOS, Linux).
    #[error("the open dialog must be shown on the main thread")]
    NotMainThread,
}

/// The folder the dialog starts in: of the candidates in order (the folder chosen last time, the project's folder,
/// home), the first that exists, or else the nearest existing folder above it. A candidate on a drive that is gone
/// gives nothing, and the next one counts.
pub fn start_folder(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates
        .into_iter()
        .find_map(|candidate| nearest_folder(&candidate))
}

fn nearest_folder(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|p| !p.as_os_str().is_empty() && p.is_dir())
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ontologies() -> Filter {
        Filter {
            name: "Ontologies".to_owned(),
            extensions: vec!["ttl".to_owned(), "owl".to_owned()],
        }
    }

    fn all() -> Filter {
        Filter {
            name: "All Files".to_owned(),
            extensions: Vec::new(),
        }
    }

    #[test]
    fn start_folder_falls_back_to_existing_parent() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let gone = dir.path().join("gone").join("deeper");
        assert_eq!(start_folder([gone]), Some(dir.path().to_path_buf()));
        // A file names its folder.
        let file = dir.path().join("a.ttl");
        std::fs::write(&file, "").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(start_folder([file]), Some(dir.path().to_path_buf()));
    }

    #[test]
    fn start_folder_order() {
        let remembered = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let project = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let first = start_folder([
            remembered.path().to_path_buf(),
            project.path().to_path_buf(),
        ]);
        assert_eq!(first, Some(remembered.path().to_path_buf()));
        // A relative path with no existing folder (a drive that is gone, in effect) leaves it to the next candidate.
        let next = start_folder([
            PathBuf::from("no-such-folder-noesis"),
            project.path().to_path_buf(),
        ]);
        assert_eq!(next, Some(project.path().to_path_buf()));
        assert_eq!(start_folder(Vec::new()), None);
    }

    #[test]
    fn the_panel_lets_every_file_through_where_another_filter_does() {
        let request = |filters| Request {
            filters,
            ..Request::default()
        };
        // An ontology file without a known extension stays choosable, as under „All Files“ elsewhere.
        assert_eq!(request(vec![ontologies(), all()]).panel_extensions(), None);
        assert_eq!(
            request(vec![ontologies()]).panel_extensions(),
            Some(&["ttl".to_owned(), "owl".to_owned()][..])
        );
        assert_eq!(request(Vec::new()).panel_extensions(), None);
    }

    #[test]
    fn filter_pattern_per_system() {
        assert_eq!(ontologies().label(), "Ontologies (*.ttl, *.owl)");
        assert_eq!(all().label(), "All Files");
        assert_eq!(ontologies().windows_spec(), "*.ttl;*.owl");
        assert_eq!(all().windows_spec(), "*.*");
        assert_eq!(
            ontologies().gtk_patterns(),
            ["*.[tT][tT][lL]", "*.[oO][wW][lL]"]
        );
        assert_eq!(all().gtk_patterns(), ["*"]);
    }
}
