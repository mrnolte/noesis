//! Task-based saving, structured refusals, external-change choices, own writes
//! and automatic saving.

mod common;

use common::Folder;
use std::fs;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use api::dto::{CommandDto, RevisionDto, TaskEventDto, TaskKindDto, TransactionDto};
use api::source::{InputDto, TextEditDto};
use api::{
    AutoSave, BothValues, Core, CoreOptions, DiskChange, DocId, Event, FileVersionDto, Layer,
    MergeLoss, MergedDocument, ModelChanged, OpenOptions, ProjectInfo, ReloadOptions,
    SaveErrorCode, SaveReport, SaveRequest, SettingValueDto, UserSettings, options,
};
use camino::{Utf8Path, Utf8PathBuf};
use model::ContentHash;

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

const A_TTL: &str = "@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/a> a owl:Ontology .

:A a owl:Class .

:B a owl:Class ;
    rdfs:subClassOf :A .
";

const B_TTL: &str = "@prefix : <http://example.org/b#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/b> a owl:Ontology .

:C a owl:Class .
";

const C_OWL: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns="http://example.org/c#"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <owl:Ontology rdf:about="http://example.org/c"/>
    <owl:Class rdf:about="http://example.org/c#X"/>
</rdf:RDF>
"#;

const O_OFN: &str = "Prefix(:=<http://example.org/o#>)\nOntology(<http://example.org/o>\nDeclaration(Class(:O))\n)\n";

/// A format the syntax layer keeps no source text of: saving writes it anew.
const O_OWX: &str = "<?xml version=\"1.0\"?>\n<Ontology xmlns=\"http://www.w3.org/2002/07/owl#\" \
                     ontologyIRI=\"http://example.org/o\">\n\
                     <Declaration><Class IRI=\"http://example.org/o#O\"/></Declaration>\n</Ontology>\n";

impl Folder {
    fn write(&self, name: &str, text: &str) -> Utf8PathBuf {
        let path = self.path.join(name);
        fs::write(&path, text).unwrap_or_else(|e| panic!("{name}: {e}"));
        path
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
}

fn project(files: &[(&str, &str)]) -> Folder {
    let folder = common::folder();
    for (name, text) in files {
        folder.write(name, text);
    }
    folder
}

fn options(folder: &Utf8Path) -> OpenOptions {
    OpenOptions {
        offline: true,
        cache: Some(folder.join(".cache")),
        timeout: Some(Duration::from_secs(10)),
        ..OpenOptions::default()
    }
}

/// A core that saves only when asked.
fn core() -> Core {
    // The default saves by itself only when the window loses the focus, which these tests do not report.
    Core::new().unwrap_or_else(|e| panic!("core: {e}"))
}

/// A core whose user settings are `settings`; the folder holds them as long as it lives.
fn core_with_settings(settings: &str) -> (Core, Folder) {
    let user = common::folder();
    let file = user.write("settings.toml", settings);
    let core = Core::with(CoreOptions {
        user_settings: UserSettings::at(file),
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    (core, user)
}

fn open(core: &Core, folder: &Folder) -> ProjectInfo {
    let info = core
        .open_project(&folder.path, &options(&folder.path))
        .unwrap_or_else(|e| panic!("{}: {e}", folder.path));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    info
}

fn doc(info: &ProjectInfo, file: &str) -> DocId {
    info.documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded"))
}

fn latest(core: &Core) -> RevisionDto {
    core.snapshots().latest().revision().into()
}

/// Sets the prefix `ex` in `doc`: a change that is not saved.
fn change(core: &Core, doc: DocId) {
    change_to(core, doc, "ex");
}

/// Sets the prefix `prefix` in `doc`: another name, another change.
fn change_to(core: &Core, doc: DocId, prefix: &str) {
    let tx = TransactionDto {
        label: api::foreign("Set prefix"),
        commands: vec![CommandDto::SetPrefix {
            doc: doc.into(),
            prefix: prefix.to_owned(),
            namespace: "http://example.org/ex#".to_owned(),
        }],
        expected: latest(core),
    };
    core.execute(tx).unwrap_or_else(|e| panic!("{e}"));
}

fn dirty(core: &Core, doc: DocId) -> bool {
    core.view_document(doc)
        .unwrap_or_else(|e| panic!("{e}"))
        .doc
        .dirty
}

fn text(core: &Core, doc: DocId) -> String {
    core.view_source(doc).unwrap_or_else(|e| panic!("{e}")).text
}

fn save(core: &Core, docs: &[DocId]) -> SaveReport {
    core.save(docs, &SaveRequest::default())
        .unwrap_or_else(|e| panic!("save: {e}"))
}

fn codes(report: &SaveReport) -> Vec<(DocId, SaveErrorCode)> {
    report
        .failed
        .iter()
        .map(|e| (e.doc.into(), e.code))
        .collect()
}

fn with_d(text: &str) -> String {
    format!("{text}\n:D a owl:Class .\n")
}

/// Waits for an event `pick` accepts.
fn wait_for<T>(events: &Receiver<Event>, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    let end = Instant::now() + GUARD;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match events.recv_timeout(left) {
            Ok(event) => {
                if let Some(found) = pick(event) {
                    return found;
                }
            }
            Err(err) => panic!("no such event: {err}"),
        }
    }
}

/// Waits until `file` of `folder` no longer reads `old`: written, though the writer may not know yet.
fn wait_written(folder: &Folder, file: &str, old: &str) {
    let end = Instant::now() + GUARD;
    while folder.read(file) == old {
        assert!(Instant::now() < end, "{file} never written");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Waits until the writer recorded that `doc` was saved.
fn wait_saved(events: &Receiver<Event>, doc: DocId) -> ModelChanged {
    wait_for(events, |event| match event {
        Event::ModelChanged(changed) if changed.saved.contains(&doc.into()) => Some(changed),
        _ => None,
    })
}

#[test]
fn save_runs_as_task_and_marks_saved() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    assert!(dirty(&core, a));
    let events = core.subscribe();
    let report = save(&core, &[a]);
    assert_eq!(report.saved, vec![a.into()]);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(!dirty(&core, a));
    assert_eq!(folder.read("a.ttl"), text(&core, a));
    assert!(folder.read("a.ttl").contains("@prefix ex:"));
    assert!(core.wait_for_task_events(), "task events forwarded");
    let all: Vec<Event> = events.try_iter().collect();
    let task = all.iter().find_map(|event| match event {
        Event::TaskProgress(TaskEventDto::Queued { status })
            if status.kind == TaskKindDto::Save =>
        {
            Some(status.title.english())
        }
        _ => None,
    });
    assert_eq!(task.as_deref(), Some("Save a.ttl"));
    let saved = all.iter().find_map(|event| match event {
        Event::ModelChanged(changed) if changed.label.english() == "Save" => {
            Some(changed.saved.clone())
        }
        _ => None,
    });
    assert_eq!(saved, Some(vec![a.into()]));

    // Nothing to save: the file is left alone.
    let again = save(&core, &[a]);
    assert!(again.saved.is_empty() && again.failed.is_empty());
}

#[test]
fn save_waits_for_source_mapping() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let hold = core.hold_source_mapping();
    let info = core
        .open_project(&folder.path, &options(&folder.path))
        .unwrap_or_else(|e| panic!("{e}"));
    let a = doc(&info, "a.ttl");
    let waits = tasks::pause::hold("save.mapping");
    let saver = {
        let core = core.clone();
        thread::spawn(move || core.save(&[a], &SaveRequest::default()))
    };
    // Saving reached the source text before it is there; without waiting it would need a new layout.
    assert!(waits.reached(GUARD));
    waits.release();
    drop(hold);
    let report = saver
        .join()
        .unwrap_or_else(|_| panic!("panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(folder.read("a.ttl"), A_TTL, "never rewritten canonically");
    change(&core, a);
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), text(&core, a));
}

#[test]
fn save_all_reports_each_failure_and_saves_the_rest() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    change(&core, a);
    change(&core, b);
    // Changed by another program; the watcher is off, so the core learns it while saving.
    folder.write("b.ttl", &with_d(B_TTL));
    let report = core
        .save_all(&SaveRequest::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.saved, vec![a.into()]);
    assert_eq!(codes(&report), vec![(b, SaveErrorCode::ExternallyChanged)]);
    assert_eq!(folder.read("b.ttl"), with_d(B_TTL), "not overwritten");
    assert!(dirty(&core, b));
    assert_eq!(core.externally_changed(), vec![b]);
}

#[test]
fn a_save_that_fails_ends_its_task_as_failed() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    change(&core, a);
    change(&core, b);
    fs::remove_file(folder.path.join("b.ttl")).unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    let report = save(&core, &[a, b]);
    assert_eq!(report.saved, vec![a.into()]);
    assert_eq!(codes(&report), vec![(b, SaveErrorCode::ExternallyDeleted)]);
    assert!(!dirty(&core, a) && dirty(&core, b));
    // The tasks end as the report says, once each.
    let mut titles = std::collections::HashMap::new();
    let mut ends = Vec::new();
    let deadline = Instant::now() + GUARD;
    while ends.len() < 2 && Instant::now() < deadline {
        match events.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::TaskProgress(TaskEventDto::Queued { status })) => {
                titles.insert(status.id, status.title.english());
            }
            Ok(Event::TaskProgress(TaskEventDto::Finished { id, end })) => {
                if let Some(title) = titles
                    .get(&id)
                    .filter(|t| t.starts_with("Save ") && t.ends_with(".ttl"))
                {
                    ends.push((
                        title.clone(),
                        matches!(end, api::dto::TaskEndDto::Failed { .. }),
                    ));
                }
            }
            _ => {}
        }
    }
    ends.sort();
    assert_eq!(
        ends,
        vec![
            ("Save a.ttl".to_owned(), false),
            ("Save b.ttl".to_owned(), true)
        ]
    );
}

#[test]
fn save_of_deleted_file_is_refused() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    fs::remove_file(folder.path.join("a.ttl")).unwrap_or_else(|e| panic!("{e}"));
    let report = save(&core, &[a]);
    assert_eq!(codes(&report), vec![(a, SaveErrorCode::ExternallyDeleted)]);
    assert!(!folder.path.join("a.ttl").exists());

    // „Keep Mine (Recreate File on Save)“.
    keep_mine(&core, a);
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), text(&core, a));
}

/// „Keep Mine“ for `doc` in the version of its file the core knows.
fn keep_mine(core: &Core, doc: DocId) {
    let seen: Vec<DiskChange> = core
        .disk_changes()
        .into_iter()
        .filter(|change| DocId::from(change.doc) == doc)
        .collect();
    assert_eq!(seen.len(), 1, "{doc} is not to be decided");
    core.keep_mine(&seen).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn keeping_mine_for_a_deleted_file_does_not_overwrite_one_made_again() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    fs::remove_file(folder.path.join("a.ttl")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        codes(&save(&core, &[a])),
        vec![(a, SaveErrorCode::ExternallyDeleted)]
    );
    keep_mine(&core, a);
    // Another program makes the file again before the save.
    let theirs = with_d(A_TTL);
    folder.write("a.ttl", &theirs);
    let report = save(&core, &[a]);
    assert_eq!(codes(&report), vec![(a, SaveErrorCode::ExternallyChanged)]);
    assert!(
        report.failed[0]
            .disk
            .as_ref()
            .is_some_and(|disk| disk.hash.is_some())
    );
    assert_eq!(folder.read("a.ttl"), theirs);
    assert!(dirty(&core, a));
}

#[test]
fn a_version_decided_about_is_not_asked_again() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let path = folder.write("a.ttl", &with_d(A_TTL));
    let events = core.subscribe();
    let reload = |path: &Utf8PathBuf| {
        core.reload(std::slice::from_ref(path), &ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"))
    };
    reload(&path);
    keep_mine(&core, a);
    // Read again in the same version: decided, nothing to ask; also a dismissed question is not asked again then.
    reload(&path);
    assert!(core.externally_changed().is_empty());
    // In another version: asked again.
    let path = folder.write("a.ttl", &with_d(&with_d(A_TTL)));
    reload(&path);
    assert_eq!(core.externally_changed(), vec![a]);
    let asked: Vec<usize> = events
        .try_iter()
        .filter_map(|event| match event {
            Event::ExternallyChanged(changed) => Some(changed.changed.len()),
            _ => None,
        })
        .collect();
    assert_eq!(asked, vec![1, 1]);
}

#[test]
fn keep_mine_overwrites_and_clears_externally_changed() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let path = folder.write("a.ttl", &with_d(A_TTL));
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(core.externally_changed(), vec![a]);
    keep_mine(&core, a);
    assert!(core.externally_changed().is_empty());

    // The file changes once more: that change was not seen, so it is not overwritten.
    folder.write("a.ttl", &with_d(&with_d(A_TTL)));
    let report = save(&core, &[a]);
    assert_eq!(codes(&report), vec![(a, SaveErrorCode::ExternallyChanged)]);

    keep_mine(&core, a);
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), text(&core, a));
    assert!(!folder.read("a.ttl").contains(":D a owl:Class"));
    assert!(!dirty(&core, a));
    assert!(core.externally_changed().is_empty());
}

#[test]
fn take_external_discards_unsaved_changes() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let path = folder.write("a.ttl", &with_d(A_TTL));
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    core.reload_documents(
        &[a],
        &ReloadOptions {
            discard_unsaved: true,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&core, a), with_d(A_TTL));
    assert!(!dirty(&core, a));
    assert!(core.externally_changed().is_empty());
}

#[test]
fn merge_external_in_core() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let path = folder.write("a.ttl", &with_d(A_TTL));
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(core.externally_changed(), vec![a]);
    let events = core.subscribe();
    let report = core
        .merge_external(&[a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let [merged] = &report.merged[..] else {
        panic!("{report:?}")
    };
    assert_eq!((merged.doc, merged.conflicts), (a.into(), 0));
    let merged_text = text(&core, a);
    assert!(merged_text.contains(":D a owl:Class"), "{merged_text}");
    assert!(merged_text.contains("@prefix ex:"), "{merged_text}");
    assert!(dirty(&core, a));
    assert!(core.externally_changed().is_empty());
    let label = wait_for(&events, |event| match event {
        Event::ModelChanged(changed) if changed.changed_docs.contains(&a.into()) => {
            Some(changed.label.english())
        }
        _ => None,
    });
    assert_eq!(label, "Merge External Changes");

    // The file read is the base now: saving overwrites it without asking.
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), merged_text);
}

#[test]
fn a_merge_keeps_the_comments_of_the_file_or_says_that_they_go() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let path = folder.write(
        "a.ttl",
        &format!("{}\n# checked by a colleague\n", with_d(A_TTL)),
    );
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let report = core
        .merge_external(&[a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(text(&core, a).contains(":D a owl:Class"));
    assert!(
        text(&core, a).contains("# checked by a colleague") || !report.failed.is_empty(),
        "the comment written on disk is gone"
    );
}

#[test]
fn a_merge_says_which_values_both_replaced() {
    let file = |label: &str, version: &str| {
        format!(
            "{A_TTL}:A rdfs:label \"{label}\"@en .\n<http://example.org/a> owl:versionInfo \"{version}\" .\n"
        )
    };
    let folder = project(&[("a.ttl", &file("old", "1"))]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    let input = |old: &str, new: &str| {
        let opened = core.open_source(a, "main", None);
        let opened = opened.unwrap_or_else(|e| panic!("{e}"));
        let from = text(&core, a).find(old).unwrap_or_else(|| panic!("{old}"));
        let input = InputDto {
            editor: opened.editor,
            seq: 1,
            base: opened.view.version,
            edits: vec![TextEditDto {
                from,
                to: from + old.len(),
                text: new.to_owned(),
            }],
        };
        core.input_text(input, "main")
            .unwrap_or_else(|e| panic!("{e}"));
    };
    input("\"old\"", "\"mine\"");
    input("\"1\"", "\"2\"");
    let path = folder.write("a.ttl", &file("theirs", "3"));
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let report = core
        .merge_external(&[a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let both = |subject: Option<&str>, property: &str, mine: &str, theirs: &str| BothValues {
        subject: subject.map(str::to_owned),
        subject_iri: subject.map(|name| format!("http://example.org/a#{name}")),
        property: property.to_owned(),
        property_iri: model::tokens::expand(property, &model::Prefixes::default())
            .unwrap_or_default(),
        mine: vec![mine.to_owned()],
        theirs: vec![theirs.to_owned()],
    };
    assert_eq!(
        report.merged,
        [MergedDocument {
            doc: a.into(),
            conflicts: 0,
            both: vec![
                both(None, "owl:versionInfo", "\"2\"", "\"3\""),
                both(Some("A"), "rdfs:label", "\"mine\"@en", "\"theirs\"@en"),
            ],
        }]
    );
}

#[test]
fn a_merge_that_would_lose_an_own_comment_asks_first() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let opened = core
        .open_source(a, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let end = text(&core, a).len();
    let input = InputDto {
        editor: opened.editor,
        seq: 1,
        base: opened.view.version,
        edits: vec![TextEditDto {
            from: end,
            to: end,
            text: "# my note\n".to_owned(),
        }],
    };
    core.input_text(input, "main")
        .unwrap_or_else(|e| panic!("{e}"));
    let theirs = format!("{}# checked by a colleague\n", with_d(A_TTL));
    let path = folder.write("a.ttl", &theirs);
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));

    let before = (text(&core, a), latest(&core));
    let merge = |agreed: &[MergeLoss]| {
        core.merge_external(&[a], agreed)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let report = merge(&[]);
    let loss = |text: &str| MergeLoss {
        doc: a.into(),
        texts: vec![text.to_owned()],
    };
    assert_eq!(report.losses, [loss("# my note")]);
    assert!(
        report.merged.is_empty() && report.failed.is_empty(),
        "{report:?}"
    );
    assert_eq!((text(&core, a), latest(&core)), before);
    assert_eq!(core.externally_changed(), vec![a]);
    // Agreeing to something else is no agreement.
    assert_eq!(merge(&[loss("# another")]).losses, report.losses);

    let agreed = merge(&report.losses);
    assert!(
        agreed.losses.is_empty() && agreed.failed.is_empty(),
        "{agreed:?}"
    );
    assert_eq!(agreed.merged.len(), 1);
    let merged = text(&core, a);
    assert!(merged.contains("# checked by a colleague") && !merged.contains("# my note"));
    assert!(merged.contains("@prefix ex:"), "{merged}");
    assert!(core.externally_changed().is_empty());
    // Undo brings the own comment back, and the file is one of another program again: to be decided about, not to be
    // written over. Redo lifts that.
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&core, a), before.0);
    assert_eq!(core.externally_changed(), vec![a]);
    let refused = save(&core, &[a]);
    assert_eq!(codes(&refused), [(a, SaveErrorCode::ExternallyChanged)]);
    assert_eq!(folder.read("a.ttl"), theirs);
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&core, a), merged);
    assert!(core.externally_changed().is_empty());
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), merged);
}

#[test]
fn an_undone_merge_leaves_the_file_to_be_decided_about_again() {
    for saved in [false, true] {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
        let info = open(&core, &folder);
        let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
        change(&core, a);
        let mine = text(&core, a);
        let path = folder.write("a.ttl", &with_d(A_TTL));
        core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let merge = || {
            let report = core.merge_external(&[a], &[]);
            let report = report.unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(report.merged.len(), 1, "{report:?}");
            text(&core, a)
        };
        let merged = merge();
        if saved {
            assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
        }
        let disk = folder.read("a.ttl");
        core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(text(&core, a), mine);
        assert!(dirty(&core, a), "saved: {saved}");
        assert_eq!(core.externally_changed(), vec![a], "saved: {saved}");

        // Nothing writes over the other program's text by itself.
        change(&core, b);
        let events = core.subscribe();
        core.focus_lost();
        wait_saved(&events, b);
        let end = Instant::now() + GUARD;
        while core.auto_save_rounds() < 1 {
            assert!(Instant::now() < end, "the round never ended");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(folder.read("a.ttl"), disk, "saved: {saved}");

        // Merged again it is as the first time.
        core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(merge(), merged, "saved: {saved}");
        assert!(core.externally_changed().is_empty());

        // The user decides for the own version and writes it. Redone, the merge is a change to that file like any.
        core.undo().unwrap_or_else(|e| panic!("{e}"));
        keep_mine(&core, a);
        assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
        assert_eq!(folder.read("a.ttl"), mine);
        core.redo().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(text(&core, a), merged);
        assert!(dirty(&core, a) && core.externally_changed().is_empty());
        core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert!(!dirty(&core, a) && core.externally_changed().is_empty());
        core.redo().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
        assert_eq!(folder.read("a.ttl"), merged);
    }
}

/// Whether „B SubClassOf A“ is in `doc`, and under which id.
fn b_sub_a(core: &Core, doc: DocId) -> Option<model::AxiomId> {
    let snapshot = core.snapshots().latest();
    let document = snapshot.document(doc).unwrap_or_else(|| panic!("no {doc}"));
    let mut ids = document
        .store()
        .iter()
        .filter(|(_, comp)| format!("{comp:?}").contains("SubClassOf"))
        .map(|(key, _)| model::AxiomId { doc, key });
    ids.next()
}

/// Both sides removed the same axiom, so the merge changes nothing in the document. The own removal undone, the axiom
/// is still one the file lost to another program: saving asks before it writes it back.
#[test]
fn a_merge_that_changes_nothing_can_be_undone_and_the_file_is_asked_about_again() {
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    let read_anew = || {
        let other = Core::new().unwrap_or_else(|e| panic!("{e}"));
        let a = doc(&open(&other, &folder), "a.ttl");
        b_sub_a(&other, a).is_some()
    };
    // Another own change, so that the document has something to save all along.
    change(&core, a);
    let id = b_sub_a(&core, a).unwrap_or_else(|| panic!("no axiom"));
    core.execute(TransactionDto {
        label: api::foreign("Delete"),
        commands: vec![CommandDto::RemoveComponent { id: id.into() }],
        expected: latest(&core),
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let mine = text(&core, a);
    let theirs: String = mine
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("@prefix ex:"))
        .collect();
    assert_ne!(mine, theirs);
    let path = folder.write("a.ttl", &theirs);
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let merge = || {
        let report = core
            .merge_external(&[a], &[])
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(report.merged.len(), 1, "{report:?}");
        assert!(core.externally_changed().is_empty());
    };
    merge();
    assert_eq!(text(&core, a), mine);

    // Redone, nothing is to be decided; undone again, it is.
    for _ in 0..2 {
        core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(core.externally_changed(), vec![a]);
        core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert!(b_sub_a(&core, a).is_some());
        let refused = save(&core, &[a]);
        assert_eq!(codes(&refused), [(a, SaveErrorCode::ExternallyChanged)]);
        assert_eq!(folder.read("a.ttl"), theirs);
        assert!(!read_anew());
        core.redo().unwrap_or_else(|e| panic!("{e}"));
        core.redo().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(text(&core, a), mine);
        assert!(core.externally_changed().is_empty());
    }

    // Merged instead of overwritten, the removal of the other program counts.
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    merge();
    assert!(b_sub_a(&core, a).is_none());
    assert!(save(&core, &[a]).failed.is_empty());
    assert!(!read_anew());
}

#[test]
fn a_merge_into_a_format_written_anew_names_the_comments_of_the_file() {
    let owx = |class: &str, comment: &str| {
        format!(
            r#"<?xml version="1.0"?>
<Ontology xmlns="http://www.w3.org/2002/07/owl#" ontologyIRI="http://example.org/o">{comment}
    <Declaration><Class IRI="http://example.org/o#A"/></Declaration>{class}
</Ontology>
"#
        )
    };
    let folder = project(&[("o.owx", &owx("", "")), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let o = doc(&info, "o.owx");
    let kept: Vec<bool> = [o, doc(&info, "b.ttl")]
        .iter()
        .filter_map(|id| info.documents.iter().find(|document| document.id == *id))
        .map(|document| document.keeps_text)
        .collect();
    assert_eq!(kept, [false, true]);
    change(&core, o);
    let class = r#"<Declaration><Class IRI="http://example.org/o#D"/></Declaration>"#;
    let path = folder.write("o.owx", &owx(class, "<!-- checked -->"));
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let merge = |agreed: &[MergeLoss]| {
        core.merge_external(&[o], agreed)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let report = merge(&[]);
    assert_eq!(report.losses.len(), 1, "{report:?}");
    assert_eq!(report.losses[0].texts, ["<!-- checked -->"]);
    let agreed = merge(&report.losses);
    assert_eq!(
        (agreed.merged.len(), agreed.losses.len()),
        (1, 0),
        "{agreed:?}"
    );
}

/// A save of `a.ttl` that wrote the file and is not recorded yet.
struct Unrecorded {
    core: Core,
    folder: Folder,
    a: DocId,
    hold: api::SaveHold,
    saver: thread::JoinHandle<SaveReport>,
}

impl Unrecorded {
    /// Changes `a.ttl` and saves it, up to the record.
    fn new() -> Unrecorded {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let core = core();
        let info = open(&core, &folder);
        let a = doc(&info, "a.ttl");
        change(&core, a);
        Unrecorded::saving(core, folder, a)
    }

    /// Saves the document `a` of `core`, changed already, up to the record.
    fn saving(core: Core, folder: Folder, a: DocId) -> Unrecorded {
        let hold = core.hold_saving();
        let settled = tasks::pause::hold("save.settled");
        let saver = {
            let core = core.clone();
            thread::spawn(move || save(&core, &[a]))
        };
        // Written is not enough: what the save wrote over may not be settled by then.
        assert!(settled.reached(GUARD), "never written");
        settled.release();
        assert_eq!(folder.read("a.ttl"), text(&core, a));
        Unrecorded {
            core,
            folder,
            a,
            hold,
            saver,
        }
    }

    /// Another program writes `text` to the file and the watcher reports it.
    fn changed_outside(&self, text: &str) {
        let path = self.folder.write("a.ttl", text);
        self.core
            .reload(std::slice::from_ref(&path), &ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
    }

    /// Lets the save go on to its end.
    fn end(self) -> (Core, Folder, DocId, SaveReport) {
        drop(self.hold);
        let report = self
            .saver
            .join()
            .unwrap_or_else(|_| panic!("save panicked"));
        (self.core, self.folder, self.a, report)
    }

    /// Lets the save be recorded: it reports the document saved, which no longer differs from its file.
    fn record(self) -> (Core, Folder, DocId) {
        let (core, folder, a, report) = self.end();
        assert_eq!(
            (&report.saved, codes(&report)),
            (&vec![a.into()], vec![]),
            "{report:?}"
        );
        assert_eq!(folder.read("a.ttl"), text(&core, a));
        assert!(!dirty(&core, a));
        (core, folder, a)
    }

    /// Lets the save go on, which finds nothing of its own left to save: the user took the file meanwhile.
    fn taken(self) -> (Core, Folder, DocId) {
        let (core, folder, a, report) = self.end();
        assert!(
            report.saved.is_empty() && report.failed.is_empty(),
            "{report:?}"
        );
        (core, folder, a)
    }

    /// Lets the save go on, which is not recorded: the user is to decide about the file first.
    fn refused(self) -> (Core, Folder, DocId) {
        let (core, folder, a, report) = self.end();
        assert_not_saved(&core, a, &report);
        (core, folder, a)
    }

    /// Lets the save be recorded while a reload waits at `held`, and the reload go on only then.
    fn record_during(self, held: tasks::pause::Hold) -> (Core, Folder, DocId) {
        let events = self.core.subscribe();
        drop(self.hold);
        wait_saved(&events, self.a);
        held.release();
        let report = self
            .saver
            .join()
            .unwrap_or_else(|_| panic!("save panicked"));
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        (self.core, self.folder, self.a)
    }
}

/// `report` says that `doc` was not saved and asks about the version of its file that is to be decided about: whoever
/// closes the window after the save keeps it open.
fn assert_not_saved(core: &Core, doc: DocId, report: &SaveReport) {
    let asked = core.disk_changes();
    assert_eq!(asked.len(), 1, "{asked:?}");
    let code = match asked[0].disk.hash {
        Some(_) => SaveErrorCode::ExternallyChanged,
        None => SaveErrorCode::ExternallyDeleted,
    };
    assert!(report.saved.is_empty(), "{report:?}");
    assert_eq!(codes(report), vec![(doc, code)], "{report:?}");
    assert_eq!(report.failed[0].disk.as_ref(), Some(&asked[0].disk));
    assert!(dirty(core, doc), "the file does not hold the document");
    assert_eq!(core.unsaved_documents(), vec![doc]);
}

/// `doc` is as `file` of `folder` is now, which leaves nothing to save or to decide.
fn assert_as_on_disk(core: &Core, doc: DocId, folder: &Folder, file: &str) {
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let disk = folder.read(file);
    assert_eq!(text(core, doc), disk);
    assert!(!dirty(core, doc));
    assert_eq!(known_file(core, doc), ContentHash::of(disk.as_bytes()));
    assert!(core.externally_changed().is_empty());
}

/// What was told about files changed on disk: the versions to decide about and those settled.
fn told(events: &Receiver<Event>) -> Vec<(Vec<DiskChange>, Vec<DiskChange>)> {
    events
        .try_iter()
        .filter_map(|event| match event {
            Event::ExternallyChanged(told) => Some((told.changed, told.resolved)),
            _ => None,
        })
        .collect()
}

/// `text` as the version of the file of `doc`.
fn version(doc: DocId, text: &str) -> DiskChange {
    DiskChange {
        doc: doc.into(),
        disk: FileVersionDto {
            hash: Some(ContentHash::of(text.as_bytes()).to_string()),
        },
    }
}

/// The hash of the file `a` was last read or written as.
fn known_file(core: &Core, doc: DocId) -> ContentHash {
    core.snapshots()
        .latest()
        .document(doc)
        .unwrap_or_else(|| panic!("{doc:?} is open"))
        .file()
        .hash
}

fn save_across_external_change(discard_unsaved: bool) -> (Core, Folder, DocId) {
    let saving = Unrecorded::new();
    let (core, folder, a) = (&saving.core, &saving.folder, saving.a);
    let mine = text(core, a);
    let theirs = with_d(A_TTL);
    folder.write("a.ttl", &theirs);
    core.reload_documents(&[a], &ReloadOptions { discard_unsaved })
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    if discard_unsaved {
        assert_eq!(text(core, a), theirs);
        assert!(!dirty(core, a));
    } else {
        assert_eq!(core.externally_changed(), vec![a]);
        assert_eq!(text(core, a), mine);
    }
    let (core, folder, a) = if discard_unsaved {
        saving.taken()
    } else {
        saving.refused()
    };
    assert_eq!(folder.read("a.ttl"), theirs);
    (core, folder, a)
}

#[test]
fn recording_a_save_keeps_a_newer_external_change() {
    let (core, folder, a) = save_across_external_change(false);
    let mine = text(&core, a);
    let theirs = folder.read("a.ttl");
    assert_eq!(core.externally_changed(), vec![a], "newer conflict lost");
    assert!(dirty(&core, a), "the file does not hold the document");
    // Nothing decided yet: the next save asks and leaves the file alone.
    let report = save(&core, &[a]);
    assert_eq!(codes(&report), vec![(a, SaveErrorCode::ExternallyChanged)]);
    assert_eq!(folder.read("a.ttl"), theirs);
    // „Keep Mine“ still writes the document.
    keep_mine(&core, a);
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), mine);
    assert!(!dirty(&core, a));
    assert!(core.externally_changed().is_empty());
}

#[test]
fn an_external_change_found_while_a_save_is_recorded_merges_with_mine() {
    let (core, folder, a) = save_across_external_change(false);
    let theirs = folder.read("a.ttl");
    let report = core
        .merge_external(&[a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.merged.len(), 1, "{report:?}");
    let merged = text(&core, a);
    assert!(merged.contains(":D a owl:Class"), "{merged}");
    assert!(merged.contains("ex:"), "{merged}");
    assert_eq!(known_file(&core, a), ContentHash::of(theirs.as_bytes()));
    assert!(core.externally_changed().is_empty());
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), merged);
}

#[test]
fn recording_a_save_preserves_the_reloaded_file_state() {
    let (core, folder, a) = save_across_external_change(true);
    let theirs = folder.read("a.ttl");
    assert_eq!(text(&core, a), theirs);
    assert!(!dirty(&core, a), "reloaded text marked dirty");
    assert_eq!(known_file(&core, a), ContentHash::of(theirs.as_bytes()));
    assert!(core.externally_changed().is_empty());
    // The file taken is what the next save starts from.
    change(&core, a);
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), text(&core, a));
    assert!(folder.read("a.ttl").contains(":D a owl:Class"));
    assert!(!dirty(&core, a));
}

#[test]
fn a_record_that_no_longer_counts_announces_no_save() {
    let saving = Unrecorded::new();
    let (core, a) = (saving.core.clone(), saving.a);
    saving.folder.write("a.ttl", &with_d(A_TTL));
    core.reload_documents(
        &[a],
        &ReloadOptions {
            discard_unsaved: true,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    saving.taken();
    let saved = events
        .try_iter()
        .any(|event| matches!(&event, Event::ModelChanged(c) if c.saved.contains(&a.into())));
    assert!(!saved, "the file read since is not the one written");
}

#[test]
fn keeping_mine_while_a_save_is_recorded_still_writes_mine() {
    let saving = Unrecorded::new();
    saving.changed_outside(&with_d(A_TTL));
    let mine = text(&saving.core, saving.a);
    keep_mine(&saving.core, saving.a);
    // Decided: the same save goes on and writes over it.
    let (core, folder, a) = saving.record();
    assert_eq!(folder.read("a.ttl"), mine);
    assert_eq!(text(&core, a), mine);
    assert!(core.externally_changed().is_empty());
}

#[test]
fn a_merge_while_a_save_is_recorded_is_saved_too() {
    let saving = Unrecorded::new();
    let theirs = with_d(A_TTL);
    saving.changed_outside(&theirs);
    let report = saving
        .core
        .merge_external(&[saving.a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.merged.len(), 1, "{report:?}");
    let merged = text(&saving.core, saving.a);
    assert!(merged.contains(":D a owl:Class") && merged.contains("ex:"));
    let (core, folder, a) = saving.record();
    assert_eq!(folder.read("a.ttl"), merged);
    assert_eq!(known_file(&core, a), ContentHash::of(merged.as_bytes()));
}

#[test]
fn a_version_overwritten_that_comes_back_is_asked_about_again() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let theirs = with_d(A_TTL);
    let path = folder.write("a.ttl", &theirs);
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    keep_mine(&core, a);
    let saving = Unrecorded::saving(core, folder, a);
    // The decision went with the write: the same version again is another change.
    saving.changed_outside(&theirs);
    assert_eq!(saving.core.externally_changed(), vec![a]);
    let (core, folder, a) = saving.refused();
    assert_eq!(core.externally_changed(), vec![a]);
    let report = save(&core, &[a]);
    assert_eq!(codes(&report), vec![(a, SaveErrorCode::ExternallyChanged)]);
    assert_eq!(folder.read("a.ttl"), theirs);
}

/// What another program does to `a.ttl`: writes a text, or deletes the file.
fn put(folder: &Folder, text: Option<&str>) {
    match text {
        Some(text) => {
            folder.write("a.ttl", text);
        }
        None => fs::remove_file(folder.path.join("a.ttl")).unwrap_or_else(|e| panic!("{e}")),
    }
}

/// The file `a.ttl` changed as `put` says and the watcher reported it.
fn put_and_reported(core: &Core, folder: &Folder, text: Option<&str>) {
    put(folder, text);
    let path = folder.path.join("a.ttl");
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
}

/// Changes `a.ttl` and saves it over what `before` makes of the file. Right after the file is written, before the save
/// did anything else, `back` is there again and reported. That is a new change: the document stays unsaved with the
/// changes of the user, who is asked.
fn assert_asked_about_what_came_back(
    before: impl FnOnce(&Core, &Folder, DocId),
    back: Option<&str>,
    typed_on: bool,
) {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    change(&core, a);
    before(&core, &folder, a);
    let mut mine = text(&core, a);
    let written = tasks::pause::hold("save.written");
    let looked = tasks::pause::hold("save.looked");
    let saver = {
        let core = core.clone();
        thread::spawn(move || save(&core, &[a]))
    };
    assert!(written.reached(GUARD), "never written");
    assert_eq!(folder.read("a.ttl"), mine);
    put_and_reported(&core, &folder, back);
    if typed_on {
        change_to(&core, a, "other");
        mine = text(&core, a);
    }
    written.release();
    assert!(looked.reached(GUARD), "never looked at the file");
    let asked = vec![DiskChange {
        doc: a.into(),
        disk: FileVersionDto {
            hash: back.map(|text| ContentHash::of(text.as_bytes()).to_string()),
        },
    }];
    assert_eq!(core.disk_changes(), asked);
    looked.release();
    let report = saver.join().unwrap_or_else(|_| panic!("save panicked"));
    assert_not_saved(&core, a, &report);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(core.disk_changes(), asked);
    assert_eq!(text(&core, a), mine, "the changes of the user went");
    assert!(dirty(&core, a), "the file does not hold the document");

    let refused = match back {
        Some(_) => SaveErrorCode::ExternallyChanged,
        None => SaveErrorCode::ExternallyDeleted,
    };
    assert_eq!(codes(&save(&core, &[a])), vec![(a, refused)]);
    assert_eq!(
        fs::read_to_string(folder.path.join("a.ttl"))
            .ok()
            .as_deref(),
        back
    );
    keep_mine(&core, a);
    assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
    assert_eq!(folder.read("a.ttl"), mine);
    assert!(!dirty(&core, a));
    assert!(core.externally_changed().is_empty());
}

#[test]
fn an_overwritten_version_back_before_its_save_is_settled_is_asked_about_again() {
    let theirs = with_d(A_TTL);
    for typed_on in [false, true] {
        let kept = |core: &Core, folder: &Folder, a: DocId| {
            put_and_reported(core, folder, Some(&theirs));
            keep_mine(core, a);
        };
        assert_asked_about_what_came_back(kept, Some(&theirs), typed_on);
    }
}

#[test]
fn a_file_created_again_and_deleted_before_its_save_is_settled_is_asked_about_again() {
    let kept = |core: &Core, folder: &Folder, a: DocId| {
        put_and_reported(core, folder, None);
        keep_mine(core, a);
    };
    assert_asked_about_what_came_back(kept, None, false);
}

/// The file is in a version a save may replace again, which nobody reported: the question is about another one still.
#[test]
fn a_version_asked_about_that_comes_back_before_a_save_is_settled_stays_asked_about() {
    let theirs = with_d(A_TTL);
    let newer = theirs.replace(":D a", ":E a");
    let as_read = |core: &Core, folder: &Folder, _: DocId| {
        put_and_reported(core, folder, Some(&theirs));
        put(folder, Some(A_TTL));
    };
    assert_asked_about_what_came_back(as_read, Some(&theirs), false);
    let as_kept = |core: &Core, folder: &Folder, a: DocId| {
        put_and_reported(core, folder, Some(&theirs));
        keep_mine(core, a);
        put_and_reported(core, folder, Some(&newer));
        put(folder, Some(&theirs));
    };
    assert_asked_about_what_came_back(as_kept, Some(&newer), false);
}

#[test]
fn a_reload_that_ends_after_a_save_was_recorded_reads_the_file_again() {
    let saving = Unrecorded::new();
    let theirs = with_d(A_TTL);
    let path = saving.folder.write("a.ttl", &theirs);
    let hold = tasks::pause::hold("reload.started");
    let reloading = {
        let core = saving.core.clone();
        thread::spawn(move || core.reload(std::slice::from_ref(&path), &ReloadOptions::default()))
    };
    // It found the document unsaved; meanwhile the save is recorded, which makes it clean.
    assert!(hold.reached(GUARD), "the reload did not start");
    let (core, _folder, a) = saving.record_during(hold);
    let report = reloading
        .join()
        .unwrap_or_else(|_| panic!("panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert!(report.externally_changed.is_empty(), "{report:?}");
    assert!(core.externally_changed().is_empty());
    assert_eq!(text(&core, a), theirs);
    assert!(!dirty(&core, a));
}

/// Puts the version the document came from back before the save is recorded, which is not saved then; `decide` leaves
/// nothing to decide.
fn put_back_before_the_record(reported: bool, decide: impl FnOnce(&Core, &Folder, DocId)) {
    let saving = Unrecorded::new();
    let mine = text(&saving.core, saving.a);
    if reported {
        saving.changed_outside(A_TTL);
    } else {
        saving.folder.write("a.ttl", A_TTL);
    }
    let (core, folder, a) = saving.refused();
    assert_eq!(core.disk_changes(), vec![version(a, A_TTL)]);
    assert_eq!(folder.read("a.ttl"), A_TTL);
    assert_eq!(text(&core, a), mine);
    // The watcher tells late: that is still to be decided.
    put_and_reported(&core, &folder, Some(A_TTL));
    assert_eq!(core.disk_changes(), vec![version(a, A_TTL)]);
    assert!(dirty(&core, a));
    decide(&core, &folder, a);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_as_on_disk(&core, a, &folder, "a.ttl");
}

#[test]
fn a_file_put_back_before_a_save_is_recorded_is_asked_about() {
    for reported in [false, true] {
        put_back_before_the_record(reported, |core, folder, a| {
            let mine = text(core, a);
            keep_mine(core, a);
            assert_eq!(save(core, &[a]).saved, vec![a.into()]);
            assert_eq!(folder.read("a.ttl"), mine);
        });
    }
    // Saved again without an answer: the file is as the document knows it.
    put_back_before_the_record(false, |core, folder, a| {
        let mine = text(core, a);
        let report = core
            .save_all(&SaveRequest::default())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(report.saved, vec![a.into()]);
        assert_eq!(folder.read("a.ttl"), mine);
    });
}

#[test]
fn a_file_put_back_before_a_save_is_recorded_can_be_taken_or_merged() {
    put_back_before_the_record(false, |core, _, a| {
        let discard = ReloadOptions {
            discard_unsaved: true,
        };
        core.reload_documents(&[a], &discard)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(text(core, a), A_TTL);
    });
    put_back_before_the_record(false, |core, folder, a| {
        let mine = text(core, a);
        let report = core
            .merge_external(&[a], &[])
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(report.merged.len(), 1, "{report:?}");
        assert!(core.externally_changed().is_empty());
        assert_eq!(text(core, a), mine);
        assert_eq!(save(core, &[a]).saved, vec![a.into()]);
        assert_eq!(folder.read("a.ttl"), mine);
    });
}

#[test]
fn a_file_put_back_during_an_automatic_save_is_asked_about() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    change(&core, a);
    let events = core.subscribe();
    let hold = core.hold_saving();
    core.focus_lost();
    wait_written(&folder, "a.ttl", A_TTL);
    folder.write("a.ttl", A_TTL);
    drop(hold);
    let asked = wait_for(&events, |event| match event {
        Event::ExternallyChanged(told) if !told.changed.is_empty() => Some(told.changed),
        Event::ModelChanged(changed) if changed.saved.contains(&a.into()) => {
            panic!("told as saved")
        }
        _ => None,
    });
    assert_eq!(asked, vec![version(a, A_TTL)]);
    assert!(dirty(&core, a));
}

#[test]
fn a_file_put_back_is_asked_about_by_a_save_that_overtakes_a_reload() {
    let saving = Unrecorded::new();
    let path = saving.folder.write("a.ttl", A_TTL);
    let hold = tasks::pause::hold("reload.started");
    let reloading = {
        let core = saving.core.clone();
        thread::spawn(move || core.reload(std::slice::from_ref(&path), &ReloadOptions::default()))
    };
    assert!(hold.reached(GUARD), "the reload did not start");
    let mine = text(&saving.core, saving.a);
    let (core, _folder, a) = saving.refused();
    hold.release();
    reloading
        .join()
        .unwrap_or_else(|_| panic!("panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(core.disk_changes(), vec![version(a, A_TTL)]);
    assert_eq!(text(&core, a), mine);
    assert!(dirty(&core, a));
}

/// A client that syncs files deletes the file just written and puts it there again, which is reported or not yet.
#[test]
fn a_written_file_deleted_and_there_again_before_the_record_is_saved() {
    for reported in [false, true] {
        let saving = Unrecorded::new();
        let mine = saving.folder.read("a.ttl");
        put_and_reported(&saving.core, &saving.folder, None);
        assert_eq!(saving.core.externally_changed(), vec![saving.a]);
        if reported {
            saving.changed_outside(&mine);
        } else {
            saving.folder.write("a.ttl", &mine);
        }
        let (core, folder, a) = saving.record();
        assert_eq!(folder.read("a.ttl"), mine);
        assert_as_on_disk(&core, a, &folder, "a.ttl");
    }
}

/// Another program holds the file for a moment right after it wrote it.
#[cfg(windows)]
#[test]
fn a_file_locked_right_after_a_save_wrote_it_is_read_once_it_is_free() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    change(&core, a);
    let theirs = with_d(A_TTL);
    put_and_reported(&core, &folder, Some(&theirs));
    keep_mine(&core, a);
    let written = tasks::pause::hold("save.written");
    let saver = {
        let core = core.clone();
        thread::spawn(move || save(&core, &[a]))
    };
    assert!(written.reached(GUARD), "never written");
    // A reload takes the version for the one still to be written over and tells nothing.
    put_and_reported(&core, &folder, Some(&theirs));
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(folder.path.join("a.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    written.release();
    thread::sleep(Duration::from_millis(100));
    drop(locked);
    let report = saver.join().unwrap_or_else(|_| panic!("save panicked"));
    assert_not_saved(&core, a, &report);
    assert_eq!(core.disk_changes(), vec![version(a, &theirs)]);
}

#[test]
fn a_written_file_is_read_if_another_version_was_taken_before_the_record() {
    let saving = Unrecorded::new();
    let mine = saving.folder.read("a.ttl");
    saving.folder.write("a.ttl", &with_d(A_TTL));
    saving
        .core
        .reload_documents(
            &[saving.a],
            &ReloadOptions {
                discard_unsaved: true,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    // What the save wrote is there again: a reload takes it for the write under way.
    saving.changed_outside(&mine);
    let (core, folder, a) = saving.taken();
    assert_eq!(folder.read("a.ttl"), mine);
    assert_as_on_disk(&core, a, &folder, "a.ttl");
}

/// A save that found `a.ttl` changed, held before it reports: it still waits for the record of `b.ttl`.
fn save_refused_and_held() -> Unrecorded {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    change(&core, a);
    change(&core, b);
    folder.write("a.ttl", &with_d(A_TTL));
    let events = core.subscribe();
    let hold = core.hold_saving();
    let saver = {
        let core = core.clone();
        thread::spawn(move || save(&core, &[b, a]))
    };
    wait_for(&events, |event| match event {
        Event::TaskProgress(TaskEventDto::Finished {
            end: api::dto::TaskEndDto::Failed { .. },
            ..
        }) => Some(()),
        _ => None,
    });
    Unrecorded {
        core,
        folder,
        a,
        hold,
        saver,
    }
}

#[test]
fn a_version_a_refused_save_found_does_not_replace_a_newer_one() {
    let saving = save_refused_and_held();
    let newer = with_d(A_TTL).replace(":D a", ":E a");
    saving.changed_outside(&newer);
    drop(saving.hold);
    let report = saving.saver.join().unwrap_or_else(|_| panic!("panicked"));
    let newer = version(saving.a, &newer);
    assert_eq!(
        codes(&report),
        vec![(saving.a, SaveErrorCode::ExternallyChanged)]
    );
    assert_eq!(report.failed[0].disk.as_ref(), Some(&newer.disk));
    assert_eq!(saving.core.disk_changes(), vec![newer]);
}

#[test]
fn a_refused_save_leaves_nothing_to_decide_about_a_file_taken_since() {
    let saving = save_refused_and_held();
    saving
        .core
        .reload_documents(
            &[saving.a],
            &ReloadOptions {
                discard_unsaved: true,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    drop(saving.hold);
    let report = saving.saver.join().unwrap_or_else(|_| panic!("panicked"));
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_as_on_disk(&saving.core, saving.a, &saving.folder, "a.ttl");
}

#[test]
fn keeping_mine_counts_only_for_the_version_still_asked_about() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let first = with_d(A_TTL);
    let second = first.replace(":D a", ":E a");
    let reload = |text: &str| {
        let path = folder.write("a.ttl", text);
        core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
    };
    reload(&first);
    let asked = core.disk_changes();
    reload(&second);
    let events = core.subscribe();
    core.keep_mine(&asked).unwrap_or_else(|e| panic!("{e}"));
    let second = version(a, &second);
    assert_eq!(core.disk_changes(), vec![second.clone()]);
    // The answer was for an older question: the newer one is asked again.
    assert_eq!(told(&events), vec![(vec![second], vec![])]);
    folder.write("a.ttl", &first);
    let report = save(&core, &[a]);
    assert_eq!(codes(&report), vec![(a, SaveErrorCode::ExternallyChanged)]);
    assert_eq!(folder.read("a.ttl"), first);
}

#[test]
fn what_settles_a_change_on_disk_names_its_version() {
    let theirs = with_d(A_TTL);
    type Settle = fn(&Core, DocId);
    let settles: [(&str, Settle); 2] = [
        ("merge", |core, a| {
            let report = core
                .merge_external(&[a], &[])
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(report.merged.len(), 1, "{report:?}");
        }),
        ("take", |core, a| {
            core.reload_documents(
                &[a],
                &ReloadOptions {
                    discard_unsaved: true,
                },
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }),
    ];
    for (name, settle) in settles {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let core = core();
        let info = open(&core, &folder);
        let a = doc(&info, "a.ttl");
        change(&core, a);
        // The user is asked about a first version; the file changes again before the answer.
        for text in [with_d(&theirs), theirs.clone()] {
            let path = folder.write("a.ttl", &text);
            core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
                .unwrap_or_else(|e| panic!("{e}"));
        }
        let events = core.subscribe();
        settle(&core, a);
        assert_eq!(
            told(&events),
            vec![(vec![], vec![version(a, &theirs)])],
            "{name}"
        );
        assert!(core.externally_changed().is_empty());
    }
}

#[test]
fn a_reload_that_cannot_read_again_keeps_what_it_did() {
    let saving = Unrecorded::new();
    let path = saving.folder.write("a.ttl", &with_d(A_TTL));
    let first = tasks::pause::hold("reload.started");
    let reloading = {
        let core = saving.core.clone();
        thread::spawn(move || core.reload(std::slice::from_ref(&path), &ReloadOptions::default()))
    };
    assert!(first.reached(GUARD), "the reload did not start");
    let events = saving.core.subscribe();
    drop(saving.hold);
    wait_saved(&events, saving.a);
    let second = tasks::pause::hold("reload.started");
    first.release();
    assert!(second.reached(GUARD), "it was not read again");
    saving
        .core
        .close_project(&api::CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    second.release();
    let report = reloading.join().unwrap_or_else(|_| panic!("panicked"));
    assert!(report.is_ok(), "{report:?}");
    saving.saver.join().unwrap_or_else(|_| panic!("panicked"));
}

#[test]
fn a_file_renamed_while_a_save_is_recorded_leaves_mine_to_be_decided_about() {
    let saving = Unrecorded::new();
    let mine = text(&saving.core, saving.a);
    let (from, to) = (
        saving.folder.path.join("a.ttl"),
        saving.folder.path.join("renamed.ttl"),
    );
    fs::rename(&from, &to).unwrap_or_else(|e| panic!("{e}"));
    saving
        .core
        .reload(&[from, to], &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let (core, folder, a) = saving.refused();
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    // The bytes are not those last read or recorded: the renamed file is another document, and the file of this one
    // is gone.
    let missing = FileVersionDto { hash: None };
    assert_eq!(
        core.disk_changes(),
        vec![DiskChange {
            doc: a.into(),
            disk: missing
        }]
    );
    assert_eq!(text(&core, a), mine);
    assert!(dirty(&core, a), "no file holds the document");
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    let renamed = doc(&info, "renamed.ttl");
    assert_ne!(renamed, a);
    assert_eq!(text(&core, renamed), folder.read("renamed.ttl"));
}

#[test]
fn a_conflict_a_save_finds_during_a_merge_stays() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    folder.write("a.ttl", &with_d(A_TTL));
    let hold = tasks::pause::hold("merge.read");
    let merging = {
        let core = core.clone();
        thread::spawn(move || core.merge_external(&[a], &[]))
    };
    assert!(hold.reached(GUARD), "the merge did not read the file");
    let newer = with_d(A_TTL).replace(":D a", ":E a");
    folder.write("a.ttl", &newer);
    let report = save(&core, &[a]);
    assert_eq!(codes(&report), vec![(a, SaveErrorCode::ExternallyChanged)]);
    hold.release();
    let report = merging
        .join()
        .unwrap_or_else(|_| panic!("panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.merged.len(), 1, "{report:?}");
    assert_eq!(core.externally_changed(), vec![a], "newer conflict lost");
    // It is still there to be decided.
    let report = core
        .merge_external(&[a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.merged.len(), 1, "{report:?}");
    assert!(text(&core, a).contains(":E a owl:Class"));
    assert!(core.externally_changed().is_empty());
}

#[test]
fn reload_between_write_and_mark_saved_is_no_external_change() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let events = core.subscribe();
    let hold = core.hold_saving();
    let saver = {
        let core = core.clone();
        thread::spawn(move || core.save(&[a], &SaveRequest::default()))
    };
    wait_written(&folder, "a.ttl", A_TTL);
    // The file is written, the writer does not know yet: the document is still dirty with the old file state.
    let path = folder.path.join("a.ttl");
    let report = core
        .reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(report.externally_changed.is_empty(), "own write");
    drop(hold);
    let saved = saver
        .join()
        .unwrap_or_else(|_| panic!("panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(saved.saved, vec![a.into()]);
    assert!(!dirty(&core, a));
    let external = events.try_iter().any(|event| {
        matches!(&event, Event::ExternallyChanged(_))
            || matches!(&event, Event::ModelChanged(c) if c.label.english() == "External Change")
    });
    assert!(!external);
    assert!(core.externally_changed().is_empty());
}

#[test]
fn a_second_save_of_a_file_waits_until_the_first_is_recorded() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let hold = core.hold_saving();
    let saver = |core: &Core| {
        let core = core.clone();
        thread::spawn(move || core.save(&[a], &SaveRequest::default()))
    };
    let first = saver(&core);
    wait_written(&folder, "a.ttl", A_TTL);
    // Typed on while the first save is not recorded yet, and saved again.
    change_to(&core, a, "other");
    let second = saver(&core);
    thread::sleep(Duration::from_millis(200));
    // Held as well, it would not be finished either: what tells is that it wrote nothing.
    assert!(!second.is_finished(), "the second save ended");
    let written = folder.read("a.ttl");
    assert!(written.contains("@prefix ex:"), "{written}");
    assert!(!written.contains("other"), "the second save went ahead");
    drop(hold);
    for saving in [first, second] {
        let report = saving
            .join()
            .unwrap_or_else(|_| panic!("panicked"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }
    assert_eq!(folder.read("a.ttl"), text(&core, a));
    assert!(!dirty(&core, a));
    assert!(core.externally_changed().is_empty());
}

#[test]
fn rewrite_needs_confirmation_once_per_document() {
    let folder = project(&[("o.owx", O_OWX)]);
    let core = core();
    let info = open(&core, &folder);
    let o = doc(&info, "o.owx");
    change(&core, o);
    let report = save(&core, &[o]);
    assert_eq!(
        codes(&report),
        vec![(o, SaveErrorCode::RewriteNeedsConfirmation)]
    );
    assert_eq!(folder.read("o.owx"), O_OWX);

    let report = core
        .save(
            &[o],
            &SaveRequest {
                allow_rewrite: true,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.saved, vec![o.into()]);
    assert!(folder.read("o.owx").contains("<Prefix name=\"ex\""));

    // Remembered for the session.
    let tx = TransactionDto {
        label: api::foreign("Remove prefix"),
        commands: vec![CommandDto::RemovePrefix {
            doc: o.into(),
            prefix: "ex".to_owned(),
        }],
        expected: latest(&core),
    };
    core.execute(tx).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(save(&core, &[o]).saved, vec![o.into()]);
}

#[test]
fn functional_with_source_saves_without_confirmation() {
    let folder = project(&[("o.ofn", O_OFN)]);
    let core = core();
    let info = open(&core, &folder);
    let o = doc(&info, "o.ofn");
    change(&core, o);
    let report = save(&core, &[o]);
    assert_eq!(report.saved, vec![o.into()]);
    let written = folder.read("o.ofn");
    assert_eq!(written, text(&core, o));
    assert_eq!(
        written,
        O_OFN.replace(
            "Prefix(:=<http://example.org/o#>)
",
            "Prefix(:=<http://example.org/o#>)
Prefix(ex:=<http://example.org/ex#>)
"
        )
    );
}

#[test]
fn rdf_xml_with_source_saves_without_confirmation() {
    let folder = project(&[("c.owl", C_OWL)]);
    let core = core();
    let info = open(&core, &folder);
    let c = doc(&info, "c.owl");
    change(&core, c);
    let report = save(&core, &[c]);
    assert_eq!(report.saved, vec![c.into()]);
    let written = folder.read("c.owl");
    assert_eq!(written, text(&core, c));
    assert!(written.contains("<owl:Class rdf:about=\"http://example.org/c#X\"/>"));
}

#[test]
fn auto_save_after_idle() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let (core, _user) =
        core_with_settings("[save]\non_focus_loss = false\nafter_idle = true\nidle_seconds = 1\n");
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    let events = core.subscribe();
    let changed = Instant::now();
    change(&core, a);
    wait_saved(&events, a);
    assert!(
        changed.elapsed() >= Duration::from_secs(1),
        "not before the quiet time"
    );
    assert!(!dirty(&core, a));
    assert_eq!(folder.read("a.ttl"), text(&core, a));
}

#[test]
fn auto_save_on_focus_loss() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        core.auto_save(),
        AutoSave {
            on_focus_loss: true,
            after_idle: None
        },
        "the default"
    );
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let events = core.subscribe();
    core.focus_lost();
    wait_saved(&events, a);
    assert!(!dirty(&core, a));
}

#[test]
fn focus_loss_and_idle_save_independently() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let (core, _user) = core_with_settings("");
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    // Turned on while the project is open; saving on focus loss stays.
    core.set_setting(
        Layer::User,
        options::SAVE_AFTER_IDLE.key(),
        Some(SettingValueDto::Bool(true)),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    core.set_setting(
        Layer::User,
        options::SAVE_IDLE_SECONDS.key(),
        Some(SettingValueDto::Int(1)),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        core.auto_save(),
        AutoSave {
            on_focus_loss: true,
            after_idle: Some(1)
        }
    );
    let events = core.subscribe();
    change(&core, a);
    core.focus_lost();
    wait_saved(&events, a);
    let changed = Instant::now();
    core.execute(TransactionDto {
        label: api::foreign("Set prefix"),
        commands: vec![CommandDto::SetPrefix {
            doc: a.into(),
            prefix: "other".to_owned(),
            namespace: "http://example.org/other#".to_owned(),
        }],
        expected: latest(&core),
    })
    .unwrap_or_else(|e| panic!("{e}"));
    wait_saved(&events, a);
    assert!(
        changed.elapsed() >= Duration::from_secs(1),
        "after the quiet time, without a loss of focus"
    );
    assert!(!dirty(&core, a));
}

#[test]
fn auto_save_skips_unconfirmed_and_externally_changed() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL), ("o.owx", O_OWX)]);
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = open(&core, &folder);
    let (a, b, o) = (
        doc(&info, "a.ttl"),
        doc(&info, "b.ttl"),
        doc(&info, "o.owx"),
    );
    change(&core, a);
    change(&core, b);
    change(&core, o);
    let path = folder.write("a.ttl", &with_d(A_TTL));
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    core.focus_lost();
    wait_saved(&events, b);
    let end = Instant::now() + GUARD;
    while core.auto_save_rounds() < 1 {
        assert!(Instant::now() < end, "the round never ended");
        thread::sleep(Duration::from_millis(5));
    }
    assert!(dirty(&core, a), "changed on disk: the user is asked first");
    assert!(
        dirty(&core, o),
        "a new layout needs the user's confirmation"
    );
    assert_eq!(folder.read("a.ttl"), with_d(A_TTL));
    assert_eq!(folder.read("o.owx"), O_OWX);
    let failed = events
        .try_iter()
        .any(|event| matches!(event, Event::AutoSaveFailed(_)));
    assert!(!failed, "neither is a failure to report");
}

#[test]
fn event_names_deleted_files() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    change(&core, a);
    change(&core, b);
    let pa = folder.path.join("a.ttl");
    fs::remove_file(&pa).unwrap_or_else(|e| panic!("{e}"));
    let pb = folder.write("b.ttl", &with_d(B_TTL));
    let events = core.subscribe();
    core.reload(&[pa, pb], &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let changed = wait_for(&events, |event| match event {
        Event::ExternallyChanged(changed) => Some(changed),
        _ => None,
    });
    assert_eq!(
        changed.changed,
        vec![
            DiskChange {
                doc: a.into(),
                disk: FileVersionDto { hash: None },
            },
            DiskChange {
                doc: b.into(),
                disk: FileVersionDto {
                    hash: Some(ContentHash::of(with_d(B_TTL).as_bytes()).to_string()),
                },
            },
        ]
    );
    assert!(changed.resolved.is_empty());
}

#[test]
fn merge_then_save_with_watcher() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = core
        .open_project(
            &folder.path,
            &OpenOptions {
                watch: true,
                ..options(&folder.path)
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let a = doc(&info, "a.ttl");
    change(&core, a);
    let events = core.subscribe();
    folder.write("a.ttl", &with_d(A_TTL));
    wait_for(&events, |event| match event {
        Event::ExternallyChanged(changed) => Some(changed),
        _ => None,
    });
    core.merge_external(&[a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let (done, wait) = std::sync::mpsc::channel();
    let saver = core.clone();
    thread::spawn(move || {
        let _ = done.send(saver.save_all(&SaveRequest::default()));
    });
    let report = wait
        .recv_timeout(GUARD)
        .unwrap_or_else(|e| panic!("saving hangs: {e}"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.saved, vec![a.into()], "{:?}", report.failed);
    assert_eq!(folder.read("a.ttl"), text(&core, a));
}

#[test]
fn merge_reports_a_base_changed_while_reading() {
    // After the file was read, and after it was compared: either way the read is older than the base by then.
    for point in ["merge.read", "merge.compared"] {
        let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
        let core = core();
        let info = open(&core, &folder);
        let a = doc(&info, "a.ttl");
        change(&core, a);
        let path = folder.write("a.ttl", &with_d(A_TTL));
        core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let hold = tasks::pause::hold(point);
        let merging = {
            let core = core.clone();
            thread::spawn(move || core.merge_external(&[a], &[]))
        };
        assert!(hold.reached(GUARD), "{point}");
        // Meanwhile the user keeps theirs and saves: the base is new.
        keep_mine(&core, a);
        assert_eq!(save(&core, &[a]).saved, vec![a.into()]);
        hold.release();
        let report = merging
            .join()
            .unwrap_or_else(|_| panic!("joins"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(report.merged.is_empty(), "{point}: {report:?}");
        assert_eq!(report.failed.len(), 1, "{point}");
        // Nothing of the old reading went in: model and file hold what was saved.
        assert!(!text(&core, a).contains(":D a owl:Class"), "{point}");
        assert!(!folder.read("a.ttl").contains(":D a owl:Class"), "{point}");
    }
}

#[test]
fn merge_stops_at_a_file_that_does_not_read_whole() {
    let ofn = "Prefix(:=<http://example.org/f#>)\nOntology(<http://example.org/f>\nDeclaration(Class(:A))\n\
               Declaration(Class(:B))\nSubClassOf(:B :A)\n)\n";
    // Another program adds :D and breaks the statement about :B.
    let cases = [
        (
            "a.ttl",
            A_TTL.to_owned(),
            with_d(A_TTL).replace("rdfs:subClassOf :A .", "rdfs:subClassOf ( ."),
        ),
        (
            "f.ofn",
            ofn.to_owned(),
            ofn.replace(
                "SubClassOf(:B :A)",
                "SubClassOf(:B :A\nDeclaration(Class(:D))",
            ),
        ),
    ];
    for (name, before, broken) in cases {
        let folder = project(&[(name, &before), ("b.ttl", B_TTL)]);
        let core = core();
        let info = open(&core, &folder);
        let a = doc(&info, name);
        change(&core, a);
        let mine = text(&core, a);
        let path = folder.write(name, &broken);
        core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let report = core
            .merge_external(&[a], &[])
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(report.merged.is_empty(), "{name}: {report:?}");
        let [failed] = &report.failed[..] else {
            panic!("{name}: {report:?}")
        };
        assert_eq!(failed.doc, a.into());
        assert!(
            failed.message.english().contains("line"),
            "{name}: {}",
            failed.message
        );
        // Mine stays, with the axiom about :B, and the file is still to be decided about.
        assert_eq!(text(&core, a), mine, "{name}");
        assert!(dirty(&core, a));
        assert_eq!(core.externally_changed(), vec![a], "{name}");
        assert_eq!(folder.read(name), broken);
    }
}

#[test]
fn merge_of_several_files_reports_each() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    change(&core, a);
    change(&core, b);
    let pa = folder.write("a.ttl", &with_d(A_TTL));
    let pb = folder.write("b.ttl", &with_d(B_TTL));
    core.reload(&[pa, pb.clone()], &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    // b.ttl goes before the merge reads it.
    fs::remove_file(&pb).unwrap_or_else(|e| panic!("{e}"));
    let report = core
        .merge_external(&[a, b], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        report.merged.iter().map(|m| m.doc).collect::<Vec<_>>(),
        vec![a.into()]
    );
    assert_eq!(
        report.failed.iter().map(|f| f.doc).collect::<Vec<_>>(),
        vec![b.into()]
    );
    assert!(text(&core, a).contains(":D a owl:Class"));
    assert_eq!(core.externally_changed(), vec![b]);
}

#[test]
fn focus_loss_during_auto_save_saves_later_changes() {
    let folder = project(&[("a.ttl", A_TTL), ("b.ttl", B_TTL)]);
    let (core, _user) = core_with_settings("");
    let info = open(&core, &folder);
    let (a, b) = (doc(&info, "a.ttl"), doc(&info, "b.ttl"));
    let events = core.subscribe();
    // The first save writes A and is held before it records the write.
    let hold = core.hold_saving();
    change(&core, a);
    core.focus_lost();
    wait_written(&folder, "a.ttl", A_TTL);
    // Back in Noesis, B changes, and the focus goes again while the first save runs.
    change(&core, b);
    core.focus_lost();
    let end = Instant::now() + GUARD;
    while core.auto_saves_asked() < 2 {
        assert!(Instant::now() < end, "never asked");
        thread::sleep(Duration::from_millis(5));
    }
    drop(hold);
    wait_saved(&events, a);
    wait_saved(&events, b);
    assert!(!dirty(&core, a) && !dirty(&core, b));
    assert_ne!(folder.read("b.ttl"), B_TTL, "B is written too");
}

#[test]
fn pending_focus_loss_does_not_save_the_next_project() {
    let first = project(&[("a.ttl", A_TTL)]);
    let next = project(&[("other.ttl", A_TTL)]);
    let (core, _user) = core_with_settings("[save]\non_focus_loss = true\nafter_idle = false\n");
    let a = doc(&open(&core, &first), "a.ttl");
    let hold = core.hold_saving();
    change(&core, a);
    core.focus_lost();
    wait_written(&first, "a.ttl", A_TTL);
    core.focus_lost();
    let end = Instant::now() + GUARD;
    while core.auto_saves_asked() < 2 {
        assert!(Instant::now() < end, "second focus loss never arrived");
        thread::sleep(Duration::from_millis(5));
    }

    core.close_project(&api::CloseOptions {
        discard_unsaved: true,
    })
    .unwrap();
    let other = doc(&open(&core, &next), "other.ttl");
    assert_ne!(other, a);
    change(&core, other);
    let edited = text(&core, other);
    assert_ne!(edited, A_TTL);
    assert_eq!(next.read("other.ttl"), A_TTL);
    drop(hold);

    // No focus loss in the new project: the round the old request left ends without writing it.
    let end = Instant::now() + GUARD;
    while core.auto_save_rounds() < 2 {
        assert!(Instant::now() < end, "the second round never ended");
        thread::sleep(Duration::from_millis(5));
    }
    let disk = next.read("other.ttl");
    assert_ne!(disk, edited, "old focus loss wrote the new project");
    assert_eq!(disk, A_TTL);
    assert!(dirty(&core, other));

    // Its own focus loss saves it.
    let events = core.subscribe();
    core.focus_lost();
    wait_saved(&events, other);
    assert_eq!(next.read("other.ttl"), edited);
    assert!(!dirty(&core, other));
}

#[test]
fn merge_says_why_a_file_did_not_read() {
    let owx = "<?xml version=\"1.0\"?>\n<Ontology xmlns=\"http://www.w3.org/2002/07/owl#\" \
               ontologyIRI=\"http://example.org/c\">\n    <Declaration><Class IRI=\"http://example.org/c#X\"/></Declaration>\n\
               </Ontology>\n";
    let folder = project(&[("c.owx", owx), ("b.ttl", B_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let c = doc(&info, "c.owx");
    change(&core, c);
    let broken = owx.replace("</Declaration>", "");
    let path = folder.write("c.owx", &broken);
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let merge = || {
        let report = core
            .merge_external(&[c], &[])
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(report.merged.is_empty(), "{report:?}");
        match &report.failed[..] {
            [failed] => failed.message.english(),
            other => panic!("{other:?}"),
        }
    };
    let gone = "it does not exist";
    let message = merge();
    assert!(!message.contains(gone), "{message}");
    assert!(message.contains("cannot be read"), "{message}");
    assert_eq!(core.externally_changed(), vec![c]);
    assert!(dirty(&core, c));
    // A file that is gone is one.
    fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    let message = merge();
    assert!(message.contains(gone), "{message}");
}
