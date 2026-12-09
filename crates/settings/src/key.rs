//! The name under which settings files record a file of the project.

use std::fmt;

use camino::{Utf8Component, Utf8Path, Utf8PathBuf};

/// How a settings entry names a file: relative to the project folder with `/`, or absolute with `/` outside it.
/// Lexical, without asking the file system, so that the same file has the same key on every machine that checks
/// out the project; a link or a short name is therefore another key than the file it leads to. Every key, also one
/// read from a settings file, is built by [`FileKey::of`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileKey(String);

impl FileKey {
    /// The key of `path` in the project folder `root`; `.` and `..` are resolved first. On Windows the folder is
    /// found without case, as a drive or folder may be spelt otherwise; the rest keeps its spelling.
    pub fn of(root: &Utf8Path, path: &Utf8Path) -> FileKey {
        let path = normal(&root.join(path));
        let root = normal(root);
        let mut rest = path.components();
        let inside = root.components().all(|part| {
            rest.next().is_some_and(|next| {
                if cfg!(windows) {
                    next.as_str().to_lowercase() == part.as_str().to_lowercase()
                } else {
                    next == part
                }
            })
        });
        let text = if inside {
            rest.map(|c| c.as_str()).collect::<Vec<_>>().join("/")
        } else {
            path.as_str().to_owned()
        };
        FileKey(text.replace('\\', "/"))
    }

    /// The key of an entry as a settings file writes it in the project folder `root`: relative, or absolute in
    /// any spelling of the platform.
    pub(crate) fn of_entry(root: &Utf8Path, entry: &str) -> FileKey {
        FileKey::of(root, Utf8Path::new(entry))
    }

    /// Whether the file lies in the project folder (the key is relative). A Windows drive (`C:/…`) is outside on
    /// every platform, so that a settings file written on Windows reads alike elsewhere.
    pub fn is_inside(&self) -> bool {
        let drive = matches!(self.0.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
        !drive && !Utf8Path::new(&self.0).has_root()
    }

    /// The key as stored.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The path the key names in the project folder `root`.
    pub fn path(&self, root: &Utf8Path) -> Utf8PathBuf {
        root.join(&self.0)
    }
}

impl fmt::Display for FileKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for FileKey {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for FileKey {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// `path` without `.` and `..`; a `..` above the root stays at the root.
fn normal(path: &Utf8Path) -> Utf8PathBuf {
    let mut out = Utf8PathBuf::new();
    for component in path.components() {
        match component {
            Utf8Component::CurDir => {}
            Utf8Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_is_relative_with_slashes_and_outside_is_absolute() {
        let root = Utf8Path::new("/p/project");
        assert_eq!(
            FileKey::of(root, Utf8Path::new("/p/project/a/b.ttl")),
            "a/b.ttl"
        );
        assert_eq!(
            FileKey::of(root, Utf8Path::new("a/./c/../b.ttl")),
            "a/b.ttl"
        );
        assert_eq!(
            FileKey::of(root, Utf8Path::new("/p/projects/x.ttl")),
            "/p/projects/x.ttl"
        );
        assert_eq!(FileKey::of(root, Utf8Path::new("../x.ttl")), "/p/x.ttl");
        assert_eq!(FileKey::of(root, root), "");
        assert_eq!(FileKey::of(root, Utf8Path::new("/../../x.ttl")), "/x.ttl");
    }

    #[test]
    fn only_a_relative_key_is_inside() {
        let root = Utf8Path::new("/p/project");
        assert!(FileKey::of(root, Utf8Path::new("a/b.ttl")).is_inside());
        assert!(FileKey::of(root, root).is_inside());
        assert!(!FileKey::of(root, Utf8Path::new("../x.ttl")).is_inside());
        assert!(!FileKey::of(root, Utf8Path::new("C:/x.ttl")).is_inside());
    }

    #[test]
    fn key_names_its_path_again() {
        let root = Utf8Path::new("/p");
        let key = FileKey::of(root, Utf8Path::new("/p/a/b.ttl"));
        assert_eq!(key.path(root), Utf8PathBuf::from("/p/a/b.ttl"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_separators_become_slashes() {
        let root = Utf8Path::new(r"C:\p");
        assert_eq!(FileKey::of(root, Utf8Path::new(r"C:\p\a\b.ttl")), "a/b.ttl");
        assert_eq!(FileKey::of(root, Utf8Path::new(r"D:\x.ttl")), "D:/x.ttl");
        assert_eq!(FileKey::of(root, Utf8Path::new(r"c:\P\A\b.ttl")), "A/b.ttl");
    }
}
