//! What the log says about the work of the core: a sentence for each step, a fault once, and never what the files
//! hold.
//!
//! The core works on threads of its own, so each test installs its subscriber for the whole process: nextest runs
//! every test in one of its own.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use api::dto::{CommandDto, ErrorDto, TransactionDto};
use api::edit::{FieldEditDto, FieldTarget, FieldValueDto, HeaderField, OntologyGroup, TextItemDto};
use api::fileops::{NewFileDto, NewFileFormat, NewFileKind};
use api::logging::{self, Level};
use api::refactor::{NewEntityDto, ReparentDto};
use api::source::{InputDto, TextEditDto};
use api::view::{EntityKindDto, EntityScope};
use api::{
    ApiError, CloseOptions, Core, CoreOptions, DocId, InputKind, Layer, OpenOptions, ProblemFilter,
    ProjectInfo, QuickFixKind, ReloadOptions, SaveRequest, SettingValueDto, SuppressScope,
    UserSettings,
};
use camino::Utf8PathBuf;
use common::Folder;
use testkit::LogText;

const A_TTL: &str = "@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/a> a owl:Ontology .

:A a owl:Class .
";

/// The log of this process from `level` on.
fn log_at(level: Level) -> LogText {
    let log = LogText::default();
    logging::install(logging::subscriber(logging::own_at(level), log.clone()))
        .unwrap_or_else(|e| panic!("{e}"));
    log
}

fn write(folder: &Folder, name: &str, text: &str) -> Utf8PathBuf {
    let path = folder.path.join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    fs::write(&path, text).unwrap_or_else(|e| panic!("{name}: {e}"));
    path
}

fn project(files: &[(&str, &str)]) -> Folder {
    let folder = common::folder();
    for (name, text) in files {
        write(&folder, name, text);
    }
    folder
}

fn core() -> Core {
    Core::new().unwrap_or_else(|e| panic!("core: {e}"))
}

fn options(folder: &Folder) -> OpenOptions {
    OpenOptions {
        offline: true,
        cache: Some(folder.path.join(".cache")),
        timeout: Some(Duration::from_secs(10)),
        ..OpenOptions::default()
    }
}

fn open(core: &Core, folder: &Folder) -> ProjectInfo {
    let info = core
        .open_project(&folder.path, &options(folder))
        .unwrap_or_else(|e| panic!("{e}"));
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

fn latest(core: &Core) -> api::dto::RevisionDto {
    core.snapshots().latest().revision().into()
}

fn set_prefix(core: &Core, doc: DocId, prefix: &str) -> Result<(), ApiError> {
    core.execute(TransactionDto {
        label: api::foreign("Set prefix"),
        commands: vec![CommandDto::SetPrefix {
            doc: doc.into(),
            prefix: prefix.to_owned(),
            namespace: "http://example.org/ex#".to_owned(),
        }],
        expected: latest(core),
    })
    .map(|_| ())
}

/// Hands `result` to the app: an error leaves the core as the app takes it.
fn answered<T>(result: Result<T, ApiError>) -> Option<T> {
    result.map_err(ErrorDto::from).ok()
}

/// The lines of `log` at `warn` or `error`.
fn faults(log: &LogText) -> Vec<String> {
    let mut lines = log.lines_with(" WARN ");
    lines.extend(log.lines_with("ERROR "));
    lines
}

#[test]
fn each_step_is_one_sentence() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let info = open(&core, &folder);
    let a = doc(&info, "a.ttl");
    assert_eq!(log.lines_with("project opened").len(), 1, "{}", log.text());
    assert_eq!(log.lines_with("file loaded").len(), 1, "{}", log.text());

    log.clear();
    set_prefix(&core, a, "ex").unwrap_or_else(|e| panic!("{e}"));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    let report = core
        .save(&[a], &SaveRequest::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.saved.len(), 1);
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let text = log.text();
    let said: Vec<&str> = text
        .lines()
        .filter_map(|line| line.split(" api::core::").nth(1))
        .filter_map(|line| line.split_once(": "))
        .map(|(_, sentence)| {
            sentence
                .split_once(' ')
                .map_or(sentence, |(first, _)| first)
        })
        .collect();
    assert_eq!(
        said,
        ["changed", "undone", "redone", "saved", "project"],
        "{text}"
    );
    assert_eq!(text.lines().count(), said.len(), "{text}");
    for word in ["changed", "undone", "redone", "saved"] {
        let line = log.lines_with(&format!(": {word} "));
        assert!(line[0].contains("a.ttl"), "{}", line[0]);
        assert!(line[0].contains("revision="), "{}", line[0]);
    }
}

#[test]
fn typing_on_is_one_sentence() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    let opened = core
        .open_source(a, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    log.clear();
    let mut base = opened.view.version;
    let end = A_TTL.len();
    for (seq, letter) in ["#", " ", "n"].into_iter().enumerate() {
        let taken = core
            .input_text(
                InputDto {
                    editor: opened.editor,
                    seq: seq as u64 + 1,
                    base,
                    edits: vec![TextEditDto {
                        from: end + seq,
                        to: end + seq,
                        text: letter.to_owned(),
                    }],
                },
                "main",
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(taken.applied);
        base = latest(&core);
    }
    assert_eq!(log.lines_with(": changed ").len(), 1, "{}", log.text());
}

#[test]
fn an_undo_without_a_step_says_nothing() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    log.clear();
    answered(core.undo());
    answered(core.redo());
    assert_eq!(log.text(), "");
    // The writer answers in turn, so the line of the next step would follow one of the undo.
    set_prefix(&core, a, "ex").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(log.text().lines().count(), 1, "{}", log.text());
}

#[test]
fn a_refused_change_is_told_once() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    log.clear();
    let refused = core.edit_field(FieldEditDto {
        target: FieldTarget::Header {
            doc: a.into(),
            field: HeaderField::OntologyIri,
        },
        value: FieldValueDto::Text {
            text: "no iri at all".to_owned(),
        },
        expected: latest(&core),
    });
    assert!(answered(refused).is_none());
    let text = log.text();
    assert_eq!(text.lines().count(), 1, "{text}");
    assert_eq!(faults(&log).len(), 1, "{text}");
    assert!(text.contains(": refused why="), "{text}");
}

/// The window says what is different now, the log the revisions, and nothing of what the files hold.
#[test]
fn a_conflict_is_told_with_its_revisions() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    let old = latest(&core);
    set_prefix(&core, a, "secret").unwrap_or_else(|e| panic!("{e}"));
    log.clear();
    let refused = core.execute(TransactionDto {
        label: api::foreign("Hidden Label"),
        expected: old,
        commands: vec![CommandDto::RemovePrefix {
            doc: a.into(),
            prefix: "secret".to_owned(),
        }],
    });
    assert!(answered(refused).is_none());
    let text = log.text();
    assert_eq!(text.lines().count(), 1, "{text}");
    let now = core.snapshots().latest().revision();
    assert!(text.contains(&format!("now at {now}")), "{text}");
    assert!(text.contains("based on "), "{text}");
    for hidden in ["secret", "Hidden Label"] {
        assert!(!text.contains(hidden), "{text}");
    }
}

#[test]
fn a_save_that_fails_is_told_once_with_its_file() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    set_prefix(&core, a, "ex").unwrap_or_else(|e| panic!("{e}"));
    write(&folder, "a.ttl", &format!("{A_TTL}\n:B a owl:Class .\n"));
    log.clear();
    let report = core
        .save(&[a], &SaveRequest::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.failed.len(), 1);
    let faults = faults(&log);
    assert_eq!(faults.len(), 1, "{}", log.text());
    assert!(faults[0].contains("file refused"), "{}", faults[0]);
    assert!(faults[0].contains("a.ttl"), "{}", faults[0]);
    assert!(log.lines_with(": saved ").is_empty(), "{}", log.text());
}

#[test]
fn a_merge_says_what_it_did() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    set_prefix(&core, a, "ex").unwrap_or_else(|e| panic!("{e}"));
    let path = write(&folder, "a.ttl", &format!("{A_TTL}\n:B a owl:Class .\n"));
    core.reload(std::slice::from_ref(&path), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let report = core
        .merge_external(&[a], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.merged.len(), 1);
    let merged = log.lines_with(": merged ");
    assert_eq!(merged.len(), 1, "{}", log.text());
    assert!(merged[0].contains("a.ttl"), "{}", merged[0]);
    assert!(merged[0].contains("conflicts=0"), "{}", merged[0]);
    assert_eq!(faults(&log), [""; 0], "{}", log.text());
}

#[test]
fn a_cancelled_opening_is_no_fault() {
    use api::Event;
    use api::dto::TaskEventDto;

    let log = log_at(Level::DEBUG);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let events = core.subscribe();
    let hold = tasks::pause::hold("load.settings_read");
    let result = std::thread::scope(|scope| {
        let opening = scope.spawn(|| core.open_project(&folder.path, &options(&folder)));
        assert!(hold.reached(Duration::from_secs(20)));
        let group = loop {
            match events.recv_timeout(Duration::from_secs(20)) {
                Ok(Event::TaskProgress(TaskEventDto::Queued { status }))
                    if status.parent.is_none() =>
                {
                    break status.id;
                }
                Ok(_) => {}
                Err(err) => panic!("no task of the opening: {err}"),
            }
        };
        core.cancel_task(group.into())
            .unwrap_or_else(|e| panic!("{e}"));
        hold.release();
        opening
            .join()
            .unwrap_or_else(|_| panic!("opening panicked"))
    });
    assert!(matches!(result, Err(ApiError::Cancelled)), "{result:?}");
    answered(result);
    assert_eq!(log.lines_with("not done").len(), 1, "{}", log.text());
    assert!(
        log.lines_with("project opened").is_empty(),
        "{}",
        log.text()
    );
    assert_eq!(faults(&log), [""; 0], "{}", log.text());
}

#[test]
fn after_closing_nothing_is_a_fault() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    let a = doc(&open(&core, &folder), "a.ttl");
    core.close_project(&CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(log.lines_with("project closed").len(), 1, "{}", log.text());
    log.clear();
    // What a window still asks while it learns that the project is gone.
    answered(core.view_document(a));
    answered(core.view_source(a));
    answered(core.check());
    answered(core.undo());
    assert_eq!(log.text(), "");
}

#[test]
fn a_place_known_only_roughly_is_no_warning() {
    let log = log_at(Level::DEBUG);
    // `owl:unionOf` on a named class: read as one axiom of the whole block.
    let folder = project(&[(
        "a.ttl",
        "@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/a> a owl:Ontology .

:B a owl:Class .
:C a owl:Class .
:A a owl:Class ;
    owl:unionOf ( :B :C ) .
",
    )]);
    let core = core();
    open(&core, &folder);
    assert_eq!(faults(&log), [""; 0], "{}", log.text());
    assert_eq!(
        log.lines_with("only the place of their block").len(),
        1,
        "{}",
        log.text()
    );
}

#[test]
fn a_file_that_does_not_load_is_told_once_until_it_changes() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL), ("broken.owx", "<Ontology>\n")]);
    let core = core();
    open(&core, &folder);
    assert_eq!(faults(&log).len(), 1, "{}", log.text());
    assert!(faults(&log)[0].contains("broken.owx"), "{}", log.text());

    log.clear();
    let other = write(&folder, "a.ttl", &format!("{A_TTL}\n:B a owl:Class .\n"));
    core.reload(std::slice::from_ref(&other), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        log.lines_with("files read again").len(),
        1,
        "{}",
        log.text()
    );
    assert_eq!(faults(&log), [""; 0], "{}", log.text());

    let broken = write(&folder, "broken.owx", "<Ontology><\n");
    core.reload(std::slice::from_ref(&broken), &ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(faults(&log).len(), 1, "{}", log.text());
}

#[test]
fn a_panic_of_a_task_is_told_without_its_text() {
    let error = ApiError::Panicked(api::foreign("panicked"));
    let log = log_at(Level::INFO);
    let _ = ErrorDto::from(&error);
    assert_eq!(log.lines_with(" WARN ").len(), 1, "{}", log.text());
    assert!(log.lines_with("ERROR ").is_empty(), "{}", log.text());
}

#[test]
fn the_log_does_not_grow_with_the_axioms() {
    let log = log_at(Level::TRACE);
    let lines = |classes: usize| {
        let mut text = A_TTL.to_owned();
        for i in 0..classes {
            text.push_str(&format!(":C{i} a owl:Class ; owl:unionOf ( :A :D{i} ) .\n"));
        }
        let folder = project(&[("a.ttl", &text)]);
        let core = core();
        log.clear();
        open(&core, &folder);
        core.check().unwrap_or_else(|e| panic!("{e}"));
        // A long check pauses more often than a short one, but not once for each axiom.
        log.text().lines().count()
    };
    let (few, many) = (lines(5), lines(1005));
    assert!(few > 10, "{few}");
    assert!(
        many < few + 100,
        "{few} lines, with 1000 axioms more {many}"
    );
}

/// What no line of the log may hold: every text of the project below that is content has it.
const MARK: &str = "zq7";

const MARKED_TTL: &str = r#"@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

# zq7 in a comment of the file
<http://example.org/a> a owl:Ontology ;
    owl:imports <http://example.org/nowhere> ;
    rdfs:comment "zq7 about the ontology" .

:note a owl:AnnotationProperty ; rdfs:label "zq7 note" .
:size a owl:DatatypeProperty ; rdfs:label "zq7 size"@en-zq7tag .
:A a owl:Class ; rdfs:label "zq7 label"@en , "zq7 label"@en-zq7tag ; rdfs:comment "zq7 comment" .
:B a owl:Class ;
    rdfs:subClassOf :A , [ a owl:Restriction ; owl:onProperty :size ; owl:hasValue "zq7 value" ] .
[] a owl:Axiom ; owl:annotatedSource :B ; owl:annotatedProperty rdfs:subClassOf ; owl:annotatedTarget :A ;
    :note "zq7 nested" .
:i a owl:NamedIndividual , :A ; :size "zq7 number"^^xsd:integer ; :note "zq7" .
:lone rdfs:comment "zq7 of something undeclared" .
"#;

/// Files that do not parse, each with the mark where its parser stops.
const BROKEN: &[(&str, &str)] = &[
    (
        "broken.ttl",
        "@prefix : <http://e/b#> .\n:A :b \"zq7 open\n zq7:zq7 zq7 .\n",
    ),
    (
        "broken.ofn",
        "Prefix(:=<http://e/f#>)\nOntology(<http://e/f>\nzq7Axiom(\"zq7\" zq7:zq7)\n)\n",
    ),
    (
        "broken.omn",
        "Prefix: : <http://e/m#>\nOntology: <http://e/m>\nClass: zq7:A\n  zq7Of: \"zq7\"\n",
    ),
    (
        "broken.owx",
        "<?xml version=\"1.0\"?>\n<Ontology xmlns=\"http://www.w3.org/2002/07/owl#\" ontologyIRI=\"http://e/x\">\n\
         <zq7 zq7=\"zq7\">zq7</zq8></Ontology>\n",
    ),
    (
        "broken.owl",
        "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <zq7:zq7 zq7=\"zq7\">zq7</rdf:RDF>\n",
    ),
    (
        "broken.obo",
        "format-version: 1.2\n\n[Term]\nid: zq7 zq7\nzq7: \"zq7\n",
    ),
    (
        "catalog-v001.xml",
        "<?xml version=\"1.0\"?>\n<catalog><zq7 zq7=\"zq7\"></catalog>\n",
    ),
    (
        ".noesis/settings.toml",
        "[project]\nname = \"zq7\"\nlanguages = [\"zq7 zq7\"]\nzq7 = \"zq7\"\n",
    ),
    (
        ".noesis/suppressions.toml",
        "[[suppress]]\nrule = \"zq7 zq7\"\nzq7 = zq7\n",
    ),
];

/// Everything the user can do, on files full of the mark: refused, failed or done.
///
/// The fixes come only with `fixes`: each waits for a check of its own.
fn work_through(core: &Core, folder: &Folder, fixes: bool) {
    let info = open(core, folder);
    let a = doc(&info, "a.ttl");
    let marked = |text: &str| format!("{MARK} {text}");
    let class = |name: &str| format!("http://example.org/a#{name}");

    // Views.
    let scope = EntityScope::default();
    for kind in [EntityKindDto::Class, EntityKindDto::NamedIndividual] {
        answered(core.entity_children_in(&scope, kind, None, 0, 100));
        answered(core.entity_filter_in(&scope, MARK, 10, Some(kind)));
    }
    for name in ["A", "B", "i", "lone", MARK] {
        answered(core.view_entity(&class(name)));
        answered(core.view_entity_source(&class(name)));
    }
    answered(core.view_entity(&marked("no iri")));
    answered(core.view_ontology(a));
    answered(core.ontology_language(a));
    answered(core.view_namespace(a, MARK));
    answered(core.follow_link(&marked("link")));
    answered(core.read_file("no such file"));
    answered(core.read_file("broken.obo"));
    answered(core.project_files_filter(MARK, 10));

    // Problems and every fix of theirs.
    let filter = ProblemFilter {
        text: Some(MARK.to_owned()),
        ..ProblemFilter::default()
    };
    answered(core.problem_summary(&filter));
    let problems = answered(core.check()).map_or_else(Vec::new, |found| found.diagnostics);
    assert!(!problems.is_empty());
    let mut rules = BTreeSet::new();
    for problem in problems.iter().filter(|p| fixes && rules.insert(p.rule)) {
        for fix in &problem.fixes {
            let input = match &fix.kind {
                QuickFixKind::Navigate { .. } | QuickFixKind::AcceptReadBack { .. } => continue,
                QuickFixKind::Change { .. } => None,
                // Paths may stand in the log, as those of files do.
                QuickFixKind::Input {
                    input: InputKind::FilePath,
                    ..
                } => Some("no such file"),
                QuickFixKind::Input { .. } => Some(MARK),
            };
            if let Some(preview) = answered(core.preview_quick_fix(&problem.id, &fix.key, input)) {
                answered(core.apply_quick_fix(&problem.id, &fix.key, input, &preview.key));
                answered(core.undo());
            }
        }
    }
    answered(core.apply_quick_fix(MARK, MARK, Some(MARK), MARK));
    for problem in problems.iter().take(3) {
        answered(core.suppress_diagnostic(&problem.id, SuppressScope::Here));
        answered(core.undo());
    }

    // Fields: right ones, wrong ones, and the names of steps.
    let edit = |target: FieldTarget, value: FieldValueDto| {
        answered(core.edit_field(FieldEditDto {
            target,
            value,
            expected: latest(core),
        }))
    };
    let text = |text: String| FieldValueDto::Text { text };
    let annotation = |property: &str| FieldValueDto::Annotation {
        property: Some(property.to_owned()),
        value: Some(marked("typed")),
        value_type: None,
    };
    let about = |group: OntologyGroup| FieldTarget::AddToOntology {
        doc: a.into(),
        group,
    };
    let added = edit(
        about(OntologyGroup::Annotations),
        annotation("rdfs:comment"),
    );
    let added = added.unwrap_or_else(|| panic!("no annotation added"));
    edit(about(OntologyGroup::Annotations), annotation(&marked("p")));
    edit(about(OntologyGroup::Imports), text(marked("import")));
    edit(
        about(OntologyGroup::GeneralClassAxioms),
        text(marked("gca")),
    );
    let to_class = |group: &str| FieldTarget::AddToEntity {
        doc: Some(a.into()),
        iri: class("A"),
        group: group.to_owned(),
    };
    edit(
        to_class("class.subClassOf"),
        text(format!("size value \"{MARK}\"")),
    );
    edit(to_class("class.subClassOf"), text(marked("and or (")));
    edit(to_class(MARK), text(marked("group")));
    for id in added.created {
        edit(
            FieldTarget::AddAnnotation {
                id,
                annotation: None,
            },
            annotation("rdfs:comment"),
        );
        edit(
            FieldTarget::Row {
                id,
                annotation: Some(MARK.to_owned()),
                subject: Some(marked("subject")),
            },
            text(marked("row")),
        );
    }
    for field in [HeaderField::OntologyIri, HeaderField::VersionIri] {
        edit(
            FieldTarget::Header {
                doc: a.into(),
                field,
            },
            text(marked("header")),
        );
    }
    edit(
        FieldTarget::Prefix {
            doc: a.into(),
            name: None,
        },
        FieldValueDto::Prefix {
            name: Some(marked("prefix")),
            namespace: Some(marked("namespace")),
        },
    );
    answered(core.execute(TransactionDto {
        label: api::foreign(marked("step")),
        commands: vec![CommandDto::SetPrefix {
            doc: a.into(),
            prefix: "ex".to_owned(),
            namespace: marked("namespace"),
        }],
        expected: latest(core),
    }));
    answered(core.undo());
    answered(core.redo());

    // Entities.
    for iri in [Some(class("New")), Some(marked("no iri")), None] {
        let request = NewEntityDto {
            kind: EntityKindDto::Class,
            name: marked("name"),
            iri,
            parent: Some(class("A")),
            doc: Some(a.into()),
            created: None,
        };
        let preview = answered(core.preview_new_entity(&request));
        // The generated IRI is made of the name; IRIs may stand in the log.
        if let (Some(preview), Some(_)) = (preview, &request.iri) {
            answered(core.new_entity(&request, preview.revision, &preview.key));
            answered(core.new_entity(&request, preview.revision, MARK));
        }
    }
    let gone = [class("B")];
    if let Some(preview) = answered(core.preview_delete_entities(&gone)) {
        answered(core.delete_entities(&gone, preview.revision));
        answered(core.undo());
    }

    // The text editor: right, broken, and out of date.
    if let Some(opened) = answered(core.open_source(a, "main", None)) {
        let mut seq = 0;
        let mut base = opened.view.version;
        for typed in [
            format!("# {MARK} comment\n"),
            format!(":C {MARK}:{MARK} \"{MARK}\n"),
            format!("{MARK} "),
        ] {
            seq += 1;
            answered(core.input_text(
                InputDto {
                    editor: opened.editor,
                    seq,
                    base,
                    edits: vec![TextEditDto {
                        from: 0,
                        to: 0,
                        text: typed,
                    }],
                },
                "main",
            ));
            base = latest(core);
        }
        core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
        answered(core.check());
        answered(set_prefix(core, a, "other"));
        for _ in 0..seq {
            answered(core.undo());
        }
    }

    // Files and settings.
    for (name, ontology_iri) in [
        ("new", Some("http://example.org/new")),
        ("worse", Some(MARK)),
    ] {
        let request = NewFileDto {
            kind: NewFileKind::Ontology,
            folder: String::new(),
            name: name.to_owned(),
            format: Some(NewFileFormat::Turtle),
            ontology_iri: ontology_iri.map(str::to_owned),
            set_current: false,
        };
        if let Some(preview) = answered(core.preview_new_file(&request)) {
            answered(core.new_file(&request, &preview.key));
        }
    }
    let broken = [String::from("broken.ttl")];
    if let Some(preview) = answered(core.preview_delete_files(&broken)) {
        answered(core.delete_files(&broken, &preview.key));
        answered(core.undo());
    }
    answered(core.set_setting(
        Layer::Project,
        "project.name",
        Some(SettingValueDto::Text(marked("project"))),
    ));
    answered(core.set_setting(
        Layer::Project,
        MARK,
        Some(SettingValueDto::Text(MARK.to_owned())),
    ));
    answered(core.rename_project(Some(&marked("project"))));

    // Changed on disk, saved, merged, taken as they are.
    let path = write(
        folder,
        "a.ttl",
        &MARKED_TTL.replace("zq7 comment", "zq7 theirs"),
    );
    answered(core.save(&[a], &SaveRequest::default()));
    answered(core.reload(std::slice::from_ref(&path), &ReloadOptions::default()));
    answered(core.merge_external(&[a], &[]));
    answered(core.save_all(&SaveRequest::default()));
    write(
        folder,
        "a.ttl",
        "@prefix : <http://e/b#> .\n:A \"zq7\" zq7 .\n",
    );
    answered(core.reload(
        std::slice::from_ref(&path),
        &ReloadOptions {
            discard_unsaved: true,
        },
    ));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    answered(core.check());
    answered(core.close_project(&CloseOptions {
        discard_unsaved: true,
    }));
}

/// The window that asks may not know yet that another one changed the order.
#[test]
fn a_move_that_comes_after_the_order_changed_is_refused_in_the_log() {
    let log = log_at(Level::INFO);
    let folder = project(&[("a.ttl", A_TTL)]);
    let core = core();
    open(&core, &folder);
    let doc = core
        .snapshots()
        .latest()
        .documents()
        .next()
        .map(|document| document.id())
        .unwrap_or_else(|| panic!("no document"));
    let item = TextItemDto::Prefix {
        name: "owl".to_owned(),
    };
    let refused = core
        .move_in_text(doc, &item, None, latest(&core))
        .map(|_| ())
        .expect_err("moved in the order of the user");
    drop(ErrorDto::from(refused));
    let text = log.text();
    let told: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("error-rows-in-own-order"))
        .collect();
    assert_eq!(told.len(), 1, "{text}");
    assert!(
        told[0].contains("WARN") && told[0].contains("refused"),
        "{text}"
    );
}

/// Labels are what the files say: neither the names a window asks for nor messages about their entities bring them into
/// the log, which has IRIs.
#[test]
fn the_log_never_holds_a_label() {
    let log = log_at(Level::TRACE);
    let text = A_TTL.replace(
        ":A a owl:Class .",
        ":A a owl:Class ; <http://www.w3.org/2000/01/rdf-schema#label> \"zq7 label\"@en .
:B a owl:Class ; <http://www.w3.org/2000/01/rdf-schema#subClassOf> :A .",
    );
    let folder = project(&[("a.ttl", &text)]);
    let core = core();
    open(&core, &folder);
    let class = |name: &str| format!("http://example.org/a#{name}");
    let named = || {
        core.entity_names(&[class("A")])
            .unwrap_or_else(|e| panic!("{e}"))
    };
    assert_eq!(named().names[0].text, "zq7 label");
    answered(core.problem_summary(&ProblemFilter {
        text: Some("zq7 label".to_owned()),
        ..ProblemFilter::default()
    }));
    let below = [ReparentDto {
        kind: EntityKindDto::Class,
        child: class("A"),
        from: None,
    }];
    let refused = core
        .reparent(&below, Some(&class("B")), false, latest(&core))
        .map(|_| ())
        .expect_err("below itself");
    let message = ErrorDto::from(refused).message;
    assert!(message.english().contains(&format!("<{}>", class("A"))));
    core.delete_entities(&[class("A")], latest(&core))
        .unwrap_or_else(|e| panic!("{e}"));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    let text = log.text();
    assert!(
        text.contains("refused") && text.contains(": undone "),
        "{text}"
    );
    assert!(!text.contains("zq7"), "{text}");
}

#[test]
fn no_content_reaches_the_log() {
    let log = log_at(Level::TRACE);
    let mut files = vec![("a.ttl", MARKED_TTL)];
    files.extend(BROKEN);
    let folder = project(&files);
    let user = project(&[(
        "settings.toml",
        "[ui]\nlanguage = \"zq7 zq7\"\nzq7 = [\"zq7\"]\n",
    )]);
    let outside = common::folder();
    let core = Core::with(CoreOptions {
        trash: Some(Arc::new(api::trash::FolderTrash::new(
            outside.path.join("trash"),
        ))),
        user_settings: UserSettings::at(user.path.join("settings.toml")),
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    work_through(&core, &folder, true);
    // Again with settings that parse, so that what follows them runs too.
    write(&folder, "a.ttl", MARKED_TTL);
    write(
        &folder,
        ".noesis/settings.toml",
        "[project]\nname = \"zq7\"\n",
    );
    write(&folder, ".noesis/suppressions.toml", "");
    fs::remove_file(folder.path.join("catalog-v001.xml")).unwrap_or_else(|e| panic!("{e}"));
    work_through(&core, &folder, false);
    drop(core);

    let text = log.text();
    let leaks: BTreeSet<&str> = text.lines().filter(|line| line.contains(MARK)).collect();
    assert!(leaks.is_empty(), "{leaks:#?}");
    // It ran: each kind of line is there.
    for said in [
        "project opened",
        "file not loaded",
        "refused",
        ": changed ",
        ": undone ",
        ": redone ",
        ": saved ",
        ": merged ",
        "file refused",
        "files read again",
        "project closed",
        " TRACE ",
        "DEBUG ",
    ] {
        assert!(text.contains(said), "no `{said}` in\n{text}");
    }
}
