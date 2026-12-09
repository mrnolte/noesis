//! Watching the project folder: changes come in bundles after 200 ms without further events, at the latest after 2 s.

mod common;

use std::collections::BTreeSet;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use camino::Utf8PathBuf;
use common::{Folder, ontology};
use resolver::watch::{DEBOUNCE, Debouncer, MAX_DELAY, Watcher};

fn paths(names: &[&str]) -> BTreeSet<Utf8PathBuf> {
    names.iter().map(Utf8PathBuf::from).collect()
}

#[test]
fn debounce_bundles_events_within_200_ms() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut debouncer = Debouncer::new(DEBOUNCE, MAX_DELAY);
    assert_eq!(debouncer.deadline(), None, "nothing to wait for");
    debouncer.add(Utf8PathBuf::from("a.ttl"), at(0));
    debouncer.add(Utf8PathBuf::from("b.ttl"), at(150));
    assert_eq!(debouncer.take(at(300)), None, "150 ms after the last event");
    assert_eq!(debouncer.deadline(), Some(at(350)));
    debouncer.add(Utf8PathBuf::from("a.ttl"), at(320));
    assert_eq!(debouncer.take(at(520)), Some(paths(&["a.ttl", "b.ttl"])));
    assert_eq!(debouncer.take(at(2000)), None, "taken");
    assert_eq!(debouncer.deadline(), None);
}

#[test]
fn debounce_caps_continuous_events() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut debouncer = Debouncer::new(DEBOUNCE, MAX_DELAY);
    // An event every 100 ms: never 200 ms of quiet.
    for i in 0..20 {
        debouncer.add(Utf8PathBuf::from(format!("{i}.ttl")), at(i * 100));
    }
    assert_eq!(
        debouncer.deadline(),
        Some(at(2000)),
        "2 s after the first event"
    );
    let bundle = debouncer.take(at(2000));
    assert_eq!(bundle.map(|b| b.len()), Some(20));
}

/// Waits up to 20 s for a bundle that contains `path`.
fn wait_for(bundles: &mpsc::Receiver<BTreeSet<Utf8PathBuf>>, path: &Utf8PathBuf) -> bool {
    wait_for_any(bundles, std::slice::from_ref(path))
}

/// Waits up to 20 s for a bundle that contains one of `paths`.
fn wait_for_any(bundles: &mpsc::Receiver<BTreeSet<Utf8PathBuf>>, paths: &[Utf8PathBuf]) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match bundles.recv_timeout(left) {
            Ok(bundle) if paths.iter().any(|p| bundle.contains(p)) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

fn watcher(
    folder: &Folder,
    outside: &[Utf8PathBuf],
) -> (Watcher, mpsc::Receiver<BTreeSet<Utf8PathBuf>>) {
    let (sender, receiver) = mpsc::channel();
    let watcher = Watcher::new(&folder.path, outside.iter().cloned(), move |bundle| {
        let _ = sender.send(bundle.paths);
    })
    .unwrap_or_else(|e| panic!("watcher: {e}"));
    (watcher, receiver)
}

#[test]
fn watcher_reports_change_in_project_folder() {
    let folder = Folder::new();
    folder.write("a.ttl", &ontology("http://e/a", &[]));
    let (_watcher, bundles) = watcher(&folder, &[]);
    let b = folder.write("sub/b.ttl", &ontology("http://e/b", &[]));
    // Under inotify a new folder is watched only once it exists: a file written right after may come as the
    // folder alone, which reloading reads as a whole.
    assert!(
        wait_for_any(&bundles, &[b.clone(), folder.path.join("sub")]),
        "a new file in a new folder"
    );
    let a = folder.write("a.ttl", &ontology("http://e/a2", &[]));
    assert!(wait_for(&bundles, &a), "a changed file");
}

/// The project folder behind a symlink: macOS reports changes under the resolved path (`/var/folders` is
/// `/private/var/folders`), the project knows the path it was opened with.
#[cfg(unix)]
#[test]
fn watcher_reports_paths_as_given_behind_a_symlink() {
    let folder = Folder::new();
    folder.write("a.ttl", &ontology("http://e/a", &[]));
    let links = Folder::new();
    let link = links.path.join("project");
    std::os::unix::fs::symlink(&folder.path, &link).unwrap_or_else(|e| panic!("symlink: {e}"));
    let (sender, bundles) = mpsc::channel();
    let _watcher = Watcher::new(&link, [], move |bundle| {
        let _ = sender.send(bundle.paths);
    })
    .unwrap_or_else(|e| panic!("watcher: {e}"));
    folder.write("a.ttl", &ontology("http://e/a2", &[]));
    assert!(
        wait_for(&bundles, &link.join("a.ttl")),
        "the change under the path as given"
    );
}

#[test]
fn watcher_ignores_other_files_and_skipped_folders() {
    let folder = Folder::new();
    let (_watcher, bundles) = watcher(&folder, &[]);
    folder.write("notes.txt", "text");
    folder.write("target/out.ttl", &ontology("http://e/x", &[]));
    let a = folder.write("a.ttl", &ontology("http://e/a", &[]));
    let end = Instant::now() + Duration::from_secs(20);
    let mut seen = BTreeSet::new();
    while !seen.contains(&a) && Instant::now() < end {
        if let Ok(bundle) = bundles.recv_timeout(Duration::from_secs(1)) {
            seen.extend(bundle);
        }
    }
    assert!(seen.contains(&a));
    assert!(
        seen.iter()
            .all(|p| !p.as_str().ends_with("notes.txt") && !p.as_str().contains("target")),
        "{seen:?}"
    );
}

#[test]
fn watcher_reports_change_of_external_file() {
    let folder = Folder::new();
    let outside = Folder::new();
    let ext = outside.write("ext.ttl", &ontology("http://e/ext", &[]));
    outside.write("other.ttl", &ontology("http://e/other", &[]));
    let (mut watcher, bundles) = watcher(&folder, std::slice::from_ref(&ext));
    outside.write("other.ttl", &ontology("http://e/other2", &[]));
    outside.write("ext.ttl", &ontology("http://e/ext2", &[]));
    assert!(wait_for(&bundles, &ext));
    // Not watched any more.
    watcher.watch_files(std::iter::empty());
    outside.write("ext.ttl", &ontology("http://e/ext3", &[]));
    let late = folder.write("late.ttl", &ontology("http://e/late", &[]));
    let mut seen = BTreeSet::new();
    let end = Instant::now() + Duration::from_secs(20);
    while !seen.contains(&late) && Instant::now() < end {
        if let Ok(bundle) = bundles.recv_timeout(Duration::from_secs(1)) {
            seen.extend(bundle);
        }
    }
    assert!(seen.contains(&late));
    assert!(!seen.contains(&ext), "{seen:?}");
    assert!(!seen.iter().any(|p| p.as_str().ends_with("other.ttl")));
}

/// The file tree of the Project tool window shows every file: the bundles name the other files below the
/// root too, apart from the paths to reload, and still not the ones in skipped folders.
#[test]
fn watcher_lists_other_files_apart() {
    let folder = Folder::new();
    // The folders exist before watching starts: under inotify a file in a new folder may come as the folder only.
    for name in ["docs", "target"] {
        std::fs::create_dir_all(folder.path.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    let (sender, bundles) = mpsc::channel();
    let _watcher = Watcher::new(&folder.path, [], move |bundle| {
        let _ = sender.send(bundle);
    })
    .unwrap_or_else(|e| panic!("watcher: {e}"));
    folder.write("target/out.txt", "skipped");
    let notes = folder.write("docs/notes.md", "text");
    let a = folder.write("a.ttl", &ontology("http://e/a", &[]));
    let end = Instant::now() + Duration::from_secs(20);
    let mut changes = resolver::watch::Changes::default();
    while !(changes.listed.contains(&notes) && changes.paths.contains(&a)) && Instant::now() < end {
        if let Ok(bundle) = bundles.recv_timeout(Duration::from_secs(1)) {
            changes.paths.extend(bundle.paths);
            changes.listed.extend(bundle.listed);
        }
    }
    assert!(changes.listed.contains(&notes), "{changes:?}");
    assert!(changes.listed.contains(&a), "{changes:?}");
    assert!(!changes.paths.contains(&notes), "{changes:?}");
    assert!(
        changes
            .listed
            .iter()
            .all(|p| !p.as_str().contains("target")),
        "{changes:?}"
    );
}

#[test]
fn watcher_reports_noted_file_in_skipped_folder() {
    let folder = Folder::new();
    let settings = folder.path.join(".noesis/settings.toml");
    let (sender, bundles) = mpsc::channel();
    let mut watcher = Watcher::new(&folder.path, [], move |bundle| {
        let _ = sender.send(bundle.noted);
    })
    .unwrap_or_else(|e| panic!("watcher: {e}"));
    watcher.note([settings.clone()]);
    // `.noesis/` is skipped, but the settings in it are noted: the new folder or the file itself.
    folder.write(".noesis/settings.toml", "[project]\nname = \"A\"\n");
    assert!(wait_for(&bundles, &settings), "a new settings file");
    folder.write(".noesis/settings.toml", "[project]\nname = \"B\"\n");
    assert!(wait_for(&bundles, &settings), "a changed settings file");
}

#[test]
fn watcher_ignores_workspace_file() {
    let folder = Folder::new();
    folder.write(".noesis/settings.toml", "[project]\nname = \"A\"\n");
    let settings = folder.path.join(".noesis/settings.toml");
    let marker = folder.path.join("a.ttl");
    let (sender, bundles) = mpsc::channel();
    let mut watcher = Watcher::new(&folder.path, [], move |bundle| {
        let _ = sender.send(bundle);
    })
    .unwrap_or_else(|e| panic!("watcher: {e}"));
    watcher.note([settings.clone()]);
    // The UI state and its .gitignore change often: no reload, no settings.
    folder.write(".noesis/workspace.json", "{\"version\":1}");
    folder.write(".noesis/.gitignore", "workspace.json\n");
    folder.write("a.ttl", &ontology("http://example.org/a", &[]));
    let end = Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        let Ok(changes) = bundles.recv_timeout(left) else {
            break;
        };
        let done = changes.paths.contains(&marker);
        seen.push(changes);
        if done {
            break;
        }
    }
    assert!(seen.iter().any(|c| c.paths.contains(&marker)), "{seen:?}");
    for changes in &seen {
        let all = changes
            .paths
            .iter()
            .chain(&changes.listed)
            .chain(&changes.noted);
        assert!(
            all.clone()
                .all(|p| !p.as_str().contains("workspace.json")
                    && !p.as_str().ends_with(".gitignore")),
            "{changes:?}"
        );
        // Only the marker asks for a reload. On Windows a write in `.noesis/` also names the folder, so the noted
        // settings may come along; the core reads them again and tells nothing if nothing changed.
        assert!(changes.paths.iter().all(|p| *p == marker), "{changes:?}");
    }
}

/// A folder made while watching (New Folder in the Project tool window) is
/// watched too: a file put into it later comes.
#[test]
fn files_in_a_new_folder_are_reported() {
    let folder = Folder::new();
    let (sender, bundles) = mpsc::channel();
    let _watcher = Watcher::new(&folder.path, [], move |bundle| {
        let _ = sender.send(bundle.listed);
    })
    .unwrap_or_else(|e| panic!("watcher: {e}"));
    let made = folder.path.join("modules");
    std::fs::create_dir(&made).unwrap_or_else(|e| panic!("mkdir: {e}"));
    assert!(wait_for(&bundles, &made), "the new folder");
    let notes = folder.write("modules/notes.md", "text");
    assert!(wait_for(&bundles, &notes), "a file in the new folder");
    let deeper = folder.path.join("modules/deeper");
    std::fs::create_dir(&deeper).unwrap_or_else(|e| panic!("mkdir: {e}"));
    assert!(wait_for(&bundles, &deeper), "a folder in the new folder");
    let inner = folder.write("modules/deeper/inner.md", "text");
    assert!(wait_for(&bundles, &inner), "a file two levels down");
}

/// Changing the watched folders while events come in does not block: watching a folder waits for the thread that
/// delivers the events.
#[test]
fn watching_other_folders_while_events_arrive_does_not_block() {
    let folder = Folder::new();
    let one = Folder::new();
    let two = Folder::new();
    let a = one.write("a.ttl", &ontology("http://e/a", &[]));
    let b = two.write("b.ttl", &ontology("http://e/b", &[]));
    let (mut watcher, _bundles) = watcher(&folder, &[]);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writing = {
        let stop = std::sync::Arc::clone(&stop);
        let root = folder.path.clone();
        std::thread::spawn(move || {
            let mut i = 0u32;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = std::fs::write(root.join(format!("{}.ttl", i % 8)), i.to_string());
                i += 1;
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    };
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        for i in 0..100 {
            let file = if i % 2 == 0 { &a } else { &b };
            watcher.watch_files([file.clone()]);
        }
        let _ = done.send(());
    });
    let result = finished.recv_timeout(Duration::from_secs(20));
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = writing.join();
    assert!(result.is_ok(), "watching other folders blocked");
}
