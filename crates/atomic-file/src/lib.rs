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

/// The check of [`write_checked`] on the content of the file now (`None`: no file).
type Check<'a, E> = &'a mut dyn FnMut(Option<&[u8]>) -> Result<(), E>;

/// How the names of temporary files start and end.
const TEMPORARY: (&str, &str) = (".noesis-", ".tmp");

/// How often the target is read or replaced while another process holds it.
const ATTEMPTS: u32 = 5;

/// The pause after the first failed attempt; it doubles after each further one.
const PAUSE: Duration = Duration::from_millis(20);

/// Replaces the content of `path` by `bytes` under `policy`.
pub fn write(path: impl AsRef<Path>, bytes: &[u8], policy: &Policy) -> io::Result<Written> {
    let unchecked: Option<Check<'_, Infallible>> = None;
    write_with(path.as_ref(), bytes, policy, unchecked).map_err(only_io)
}

/// Replaces the content of `path` by `bytes` under `policy` if `check` accepts the content the file holds now
/// (`None`: no file). With links followed, the content is the final target's.
///
/// `check` is asked before anything is written and again right before each attempt to replace the file, so that a
/// change by another program while the bytes were written or the file was locked is seen too; so the file is read
/// once more for each attempt. Between the last check and the rename a change can still get lost: the programs share
/// no lock.
pub fn write_checked<E>(
    path: impl AsRef<Path>,
    bytes: &[u8],
    policy: &Policy,
    mut check: impl FnMut(Option<&[u8]>) -> Result<(), E>,
) -> Result<Written, Error<E>> {
    write_with(path.as_ref(), bytes, policy, Some(&mut check))
}

fn write_with<E>(
    path: &Path,
    bytes: &[u8],
    policy: &Policy,
    mut check: Option<Check<'_, E>>,
) -> Result<Written, Error<E>> {
    let target = if policy.follow_links {
        resolve_links(path)?
    } else {
        path.to_path_buf()
    };
    if check.is_some() || policy.skip_unchanged {
        let current = retrying(policy, &target, || Ok(content(&target)?))?;
        if let Some(check) = &mut check {
            check(current.as_deref()).map_err(Error::Refused)?;
        }
        if policy.skip_unchanged && current.as_deref() == Some(bytes) {
            logging::debug!("a file already holds the bytes; not written", file = path);
            return Ok(Written::Unchanged);
        }
    }
    let dir = folder(&target);
    if policy.create_parents {
        fs::create_dir_all(dir)?;
    }
    let mut temp = Some(temporary(&target, dir, bytes, policy)?);
    retrying(policy, &target, || {
        if let Some(check) = &mut check {
            check(content(&target)?.as_deref()).map_err(Error::Refused)?;
        }
        Ok(persist(&mut temp, &target)?)
    })?;
    if policy.sync_folder {
        flush(dir);
    }
    logging::debug!("file written", file = path);
    Ok(Written::Replaced)
}

/// Does `action` on the file `path`, again after a pause while another process holds it, if `policy` says so
/// ([`Policy::retry_locked`]).
pub fn retry<T>(
    path: impl AsRef<Path>,
    policy: &Policy,
    mut action: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    retrying(policy, path.as_ref(), || Ok(action()?)).map_err(only_io)
}

/// The new content of a file, complete and synced beside it. It goes when dropped before it takes its place.
#[derive(Debug)]
pub struct Prepared {
    file: tempfile::NamedTempFile,
}

/// Writes `bytes` beside `target` under `policy`, whose links are not followed. [`Prepared::replace`] then puts them in
/// place without the time writing takes.
pub fn prepare(target: impl AsRef<Path>, bytes: &[u8], policy: &Policy) -> io::Result<Prepared> {
    let target = target.as_ref();
    let dir = folder(target);
    if policy.create_parents {
        fs::create_dir_all(dir)?;
    }
    let file = temporary(target, dir, bytes, policy)?;
    Ok(Prepared { file })
}

impl Prepared {
    /// Replaces the file `target` in the folder it was prepared for.
    pub fn replace(self, target: impl AsRef<Path>, policy: &Policy) -> io::Result<()> {
        let target = target.as_ref();
        let mut temp = Some(self.file);
        retry(target, policy, || persist(&mut temp, target))?;
        if policy.sync_folder {
            flush(folder(target));
        }
        Ok(())
    }
}

/// Removes temporary files of this crate in `dir` last written more than `age` ago: their writers ended early.
pub fn remove_abandoned(dir: impl AsRef<Path>, age: Duration) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let old = || {
            let written = entry.metadata()?.modified()?;
            Ok::<_, io::Error>(written.elapsed().is_ok_and(|passed| passed > age))
        };
        if name.starts_with(TEMPORARY.0)
            && name.ends_with(TEMPORARY.1)
            && old().unwrap_or(false)
            && let Err(err) = fs::remove_file(entry.path())
        {
            logging::debug!(
                "cannot remove a temporary file",
                file = entry.path(),
                why = err
            );
        }
    }
}

/// Renames `temp` onto `target`; it stays in `temp` if that fails.
fn persist(temp: &mut Option<tempfile::NamedTempFile>, target: &Path) -> io::Result<()> {
    match temp.take().map(|file| file.persist(target)) {
        Some(Err(err)) => {
            *temp = Some(err.file);
            Err(err.error)
        }
        Some(Ok(_)) | None => Ok(()),
    }
}

/// Flushes the folder `dir` of a file just put in place. The file is there already; reporting an error would make the
/// caller take a written file for an unwritten one.
fn flush(dir: &Path) {
    if let Err(err) = sync_dir(dir) {
        logging::warn!(
            "cannot flush the folder after writing",
            folder = dir,
            why = err
        );
    }
}

/// The error of an action without a check.
fn only_io(err: Error<Infallible>) -> io::Error {
    match err {
        Error::Io(err) => err,
        Error::Refused(never) => match never {},
    }
}

/// What the file `path` holds; `None` if there is none.
fn content(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(current) => Ok(Some(current)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// Does `action` on `target`, again after a pause while another process holds it ([`Policy::retry_locked`]).
fn retrying<T, E>(
    policy: &Policy,
    target: &Path,
    mut action: impl FnMut() -> Result<T, Error<E>>,
) -> Result<T, Error<E>> {
    let attempts = if policy.retry_locked { ATTEMPTS } else { 1 };
    let mut pause = PAUSE;
    for attempt in 1..attempts {
        match action() {
            Err(Error::Io(err)) if is_locked(&err) => {
                logging::debug!(
                    "a file is locked; trying again",
                    file = target,
                    attempt = attempt,
                    why = err
                );
                std::thread::sleep(pause);
                pause *= 2;
            }
            done => return done,
        }
    }
    action()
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

/// A synced temporary file in `dir` with `bytes` and the permissions `target` is to have. Its name does not grow with
/// the target's, which may be as long as the file system allows.
fn temporary(
    target: &Path,
    dir: &Path,
    bytes: &[u8],
    policy: &Policy,
) -> io::Result<tempfile::NamedTempFile> {
    let existing = match fs::metadata(target) {
        Ok(meta) => Some(meta),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    let permissions = existing
        .as_ref()
        .filter(|_| policy.keep_permissions)
        .map(fs::Metadata::permissions);
    let mut temp = empty_temporary(dir, existing.is_some(), policy)?;
    temp.write_all(bytes)?;
    // A read-only temporary file could not be deleted on failure under Windows.
    if let Some(permissions) = permissions
        && cfg!(unix)
    {
        fs::set_permissions(temp.path(), permissions)?;
    }
    temp.as_file().sync_all()?;
    Ok(temp)
}

/// An empty temporary file in `dir`: private if it `replaces` a file (which may be private), until it gets that
/// file's permissions once written.
fn empty_temporary(
    dir: &Path,
    replaces: bool,
    policy: &Policy,
) -> io::Result<tempfile::NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(TEMPORARY.0).suffix(TEMPORARY.1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // A temporary file is private (0600) by default.
        if !replaces && policy.new_file == NewFile::Shared {
            builder.permissions(fs::Permissions::from_mode(0o666));
        }
    }
    #[cfg(not(unix))]
    let _ = (replaces, policy);
    builder.tempfile_in(dir)
}

/// Makes the new file `target` with what `fill` writes to it and `permissions`, and returns what `fill` returned. The
/// content goes to a temporary file in the folder of `target` first, which takes the name only once it is complete
/// and synced, and never replaces anything: if there is something at `target` by then, it stays as it is, the
/// temporary file goes, and the error is [`io::ErrorKind::AlreadyExists`]. So `target` never shows a part of the
/// content, and a failure removes nothing but the temporary file.
pub fn create_new<T>(
    target: impl AsRef<Path>,
    permissions: Option<fs::Permissions>,
    fill: impl FnOnce(&mut fs::File) -> io::Result<T>,
) -> io::Result<T> {
    let target = target.as_ref();
    if fs::symlink_metadata(target).is_ok() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    let dir = folder(target);
    let mut temp = empty_temporary(dir, false, &Policy::PROJECT_FILE)?;
    let filled = fill(temp.as_file_mut())?;
    // A read-only temporary file could not be deleted on failure under Windows: there the flag comes after.
    if let Some(permissions) = &permissions
        && cfg!(unix)
    {
        temp.as_file().set_permissions(permissions.clone())?;
    }
    temp.as_file().sync_all()?;
    // A scanner may hold what was just written for a moment.
    let mut temp = Some(temp);
    let file = retry(target, &Policy::PROJECT_FILE, || {
        let held = temp
            .take()
            .ok_or_else(|| io::Error::other("the new file is gone"))?;
        held.persist_noclobber(target).map_err(|err| {
            temp = Some(err.file);
            err.error
        })
    })?;
    if let Some(permissions) = permissions
        && !cfg!(unix)
        && let Err(err) = file.set_permissions(permissions)
    {
        logging::warn!(
            "cannot set the permissions of the new file",
            file = target,
            why = err
        );
    }
    flush(dir);
    Ok(filled)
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

    #[test]
    fn a_new_file_appears_only_complete_and_never_over_another() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let target = dir.path().join("new.txt");
        let written = create_new(&target, None, |file| {
            file.write_all(b"one")?;
            // Nothing shows under the name while it is written; another program takes it meanwhile.
            assert!(!target.exists());
            fs::write(&target, b"theirs")?;
            file.write_all(b"two")
        });
        assert_eq!(
            written.map_err(|e| e.kind()).err(),
            Some(io::ErrorKind::AlreadyExists)
        );
        assert_eq!(fs::read(&target).unwrap_or_default(), b"theirs");
        assert!(leftovers(dir.path()).is_empty());
        // Without anything there, it is made.
        let other = dir.path().join("other.txt");
        create_new(&other, None, |file| file.write_all(b"mine")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fs::read(&other).unwrap_or_default(), b"mine");
    }

    #[test]
    fn a_failed_fill_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let target = dir.path().join("new.txt");
        let failed = create_new(&target, None, |_| -> io::Result<()> {
            Err(io::Error::other("source gone"))
        });
        assert!(failed.is_err());
        assert!(!target.exists());
        assert!(leftovers(dir.path()).is_empty());
    }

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
    fn a_change_while_the_bytes_are_written_is_refused() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        for before in [Some(b"seen".as_slice()), None] {
            let path = dir.path().join("a.txt");
            let _ = fs::remove_file(&path);
            if let Some(before) = before {
                fs::write(&path, before).unwrap_or_else(|e| panic!("{e}"));
            }
            let mut asked = 0;
            let result = write_checked(&path, b"mine", &Policy::PROJECT_FILE, |current| {
                asked += 1;
                if current != before {
                    return Err("changed");
                }
                // Another program writes right after the first look.
                fs::write(&path, b"theirs").unwrap_or_else(|e| panic!("{e}"));
                Ok(())
            });
            assert!(
                matches!(result, Err(Error::Refused("changed"))),
                "{before:?}: {result:?}"
            );
            assert_eq!(asked, 2);
            assert_eq!(fs::read(&path).unwrap_or_default(), b"theirs");
            assert!(leftovers(dir.path()).is_empty());
        }
    }

    #[test]
    fn names_as_long_as_the_file_system_allows_are_written() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        // At most 255 bytes (Linux, macOS) or 255 UTF-16 units (Windows).
        for name in [format!("{}.ttl", "a".repeat(251)), "ä".repeat(127)] {
            let path = dir.path().join(name);
            let long = if cfg!(windows) {
                // Beyond the limit of 260 characters for a path without this prefix.
                PathBuf::from(format!(r"\\?\{}", path.display()))
            } else {
                path
            };
            fs::write(&long, b"old").unwrap_or_else(|e| panic!("{e}"));
            write(&long, b"new", &Policy::PROJECT_FILE).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(fs::read(&long).unwrap_or_default(), b"new");
        }
        assert!(leftovers(dir.path()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn the_temporary_file_for_an_existing_file_is_private_before_it_is_written() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let mode = empty_temporary(dir.path(), true, &Policy::PROJECT_FILE)
            .and_then(|temp| temp.as_file().metadata())
            .map(|meta| meta.permissions().mode() & 0o777)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(mode, 0o600);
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

    #[test]
    fn prepared_content_replaces_the_file_or_goes() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("new/a.txt");
        for bytes in [b"one", b"two"] {
            let prepared = prepare(&path, bytes, &Policy::CACHE).unwrap_or_else(|e| panic!("{e}"));
            assert_ne!(fs::read(&path).unwrap_or_default(), bytes);
            prepared
                .replace(&path, &Policy::CACHE)
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(fs::read(&path).unwrap_or_default(), bytes);
        }
        drop(prepare(&path, b"three", &Policy::CACHE));
        assert_eq!(fs::read(&path).unwrap_or_default(), b"two");
        assert!(leftovers(&dir.path().join("new")).is_empty());
    }

    #[test]
    fn only_old_temporary_files_are_abandoned() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let age = Duration::from_secs(60);
        for (name, old) in [
            (".noesis-old.tmp", true),
            (".noesis-new.tmp", false),
            ("theirs.tmp", true),
        ] {
            let file = fs::File::create(dir.path().join(name)).unwrap_or_else(|e| panic!("{e}"));
            if old {
                file.set_modified(std::time::SystemTime::now() - 2 * age)
                    .unwrap_or_else(|e| panic!("{e}"));
            }
        }
        remove_abandoned(dir.path(), age);
        let mut left = leftovers(dir.path());
        left.sort();
        assert_eq!(left, [".noesis-new.tmp", "theirs.tmp"]);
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

    #[cfg(windows)]
    #[test]
    fn a_target_no_one_may_read_for_a_moment_is_read_once_free() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("a.txt");
        fs::write(&path, b"seen").unwrap_or_else(|e| panic!("{e}"));
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap_or_else(|e| panic!("{e}"));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(held);
        });
        let result = write_checked(&path, b"mine", &Policy::PROJECT_FILE, |current| {
            if current == Some(b"seen".as_slice()) {
                Ok(())
            } else {
                Err("changed")
            }
        });
        release.join().unwrap_or_else(|_| panic!("joins"));
        assert!(matches!(result, Ok(Written::Replaced)), "{result:?}");
        assert_eq!(fs::read(&path).unwrap_or_default(), b"mine");
    }

    #[cfg(windows)]
    #[test]
    fn a_change_while_the_target_is_locked_is_refused() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("a.txt");
        fs::write(&path, b"seen").unwrap_or_else(|e| panic!("{e}"));
        let mut held = Some(
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&path)
                .unwrap_or_else(|e| panic!("{e}")),
        );
        let mut asked = 0;
        let result = write_checked(&path, b"mine", &Policy::PROJECT_FILE, |current| {
            asked += 1;
            if current != Some(b"seen".as_slice()) {
                return Err("changed");
            }
            // The first rename failed on the lock; whoever held the file then writes it.
            if asked == 3 {
                drop(held.take());
                fs::write(&path, b"theirs").unwrap_or_else(|e| panic!("{e}"));
                held = fs::OpenOptions::new()
                    .read(true)
                    .share_mode(1)
                    .open(&path)
                    .ok();
            }
            if asked == 4 {
                return Err("asked again with the old content");
            }
            Ok(())
        });
        assert!(
            matches!(result, Err(Error::Refused("changed"))),
            "{result:?}"
        );
        drop(held);
        assert_eq!(fs::read(&path).unwrap_or_default(), b"theirs");
        assert!(leftovers(dir.path()).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn a_new_file_held_for_a_moment_takes_its_name_once_free() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let target = dir.path().join("new.txt");
        let mut release = None;
        create_new(&target, None, |file| {
            // A scanner opens what was just written, without letting others rename it.
            let held = fs::OpenOptions::new()
                .read(true)
                .share_mode(3)
                .open(dir.path().join(&leftovers(dir.path())[0]))?;
            release = Some(std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                drop(held);
            }));
            file.write_all(b"mine")
        })
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fs::read(&target).unwrap_or_default(), b"mine");
        assert!(release.is_some_and(|thread| thread.join().is_ok()));
        assert!(leftovers(dir.path()).is_empty());
    }
}
