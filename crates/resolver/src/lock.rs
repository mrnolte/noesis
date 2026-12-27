//! A lock on a file, which keeps the writers of the web cache apart, in this process and in others.

use std::fs::{File, TryLockError};
use std::io;
use std::time::{Duration, Instant};

use atomic_file::Policy;
use camino::Utf8Path;
use tasks::pause;

/// How a file is locked without waiting: [`File::try_lock`], but for tests.
pub(crate) type TryLock = fn(&File) -> Result<(), TryLockError>;

/// The longest pause between two attempts.
const LONGEST_PAUSE: Duration = Duration::from_millis(50);

/// The right to change what a lock file stands for, while it lives; the system also ends it with the process.
pub(crate) struct Lock {
    file: Option<File>,
}

impl Lock {
    /// Locks the file `path`, made if missing. While another holds it, tries again for as long as `patience`; then the
    /// error is [`io::ErrorKind::TimedOut`]. On a file system without locks the result is a lock that is not
    /// [`held`](Lock::held).
    pub(crate) fn take(path: &Utf8Path, patience: Duration, try_lock: TryLock) -> io::Result<Lock> {
        let file = atomic_file::retry(path, &Policy::CACHE, || {
            File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path)
        })?;
        let until = Instant::now() + patience;
        let mut wait = Duration::from_millis(1);
        loop {
            match try_lock(&file) {
                Ok(()) => return Ok(Lock { file: Some(file) }),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(err)) if err.kind() == io::ErrorKind::Interrupted => {
                    continue;
                }
                Err(TryLockError::Error(err)) if knows_no_locks(&err) => {
                    logging::debug!("the file system knows no locks", file = path, why = err);
                    return Ok(Lock { file: None });
                }
                Err(TryLockError::Error(err)) => return Err(err),
            }
            pause::point("cache.waiting");
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("another program holds {path}"),
                ));
            }
            std::thread::sleep(wait.min(left));
            wait = (wait * 2).min(LONGEST_PAUSE);
        }
    }

    /// Whether others are really kept out.
    pub(crate) fn held(&self) -> bool {
        self.file.is_some()
    }
}

/// Whether `err` says that the file system has no locks, as some network and removable drives do.
fn knows_no_locks(err: &io::Error) -> bool {
    let codes: &[i32] = if cfg!(windows) {
        // ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED.
        &[1, 50]
    } else if cfg!(target_os = "macos") {
        // ENOTSUP, ENOLCK, EOPNOTSUPP.
        &[45, 77, 102]
    } else {
        // ENOLCK, EOPNOTSUPP.
        &[37, 95]
    };
    err.kind() == io::ErrorKind::Unsupported
        || err.raw_os_error().is_some_and(|code| codes.contains(&code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_of_file_systems_without_locks_are_told_from_others() {
        let (without, others): (&[i32], &[i32]) = if cfg!(windows) {
            (&[1, 50], &[5, 32, 33])
        } else if cfg!(target_os = "macos") {
            (&[45, 77, 102], &[13, 5])
        } else {
            (&[37, 95], &[13, 5])
        };
        for code in without {
            assert!(
                knows_no_locks(&io::Error::from_raw_os_error(*code)),
                "{code}"
            );
        }
        for code in others {
            assert!(
                !knows_no_locks(&io::Error::from_raw_os_error(*code)),
                "{code}"
            );
        }
        assert!(knows_no_locks(&io::Error::from(io::ErrorKind::Unsupported)));
    }
}
