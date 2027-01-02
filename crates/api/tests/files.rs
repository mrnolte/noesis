//! Files opened and added: what dropped paths are, the text tab's reading
//! and writing, and copying files into the project as a task.

mod common;

use common::Folder;
use std::fs;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use api::dto::{ErrorDto, TaskEventDto, TaskIdDto};
use api::files::{AddSource, CopyPolicy, FileEntryKind, SkipReason, TEXT_LIMIT};
use api::literal::{TextBlock, TextRun};
use api::reference::{FileLink, IMAGE_LIMIT};
use api::{ApiError, Core, Event, FileVersionDto, OpenOptions};
use camino::{Utf8Path, Utf8PathBuf};

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

const A_TTL: &str = "@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/a> a owl:Ontology .

:A a owl:Class .
";

impl Folder {
    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> Utf8PathBuf {
        let path = self.path.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{parent}: {e}"));
        }
        fs::write(&path, bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        path
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
}

fn open(files: &[(&str, &str)]) -> (Core, Folder) {
    let folder = common::folder();
    for (name, text) in files {
        folder.write(name, text);
    }
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(folder.path.join(".cache")),
        timeout: Some(Duration::from_secs(10)),
        ..OpenOptions::default()
    };
    core.open_project(&folder.path, &options)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.path));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    (core, folder)
}

fn source(path: &Utf8Path, policy: CopyPolicy) -> AddSource {
    AddSource {
        path: path.to_string(),
        policy,
        confirmed: None,
    }
}

/// The names `add_conflicts` finds taken, in order.
fn taken(core: &Core, sources: &[String], folder: &str) -> Vec<String> {
    core.add_conflicts(sources, folder)
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|c| c.name)
        .collect()
}

#[test]
fn inspect_paths_classifies_and_finds_documents() {
    let (core, folder) = open(&[
        ("a.ttl", A_TTL),
        ("catalog-v001.xml", "<catalog/>"),
        ("notes.md", "# Notes"),
    ]);
    fs::create_dir_all(folder.path.join("docs")).unwrap_or_else(|e| panic!("{e}"));
    let outside = common::folder();
    let far = outside.write("far.ttl", A_TTL);
    let paths: Vec<String> = [
        folder.path.join("a.ttl"),
        folder.path.join("catalog-v001.xml"),
        folder.path.join("notes.md"),
        folder.path.join("docs"),
        far.clone(),
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    let found = core.inspect_paths(&paths).unwrap_or_else(|e| panic!("{e}"));
    assert!(found.addable);
    let kinds: Vec<_> = found.paths.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [
            FileEntryKind::Ontology,
            FileEntryKind::Catalog,
            FileEntryKind::Other,
            FileEntryKind::Folder,
            FileEntryKind::Ontology
        ]
    );
    let relative: Vec<_> = found.paths.iter().map(|p| p.relative.as_deref()).collect();
    assert_eq!(
        relative,
        [
            Some("a.ttl"),
            Some("catalog-v001.xml"),
            Some("notes.md"),
            Some("docs"),
            None
        ]
    );
    assert!(found.paths[0].doc.is_some());
    assert!(found.paths[4].doc.is_none());
    assert_eq!(found.paths[4].name, "far.ttl");
    assert_eq!(found.paths[4].path, far.to_string());
}

#[test]
fn add_files_copies_into_folder() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    fs::create_dir_all(folder.path.join("imports")).unwrap_or_else(|e| panic!("{e}"));
    let outside = common::folder();
    let file = outside.write("b.ttl", A_TTL);
    outside.write("pack/one.txt", "one");
    outside.write("pack/deep/two.txt", "two");
    let added = core
        .add_files(
            &[
                source(&file, CopyPolicy::KeepBoth),
                source(&outside.path.join("pack"), CopyPolicy::KeepBoth),
            ],
            "imports",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let paths: Vec<_> = added.iter().map(|a| a.path.as_deref()).collect();
    assert_eq!(paths, [Some("imports/b.ttl"), Some("imports/pack")]);
    assert_eq!(folder.read("imports/b.ttl"), A_TTL);
    assert_eq!(folder.read("imports/pack/one.txt"), "one");
    assert_eq!(folder.read("imports/pack/deep/two.txt"), "two");
    assert!(file.exists());
}

#[test]
fn add_files_keep_both_replace_skip() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("n.txt", "old"), ("m.txt", "mine")]);
    let outside = common::folder();
    let n = outside.write("n.txt", "new");
    let m = outside.write("m.txt", "theirs");
    let a = outside.write("a.ttl", A_TTL);
    let names = taken(&core, &[n.to_string(), m.to_string(), a.to_string()], "");
    assert_eq!(names, ["n.txt", "m.txt", "a.ttl"]);
    let added = core
        .add_files(
            &[
                source(&n, CopyPolicy::Replace),
                source(&m, CopyPolicy::Skip),
                source(&a, CopyPolicy::KeepBoth),
            ],
            "",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let paths: Vec<_> = added.iter().map(|a| a.path.as_deref()).collect();
    assert_eq!(paths, [Some("n.txt"), None, Some("a (2).ttl")]);
    assert_eq!(folder.read("n.txt"), "new");
    assert_eq!(folder.read("m.txt"), "mine");
    assert_eq!(folder.read("a (2).ttl"), A_TTL);
    // Kept both again: the next free number.
    let again = core
        .add_files(&[source(&a, CopyPolicy::KeepBoth)], "")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again[0].path.as_deref(), Some("a (3).ttl"));
}

#[test]
fn same_name_replacement_respects_the_skipped_source() {
    for skip_first in [true, false] {
        let (core, folder) = open(&[("a.ttl", A_TTL), ("same.txt", "old")]);
        let outside = common::folder();
        let first = outside.write("one/same.txt", "first");
        let second = outside.write("two/same.txt", "second");
        let paths = [first.to_string(), second.to_string()];
        let conflicts = core.add_conflicts(&paths, "").expect("conflicts");
        assert_eq!(
            conflicts
                .iter()
                .map(|c| (c.source, c.name.as_str()))
                .collect::<Vec<_>>(),
            [(0, "same.txt"), (1, "same.txt")]
        );
        let policy = if skip_first {
            CopyPolicy::Skip
        } else {
            CopyPolicy::Replace
        };
        let added = core
            .add_files(
                &[source(&first, policy), source(&second, CopyPolicy::Replace)],
                "",
            )
            .expect("copy");
        assert_eq!(
            folder.read("same.txt"),
            if skip_first { "second" } else { "first" }
        );
        if skip_first {
            assert!(added[0].path.is_none());
            assert_eq!(added[1].path.as_deref(), Some("same.txt"));
            assert!(!folder.path.join("same (2).txt").exists());
        } else {
            assert_eq!(folder.read("same (2).txt"), "second");
        }
    }
}

#[cfg(any(windows, unix))]
#[test]
fn merging_a_folder_preserves_external_directories() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("pack/local.txt", "local")]);
    let outside = common::folder();
    outside.write("pack/sub/new.txt", "incoming");
    let external = common::folder();
    external.write("existing.txt", "untouched");
    let link = folder.path.join("pack/sub");
    folder_link(&external.path, &link);
    let pack = outside.path.join("pack");
    let result = core.add_files(&[source(&pack, CopyPolicy::Replace)], "");
    assert_eq!(external.read("existing.txt"), "untouched");
    assert_eq!(folder.read("pack/local.txt"), "local");
    assert_eq!(
        fs::read_to_string(link.join("existing.txt")).expect("link"),
        "untouched"
    );
    let written = external.path.join("new.txt");
    if written.exists() {
        assert_eq!(external.read("new.txt"), "incoming");
        panic!("merge wrote through a destination directory link: {result:?}");
    }
    let added = result.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        added[0]
            .skipped
            .iter()
            .map(|s| s.reason)
            .collect::<Vec<_>>(),
        [SkipReason::LinkedTarget]
    );
    // The link stays a link.
    assert!(
        fs::symlink_metadata(&link)
            .expect("link")
            .file_type()
            .is_symlink()
    );
}

#[cfg(unix)]
#[test]
fn replacing_a_linked_file_leaves_the_file_behind_the_link() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    let incoming = outside.write("notes.txt", "incoming");
    let external = common::folder();
    let behind = external.write("notes.txt", "untouched");
    std::os::unix::fs::symlink(&behind, folder.path.join("notes.txt")).expect("file link");
    let added = core
        .add_files(&[source(&incoming, CopyPolicy::Replace)], "")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(external.read("notes.txt"), "untouched");
    assert_eq!(added[0].path, None);
    assert_eq!(added[0].skipped[0].reason, SkipReason::LinkedTarget);
    assert!(
        fs::symlink_metadata(folder.path.join("notes.txt"))
            .expect("link")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn merging_into_a_regular_subfolder_replaces_its_files() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("pack/sub/new.txt", "old")]);
    let outside = common::folder();
    outside.write("pack/sub/new.txt", "incoming");
    let added = core
        .add_files(
            &[source(&outside.path.join("pack"), CopyPolicy::Replace)],
            "",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(added[0].skipped.is_empty(), "{added:?}");
    assert_eq!(folder.read("pack/sub/new.txt"), "incoming");
}

#[test]
fn replacing_a_file_changed_after_the_question_keeps_it() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("same.txt", "old")]);
    let outside = common::folder();
    let incoming = outside.write("same.txt", "incoming");
    let asked = core
        .add_conflicts(&[incoming.to_string()], "")
        .unwrap_or_else(|e| panic!("{e}"));
    let confirmed = asked[0].version.clone();
    assert!(confirmed.is_some());
    folder.write("same.txt", "edited elsewhere");
    let replace = AddSource {
        confirmed: confirmed.clone(),
        ..source(&incoming, CopyPolicy::Replace)
    };
    let added = core
        .add_files(&[replace], "")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folder.read("same.txt"), "edited elsewhere");
    assert_eq!(added[0].path, None);
    assert_eq!(added[0].skipped[0].reason, SkipReason::TargetChanged);
    // Asked again, the version now is replaced.
    let asked = core
        .add_conflicts(&[incoming.to_string()], "")
        .unwrap_or_else(|e| panic!("{e}"));
    let replace = AddSource {
        confirmed: asked[0].version.clone(),
        ..source(&incoming, CopyPolicy::Replace)
    };
    core.add_files(&[replace], "")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folder.read("same.txt"), "incoming");
}

#[test]
fn a_new_copy_never_touches_a_file_put_at_its_name_meanwhile() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    let incoming = outside.write("new.txt", "incoming");
    let hold = tasks::pause::hold("copy.written");
    let result = thread::scope(|scope| {
        let copying =
            scope.spawn(|| core.add_files(&[source(&incoming, CopyPolicy::KeepBoth)], ""));
        assert!(hold.reached(GUARD), "the copy never wrote");
        // Nothing shows under the name yet; another program puts its file there.
        assert!(!folder.path.join("new.txt").exists());
        folder.write("new.txt", "theirs");
        hold.release();
        copying
            .join()
            .unwrap_or_else(|_| panic!("copying panicked"))
    });
    assert_eq!(folder.read("new.txt"), "theirs");
    let added = result.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(added[0].path, None);
    assert_eq!(added[0].skipped[0].reason, SkipReason::TargetExists);
    // Only the own temporary file went.
    let names: Vec<String> = fs::read_dir(&folder.path)
        .expect("folder")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".noesis-"))
        .collect();
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn a_new_copy_has_the_content_and_permissions_of_its_source() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    let incoming = outside.write("new.txt", "incoming");
    let mut permissions = fs::metadata(&incoming).expect("source").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&incoming, permissions).expect("read-only");
    core.add_files(&[source(&incoming, CopyPolicy::KeepBoth)], "")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folder.read("new.txt"), "incoming");
    let copied = folder.path.join("new.txt");
    assert!(
        fs::metadata(&copied)
            .expect("copy")
            .permissions()
            .readonly()
    );
    let mut writable = fs::metadata(&copied).expect("copy").permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    writable.set_readonly(false);
    fs::set_permissions(&copied, writable).expect("writable again");
}

#[test]
fn add_files_rejects_paths_outside_project() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    let file = outside.write("b.txt", "b");
    let sources = [source(&file, CopyPolicy::KeepBoth)];
    for folder in ["..", "../x", "a/../../x"] {
        assert!(
            matches!(
                core.add_files(&sources, folder),
                Err(ApiError::OutsideProject(_))
            ),
            "{folder}"
        );
        assert!(core.add_conflicts(&[file.to_string()], folder).is_err());
    }
    // The text tab neither reads nor writes relative paths outside.
    assert!(matches!(
        core.read_file("../b.txt"),
        Err(ApiError::OutsideProject(_))
    ));
    assert!(matches!(
        core.write_file("../b.txt", "x", &missing()),
        Err(ApiError::OutsideProject(_))
    ));
    // The project folder does not go into itself.
    assert!(
        core.add_files(&[source(&folder.path, CopyPolicy::KeepBoth)], "")
            .is_err()
    );
}

/// The id of the copying task once it is queued.
fn copying_task(events: &Receiver<Event>) -> TaskIdDto {
    let end = Instant::now() + GUARD;
    while Instant::now() < end {
        if let Ok(Event::TaskProgress(TaskEventDto::Queued { status })) =
            events.recv_timeout(Duration::from_millis(100))
            && status.title.english().starts_with("Copy ")
        {
            return status.id;
        }
    }
    panic!("no copying task");
}

#[test]
fn replacing_files_preserves_a_target_changed_during_copy() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("second.txt", "old")]);
    let outside = common::folder();
    let first = outside.write("first.txt", "one");
    let second = outside.write("second.txt", "two");
    let sources = [
        source(&first, CopyPolicy::KeepBoth),
        source(&second, CopyPolicy::Replace),
    ];
    let result = thread::scope(|scope| {
        let hold = core.hold_copying();
        let copying = scope.spawn(|| core.add_files(&sources, ""));
        // The plan is complete and the second copy cannot start until the hold drops.
        let end = Instant::now() + GUARD;
        while !folder.path.join("first.txt").exists() {
            assert!(Instant::now() < end, "first copy never started");
            thread::sleep(Duration::from_millis(10));
        }
        folder.write("second.txt", "edited elsewhere");
        drop(hold);
        copying
            .join()
            .unwrap_or_else(|_| panic!("copying panicked"))
    });
    assert_eq!(folder.read("first.txt"), "one");
    let actual = folder.read("second.txt");
    assert_ne!(actual, "two", "copy overwrote a newer target: {result:?}");
    assert_eq!(actual, "edited elsewhere");
    // The first copy is reported as done, the second as left out.
    let added = result.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(added[0].path.as_deref(), Some("first.txt"));
    assert_eq!(added[1].path, None);
    assert_eq!(added[1].skipped[0].reason, SkipReason::TargetChanged);
}

#[test]
fn add_files_is_a_cancellable_task() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    for i in 0..5 {
        outside.write(&format!("pack/f{i}.txt"), format!("{i}"));
    }
    let events = core.subscribe();
    let hold = core.hold_copying();
    let pack = outside.path.join("pack");
    let result = thread::scope(|scope| {
        let copying = scope.spawn(|| core.add_files(&[source(&pack, CopyPolicy::KeepBoth)], ""));
        let id = copying_task(&events);
        // The hold keeps the task after its first file.
        let end = Instant::now() + GUARD;
        while !folder.path.join("pack/f0.txt").exists() && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
        }
        core.cancel_task(id.into())
            .unwrap_or_else(|e| panic!("{e}"));
        drop(hold);
        copying
            .join()
            .unwrap_or_else(|_| panic!("copying panicked"))
    });
    assert!(matches!(result, Err(ApiError::Cancelled)), "{result:?}");
    // What was copied before stays; the rest is not copied.
    assert_eq!(folder.read("pack/f0.txt"), "0");
    assert!(!folder.path.join("pack/f4.txt").exists());
}

#[test]
fn collecting_a_folder_to_copy_can_be_cancelled_before_anything_is_written() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    outside.write("pack/f0.txt", "0");
    outside.write("pack/sub/f1.txt", "1");
    let events = core.subscribe();
    let hold = tasks::pause::hold("copy.collecting");
    let pack = outside.path.join("pack");
    let result = thread::scope(|scope| {
        let copying = scope.spawn(|| core.add_files(&[source(&pack, CopyPolicy::KeepBoth)], ""));
        assert!(hold.reached(GUARD), "the folder was not collected");
        // While the folder is read, the copy is already a task that can be cancelled.
        let id = copying_task(&events);
        core.cancel_task(id.into())
            .unwrap_or_else(|e| panic!("{e}"));
        hold.release();
        copying
            .join()
            .unwrap_or_else(|_| panic!("copying panicked"))
    });
    assert!(matches!(result, Err(ApiError::Cancelled)), "{result:?}");
    assert!(!folder.path.join("pack").exists());
}

#[test]
fn read_file_rejects_binary_non_utf8_and_large() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("notes.md", "# Notes\n")]);
    let text = core.read_file("notes.md").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text.text, "# Notes\n");
    assert_eq!(text.path, "notes.md");
    // Absolute paths outside the project too.
    let outside = common::folder();
    let far = outside.write("far.txt", "far");
    assert_eq!(
        core.read_file(far.as_str())
            .unwrap_or_else(|e| panic!("{e}"))
            .text,
        "far"
    );
    folder.write("bin.dat", [1u8, 0, 2]);
    folder.write("latin1.txt", [b'K', 0xe4, b's', b'e']);
    let size = usize::try_from(TEXT_LIMIT + 1).unwrap_or(usize::MAX);
    folder.write("big.txt", vec![b'a'; size]);
    assert!(matches!(
        core.read_file("bin.dat"),
        Err(ApiError::Binary(_))
    ));
    assert!(matches!(
        core.read_file("latin1.txt"),
        Err(ApiError::NotUtf8(_))
    ));
    assert!(matches!(
        core.read_file("big.txt"),
        Err(ApiError::TooLarge { .. })
    ));
    assert!(matches!(
        core.read_file("gone.txt"),
        Err(ApiError::NotFound(_))
    ));
}

#[test]
fn text_files_are_written_and_read_back_byte_for_byte() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let mut on_disk = missing();
    for text in [
        "a\nb",
        "a\nb\n",
        "a\r\nb",
        "a\r\nb\r\n",
        "a\rb\r",
        "a\r\nb\nc\rd",
        "\u{feff}😀\r\n😀\r\n",
        "",
    ] {
        on_disk = version(
            &core
                .write_file("notes.txt", text, &on_disk)
                .unwrap_or_else(|e| panic!("{e}")),
        );
        assert_eq!(
            fs::read(folder.path.join("notes.txt")).unwrap_or_else(|e| panic!("{e}")),
            text.as_bytes(),
            "{text:?}"
        );
        let read = core
            .read_file("notes.txt")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(read.text, text, "{text:?}");
    }
}

/// The version of a file with the hash `hash`.
fn version(hash: &str) -> FileVersionDto {
    FileVersionDto {
        hash: Some(hash.to_owned()),
    }
}

/// No file.
fn missing() -> FileVersionDto {
    FileVersionDto { hash: None }
}

/// What the file held when writing it was refused.
fn refused(result: Result<String, ApiError>) -> FileVersionDto {
    match result {
        Err(err @ ApiError::ChangedOnDisk { .. }) => *ErrorDto::from(&err)
            .disk
            .unwrap_or_else(|| panic!("no version in {err}")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn write_file_detects_conflict() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("notes.md", "one")]);
    let read = core.read_file("notes.md").unwrap_or_else(|e| panic!("{e}"));
    let hash = core
        .write_file("notes.md", "two", &version(&read.hash))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folder.read("notes.md"), "two");
    assert_eq!(
        core.read_file("notes.md")
            .unwrap_or_else(|e| panic!("{e}"))
            .hash,
        hash
    );
    // Changed on disk since: not written with the old hash; the error says what the file holds, and an overwrite
    // the user agrees to is for that version only.
    folder.write("notes.md", "theirs");
    let theirs = refused(core.write_file("notes.md", "three", &version(&hash)));
    assert_eq!(folder.read("notes.md"), "theirs");
    folder.write("notes.md", "theirs, again");
    let again = refused(core.write_file("notes.md", "three", &theirs));
    assert_ne!(again, theirs);
    assert_eq!(folder.read("notes.md"), "theirs, again");
    let hash = core
        .write_file("notes.md", "three", &again)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folder.read("notes.md"), "three");
    // Deleted meanwhile: refused with the hash; written anew for a file that is gone.
    fs::remove_file(folder.path.join("notes.md")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        refused(core.write_file("notes.md", "four", &version(&hash))),
        missing()
    );
    // ... but not over a file another program made since.
    folder.write("notes.md", "made again");
    let made = refused(core.write_file("notes.md", "four", &missing()));
    assert_eq!(folder.read("notes.md"), "made again");
    assert!(made.hash.is_some());
    fs::remove_file(folder.path.join("notes.md")).unwrap_or_else(|e| panic!("{e}"));
    core.write_file("notes.md", "four", &missing())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folder.read("notes.md"), "four");
    // No temporary file is left.
    let left: Vec<_> = fs::read_dir(&folder.path)
        .unwrap_or_else(|e| panic!("{e}"))
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".noesis-"))
        .collect();
    assert!(left.is_empty());
}

#[test]
fn keep_both_gives_each_copy_its_own_name() {
    for (count, existing) in [(2, false), (3, false), (2, true), (3, true)] {
        let files: &[(&str, &str)] = if existing {
            &[("a.ttl", A_TTL), ("same.txt", "mine")]
        } else {
            &[("a.ttl", A_TTL)]
        };
        let (core, folder) = open(files);
        let outsides: Vec<Folder> = (0..count).map(|_| common::folder()).collect();
        let sources: Vec<AddSource> = outsides
            .iter()
            .enumerate()
            .map(|(i, outside)| {
                source(
                    &outside.write("same.txt", format!("copy {i}")),
                    CopyPolicy::KeepBoth,
                )
            })
            .collect();
        let added = core
            .add_files(&sources, "")
            .unwrap_or_else(|e| panic!("{e}"));
        let mut paths: Vec<String> = added.iter().filter_map(|a| a.path.clone()).collect();
        for (i, path) in paths.iter().enumerate() {
            assert_eq!(folder.read(path), format!("copy {i}"), "{count} {existing}");
        }
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), count, "{count} {existing}");
        if existing {
            assert_eq!(folder.read("same.txt"), "mine");
        }
    }
}

#[cfg(unix)]
#[test]
fn copying_a_folder_skips_and_reports_folder_links() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    outside.write("pack/one.txt", "one");
    outside.write("elsewhere/two.txt", "two");
    let pack = outside.path.join("pack");
    // A link back to the folder itself, and one to another folder.
    std::os::unix::fs::symlink(&pack, pack.join("loop")).unwrap_or_else(|e| panic!("{e}"));
    std::os::unix::fs::symlink(outside.path.join("elsewhere"), pack.join("there"))
        .unwrap_or_else(|e| panic!("{e}"));
    // A link to a file is copied as its content.
    std::os::unix::fs::symlink(pack.join("one.txt"), pack.join("alias.txt"))
        .unwrap_or_else(|e| panic!("{e}"));
    let added = core
        .add_files(&[source(&pack, CopyPolicy::KeepBoth)], "")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folder.read("pack/one.txt"), "one");
    assert_eq!(folder.read("pack/alias.txt"), "one");
    assert!(!folder.path.join("pack/loop").exists());
    assert!(!folder.path.join("pack/there").exists());
    let mut skipped: Vec<&str> = added[0]
        .skipped
        .iter()
        .map(|s| s.path.rsplit('/').next().unwrap_or_default())
        .collect();
    skipped.sort_unstable();
    assert_eq!(skipped, ["loop", "there"]);
    assert!(
        added[0]
            .skipped
            .iter()
            .all(|s| s.reason == api::files::SkipReason::FolderLink)
    );
}

#[cfg(unix)]
#[test]
fn unreadable_entry_is_reported() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    outside.write("pack/one.txt", "one");
    let pack = outside.path.join("pack");
    // A link to nothing cannot be read.
    std::os::unix::fs::symlink(pack.join("gone.txt"), pack.join("broken.txt"))
        .unwrap_or_else(|e| panic!("{e}"));
    let added = core
        .add_files(&[source(&pack, CopyPolicy::KeepBoth)], "")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(folder.read("pack/one.txt"), "one");
    assert_eq!(added[0].skipped.len(), 1);
    assert!(added[0].skipped[0].path.ends_with("broken.txt"));
    assert_eq!(
        added[0].skipped[0].reason,
        api::files::SkipReason::Unreadable
    );
    let detail = added[0].skipped[0].detail.as_ref().map(|d| d.english());
    assert_eq!(detail.as_deref(), Some("it does not exist"));
}

/// The words of the system would be in its language, not in that of the app.
#[cfg(windows)]
#[test]
fn a_file_another_program_holds_is_said_to_be_in_use() {
    use std::os::windows::fs::OpenOptionsExt;
    let hold = |path: &camino::Utf8Path| {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).share_mode(0);
        options.open(path).unwrap_or_else(|e| panic!("{path}: {e}"))
    };
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    folder.write("pack/one.txt", "old");
    let outside = common::folder();
    outside.write("pack/one.txt", "one");
    outside.write("two.txt", "two");

    let target = hold(&folder.path.join("pack/one.txt"));
    let added = core
        .add_files(
            &[source(&outside.path.join("pack"), CopyPolicy::Replace)],
            "",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    drop(target);
    let [skipped] = &added[0].skipped[..] else {
        panic!("{added:?}")
    };
    assert_eq!(skipped.reason, api::files::SkipReason::Unreadable);
    let detail = skipped.detail.as_ref().map(|d| d.english());
    assert_eq!(detail.as_deref(), Some("another program is using it"));

    let two = outside.path.join("two.txt");
    let _held = hold(&two);
    let refused = core.add_files(&[source(&two, CopyPolicy::KeepBoth)], "");
    let refused = refused.err().unwrap_or_else(|| panic!("copied"));
    assert!(
        refused.to_string().contains("another program is using it"),
        "{refused}"
    );
}

#[test]
fn second_source_of_the_same_name_is_skipped_or_gets_its_own_name() {
    for (policy, expected) in [
        (CopyPolicy::Skip, None),
        (CopyPolicy::Replace, Some("same (2).txt")),
    ] {
        let (core, folder) = open(&[("a.ttl", A_TTL)]);
        let (one, two) = (common::folder(), common::folder());
        let first = one.write("same.txt", "first");
        let second = two.write("same.txt", "second");
        let added = core
            .add_files(
                &[
                    source(&first, CopyPolicy::KeepBoth),
                    source(&second, policy),
                ],
                "",
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(added[0].path.as_deref(), Some("same.txt"));
        assert_eq!(added[1].path.as_deref(), expected);
        // The first copy is never overwritten by the second.
        assert_eq!(folder.read("same.txt"), "first");
    }
}

/// The place of `path` among the entries of `folder`, as the file tree lists them.
fn listed_at(core: &Core, folder: &str, path: &str) -> u32 {
    let entries = core
        .project_files(folder)
        .unwrap_or_else(|e| panic!("{folder}: {e}"))
        .entries;
    let at = entries
        .iter()
        .position(|e| e.path == path)
        .unwrap_or_else(|| panic!("{path} not in {folder}"));
    u32::try_from(at).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_project_file_is_found_with_its_place_in_each_folder() {
    let mut names: Vec<(String, &str)> = vec![("a.ttl".into(), A_TTL), ("docs/b.md".into(), "b")];
    for n in 0..250 {
        names.push((format!("docs/many/f{n:03}.md"), "f"));
    }
    let files: Vec<(&str, &str)> = names.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    let (core, folder) = open(&files);
    let expected = vec![
        "docs".to_owned(),
        "docs/many".to_owned(),
        "docs/many/f249.md".to_owned(),
    ];
    let places = vec![
        listed_at(&core, "", "docs"),
        listed_at(&core, "docs", "docs/many"),
        listed_at(&core, "docs/many", "docs/many/f249.md"),
    ];
    // Relative to the project folder and absolute: the same place.
    for given in [
        "docs/many/f249.md".to_owned(),
        folder.path.join("docs/many/f249.md").to_string(),
    ] {
        let found = core
            .project_file_path(&given)
            .unwrap_or_else(|e| panic!("{given}: {e}"))
            .unwrap_or_else(|| panic!("{given} not found"));
        assert_eq!(found.path, expected);
        assert_eq!(found.places, places);
    }
    // Beyond the first page of its folder.
    assert!(places[2] >= 200);
}

#[test]
fn a_file_outside_the_project_or_not_listed_has_no_place() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    let elsewhere = outside.path.join("x.ttl");
    fs::write(&elsewhere, A_TTL).unwrap_or_else(|e| panic!("{e}"));
    for given in [
        elsewhere.to_string(),
        "../x.ttl".to_owned(),
        "missing.ttl".to_owned(),
        String::new(),
        folder.path.to_string(),
    ] {
        let found = core
            .project_file_path(&given)
            .unwrap_or_else(|e| panic!("{given}: {e}"));
        assert_eq!(found, None, "{given}");
    }
}

#[cfg(windows)]
#[test]
fn a_project_file_is_found_by_another_case_where_the_volume_ignores_it() {
    let (core, _folder) = open(&[("Docs/Readme.md", "r")]);
    let found = core
        .project_file_path("docs/README.md")
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("not found"));
    assert_eq!(
        found.path,
        vec!["Docs".to_owned(), "Docs/Readme.md".to_owned()]
    );
}

#[test]
fn project_entries_supply_the_folder_for_new_files() {
    let (core, _folder) = open(&[("a.ttl", A_TTL), ("docs/📚/notes.md", "text")]);
    for (folder, name, destination) in [
        ("", "a.ttl", ""),
        ("", "docs", "docs"),
        ("docs/📚", "notes.md", "docs/📚"),
    ] {
        let files = core.project_files(folder).unwrap();
        let entry = files
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .unwrap();
        assert_eq!(
            serde_json::to_value(entry).unwrap()["new_file_folder"],
            destination
        );
    }
}

/// Makes `link` a link to the folder `target`: a junction under Windows.
#[cfg(any(windows, unix))]
fn folder_link(target: &Utf8Path, link: &Utf8Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap_or_else(|e| panic!("directory link: {e}"));
    #[cfg(windows)]
    assert!(
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg("New-Item -ItemType Junction -Path $env:LINK_PATH -Target $env:LINK_TARGET -ErrorAction Stop | Out-Null")
            .env("LINK_PATH", link)
            .env("LINK_TARGET", target)
            .status()
            .unwrap_or_else(|e| panic!("create junction: {e}"))
            .success()
    );
}

#[cfg(any(windows, unix))]
#[test]
fn the_file_search_leaves_out_links_to_folders_the_tree_shows_as_folders() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("archiv-notes.ttl", "notes")]);
    let outside = common::folder();
    outside.write("inside.ttl", "outside");
    folder_link(&outside.path, &folder.path.join("archiv.ttl"));
    let list = core.project_files("").unwrap_or_else(|e| panic!("{e}"));
    let linked = list
        .entries
        .iter()
        .find(|e| e.name == "archiv.ttl")
        .unwrap_or_else(|| panic!("{list:?}"));
    assert_eq!(linked.kind, FileEntryKind::Folder);
    let found = core
        .project_files_filter("archiv", 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        found
            .entries
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        ["archiv-notes.ttl"]
    );
    assert_eq!(found.total, 1);
    // Nor is the folder behind it searched.
    let inside = core
        .project_files_filter("inside", 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(inside.total, 0);
    // The limit counts files only.
    let limited = core
        .project_files_filter("ttl", 1)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(limited.total, 2);
    assert_eq!(limited.entries.len(), 1);
}

#[cfg(unix)]
#[test]
fn the_file_search_finds_links_to_files() {
    let (core, folder) = open(&[("a.ttl", A_TTL)]);
    let outside = common::folder();
    let file = outside.write("shared.txt", "shared");
    std::os::unix::fs::symlink(&file, folder.path.join("shared-link.txt")).expect("file link");
    let found = core
        .project_files_filter("shared", 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found.total, 1);
    assert_eq!(found.entries[0].kind, FileEntryKind::Other);
}

#[test]
fn a_markdown_file_gives_the_blocks_of_the_text_given() {
    let (core, _folder) = open(&[("a.ttl", A_TTL), ("docs/notes.md", "# Saved\n")]);
    let text = "# Not saved\n\n| a |\n|---|\n\n[b](../a.ttl) <b>\n";
    let blocks = core
        .markdown_file("v", "docs/notes.md", text.to_owned())
        .unwrap_or_else(|e| panic!("{e}"));
    let [
        TextBlock::Heading {
            anchor: Some(anchor),
            ..
        },
        TextBlock::Table { .. },
        TextBlock::Paragraph { runs, .. },
    ] = blocks.as_slice()
    else {
        panic!("{blocks:?}");
    };
    assert_eq!(anchor, "not-saved");
    assert!(
        matches!(runs.as_slice(), [TextRun::Link { href, .. }, TextRun::Text { text, .. }]
            if href == "../a.ttl" && text == " <b>"),
        "{runs:?}"
    );
    assert!(matches!(
        core.markdown_file("v", "../outside.md", String::new()),
        Err(ApiError::OutsideProject(_))
    ));
}

#[test]
fn markdown_previews_limit_bytes_without_changing_the_file() {
    let (core, _folder) = open(&[("a.ttl", A_TTL), ("notes.md", "# Saved\n")]);
    let mut text = "é".repeat(256 * 1024);
    assert!(core.markdown_file("v", "notes.md", text.clone()).is_ok());
    text.push('x');
    assert!(matches!(
        core.markdown_file("v", "notes.md", text),
        Err(ApiError::TaskFailed(m)) if m.id.as_ref() == "error-markdown-too-large"
    ));
    assert_eq!(core.read_file("notes.md").unwrap().text, "# Saved\n");
}

#[test]
fn markdown_previews_count_blocks_runs_and_empty_cells() {
    let (core, _folder) = open(&[("a.ttl", A_TTL)]);
    let show = |text| core.markdown_file("v", "notes.md", text);
    assert!(show("one\n\n".repeat(2000)).is_ok());
    for text in [
        "one\n\n".repeat(2001),
        "a *b* ".repeat(2100),
        format!("| a | b |\n|---|---|\n{}", "| | |\n".repeat(2000)),
        format!("{}\n\n{}", "x".repeat(256 * 1024), "one\n\n".repeat(2000)),
    ] {
        assert!(matches!(
            show(text),
            Err(ApiError::TaskFailed(m)) if m.id.as_ref() == "error-markdown-too-large"
        ));
    }
}

#[test]
fn markdown_previews_count_the_pieces_of_highlighted_code() {
    let (core, _folder) = open(&[("a.ttl", A_TTL)]);
    let preview = |lang: &str| {
        let code = ":Pizza a owl:Class .\n".repeat(200);
        core.markdown_file("v", "notes.md", format!("```{lang}\n{code}```\n").repeat(6))
    };
    assert!(preview("").is_ok());
    assert!(matches!(
        preview("ttl"),
        Err(ApiError::TaskFailed(m)) if m.id.as_ref() == "error-markdown-too-large"
    ));
}

#[test]
fn reading_a_long_markdown_file_can_be_cancelled() {
    let (core, _folder) = open(&[("a.ttl", A_TTL)]);
    let long = format!("{}\n\n", "Some words. ".repeat(25)).repeat(1000);
    let whole = core
        .markdown_file("v", "long.md", long.clone())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(whole.len(), 1000);
    let hold = tasks::pause::hold("markdown.reading");
    let result = thread::scope(|scope| {
        let reading = scope.spawn(|| core.markdown_file("v", "long.md", long));
        assert!(hold.reached(GUARD));
        let task = core.tasks().tasks.pop().expect("the reading is a task");
        assert!(task.cancellable);
        core.cancel_task(task.id.into())
            .unwrap_or_else(|e| panic!("{e}"));
        hold.release();
        reading
            .join()
            .unwrap_or_else(|_| panic!("reading panicked"))
    });
    assert!(matches!(result, Err(ApiError::Cancelled)), "{result:?}");
}

#[test]
fn a_view_waits_only_for_the_markdown_it_asked_for_last() {
    let (core, _folder) = open(&[("a.ttl", A_TTL)]);
    let long = format!("{}\n\n", "Some words. ".repeat(25)).repeat(1000);
    let ask = |next: &dyn Fn()| {
        let hold = tasks::pause::hold("markdown.reading");
        thread::scope(|scope| {
            let reading = scope.spawn(|| core.markdown_file("one", "long.md", long.clone()));
            assert!(hold.reached(GUARD));
            next();
            hold.release();
            reading
                .join()
                .unwrap_or_else(|_| panic!("reading panicked"))
        })
    };
    let newer = ask(&|| {
        let blocks = core.markdown_file("one", "long.md", "short".to_owned());
        assert_eq!(blocks.map(|blocks| blocks.len()).ok(), Some(1));
    });
    assert!(matches!(newer, Err(ApiError::Cancelled)), "a newer text");
    let given_up = ask(&|| core.cancel_markdown("one"));
    assert!(matches!(given_up, Err(ApiError::Cancelled)), "given up");
    let other = ask(&|| core.cancel_markdown("two"));
    assert_eq!(other.map(|blocks| blocks.len()).ok(), Some(1000));
}

#[test]
fn a_markdown_link_to_a_folder_says_where_it_leads() {
    let (core, _folder) = open(&[("a.ttl", A_TTL), ("docs/notes.md", "")]);
    let leads = |href: &str| core.markdown_link("docs/notes.md", href);
    for folder in [".", "../docs/", ".."] {
        assert!(matches!(
            leads(folder),
            Err(ApiError::Invalid(m)) if m.id.as_ref() == "error-link-to-folder"
        ));
    }
    assert!(matches!(leads("../../"), Err(ApiError::OutsideProject(_))));
}

#[test]
fn a_relative_link_opens_the_file_of_the_project() {
    let (core, _folder) = open(&[("a.ttl", A_TTL), ("docs/notes.md", ""), ("docs/b.md", "")]);
    let leads = |href: &str| core.markdown_link("docs/notes.md", href);
    let file = |path: &str, anchor: Option<&str>| FileLink::File {
        path: path.to_owned(),
        anchor: anchor.map(str::to_owned),
    };
    let section = |anchor: &str| FileLink::Section {
        anchor: anchor.to_owned(),
    };
    for (href, expected) in [
        ("../a.ttl", file("a.ttl", None)),
        ("b.md#%C3%BCber-uns", file("docs/b.md", Some("über-uns"))),
        ("b.md#", file("docs/b.md", None)),
        ("#part", section("part")),
        ("#", section("")),
        (
            "https://e.org/#x",
            FileLink::Web {
                href: "https://e.org/#x".to_owned(),
            },
        ),
    ] {
        let found = leads(href);
        assert_eq!(found.as_ref().ok(), Some(&expected), "{href}: {found:?}");
    }
    assert!(matches!(leads("gone.md"), Err(ApiError::NotFound(_))));
    assert!(matches!(
        leads("../../x.md"),
        Err(ApiError::OutsideProject(_))
    ));
    for href in [
        "javascript:alert(1)",
        "file:///C:/Windows/notepad.exe",
        "ftp://e.org/a",
        "vscode://x",
        "https://",
        "data:text/html,x",
    ] {
        let found = leads(href);
        assert!(
            matches!(found, Err(ApiError::Invalid(_))),
            "{href}: {found:?}"
        );
    }
}

#[test]
fn an_image_outside_the_project_is_not_read() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("docs/notes.md", "")]);
    let outside = common::folder();
    let secret = outside.write("secret.png", b"\x89PNG\r\n\x1a\nsecret");
    folder_link(&outside.path, &folder.path.join("docs/out"));
    let read = |src: &str| core.markdown_image("docs/notes.md", src);
    for src in [
        secret.as_str(),
        "out/secret.png",
        "//server/share/secret.png",
        &format!(
            "../../{}/secret.png",
            outside.path.file_name().unwrap_or_default()
        ),
    ] {
        let found = read(src);
        assert!(
            matches!(
                found,
                Err(ApiError::Invalid(_) | ApiError::OutsideProject(_))
            ),
            "{src}: {found:?}"
        );
    }
    // A file outside the project opens as text, but shows nothing from beside it.
    let other = outside.write("other.md", "");
    assert!(matches!(
        core.markdown_image(other.as_str(), "secret.png"),
        Err(ApiError::OutsideProject(_))
    ));
}

#[test]
fn an_image_is_told_by_its_content_and_its_size_is_limited() {
    let (core, folder) = open(&[("a.ttl", A_TTL), ("notes.md", "")]);
    let kinds: [(&str, &[u8], Option<&str>); 9] = [
        ("a.png", b"\x89PNG\r\n\x1a\n", Some("png")),
        ("wrong-name.txt", b"\xff\xd8\xff\xe0", Some("jpeg")),
        ("a.gif", b"GIF89a", Some("gif")),
        ("a.webp", b"RIFF\0\0\0\0WEBP", Some("webp")),
        ("a.SVG", b"<svg xmlns='x'/>", Some("svg+xml")),
        ("svg.txt", b"<svg xmlns='x'/>", None),
        ("page.png", b"<html><script>", None),
        ("empty.png", b"", None),
        ("bytes.svg", b"<svg\xff", None),
    ];
    for (name, bytes, kind) in kinds {
        folder.write(name, bytes);
        let found = core.markdown_image("notes.md", name);
        match kind {
            Some(kind) => assert!(
                matches!(&found, Ok(url) if url.starts_with(&format!("data:image/{kind};base64,"))),
                "{name}: {found:?}"
            ),
            None => assert!(
                matches!(found, Err(ApiError::Invalid(_))),
                "{name}: {found:?}"
            ),
        }
    }
    let mut large = b"GIF89a".to_vec();
    large.resize(usize::try_from(IMAGE_LIMIT).unwrap_or_default(), 0);
    folder.write("large.gif", &large);
    assert!(core.markdown_image("notes.md", "large.gif").is_ok());
    large.push(0);
    folder.write("large.gif", &large);
    assert!(matches!(
        core.markdown_image("notes.md", "large.gif"),
        Err(ApiError::Invalid(_))
    ));
}
