//! Interleavings of running work with the core, made certain by pause points.

use std::fs;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use camino::Utf8PathBuf;

use super::*;
use crate::dto::TaskEventDto;
use crate::view::EntityKindDto;

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

const A_TTL: &str = "@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/a> a owl:Ontology .

:A a owl:Class .
";

fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, Utf8PathBuf) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path =
        Utf8PathBuf::from_path_buf(dir.path().to_path_buf()).unwrap_or_else(|_| panic!("UTF-8"));
    for (name, text) in files {
        fs::write(path.join(name), text).unwrap_or_else(|e| panic!("{e}"));
    }
    (dir, path)
}

fn options(folder: &Utf8Path) -> OpenOptions {
    OpenOptions {
        offline: true,
        cache: Some(folder.join(".cache")),
        ..OpenOptions::default()
    }
}

/// The first task event that `wanted` picks, waiting up to [`GUARD`].
fn task_event<T>(events: &Receiver<Event>, wanted: impl Fn(&TaskEventDto) -> Option<T>) -> T {
    let until = Instant::now() + GUARD;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match events.recv_timeout(left) {
            Ok(Event::TaskProgress(event)) => {
                if let Some(found) = wanted(&event) {
                    return found;
                }
            }
            Ok(_) => {}
            Err(err) => panic!("no such task event: {err}"),
        }
    }
}

#[test]
fn fast_finished_task_leaves_no_documents() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    let hold = tasks::pause::hold("map_sources.submitted");
    let opener = {
        let core = core.clone();
        let root = root.clone();
        thread::spawn(move || core.open_project(&root, &options(&root)))
    };
    let child = task_event(&events, |event| match event {
        TaskEventDto::Queued { status }
            if status.parent.is_some() && status.title.english().starts_with("Map ") =>
        {
            Some(status.id)
        }
        _ => None,
    });
    assert!(hold.reached(GUARD));
    // The mapping ends while its submitter still stands between submitting and naming its documents.
    task_event(&events, |event| match event {
        TaskEventDto::Finished { id, .. } if *id == child => Some(()),
        _ => None,
    });
    hold.release();
    let opened = opener.join().unwrap_or_else(|_| panic!("joins"));
    assert!(opened.is_ok(), "{opened:?}");
    let until = Instant::now() + GUARD;
    while !core.inner.tasks.tasks().is_empty() && Instant::now() < until {
        thread::yield_now();
    }
    // The group's end passes the event thread after the tasks are gone.
    task_event(&events, |event| match event {
        TaskEventDto::Finished { .. } if core.inner.tasks.tasks().is_empty() => Some(()),
        _ => None,
    });
    assert!(core.inner.task_docs.is_empty());
}

/// Runs `f` on a thread and waits up to [`GUARD`] for it; `None` if it hangs.
fn within_guard<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sent, received) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let _ = sent.send(f());
    });
    received.recv_timeout(GUARD).ok()
}

#[test]
fn entity_index_after_close_during_build_does_not_hang() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    let hold = tasks::pause::hold("entity_index.reserved");
    let building = {
        let core = core.clone();
        thread::spawn(move || core.entity_index().map(|_| ()))
    };
    assert!(hold.reached(GUARD));
    core.close_project(&CloseOptions {
        discard_unsaved: true,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    hold.release();
    let _ = building.join().unwrap_or_else(|_| panic!("joins"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    let again = {
        let core = core.clone();
        within_guard(move || core.entity_index().map(|_| ()))
    };
    assert!(matches!(again, Some(Ok(()))), "{again:?}");
}

#[test]
fn input_planned_before_a_lock_comes_back_as_a_draft() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let opened = core
        .open_source(info.documents[0].id, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let hold = tasks::pause::hold("input.planned");
    let typing = {
        let core = core.clone();
        let end = opened.view.text.len();
        let input = InputDto {
            editor: opened.editor,
            seq: 1,
            base: opened.view.version,
            edits: vec![crate::source::TextEditDto {
                from: end,
                to: end,
                text: "# x\n".to_owned(),
            }],
        };
        thread::spawn(move || core.input_text(input, "main"))
    };
    assert!(hold.reached(GUARD));
    core.set_setting(
        crate::Layer::Project,
        crate::options::PROJECT_LOCKED.key(),
        Some(crate::SettingValueDto::List(vec!["a.ttl".to_owned()])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    hold.release();
    let result = typing
        .join()
        .unwrap_or_else(|_| panic!("joins"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!result.applied, "{result:?}");
    assert_eq!(
        result.message.map(|m| m.english()).as_deref(),
        Some("The document is read-only")
    );
    assert_eq!(result.drafts.map(|d| d.len()), Some(1));
}

fn named(name: &str) -> String {
    format!("[project]\nname = \"{name}\"\n")
}

#[test]
fn late_open_does_not_rename_the_next_project() {
    let (_a, alpha) = folder(&[("a.ttl", A_TTL)]);
    let (_b, beta) = folder(&[("a.ttl", A_TTL)]);
    for (root, name) in [(&alpha, "Alpha"), (&beta, "Beta")] {
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(root.join(settings::PROJECT_SETTINGS), named(name))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let hold = tasks::pause::hold("load.published");
    let opening = {
        let core = core.clone();
        let alpha = alpha.clone();
        thread::spawn(move || core.open_project(&alpha, &options(&alpha)))
    };
    assert!(hold.reached(GUARD));
    // Alpha is open; before its opening answers, it is closed and Beta opens.
    core.close_project(&CloseOptions {
        discard_unsaved: true,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let beta_info = core
        .open_project(&beta, &options(&beta))
        .unwrap_or_else(|e| panic!("{e}"));
    hold.release();
    let alpha_info = opening
        .join()
        .unwrap_or_else(|_| panic!("joins"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(alpha_info.name, "Alpha");
    let own: Vec<DocIdDto> = alpha_info.documents.iter().map(|d| d.id.into()).collect();
    assert!(
        alpha_info
            .current
            .is_none_or(|current| own.contains(&current))
    );
    assert_eq!(beta_info.name, "Beta");
    let now = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(now.name, "Beta");
}

#[test]
fn closing_drops_the_axiom_keys() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    // Finding a key keys the components of its document.
    let found = core
        .find_axioms(&["a.ttl#0000".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found, vec![None]);
    let session = Arc::downgrade(&core.session());
    assert!(session.upgrade().is_some_and(|s| !s.keys.is_empty()));
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(session.upgrade().is_none());
}

#[test]
fn a_file_opens_as_the_document_at_its_place_else_as_text() {
    let note = "\u{fc}\u{1F600}.txt";
    let (_dir, root) = folder(&[("a.ttl", A_TTL), (note, "x")]);
    let (_other, other) = folder(&[("b.txt", "y")]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    let doc = info.documents[0].id;
    let target = |path: &str| core.file_target(path).unwrap_or_else(|e| panic!("{e}"));
    let document = files::FileTarget::Document { doc: doc.into() };
    assert_eq!(target("a.ttl"), document);
    assert_eq!(target(root.join("a.ttl").as_str()), document);
    assert_eq!(target("x/../a.ttl"), document);
    assert_eq!(
        target(note),
        files::FileTarget::Text {
            path: note.to_owned()
        }
    );
    assert_eq!(
        target(root.join(note).as_str()),
        files::FileTarget::Text {
            path: note.to_owned()
        }
    );
    // Outside the project: by its absolute path.
    let outside = other.join("b.txt");
    assert_eq!(
        target(outside.as_str()),
        files::FileTarget::Text {
            path: crate::paths::shown(&root, &outside)
        }
    );
    // Another spelling of the same file is the document where the file system says so: the default volumes of
    // Windows and macOS ignore case, those of Linux do not.
    let upper = target("A.TTL");
    if cfg!(any(windows, target_os = "macos")) {
        assert_eq!(upper, document);
    } else {
        assert_eq!(
            upper,
            files::FileTarget::Text {
                path: "A.TTL".to_owned()
            }
        );
    }
}

#[test]
fn paths_below_roots_follow_the_rule_of_places() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    fs::create_dir_all(root.join("sub/deep")).unwrap_or_else(|e| panic!("{e}"));
    let (_other, other) = folder(&[]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    let below = |paths: &[&str], roots: &[&str]| {
        let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
        let roots: Vec<String> = roots.iter().map(|r| (*r).to_owned()).collect();
        core.paths_below(&paths, &roots)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let deep = root.join("sub/deep/gone.ttl");
    let outside = other.join("sub/x.ttl");
    assert_eq!(
        below(
            &[
                "sub/x.ttl",
                "sub",
                "subway/y.ttl",
                "a.ttl",
                deep.as_str(),
                outside.as_str(),
                "sub/\u{1F600}.ttl"
            ],
            &["sub"]
        ),
        vec![true, true, false, false, true, false, true]
    );
    // A file root: the file itself, nothing beside it.
    assert_eq!(
        below(&["a.ttl", "a.ttl.bak"], &["a.ttl"]),
        vec![true, false]
    );
    // Roots that are gone, a file and a folder, beside one that is there.
    assert_eq!(
        below(
            &[
                "gone/x.ttl",
                "x/../gone.ttl",
                "gone.ttl.bak",
                "sub/y.ttl",
                "a.ttl"
            ],
            &["gone", "gone.ttl", "sub"]
        ),
        vec![true, true, false, true, false]
    );
    // No roots, no paths.
    assert_eq!(below(&["a.ttl"], &[]), vec![false]);
    assert_eq!(below(&[], &["sub"]), Vec::<bool>::new());
    // Another spelling of the folder: one place where the volume ignores case (by default Windows and macOS).
    assert_eq!(
        below(&["SUB/x.ttl"], &["sub"]),
        vec![cfg!(any(windows, target_os = "macos"))]
    );
}

#[test]
fn the_open_project_is_found_by_place() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let (_other, other) = folder(&[]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    assert!(!core.shows_project(&root));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(core.shows_project(&root));
    assert!(core.shows_project(&root.join("a.ttl")));
    assert!(core.shows_project(&root.join("x/..")));
    assert!(!core.shows_project(&other));
}

/// `a.ttl` opened, its source text mapped and the whole problems built, as the Problems window has them.
fn checked() -> (tempfile::TempDir, Core, Arc<DiagnosticIndex>) {
    let (dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let (_, partial, index) = core.diagnostic_index().unwrap_or_else(|e| panic!("{e}"));
    assert!(!partial);
    (dir, core, index)
}

/// Shows an empty early result for the latest model of the open project, or for another model with `other`.
fn show_nothing_early(core: &Core, other: bool) {
    let state = core.project().unwrap_or_else(|e| panic!("{e}"));
    let mut key = core.index_key(&state, &core.inner.snapshots.latest());
    if other {
        key.model = crate::language::key::ModelKey::default();
    }
    core.show_early(&state, key, DiagnosticIndex::new(Vec::new(), &state.root));
}

/// `shown` lists the problems of the whole result `whole`, with their places in the texts. Not the same index:
/// language findings that come late put the same problems into a new one.
fn assert_shows(shown: &DiagnosticIndex, whole: &DiagnosticIndex) {
    assert!(shown.positioned());
    assert_eq!(shown.stand(None), whole.stand(None));
}

#[test]
fn the_whole_problems_take_the_place_of_the_early_ones() {
    let (dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    show_nothing_early(&core, false);
    let (_, partial, _) = core
        .diagnostic_index_soon()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(partial);
    let (_, _, whole) = core.diagnostic_index().unwrap_or_else(|e| panic!("{e}"));
    let (_, partial, shown) = core
        .diagnostic_index_soon()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!partial);
    assert_shows(&shown, &whole);
    drop(dir);
}

#[test]
fn a_second_caller_during_a_build_of_the_problems_takes_its_result() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let session = Arc::clone(&core.project().unwrap_or_else(|e| panic!("{e}")).session);
    let call = |core: &Core| {
        let core = core.clone();
        thread::spawn(move || core.diagnostic_index().map(|_| ()))
    };
    let building = tasks::pause::hold("diagnostic_index.building");
    let first = call(&core);
    assert!(building.reached(GUARD));
    // The second caller has found nothing built when the first one is still at it.
    let missed = tasks::pause::hold("diagnostic_index.missed");
    let second = call(&core);
    assert!(missed.reached(GUARD));
    missed.release();
    building.release();
    for caller in [first, second] {
        let built = caller.join().unwrap_or_else(|_| panic!("joins"));
        assert!(built.is_ok(), "{built:?}");
    }
    assert_eq!(session.index_builds.load(Ordering::SeqCst), 1);
}

#[test]
fn a_second_request_during_a_build_of_a_scoped_entity_index_takes_its_result() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let state = core.project().unwrap_or_else(|e| panic!("{e}"));
    let doc = state.documents[0].id;
    let session = Arc::clone(&state.session);
    let call = |core: &Core| {
        let core = core.clone();
        thread::spawn(move || {
            let scope = EntityScope {
                mode: ScopeMode::Current,
                current: Some(doc.into()),
                chosen: Vec::new(),
            };
            core.entity_kinds_in(&scope).map(|_| ())
        })
    };
    let building = tasks::pause::hold("scoped_index.building");
    let first = call(&core);
    assert!(building.reached(GUARD));
    // The second request has found nothing built when the first one is still at it.
    let missed = tasks::pause::hold("scoped_index.missed");
    let second = call(&core);
    assert!(missed.reached(GUARD));
    missed.release();
    building.release();
    for caller in [first, second] {
        let built = caller.join().unwrap_or_else(|_| panic!("joins"));
        assert!(built.is_ok(), "{built:?}");
    }
    assert_eq!(session.entities.scoped_builds.load(Ordering::SeqCst), 1);
}

/// The names of a class with the first `failing` builds of the entity index failing: asked for once, and again while the
/// first build runs.
fn names_asked_for_during_a_build(
    failing: usize,
) -> (tempfile::TempDir, Core, Arc<Session>, Receiver<Event>) {
    let (dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let session = Arc::clone(&core.project().unwrap_or_else(|e| panic!("{e}")).session);
    session.entities.failing.store(failing, Ordering::SeqCst);
    let events = core.subscribe();
    let building = tasks::pause::hold("entity_index.reserved");
    ask_for_a_name(&core);
    assert!(building.reached(GUARD));
    ask_for_a_name(&core);
    building.release();
    (dir, core, session, events)
}

fn ask_for_a_name(core: &Core) {
    core.entity_names(&["http://example.org/a#A".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
}

/// Whether the entity index is told to be there within `wait`.
fn index_told(events: &Receiver<Event>, wait: Duration) -> bool {
    let until = Instant::now() + wait;
    while let Ok(event) = events.recv_timeout(until.saturating_duration_since(Instant::now())) {
        if matches!(event, Event::EntityIndexReady(_)) {
            return true;
        }
    }
    false
}

#[test]
fn names_asked_for_during_a_build_that_fails_have_the_index_built_again() {
    let (_dir, _core, session, events) = names_asked_for_during_a_build(1);
    assert!(index_told(&events, GUARD));
    assert_eq!(session.entities.builds.load(Ordering::SeqCst), 2);
}

#[test]
fn an_index_that_cannot_be_built_is_not_built_without_end() {
    let (_dir, core, session, events) = names_asked_for_during_a_build(usize::MAX);
    assert!(!index_told(&events, Duration::from_millis(300)));
    assert_eq!(session.entities.builds.load(Ordering::SeqCst), 2);
    // Whoever asks from now on has it tried again.
    session.entities.failing.store(0, Ordering::SeqCst);
    ask_for_a_name(&core);
    assert!(index_told(&events, GUARD));
}

#[test]
fn an_early_result_after_the_whole_one_is_not_kept() {
    // Neither for the model checked nor for another one: the whole result stands until a whole one replaces it.
    for other in [false, true] {
        let (_dir, core, whole) = checked();
        show_nothing_early(&core, other);
        let (_, partial, shown) = core
            .diagnostic_index_soon()
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!partial);
        assert_shows(&shown, &whole);
    }
}

#[test]
fn early_problems_offer_their_fixes() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let state = core.project().unwrap_or_else(|e| panic!("{e}"));
    let snapshot = core.inner.snapshots.latest();
    let analysis = analysis::Analysis::new(
        crate::diagnostic::context::context(&state, &snapshot),
        &snapshot,
    );
    let early = state.check_with(&snapshot, &syntax::Sources::default(), &analysis);
    // The list held for the Problems window carries no fixes; they are planned when handed out.
    assert!(early.iter().all(|d| d.fixes.is_empty()));
    let ids: Vec<String> = early.iter().map(|d| d.id.clone()).collect();
    let key = core.index_key(&state, &snapshot);
    core.show_early(&state, key, DiagnosticIndex::new(early, &state.root));
    let shown = core
        .diagnostics_by_id(&ids)
        .unwrap_or_else(|e| panic!("{e}"));
    let whole = core.check().unwrap_or_else(|e| panic!("{e}")).diagnostics;
    assert!(shown.iter().any(|d| !d.fixes.is_empty()), "{shown:#?}");
    for d in &shown {
        let Some(same) = whole.iter().find(|w| w.id == d.id) else {
            continue;
        };
        assert_eq!(
            d.fixes.iter().map(|f| &f.title).collect::<Vec<_>>(),
            same.fixes.iter().map(|f| &f.title).collect::<Vec<_>>(),
            "{}",
            d.rule
        );
    }
}

#[test]
fn fixes_shown_and_applied_come_from_one_place() {
    let b = "@prefix : <http://example.org/b#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix unused: <http://example.org/unused#> .
@prefix spare: <http://example.org/spare#> .

<http://example.org/b> a owl:Ontology ;
    owl:imports <http://example.org/nowhere> .

:B a owl:Class ;
    rdfs:comment \"No language\" ;
    rdfs:subClassOf :Undeclared .
";
    let (_dir, root) = folder(&[("a.ttl", A_TTL), ("b.ttl", b)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let all = core.check().unwrap_or_else(|e| panic!("{e}")).diagnostics;
    let mut planned = 0;
    for d in &all {
        for (index, fix) in d.fixes.iter().enumerate() {
            let input = match &fix.kind {
                crate::diagnostic::QuickFixKind::Input {
                    input: crate::diagnostic::InputKind::FilePath,
                    ..
                } => root.join("a.ttl").to_string(),
                _ => "http://example.org/x".to_owned(),
            };
            let applied = core.plan_quick_fix(&d.id, &fix.key, Some(&input), None);
            match &fix.kind {
                crate::diagnostic::QuickFixKind::Navigate { .. } => {
                    assert!(applied.is_err(), "{}: {index}", d.rule);
                }
                _ => {
                    let fixed = applied.unwrap_or_else(|e| panic!("{}: {index}: {e}", d.rule));
                    assert_eq!(fixed.title, fix.title, "{}", d.rule);
                    planned += 1;
                }
            }
        }
        // A fix that was not shown is none.
        assert!(
            matches!(
                core.plan_quick_fix(&d.id, "another", None, None),
                Err(ApiError::PreviewChanged)
            ),
            "{}",
            d.rule
        );
    }
    assert!(planned > 3, "{all:#?}");
}

#[test]
fn handed_out_fixes_hold_no_spare_room() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let all = core.check().unwrap_or_else(|e| panic!("{e}")).diagnostics;
    assert!(all.iter().any(|d| !d.fixes.is_empty()));
    for d in &all {
        assert_eq!(d.fixes.capacity(), d.fixes.len(), "{}", d.rule);
    }
}

/// Two windows that show the same IRI: while one makes its entity, the other waits, and is asked again.
#[test]
fn two_new_entities_at_once_never_share_an_iri() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    fs::create_dir(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    // Of two kinds and with two labels, nothing else would tell them apart.
    let settings =
        "[new_entities]\nlabel_case = \"as_typed\"\nname_case = { individual = \"upper\" }\n";
    fs::write(root.join(".noesis/settings.toml"), settings).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let make = |kind, name: &str| {
        let request = crate::refactor::NewEntityDto {
            kind,
            name: name.to_owned(),
            iri: None,
            parent: None,
            doc: Some(info.documents[0].id.into()),
            created: None,
        };
        let shown = core
            .preview_new_entity(&request)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            shown.iri.as_deref(),
            Some("http://example.org/a#CuttingTool")
        );
        let core = core.clone();
        move || core.new_entity(&request, shown.revision, &shown.key)
    };
    let one = make(EntityKindDto::Class, "cutting tool");
    let two = make(EntityKindDto::NamedIndividual, "cuttingTool");
    let hold = tasks::pause::hold("new_entity.planned");
    let one = thread::spawn(one);
    assert!(hold.reached(GUARD));
    let two = thread::spawn(two);
    // Time for the second to get ahead of the first, if nothing keeps it.
    let until = Instant::now() + Duration::from_millis(300);
    while !two.is_finished() && Instant::now() < until {
        thread::yield_now();
    }
    hold.release();
    let one = one.join().unwrap_or_else(|_| panic!("joins"));
    let two = two.join().unwrap_or_else(|_| panic!("joins"));
    assert!(one.is_ok(), "{one:?}");
    assert!(matches!(two, Err(ApiError::PreviewChanged)), "{two:?}");
}

/// Whether all problems were told as changed before another file of the project was, or right after it: what was
/// written earlier has been seen by then. The file stays: one that is gone might have been a folder and is looked for.
fn rechecked(root: &Utf8Path, events: &Receiver<Event>) -> bool {
    fs::write(root.join("seen.md"), "seen").unwrap_or_else(|e| panic!("{e}"));
    let mut all = false;
    let mut end = Instant::now() + GUARD;
    let mut seen = false;
    while Instant::now() < end {
        match events.recv_timeout(Duration::from_millis(50)) {
            Ok(Event::DiagnosticsChanged(changed)) => all |= changed.all,
            Ok(Event::FilesChanged(_)) if !seen => {
                seen = true;
                end = Instant::now() + Duration::from_millis(700);
            }
            _ => {}
        }
    }
    assert!(seen, "the watcher told nothing");
    all
}

#[test]
fn only_a_changed_suppression_checks_again() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let suppressions = root.join(settings::SUPPRESSIONS);
    fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    let hidden = |rule: &str| format!("[[suppress]]\nrule = \"{rule}\"\nfile = \"a.ttl\"\n");
    fs::write(&suppressions, hidden("prefix.unused")).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let watched = OpenOptions {
        watch: true,
        ..options(&root)
    };
    core.open_project(&root, &watched)
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let session = Arc::clone(&core.project().unwrap_or_else(|e| panic!("{e}")).session);
    let builds = || {
        core.diagnostic_index().unwrap_or_else(|e| panic!("{e}"));
        session.index_builds.load(Ordering::SeqCst)
    };
    let events = core.subscribe();
    let before = builds();
    // What the opening and the build itself still tell.
    rechecked(&root, &events);
    assert!(!rechecked(&root, &events), "nothing was written");
    assert_eq!(builds(), before);

    // The state of the window goes into the same folder, whose change some systems report as well.
    let workspace = root.join(crate::workspace::WORKSPACE_FILE);
    for text in ["{\"version\":1}", "{\"version\":2}"] {
        crate::workspace::write_workspace(&workspace, text).unwrap_or_else(|e| panic!("{e}"));
        assert!(!rechecked(&root, &events), "checked again for {text}");
    }
    // Written again with the same entries.
    fs::write(
        &suppressions,
        format!("# hidden\n{}", hidden("prefix.unused")),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(!rechecked(&root, &events), "checked again for a comment");
    assert_eq!(builds(), before);

    fs::write(&suppressions, hidden("import.unused")).unwrap_or_else(|e| panic!("{e}"));
    assert!(rechecked(&root, &events), "a changed entry counts");
    assert_eq!(builds(), before + 1);
}

/// What is deleted might have been a folder with ontologies, so the project is resolved again; also for a program that
/// saves over a file of its own.
#[test]
fn a_deleted_file_checks_again_only_if_the_project_needed_it() {
    let catalog = r#"<?xml version="1.0"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <uri name="http://example.org/b" uri="b.ttl"/>
  <uri name="http://example.org/c" uri="c.dat"/>
</catalog>
"#;
    let importing = A_TTL.replace(
        "a owl:Ontology",
        "a owl:Ontology ; owl:imports <http://example.org/b>",
    );
    assert_ne!(importing, A_TTL);
    let (_dir, root) = folder(&[
        ("a.ttl", &importing),
        (
            "b.ttl",
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://example.org/b> a owl:Ontology .\n",
        ),
        ("catalog-v001.xml", catalog),
        ("notes.md", "notes"),
        ("old.md", "old"),
        ("c.dat", "no ontology"),
    ]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let watched = OpenOptions {
        watch: true,
        ..options(&root)
    };
    core.open_project(&root, &watched)
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let session = Arc::clone(&core.project().unwrap_or_else(|e| panic!("{e}")).session);
    let builds = || {
        core.diagnostic_index().unwrap_or_else(|e| panic!("{e}"));
        session.index_builds.load(Ordering::SeqCst)
    };
    let events = core.subscribe();
    let before = builds();
    rechecked(&root, &events);
    assert!(!rechecked(&root, &events), "nothing was written");
    assert_eq!(builds(), before);

    fs::remove_file(root.join("old.md")).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !rechecked(&root, &events),
        "checked again for a deleted note"
    );
    let saved = root.join("notes.md~");
    fs::write(&saved, "notes, saved").unwrap_or_else(|e| panic!("{e}"));
    fs::rename(&saved, root.join("notes.md")).unwrap_or_else(|e| panic!("{e}"));
    assert!(!rechecked(&root, &events), "checked again for a saved note");
    // An ontology saved as it was.
    let saved = root.join("a.ttl~");
    fs::write(&saved, &importing).unwrap_or_else(|e| panic!("{e}"));
    fs::rename(&saved, root.join("a.ttl")).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !rechecked(&root, &events),
        "checked again for the same text"
    );
    assert_eq!(builds(), before);

    // The catalog names a file that is gone: a problem, though no document changed.
    fs::remove_file(root.join("c.dat")).unwrap_or_else(|e| panic!("{e}"));
    assert!(rechecked(&root, &events), "a missing target counts");
    assert_eq!(builds(), before + 1);
    fs::remove_file(root.join("b.ttl")).unwrap_or_else(|e| panic!("{e}"));
    assert!(rechecked(&root, &events), "a deleted import counts");
    assert_eq!(builds(), before + 2);
}

/// The groups of the Problems window name every problem of a project: only those handed out have their fixes planned.
#[test]
fn problem_groups_plan_no_fixes() {
    use crate::diagnostic::fixes::PLANNED;
    let (_dir, core, _) = checked();
    let before = PLANNED.get();
    let mut ids = Vec::new();
    for order in [
        ProblemOrder::Given,
        ProblemOrder::Severity,
        ProblemOrder::Entity,
    ] {
        let listed = core
            .problem_groups(
                &ProblemFilter::default(),
                &[ProblemSource::All],
                order,
                None,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        ids = (listed.groups.into_iter().flatten())
            .flat_map(|group| group.ids)
            .collect();
        assert!(!ids.is_empty());
    }
    assert_eq!(PLANNED.get(), before);
    core.diagnostics_by_id(&ids)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(PLANNED.get(), before + ids.len());
}

/// A search of the Language window looks once for the name of an entity, however many axioms mention it: without a
/// declaration that takes a look at each of them.
#[test]
fn a_language_search_names_each_entity_once() {
    use crate::language::TargetSide;
    use crate::language_details::LanguageFilter;
    use crate::view::LABELS_READ;
    const CLASSES: usize = 30;
    let axioms: String = (0..CLASSES)
        .map(|n| {
            format!(
                ":C{n} a owl:Class ; rdfs:subClassOf [ a owl:Restriction ; \
                 owl:onProperty :p ; owl:allValuesFrom :Unknown ] .\n"
            )
        })
        .collect();
    let text = format!(
        "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n{A_TTL}:p a owl:ObjectProperty .\n{axioms}"
    );
    let (_dir, root) = folder(&[("a.ttl", &text)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    let search = |filter: &LanguageFilter| {
        let end = Instant::now() + GUARD;
        loop {
            let details = core
                .language_details(info.documents[0].id, TargetSide::Ontology, filter)
                .unwrap_or_else(|e| panic!("{e}"));
            if !details.pending {
                return details.groups.iter().map(|g| g.count).sum::<usize>();
            }
            assert!(Instant::now() < end, "still pending");
            thread::yield_now();
        }
    };
    let filter = |text: &str| LanguageFilter {
        text: Some(text.to_owned()),
        ..LanguageFilter::default()
    };
    assert!(search(&LanguageFilter::default()) >= CLASSES);
    let before = LABELS_READ.get();
    assert_eq!(search(&filter("nowhere")), 0);
    let read = LABELS_READ.get() - before;
    assert!((1..=CLASSES + 3).contains(&read), "{read} names");
    // What another filter leaves out is not looked at.
    let elsewhere = LanguageFilter {
        views: Some(vec![crate::view::ViewRef::Entity {
            iri: "http://example.org/a#Nothing".to_owned().into(),
        }]),
        ..filter("nowhere")
    };
    let before = LABELS_READ.get();
    assert_eq!(search(&elsewhere), 0);
    assert_eq!(LABELS_READ.get(), before);
}

/// A project whose file `a.ttl` was read again with the class `D`, held where the writer has the new version and the
/// new source text is not on its way yet.
struct ReadAgain {
    _dir: tempfile::TempDir,
    core: Core,
    hold: tasks::pause::Hold,
    reloading: thread::JoinHandle<Result<ReloadReport, ApiError>>,
}

/// Reads `a.ttl` again with the class `D`, up to the hold of [`ReadAgain`].
fn reload_held(dir: tempfile::TempDir, root: &Utf8Path, core: Core) -> ReadAgain {
    let hold = tasks::pause::hold("reload.applied");
    let file = root.join("a.ttl");
    fs::write(&file, format!("{A_TTL}\n:D a owl:Class .\n")).unwrap_or_else(|e| panic!("{e}"));
    let reloading = {
        let core = core.clone();
        thread::spawn(move || core.reload(&[file], &ReloadOptions::default()))
    };
    assert!(hold.reached(GUARD));
    ReadAgain {
        _dir: dir,
        core,
        hold,
        reloading,
    }
}

/// Waits until the source text of `a.ttl`, held back, is mapped with the priority of something the user waits for.
fn until_raised(core: &Core) {
    let until = Instant::now() + GUARD;
    let raised = |task: &crate::dto::TaskStatusDto| {
        task.title.english() == "Map a.ttl" && task.priority == crate::dto::PriorityDto::High
    };
    while !core.tasks().tasks.iter().any(raised) {
        assert!(Instant::now() < until, "nobody waits for it");
        thread::yield_now();
    }
}

/// Opens the project with its source text held back, runs `waiting` on a thread, which is to wait for that text, and
/// reads the file again.
fn read_again<T: Send + 'static>(
    waiting: impl FnOnce(Core, DocId) -> T + Send + 'static,
) -> (ReadAgain, thread::JoinHandle<T>) {
    let (dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let mapping = core.hold_source_mapping();
    let info = core
        .open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    let doc = info.documents[0].id;
    let waiting = {
        let core = core.clone();
        thread::spawn(move || waiting(core, doc))
    };
    until_raised(&core);
    let again = reload_held(dir, &root, core);
    // The mapping of the text read first ends here, whatever becomes of it.
    drop(mapping);
    let until = Instant::now() + GUARD;
    while !again.core.inner.tasks.tasks().is_empty() {
        assert!(Instant::now() < until, "the first mapping ends");
        thread::yield_now();
    }
    (again, waiting)
}

#[test]
fn whoever_waits_for_a_source_read_again_gets_the_new_one() {
    let (again, waiting) = read_again(|core, doc| {
        core.inner.mapping.wait(&BTreeSet::from([doc]))?;
        let (_, sources) = core.inner.snapshots.latest_with_sources();
        Ok::<_, ApiError>(sources.get(doc).map(|source| source.text().to_string()))
    });
    assert!(!waiting.is_finished(), "{:?}", waiting.join());
    let mapping = again.core.hold_source_mapping();
    again.hold.release();
    let report = again.reloading.join().unwrap_or_else(|_| panic!("joins"));
    assert!(report.is_ok(), "{report:?}");
    until_raised(&again.core);
    drop(mapping);
    let text = waiting.join().unwrap_or_else(|_| panic!("joins"));
    assert!(
        matches!(&text, Ok(Some(text)) if text.contains(":D a")),
        "{text:?}"
    );
}

/// Opens the project, waits for its source text, and reads the file again, held as in [`ReadAgain`].
fn read_again_once_mapped() -> (ReadAgain, DocId) {
    let (dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    (reload_held(dir, &root, core), info.documents[0].id)
}

#[test]
fn a_change_waits_for_a_source_read_again_before_its_mapping_is_on_its_way() {
    let (again, doc) = read_again_once_mapped();
    let change = {
        let core = again.core.clone();
        thread::spawn(move || {
            core.apply(Transaction {
                label: msg!("undo-map-source").into(),
                commands: vec![Command::SetPrefix {
                    doc,
                    prefix: "ex".to_owned(),
                    namespace: "http://example.org/ex#".to_owned(),
                }],
                expected: core.inner.snapshots.latest().revision(),
            })
        })
    };
    thread::sleep(Duration::from_millis(100));
    assert!(!change.is_finished(), "{:?}", change.join());
    again.hold.release();
    let report = again.reloading.join().unwrap_or_else(|_| panic!("joins"));
    assert!(report.is_ok(), "{report:?}");
    let applied = change.join().unwrap_or_else(|_| panic!("joins"));
    assert!(applied.is_ok(), "{applied:?}");
    let view = again.core.view_source(doc);
    let text = view.unwrap_or_else(|e| panic!("{e}")).text;
    assert!(
        text.contains("@prefix ex:") && text.contains(":D a"),
        "{text}"
    );
}

#[test]
fn a_view_of_a_source_read_again_says_that_it_comes() {
    let (again, doc) = read_again_once_mapped();
    // One that does not ask for the text does not wait for it.
    let entity = again.core.view_entity("http://example.org/a#D");
    assert!(!entity.unwrap_or_else(|e| panic!("{e}")).partial);
    let source = again.core.view_source(doc);
    let source = source.unwrap_or_else(|e| panic!("{e}"));
    assert!(source.partial && source.text.is_empty(), "{source:?}");
    // What the view asked for counts for the mapping that comes.
    let mapping = again.core.hold_source_mapping();
    again.hold.release();
    let report = again.reloading.join().unwrap_or_else(|_| panic!("joins"));
    assert!(report.is_ok(), "{report:?}");
    until_raised(&again.core);
    drop(mapping);
}

#[test]
fn closing_ends_the_wait_for_a_source_read_again() {
    let (again, waiting) = read_again(|core, doc| core.inner.mapping.wait(&BTreeSet::from([doc])));
    again
        .core
        .close_project(&CloseOptions {
            discard_unsaved: true,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let ended = within_guard(move || waiting.join().unwrap_or_else(|_| panic!("joins")));
    assert!(matches!(ended, Some(Err(ApiError::NoProject))), "{ended:?}");
    again.hold.release();
    let report = again.reloading.join().unwrap_or_else(|_| panic!("joins"));
    assert!(matches!(report, Err(ApiError::NoProject)), "{report:?}");
}

/// Asked for just before the mapping ends, a text is not answered as one that no file of the format has: an editor would
/// take the empty text.
#[test]
fn a_source_mapped_while_its_view_is_made_is_in_it() {
    let (_dir, root) = folder(&[("a.ttl", A_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let mapping = core.hold_source_mapping();
    let info = core
        .open_project(&root, &options(&root))
        .unwrap_or_else(|e| panic!("{e}"));
    let doc = info.documents[0].id;
    let hold = tasks::pause::hold("source_view.read");
    let view = {
        let core = core.clone();
        thread::spawn(move || core.view_source(doc))
    };
    assert!(hold.reached(GUARD));
    drop(mapping);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    hold.release();
    let view = view.join().unwrap_or_else(|_| panic!("joins"));
    let view = view.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((view.text.as_str(), view.editable), (A_TTL, true));
}
