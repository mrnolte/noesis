//! Synchronous daily log sink. The formatter gives its writer one complete event at a time.
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use time::{Date, OffsetDateTime, format_description::well_known::Rfc3339};
use tracing_subscriber::fmt::MakeWriter;

use super::{FILE_PREFIX, prune};

const LIMIT: u64 = 20 * 1024 * 1024;
const RESERVE: u64 = 1024 * 1024;
const NOTICE: &str = " WARN app::log: daily log limit near, warnings and errors only\n";

pub(super) struct Daily {
    dir: PathBuf,
    state: Mutex<State>,
    limit: u64,
    reserve: u64,
}

#[derive(Default)]
struct State {
    day: Option<Date>,
    checked: u64,
    limited: bool,
}

// A stalled writer must not keep the UI waiting indefinitely for a diagnostic.
fn lock_for_entry(file: &File) -> io::Result<()> {
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(TryLockError::Error(e)) => return Err(e),
        }
        if start.elapsed() >= Duration::from_millis(75) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl Daily {
    pub(super) fn open(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let sink = Daily {
            dir: dir.to_owned(),
            state: Mutex::default(),
            limit: LIMIT,
            reserve: RESERVE,
        };
        sink.append(OffsetDateTime::now_utc(), false, &[])?;
        Ok(sink)
    }

    fn append(&self, now: OffsetDateTime, important: bool, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let day = now.date();
        let path = self.dir.join(format!("{FILE_PREFIX}.{day}.log"));
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        if state.day != Some(day) {
            prune(&self.dir);
            *state = State {
                day: Some(day),
                ..State::default()
            };
        }
        if bytes.is_empty() {
            return Ok(());
        }
        // Separate app instances share the limit. Dropping this handle releases the lock
        // on every exit, including a failed seek or write.
        lock_for_entry(&file)?;
        let mut len = file.metadata()?.len();
        if len >= self.limit {
            return Ok(());
        }
        if len < state.checked {
            state.checked = 0;
            state.limited = false;
        }
        // On restart and after another process wrote, recover the switch from the file itself.
        if !state.limited && len > state.checked {
            file.seek(io::SeekFrom::Start(state.checked))?;
            let mut other = Vec::new();
            file.read_to_end(&mut other)?;
            state.limited = other
                .split_inclusive(|b| *b == b'\n')
                .any(|line| line.ends_with(NOTICE.as_bytes()));
            state.checked = len;
        }
        if state.limited && !important {
            return Ok(());
        }
        file.seek(io::SeekFrom::End(0))?;
        let size = bytes.len() as u64;
        if !state.limited && len + size > self.limit - self.reserve {
            let stamp = now.format(&Rfc3339).map_err(io::Error::other)?;
            let notice = format!("{stamp}{NOTICE}");
            if len + notice.len() as u64 <= self.limit {
                file.write_all(notice.as_bytes())?;
                len += notice.len() as u64;
            }
            state.limited = true;
        }
        if (important || !state.limited) && len + size <= self.limit {
            file.write_all(bytes)?;
            len += size;
        }
        state.checked = len;
        Ok(())
    }
}

pub(super) struct Entry<'a> {
    log: &'a Daily,
    important: bool,
}

impl<'a> MakeWriter<'a> for Daily {
    type Writer = Entry<'a>;

    fn make_writer(&'a self) -> Entry<'a> {
        Entry {
            log: self,
            important: false,
        }
    }

    fn make_writer_for(&'a self, metadata: &tracing::Metadata<'_>) -> Entry<'a> {
        Entry {
            log: self,
            important: *metadata.level() <= tracing::Level::WARN,
        }
    }
}

impl Write for Entry<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.log
            .append(OffsetDateTime::now_utc(), self.important, buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn exact_limit_and_midnight_keep_only_complete_entries() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("new");
        let mut sink = Daily::open(&dir).unwrap();
        let now = OffsetDateTime::now_utc();
        sink.limit = 512;
        sink.reserve = 256;
        let path = super::super::newest(&dir).unwrap();
        sink.append(now, false, &[b'a'; 256]).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), 256);
        sink.append(now, false, b"skip\n").unwrap();
        sink.append(now, true, &[b'b'; 257]).unwrap();
        let remain = 512 - fs::metadata(&path).unwrap().len();
        sink.append(now, true, &vec![b'c'; remain as usize])
            .unwrap();
        sink.append(now, true, b"no room\n").unwrap();
        let data = fs::read(&path).unwrap();
        assert_eq!(data.len(), 512);
        assert!(data.ends_with(&vec![b'c'; remain as usize]));
        assert!(!data.contains(&b'b'));
        assert!(Daily::open(&path).is_err());
        for i in 1..=7 {
            sink.append(
                now + time::Duration::days(i),
                false,
                "one\ntwo ü\n".as_bytes(),
            )
            .unwrap();
        }
        assert!(!path.exists());
        assert_eq!(super::super::daily(&dir).len(), 7);
        assert_eq!(
            fs::read_to_string(super::super::newest(&dir).unwrap()).unwrap(),
            "one\ntwo ü\n"
        );
    }

    #[test]
    fn a_failed_write_does_not_prevent_later_entries() {
        let dir = tempfile::tempdir().unwrap();
        let sink = Daily::open(dir.path()).unwrap();
        let now = OffsetDateTime::now_utc();
        let path = super::super::newest(dir.path()).unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(sink.append(now, true, b"cannot write\n").is_err());
        fs::remove_dir(&path).unwrap();
        sink.append(now, true, b"back\n").unwrap();
        assert_eq!(fs::read(path).unwrap(), b"back\n");
    }

    #[test]
    fn a_busy_log_never_holds_the_app_until_the_other_writer_exits() {
        let dir = tempfile::tempdir().unwrap();
        let sink = Daily::open(dir.path()).unwrap();
        let path = super::super::newest(dir.path()).unwrap();
        let held = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        held.lock().unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let sink = &sink;
            scope.spawn(move || {
                let result = sink.append(OffsetDateTime::now_utc(), true, b"blocked\n");
                let _ = send.send(result);
            });
            let result = receive.recv_timeout(std::time::Duration::from_secs(3));
            drop(held);
            assert!(matches!(result, Ok(Err(_))));
        });
        sink.append(OffsetDateTime::now_utc(), true, b"free\n")
            .unwrap();
        assert_eq!(fs::read(path).unwrap(), b"free\n");
    }

    #[test]
    fn independent_writers_share_the_limit_and_the_notice() {
        const CHILD: &str = "NOESIS_TEST_LOG_WRITER";
        if let Some(dir) = std::env::var_os(CHILD) {
            let mut sink = Daily::open(Path::new(&dir)).unwrap();
            sink.limit = 4096;
            sink.reserve = 1024;
            let now = OffsetDateTime::now_utc();
            for _ in 0..50 {
                sink.append(now, true, b"a whole line of thirty-some bytes\n")
                    .unwrap();
            }
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let children: Vec<_> = (0..4)
            .map(|_| {
                std::process::Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "log::daily::tests::independent_writers_share_the_limit_and_the_notice",
                    ])
                    .env(CHILD, dir.path())
                    .spawn()
                    .unwrap()
            })
            .collect();
        for mut child in children {
            assert!(child.wait().unwrap().success());
        }
        let text = fs::read_to_string(super::super::newest(dir.path()).unwrap()).unwrap();
        assert!((4060..=4096).contains(&text.len()));
        assert_eq!(text.matches(NOTICE).count(), 1);
        assert!(
            text.lines()
                .all(|l| l.ends_with(NOTICE.trim()) || l == "a whole line of thirty-some bytes")
        );
    }
}
