//! Several writers and readers of one cache folder, in this process and in others.

mod common;

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use camino::{Utf8Path, Utf8PathBuf};
use common::Folder;
use resolver::{Cache, CacheEntry, Response};
use tasks::pause::{self, Hold};

const IRI: &str = "http://e/o";
const TURTLE: &str = "text/turtle";
const RDF_XML: &str = "application/rdf+xml";

/// How long to wait for what must happen; only a failing test waits this long.
const LONG: Duration = Duration::from_secs(20);

fn store(cache: &Cache, requested: &str, iri: &str, media: &str, body: &str) -> CacheEntry {
    store_at(cache, SystemTime::now(), requested, iri, media, body)
        .unwrap_or_else(|e| panic!("{body}: {e}"))
}

/// Stores `body` as the answer to a request that left at `now`.
fn store_at(
    cache: &Cache,
    now: SystemTime,
    requested: &str,
    iri: &str,
    media: &str,
    body: &str,
) -> std::io::Result<CacheEntry> {
    cache.store(
        &Response {
            requested,
            iri,
            bytes: body.into(),
            content_type: Some(media.to_owned()),
            ..Response::default()
        },
        now,
    )
}

/// Stores `body` for [`IRI`] on a thread of its own, through a cache of its own.
fn writer(dir: &Utf8Path, media: &'static str, body: &'static str) -> JoinHandle<CacheEntry> {
    let cache = Cache::new(dir);
    std::thread::spawn(move || store(&cache, IRI, IRI, media, body))
}

fn joined<T>(thread: JoinHandle<T>) -> T {
    thread.join().unwrap_or_else(|_| panic!("a thread failed"))
}

fn reached(hold: &Hold, what: &str) {
    assert!(hold.reached(LONG), "nothing reached: {what}");
}

/// Checks that the cache holds `entry` with the content `body`, and no file of another version.
fn holds(dir: &Utf8Path, entry: &CacheEntry, body: &str) {
    assert_eq!(Cache::new(dir).lookup(IRI).as_ref(), Some(entry), "{body}");
    assert_eq!(
        std::fs::read_to_string(&entry.content).unwrap_or_else(|e| panic!("{body}: {e}")),
        body
    );
    let folder = entry.content.parent().unwrap_or_else(|| panic!("folder"));
    let mut files: Vec<String> = folder
        .read_dir_utf8()
        .unwrap_or_else(|e| panic!("{e}"))
        .flatten()
        .map(|file| file.file_name().to_owned())
        .collect();
    files.sort();
    let content = entry.content.file_name().unwrap_or_default();
    assert_eq!(files, [content, "meta.txt"], "{body}");
}

#[test]
fn the_later_of_two_writers_stays_readable() {
    for (first, second) in [(TURTLE, RDF_XML), (RDF_XML, TURTLE), (TURTLE, TURTLE)] {
        let folder = Folder::new();
        let published = pause::hold("cache.published");
        let one = writer(&folder.path, first, "one");
        reached(&published, "the first writer");
        let waiting = pause::hold("cache.waiting");
        let two = writer(&folder.path, second, "two");
        let waited = waiting.reached(LONG);
        waiting.release();
        published.release();
        joined(one);
        let two = joined(two);
        holds(&folder.path, &two, "two");
        assert!(waited, "the second writer did not wait for the first");
    }
}

#[test]
fn a_reader_sees_a_published_version_before_it_is_in_its_place() {
    let folder = Folder::new();
    let cache = Cache::new(folder.path.clone());
    let old = store(&cache, IRI, IRI, TURTLE, "old");
    let prepared = pause::hold("cache.prepared");
    let published = pause::hold("cache.published");
    let writing = writer(&folder.path, RDF_XML, "new");
    reached(&prepared, "the writer before it publishes");
    assert_eq!(cache.lookup(IRI), Some(old));
    prepared.release();
    reached(&published, "the writer after it published");
    let read = cache.lookup(IRI).unwrap_or_else(|| panic!("nothing read"));
    assert_eq!(&read.bytes[..], b"new");
    assert_eq!(cache.checked(IRI), Some(read.checked));
    published.release();
    assert_eq!(joined(writing), read);
    holds(&folder.path, &read, "new");
}

#[test]
fn a_writer_gives_up_after_its_patience() {
    let folder = Folder::new();
    let cache = Cache::new(folder.path.clone()).with_patience(Duration::from_millis(20));
    let entry = store(&cache, IRI, IRI, TURTLE, "held");
    let path = only(&folder.path, ".lock");
    let lock = std::fs::File::open(path).unwrap_or_else(|e| panic!("{e}"));
    lock.lock().unwrap_or_else(|e| panic!("{e}"));
    let late = |body| store_at(&cache, SystemTime::now(), IRI, IRI, TURTLE, body);
    let failed = late("late").map_err(|err| err.kind());
    assert_eq!(failed, Err(std::io::ErrorKind::TimedOut));
    let confirmed = cache.confirm(IRI, &[], &entry, SystemTime::now());
    assert!(confirmed.is_err());
    holds(&folder.path, &entry, "held");
    drop(lock);
    let after = late("after").unwrap_or_else(|e| panic!("{e}"));
    holds(&folder.path, &after, "after");
}

#[test]
fn addresses_redirecting_to_each_other_are_stored_without_a_deadlock() {
    const A: &str = "http://e/a";
    const B: &str = "http://e/b";
    let folder = Folder::new();
    // Both writers are in the middle of their targets before either goes on to the address that redirected.
    let holds = [
        pause::hold("cache.published"),
        pause::hold("cache.published"),
    ];
    let (sent, done) = mpsc::channel();
    let earlier = SystemTime::now() - Duration::from_secs(60);
    let later = earlier + Duration::from_millis(1);
    for (requested, iri, now) in [(A, B, earlier), (B, A, later)] {
        let (cache, sent) = (Cache::new(folder.path.clone()), sent.clone());
        std::thread::spawn(move || {
            let stored = store_at(&cache, now, requested, iri, TURTLE, iri);
            let _ = sent.send(stored.is_ok());
        });
    }
    for hold in &holds {
        reached(hold, "a writer");
    }
    for hold in holds {
        hold.release();
    }
    for _ in 0..2 {
        assert_eq!(
            done.recv_timeout(LONG),
            Ok(true),
            "the writers block another"
        );
    }
    let cache = Cache::new(folder.path.clone());
    for iri in [A, B] {
        let entry = cache.entry(iri).unwrap_or_else(|| panic!("{iri} is gone"));
        assert_eq!(&entry.bytes[..], iri.as_bytes());
        // The later request found `B` redirecting and `A` answering.
        let found = cache.lookup(iri).map(|entry| entry.iri);
        assert_eq!(found.as_deref(), Some(A), "{iri}");
    }
}

/// The variables that tell [`process_that_stores`] the cache folder and the point where it stops.
const DIR: &str = "NOESIS_TEST_CACHE_DIR";
const POINT: &str = "NOESIS_TEST_CACHE_POINT";

/// Another process, stopped in the middle of storing "theirs" as Turtle.
struct Other {
    process: Child,
}

impl Other {
    fn stopped_at(dir: &Utf8Path, point: &str) -> Other {
        let test = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
        let mut process = Command::new(test)
            .args(["--exact", "process_that_stores", "--ignored", "--nocapture"])
            .env(DIR, dir)
            .env(POINT, point)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("another process: {e}"));
        let out = process.stdout.take().unwrap_or_else(|| panic!("stdout"));
        let stopped = BufReader::new(out)
            .lines()
            .map_while(Result::ok)
            .any(|line| line.contains("stopped at the point"));
        assert!(stopped, "the other process ended early");
        Other { process }
    }

    /// Lets the process go on and waits for its end.
    fn finish(mut self) {
        let mut go = self.process.stdin.take().unwrap_or_else(|| panic!("stdin"));
        go.write_all(b"\n").unwrap_or_else(|e| panic!("{e}"));
        let status = self.process.wait().unwrap_or_else(|e| panic!("{e}"));
        assert!(status.success(), "{status}");
    }
}

/// A process that still runs here is stopped at its point for good: it dies there.
impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
#[ignore = "runs as the other process of the tests here"]
fn process_that_stores() {
    let (Ok(dir), Ok(point)) = (std::env::var(DIR), std::env::var(POINT)) else {
        return;
    };
    let hold = pause::hold(match point.as_str() {
        "cache.prepared" => "cache.prepared",
        "cache.published" => "cache.published",
        "cache.placed" => "cache.placed",
        other => panic!("unknown point {other}"),
    });
    let writing = writer(Utf8Path::new(&dir), TURTLE, "theirs");
    reached(&hold, "the writer");
    // The reader closes its end after this line: nothing may be printed later.
    let _ = writeln!(std::io::stdout(), "stopped at the point");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    hold.release();
    joined(writing);
    std::process::exit(0);
}

#[test]
fn a_writer_waits_for_one_in_another_process() {
    let folder = Folder::new();
    let other = Other::stopped_at(&folder.path, "cache.published");
    let waiting = pause::hold("cache.waiting");
    let mine = writer(&folder.path, RDF_XML, "mine");
    let waited = waiting.reached(LONG);
    waiting.release();
    other.finish();
    let mine = joined(mine);
    holds(&folder.path, &mine, "mine");
    assert!(waited, "the writer did not wait for the other process");
}

#[test]
fn a_process_that_dies_while_storing_leaves_a_whole_version() {
    for before in [TURTLE, RDF_XML] {
        for (point, left) in [
            ("cache.prepared", "before"),
            ("cache.published", "theirs"),
            ("cache.placed", "theirs"),
        ] {
            let folder = Folder::new();
            let cache = Cache::new(folder.path.clone());
            store(&cache, IRI, IRI, before, "before");
            drop(Other::stopped_at(&folder.path, point));
            let found = cache
                .lookup(IRI)
                .unwrap_or_else(|| panic!("{point}: nothing readable is left"));
            assert_eq!(&found.bytes[..], left.as_bytes(), "{point}");
            assert_eq!(
                std::fs::read_to_string(&found.content).unwrap_or_default(),
                left,
                "{point}"
            );
            let after = store(&cache, IRI, IRI, RDF_XML, "after");
            holds(&folder.path, &after, "after");
        }
    }
}

/// The only file in the cache folder `dir` whose name ends with `end`.
fn only(dir: &Utf8Path, end: &str) -> Utf8PathBuf {
    let mut found = dir
        .read_dir_utf8()
        .unwrap_or_else(|e| panic!("{e}"))
        .flatten()
        .map(|entry| entry.path().to_owned())
        .filter(|path| path.as_str().ends_with(end));
    let first = found.next().unwrap_or_else(|| panic!("no {end}"));
    assert_eq!(found.next(), None);
    first
}

#[test]
fn a_reader_does_not_wait_for_a_lock_held_elsewhere() {
    let folder = Folder::new();
    let cache = Cache::new(folder.path.clone());
    let entry = store(&cache, IRI, IRI, TURTLE, "held");
    let lock = std::fs::File::open(only(&folder.path, ".lock")).unwrap_or_else(|e| panic!("{e}"));
    lock.lock().unwrap_or_else(|e| panic!("{e}"));
    let (sent, read) = mpsc::channel();
    std::thread::spawn(move || sent.send(cache.lookup(IRI)).is_ok());
    assert_eq!(read.recv_timeout(LONG), Ok(Some(entry)));
}

#[test]
fn a_published_version_is_read_where_it_cannot_be_completed() {
    let folder = Folder::new();
    store(&Cache::new(folder.path.clone()), IRI, IRI, TURTLE, "before");
    drop(Other::stopped_at(&folder.path, "cache.published"));
    // Nobody can lock: neither open nor replace the lock file.
    let lock = only(&folder.path, ".lock");
    std::fs::remove_file(&lock).unwrap_or_else(|e| panic!("{e}"));
    std::fs::create_dir(&lock).unwrap_or_else(|e| panic!("{e}"));
    let found = Cache::new(folder.path.clone()).lookup(IRI);
    assert_eq!(
        found.map(|entry| entry.bytes.to_vec()),
        Some(b"theirs".to_vec())
    );
}

#[test]
fn a_process_that_dies_in_its_first_store_leaves_nothing_or_all() {
    for (point, left) in [
        ("cache.prepared", None),
        ("cache.published", Some("theirs")),
    ] {
        let folder = Folder::new();
        let cache = Cache::new(folder.path.clone());
        drop(Other::stopped_at(&folder.path, point));
        let found = cache.lookup(IRI).map(|entry| entry.bytes.to_vec());
        assert_eq!(found, left.map(|text| text.as_bytes().to_vec()), "{point}");
        let after = store(&cache, IRI, IRI, RDF_XML, "after");
        holds(&folder.path, &after, "after");
    }
}

#[cfg(unix)]
#[test]
fn a_cache_nobody_may_write_is_read() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = Folder::new();
    let dir = folder.path.join("cache");
    let cache = Cache::new(dir.clone());
    let entry = store(&cache, "http://e/from", IRI, TURTLE, "kept");
    let inner = entry.content.parent().unwrap_or_else(|| panic!("folder"));
    let set = |mode| {
        for dir in [inner, &dir] {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode))
                .unwrap_or_else(|e| panic!("{e}"));
        }
    };
    set(0o555);
    let found = [IRI, "http://e/from"].map(|iri| cache.lookup(iri));
    set(0o755);
    assert_eq!(found, [Some(entry.clone()), Some(entry)]);
}

#[test]
fn a_filled_cache_has_the_entries_a_load_leaves() {
    let folder = tempfile::tempdir().unwrap();
    let dir = camino::Utf8PathBuf::from_path_buf(folder.path().join("cache")).unwrap();
    let file = folder.path().join("a.ttl");
    std::fs::write(&file, "<http://e/a> a <http://e/B> .\n").unwrap();
    let fill = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_fill-web-cache"))
            .arg(&dir)
            .args(args)
            .status()
            .unwrap()
    };
    let path = file.to_str().unwrap();
    assert!(
        fill(&[
            "http://e/a",
            "text/turtle",
            path,
            "http://e/b",
            "text/turtle",
            path
        ])
        .success()
    );
    let cache = resolver::Cache::new(dir.clone());
    for iri in ["http://e/a", "http://e/b"] {
        let entry = cache.lookup(iri).unwrap();
        assert_eq!(entry.iri, iri);
        assert_eq!(entry.content.extension(), Some("ttl"));
        assert_eq!(
            std::fs::read(&entry.content).unwrap(),
            std::fs::read(&file).unwrap()
        );
    }
    // A missing file or half an entry is an error, not an entry less.
    assert!(!fill(&["http://e/c", "text/turtle", "missing.ttl"]).success());
    assert!(!fill(&["http://e/c", path]).success());
}
