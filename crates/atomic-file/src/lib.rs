//! Atomic file replacement: the new bytes go to a synced temporary file in the target's folder, which is then
//! renamed onto the target, so that a reader sees the old or the new content, never a mix.
//!
//! What else holds is the caller's choice, stated in a [`Policy`]; the named policies cover the uses of Noesis.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

use std::convert::Infallible;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How a file is written beyond the atomic replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Write to the final target of a chain of symbolic links instead of replacing the link by a file.
    pub follow_links: bool,
    /// Give the new file the permissions of the one it replaces (Unix; Windows knows only the read-only flag, and
    /// a read-only file cannot be replaced anyway).
    pub keep_permissions: bool,
    /// The permissions of a file that did not exist (Unix).
    pub new_file: NewFile,
    /// Retry the rename while another process holds the target (Windows: virus scanners, indexers, editors).
    pub retry_locked: bool,
    /// Flush the folder after the rename, which Unix needs to keep the rename over a crash.
    pub sync_folder: bool,
    /// Create missing parent folders.
    pub create_parents: bool,
    /// Leave a file that holds the bytes already untouched (keeps its time stamp and does not wake watchers).
    pub skip_unchanged: bool,
}

/// The permissions of a new file (Unix).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewFile {
    /// What the umask leaves of `0666`, like any program creating a file.
    Shared,
    /// Only the owner may read and write (`0600`).
    Private,
}

impl Policy {
    /// A file of the project, shared with other programs and versioned: ontologies, catalogs, text files. Everything
    /// a user's file needs; a folder that is gone stays gone, as the file belongs where the user put it.
    pub const PROJECT_FILE: Policy = Policy {
        follow_links: true,
        keep_permissions: true,
        new_file: NewFile::Shared,
        retry_locked: true,
        sync_folder: true,
        create_parents: false,
        skip_unchanged: true,
    };

    /// A settings file of the project in a folder Noesis owns (`.noesis/`): as
    /// [`PROJECT_FILE`](Self::PROJECT_FILE), creating the folder.
    pub const PROJECT_SETTINGS: Policy = Policy {
        create_parents: true,
        ..Policy::PROJECT_FILE
    };

    /// A file of the user alone: user settings, the window layout. As
    /// [`PROJECT_SETTINGS`](Self::PROJECT_SETTINGS), but a new file is private.
    pub const PRIVATE: Policy = Policy {
        new_file: NewFile::Private,
        ..Policy::PROJECT_SETTINGS
    };

    /// A file of the web cache, which only Noesis writes and only its user reads: no links to follow, no
    /// permissions to keep, and the folder is not flushed, since losing a write in a crash only costs a cache miss.
    pub const CACHE: Policy = Policy {
        follow_links: false,
        keep_permissions: false,
        new_file: NewFile::Private,
        retry_locked: true,
        sync_folder: false,
        create_parents: true,
        skip_unchanged: false,
    };
}

/// What a write did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// The file holds the new bytes.
    Replaced,
    /// The file held the bytes already and was left as it was ([`Policy::skip_unchanged`]).
    Unchanged,
}

/// Why a checked write did not happen.
#[derive(Debug)]
pub enum Error<E> {
    /// The check refused the current content.
    Refused(E),
    /// Reading or writing failed; the target is as it was.
    Io(io::Error),
}

impl<E> From<io::Error> for Error<E> {
    fn from(err: io::Error) -> Self {
        Error::Io(err)
    }
}

/// How often the rename is tried while another process holds the target.
const RENAME_ATTEMPTS: u32 = 5;

/// The pause after the first failed rename; it doubles after each further one.
const RENAME_PAUSE: Duration = Duration::from_millis(20);

/// Replaces the content of `path` by `bytes` under `policy`.
pub fn write(path: impl AsRef<Path>, bytes: &[u8], policy: &Policy) -> io::Result<Written> {
    let unchecked = None::<fn(Option<&[u8]>) -> Result<(), Infallible>>;
    write_with(path.as_ref(), bytes, policy, unchecked).map_err(|err| match err {
        Error::Io(err) => err,
        Error::Refused(never) => match never {},
    })
}

/// Replaces the content of `path` by `bytes` under `policy` if `check` accepts the content the file holds now
/// (`None`: no file). With links followed, the content is the final target's.
pub fn write_checked<E>(
    path: impl AsRef<Path>,
    bytes: &[u8],
    policy: &Policy,
    check: impl FnOnce(Option<&[u8]>) -> Result<(), E>,
) -> Result<Written, Error<E>> {
    write_with(path.as_ref(), bytes, policy, Some(check))
}

fn write_with<E>(
    path: &Path,
    bytes: &[u8],
    policy: &Policy,
    check: Option<impl FnOnce(Option<&[u8]>) -> Result<(), E>>,
) -> Result<Written, Error<E>> {
    let target = if policy.follow_links {
        resolve_links(path)?
    } else {
        path.to_path_buf()
    };
    if check.is_some() || policy.skip_unchanged {
        let current = match fs::read(&target) {
            Ok(current) => Some(current),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(Error::Io(err)),
        };
        if let Some(check) = check {
            check(current.as_deref()).map_err(Error::Refused)?;
        }
        if policy.skip_unchanged && current.as_deref() == Some(bytes) {
            tracing::debug!(path = %path.display(), "file already holds the bytes; not written");
            return Ok(Written::Unchanged);
        }
    }
    let permissions = if policy.keep_permissions {
        match fs::metadata(&target) {
            Ok(meta) => Some(meta.permissions()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(Error::Io(err)),
        }
    } else {
        None
    };
    let dir = folder(&target);
    if policy.create_parents {
        fs::create_dir_all(dir)?;
    }
    replace(&target, dir, bytes, permissions, policy)?;
    tracing::debug!(path = %path.display(), "written");
    Ok(Written::Replaced)
}

/// The folder `target` lies in.
fn folder(target: &Path) -> &Path {
    match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    }
}

/// The file `path` stands for: the final target of a chain of symbolic links, else `path` itself.
fn resolve_links(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    // The usual limit of the operating systems for nested links.
    for _ in 0..40 {
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let link = fs::read_link(&path)?;
                path = match path.parent() {
                    Some(parent) => parent.join(link),
                    None => link,
                };
            }
            _ => return Ok(path),
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

fn replace(
    target: &Path,
    dir: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
    policy: &Policy,
) -> io::Result<()> {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let prefix = format!(".{name}.noesis-");
    let mut builder = tempfile::Builder::new();
    builder.prefix(&prefix).suffix(".tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // A temporary file is private (0600) by default.
        if policy.new_file == NewFile::Shared {
            builder.permissions(fs::Permissions::from_mode(0o666));
        }
    }
    let mut temp = builder.tempfile_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    // A read-only temporary file could not be deleted on failure under Windows.
    if let Some(permissions) = permissions
        && cfg!(unix)
    {
        fs::set_permissions(temp.path(), permissions)?;
    }
    let attempts = if policy.retry_locked {
        RENAME_ATTEMPTS
    } else {
        1
    };
    let mut pause = RENAME_PAUSE;
    let mut attempt = 1;
    loop {
        match temp.persist(target) {
            Ok(_) => break,
            Err(err) if attempt < attempts && is_locked(&err.error) => {
                tracing::debug!(path = %target.display(), attempt, error = %err.error, "target locked; retrying");
                temp = err.file;
                std::thread::sleep(pause);
                pause *= 2;
                attempt += 1;
            }
            // Dropping the temporary file inside the error deletes it.
            Err(err) => return Err(err.error),
        }
    }
    // The file holds the new bytes now; reporting an error would make the caller take a written file for an
    // unwritten one.
    if policy.sync_folder
        && let Err(err) = sync_dir(dir)
    {
        tracing::warn!(dir = %dir.display(), %err, "cannot flush the folder after writing");
    }
    Ok(())
}

/// Whether `err` says another process holds the file, which may pass shortly.
fn is_locked(err: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED (5), ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33).
    cfg!(windows)
        && (err.kind() == io::ErrorKind::PermissionDenied
            || matches!(err.raw_os_error(), Some(5 | 32 | 33)))
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{e}"))
            .map(|e| e.unwrap_or_else(|e| panic!("{e}")).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect()
    }

    #[test]
    fn write_creates_parents_and_replaces() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("a/b/c.txt");
        let first =
            write(&path, b"one", &Policy::PROJECT_SETTINGS).unwrap_or_else(|e| panic!("{e}"));
        let second =
            write(&path, b"two", &Policy::PROJECT_SETTINGS).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((first, second), (Written::Replaced, Written::Replaced));
        assert_eq!(fs::read(&path).unwrap_or_default(), b"two");
        assert!(leftovers(&dir.path().join("a/b")).is_empty());
    }

    #[test]
    fn unchanged_bytes_are_not_written_when_asked() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("a.txt");
        fs::write(&path, b"same").unwrap_or_else(|e| panic!("{e}"));
        let project =
            write(&path, b"same", &Policy::PROJECT_FILE).unwrap_or_else(|e| panic!("{e}"));
        let cache = write(&path, b"same", &Policy::CACHE).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((project, cache), (Written::Unchanged, Written::Replaced));
    }

    #[test]
    fn refused_check_leaves_the_file() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("a.txt");
        fs::write(&path, b"theirs").unwrap_or_else(|e| panic!("{e}"));
        let result = write_checked(&path, b"mine", &Policy::PROJECT_FILE, |current| {
            if current == Some(b"expected".as_slice()) {
                Ok(())
            } else {
                Err("changed")
            }
        });
        assert!(matches!(result, Err(Error::Refused("changed"))));
        assert_eq!(fs::read(&path).unwrap_or_default(), b"theirs");
    }

    #[test]
    fn missing_parent_without_creating_fails_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        assert!(
            write(
                dir.path().join("missing/a.txt"),
                b"x",
                &Policy::PROJECT_FILE
            )
            .is_err()
        );
        assert!(!dir.path().join("missing").exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_or_replaced_as_the_policy_says() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let real = dir.path().join("real.txt");
        let link = dir.path().join("link.txt");
        fs::write(&real, b"old").unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&real, &link).unwrap_or_else(|e| panic!("{e}"));
        write(&link, b"new", &Policy::PROJECT_FILE).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fs::read(&real).unwrap_or_default(), b"new");
        assert!(fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()));
        write(&link, b"own", &Policy::CACHE).unwrap_or_else(|e| panic!("{e}"));
        assert!(fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_file()));
        assert_eq!(fs::read(&real).unwrap_or_default(), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn permissions_are_kept_and_new_private_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("a.txt");
        fs::write(&path, b"x").unwrap_or_else(|e| panic!("{e}"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640))
            .unwrap_or_else(|e| panic!("{e}"));
        write(&path, b"y", &Policy::PROJECT_FILE).unwrap_or_else(|e| panic!("{e}"));
        let mode = |p: &Path| {
            fs::metadata(p)
                .map(|m| m.permissions().mode() & 0o777)
                .unwrap_or(0)
        };
        assert_eq!(mode(&path), 0o640);
        let private = dir.path().join("p.txt");
        write(&private, b"y", &Policy::PRIVATE).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(mode(&private), 0o600);
    }

    #[cfg(windows)]
    #[test]
    fn locked_target_is_retried_until_it_is_free() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("a.txt");
        fs::write(&path, b"old").unwrap_or_else(|e| panic!("{e}"));
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap_or_else(|e| panic!("{e}"));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(held);
        });
        write(&path, b"new", &Policy::PROJECT_FILE).unwrap_or_else(|e| panic!("{e}"));
        release.join().unwrap_or_else(|_| panic!("joins"));
        assert_eq!(fs::read(&path).unwrap_or_default(), b"new");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap_or_else(|e| panic!("{e}"));
        let policy = Policy {
            retry_locked: false,
            ..Policy::PROJECT_FILE
        };
        assert!(write(&path, b"newer", &policy).is_err());
        drop(held);
        assert!(leftovers(dir.path()).is_empty());
    }
}
