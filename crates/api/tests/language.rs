//! Expressivity and OWL 2 profiles of an ontology and its import closure: computed on a task, followed
//! after changes, against the OWL API's values for acme-mfg (`corpus/acme-mfg/expected-language.tsv`).

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

mod common;

use common::{Folder, folder};
use std::fs;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use api::dto::{AxiomIdDto, CommandDto, TransactionDto};
use api::language::{LanguageDto, LanguageFigures, ProfileDto};
use api::{Core, DocId, Event, OpenOptions, ProjectInfo};
use camino::{Utf8Path, Utf8PathBuf};

struct Open {
    core: Core,
    info: ProjectInfo,
    events: Receiver<Event>,
    _folders: Vec<Folder>,
}

/// The project in `path`, opened offline with an empty cache, its source texts mapped.
fn open(path: &Utf8Path, folders: Vec<Folder>) -> Open {
    open_with(path, folders, false)
}

/// As [`open`], with `watch` following changes of its files.
fn open_with(path: &Utf8Path, folders: Vec<Folder>, watch: bool) -> Open {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    let cache = folder();
    let info = core
        .open_project(
            path,
            &OpenOptions {
                offline: true,
                cache: Some(cache.path.join("cache")),
                watch,
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{path}: {e}"));
    // Mapping a source text publishes a revision of its own: until then the revision moves under the test.
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut folders = folders;
    folders.push(cache);
    Open {
        core,
        info,
        events,
        _folders: folders,
    }
}

fn doc(open: &Open, file: &str) -> DocId {
    open.info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded: {:?}", open.info.documents))
}

/// The language of `doc` once nothing is pending, waiting for `LanguageChanged` in between.
fn settled(open: &Open, doc: DocId) -> LanguageDto {
    let start = Instant::now();
    loop {
        let language = open
            .core
            .ontology_language(doc)
            .unwrap_or_else(|e| panic!("{e}"));
        if !language.pending {
            return language;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "still pending: {language:?}"
        );
        while let Ok(event) = open.events.recv_timeout(Duration::from_millis(500)) {
            if let Event::LanguageChanged(changed) = event
                && changed.doc == doc.into()
            {
                break;
            }
        }
    }
}

fn profiles(text: &str) -> Vec<ProfileDto> {
    text.split(',')
        .filter(|p| !p.is_empty())
        .map(|p| match p {
            "DL" => ProfileDto::Dl,
            "EL" => ProfileDto::El,
            "QL" => ProfileDto::Ql,
            "RL" => ProfileDto::Rl,
            other => panic!("profile {other}"),
        })
        .collect()
}

/// acme-mfg's expressivity of each document and closure, and the profiles of each closure, are the OWL API's.
#[test]
fn language_of_acme_mfg_matches_reference() {
    let corpus = Utf8PathBuf::from_path_buf(testkit::corpus_dir())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let acme = corpus.join("acme-mfg");
    let open = open(&api::absolute_path(&acme).unwrap(), Vec::new());
    let expected = fs::read_to_string(acme.join("expected-language.tsv")).unwrap();
    let mut wrong = Vec::new();
    for line in expected
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let fields: Vec<&str> = line.split('\t').collect();
        let (file, scope, name) = (fields[0], fields[1], fields[2]);
        let file = Utf8Path::new(file).file_name().unwrap();
        let language = settled(&open, doc(&open, file));
        assert!(
            language.incomplete || file == "bfo-2020.owl",
            "{file}: offline, imports are missing"
        );
        let figures = match scope {
            "document" => language.document.unwrap(),
            _ => language.closure.unwrap(),
        };
        if figures.expressivity != name {
            wrong.push(format!(
                "{file} {scope}: {} instead of {name}",
                figures.expressivity
            ));
        }
        if scope == "closure" && figures.profiles != profiles(fields.get(3).copied().unwrap_or(""))
        {
            wrong.push(format!(
                "{file} {scope}: {:?} instead of {:?}",
                figures.profiles,
                fields.get(3)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const MAIN: &str = "Prefix(:=<http://example.com/>)
Ontology(<http://example.com/main>
Import(<http://example.com/lib>)
Declaration(Class(:A))
SubClassOf(:A :B)
SubClassOf(:A ObjectSomeValuesFrom(:p :B))
)
";

const LIB: &str = "Prefix(:=<http://example.com/>)
Ontology(<http://example.com/lib>
Declaration(Class(:B))
Declaration(ObjectProperty(:p))
DisjointClasses(:A :B)
)
";

const CATALOG: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.com/lib" uri="lib.ofn"/>
</catalog>
"#;

fn two_files() -> Open {
    let project = folder();
    for (name, text) in [
        ("main.ofn", MAIN),
        ("lib.ofn", LIB),
        ("catalog-v001.xml", CATALOG),
    ] {
        fs::write(project.path.join(name), text).unwrap();
    }
    let path = project.path.clone();
    open(&path, vec![project])
}

fn figures(name: &str, profiles: &[ProfileDto]) -> Option<LanguageFigures> {
    Some(LanguageFigures {
        expressivity: name.to_owned(),
        profiles: profiles.to_vec(),
    })
}

/// The document counts its own axioms with the declarations of its imports; the closure counts all of them.
#[test]
fn document_and_closure() {
    use ProfileDto::{Dl, El, Ql};
    let open = two_files();
    let main = doc(&open, "main.ofn");
    let language = settled(&open, main);
    assert_eq!(language.document, figures("ALE", &[Dl, El, Ql]));
    assert_eq!(
        language.closure,
        figures("ALE", &[Dl, El, Ql]),
        "disjoint named classes need no C"
    );
    assert!(!language.incomplete);
}

/// A change is followed: the value of the older revision stands with `pending` until the task is done.
#[test]
fn language_follows_a_change_on_a_task() {
    use ProfileDto::{Dl, El, Ql, Rl};
    let open = two_files();
    let main = doc(&open, "main.ofn");
    assert_eq!(settled(&open, main).document, figures("ALE", &[Dl, El, Ql]));

    let snapshot = open.core.snapshots().latest();
    let (key, _) = snapshot
        .document(main)
        .unwrap()
        .store()
        .iter()
        .find(|(_, comp)| format!("{comp:?}").contains("ObjectSomeValuesFrom"))
        .unwrap();
    open.core
        .execute(TransactionDto {
            label: api::foreign("Remove"),
            commands: vec![CommandDto::RemoveComponent {
                id: AxiomIdDto::from(model::AxiomId { doc: main, key }),
            }],
            expected: snapshot.revision().into(),
        })
        .unwrap();
    let right_after = open.core.ontology_language(main).unwrap();
    assert!(right_after.pending);
    assert_eq!(
        right_after.document,
        figures("ALE", &[Dl, El, Ql]),
        "the older value stands"
    );
    assert_eq!(
        settled(&open, main).document,
        figures("AL", &[Dl, El, Ql, Rl])
    );
}

/// The problems of `rule` in a whole check (which waits for the language findings, like `noesis check`).
fn problems(open: &Open, rule: &str) -> Vec<String> {
    let check = open.core.check().unwrap_or_else(|e| panic!("{e}"));
    check
        .diagnostics
        .iter()
        .filter(|d| d.rule == rule)
        .map(|d| d.message.english())
        .collect()
}

fn project(files: &[(&str, &str)]) -> Open {
    project_with(files, false)
}

fn project_with(files: &[(&str, &str)], watch: bool) -> Open {
    let project = folder();
    for (name, text) in files {
        if let Some(parent) = project.path.join(name).parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(project.path.join(name), text).unwrap();
    }
    let path = project.path.clone();
    open_with(&path, vec![project], watch)
}

const INVERSE: &str = "Prefix(:=<http://example.com/>)
Ontology(<http://example.com/inv>
Declaration(Class(:A))
Declaration(ObjectProperty(:p))
SubClassOf(:A ObjectAllValuesFrom(ObjectInverseOf(:p) :A))
SubClassOf(:A ObjectAllValuesFrom(:p :A))
)
";

#[test]
fn target_alc_warns_on_inverse() {
    use api::language::TargetSide;
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    assert!(
        problems(&open, "project.profile-exceeded").is_empty(),
        "no target yet"
    );
    open.core
        .set_language_targets(inv, TargetSide::Ontology, &[], &["ALC".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    let found = problems(&open, "project.profile-exceeded");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("inverse roles (I)"), "{found:?}");
    assert!(
        found[0].contains("beyond the target ALC of inv.ofn"),
        "{found:?}"
    );
    // In the metrics, beside the value.
    let language = settled(&open, inv);
    let targets = language.document_targets;
    assert_eq!(targets.len(), 1, "{targets:?}");
    assert_eq!(
        (targets[0].text.as_str(), targets[0].exceeded),
        ("ALC", Some(true))
    );
    // Undone, the warning goes.
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(problems(&open, "project.profile-exceeded").is_empty());
    assert!(
        open.core
            .set_language_targets(inv, TargetSide::Ontology, &[], &["ALX".to_owned()])
            .is_err()
    );
}

/// A second entry for the same file does not count while reading; clearing the targets leaves none of them.
#[test]
fn clearing_targets_with_duplicates_undoes_and_redoes() {
    use api::language::TargetSide;
    let open = project(&[
        ("inv.ofn", INVERSE),
        (
            ".noesis/settings.toml",
            "[[language.target]]\nfile = \"inv.ofn\"\nontology = \"EL\"\n\n\
             [[language.target]]\nfile = \"inv.ofn\"\nontology = \"QL\"\n",
        ),
    ]);
    let inv = doc(&open, "inv.ofn");
    let targets = |open: &Open| -> Vec<String> {
        settled(open, inv)
            .document_targets
            .iter()
            .map(|t| t.text.clone())
            .collect()
    };
    assert_eq!(targets(&open), ["EL"]);
    open.core
        .set_language_targets(inv, TargetSide::Ontology, &["EL".to_owned()], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(targets(&open), Vec::<String>::new());
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(targets(&open), ["EL"]);
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(targets(&open), Vec::<String>::new());
}

/// An entry that names its file absolutely or with `.` and `..` sets the targets of that file.
#[test]
fn language_target_written_absolute_inside_project_is_found() {
    for spelt in ["absolute", "sub/../inv.ofn"] {
        let project = folder();
        fs::write(project.path.join("inv.ofn"), INVERSE).unwrap();
        fs::create_dir_all(project.path.join(".noesis")).unwrap();
        let file = if spelt == "absolute" {
            project.path.join("inv.ofn").to_string()
        } else {
            spelt.to_owned()
        };
        fs::write(
            project.path.join(".noesis/settings.toml"),
            format!("[[language.target]]\nfile = '{file}'\nontology = \"ALC\"\n"),
        )
        .unwrap();
        let path = project.path.clone();
        let open = open(&path, vec![project]);
        assert!(
            problems(&open, "project.target-unusable").is_empty(),
            "{spelt}"
        );
        let found = problems(&open, "project.profile-exceeded");
        assert_eq!(found.len(), 1, "{spelt}: {found:?}");
    }
}

/// Targets on one side are checked independently; reordering or repeating them changes nothing.
#[test]
fn several_targets_each_warn_and_the_same_again_is_nothing() {
    use api::language::{TargetSide, TargetsSet};
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    let set = |expected: &[&str], targets: &[&str]| {
        let texts = |t: &[&str]| t.iter().map(|t| (*t).to_owned()).collect::<Vec<String>>();
        open.core
            .set_language_targets(inv, TargetSide::Ontology, &texts(expected), &texts(targets))
            .map(|set| match set {
                TargetsSet::Set { applied } => applied.effect,
                TargetsSet::Changed { current } => panic!("changed to {current:?}"),
            })
    };
    assert!(set(&[], &["ALC", "EL"]).unwrap());
    let found = problems(&open, "project.profile-exceeded");
    assert!(
        found.iter().any(|m| m.contains("beyond the target ALC")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|m| m.contains("beyond the target EL")),
        "{found:?}"
    );
    let language = settled(&open, inv);
    let texts: Vec<&str> = language
        .document_targets
        .iter()
        .map(|t| t.text.as_str())
        .collect();
    assert_eq!(texts, ["EL", "ALC"], "profiles first");
    // The same in another order: no step, no run.
    assert!(!set(&["ALC", "EL"], &["ALC", "EL"]).unwrap());
    assert!(!set(&["EL", "ALC"], &["EL", "ALC"]).unwrap());
    // Two names are no target.
    assert!(set(&["EL", "ALC"], &["ALC", "SHIQ"]).is_err());
    // None at all: removed; again: nothing.
    assert!(set(&["EL", "ALC"], &[]).unwrap());
    assert!(!set(&[], &[]).unwrap());
    assert!(problems(&open, "project.profile-exceeded").is_empty());
}

#[test]
fn profile_target_el_warns_on_only() {
    use api::language::TargetSide;
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    open.core
        .set_language_targets(inv, TargetSide::Ontology, &[], &["EL".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    let found = problems(&open, "project.profile-exceeded");
    // Both `only` axioms are outside EL; the inverse is one more.
    assert!(found.len() >= 2, "{found:?}");
    assert!(
        found.iter().all(|m| m.contains("beyond the target EL")),
        "{found:?}"
    );
}

#[test]
fn axiom_outside_dl_warns() {
    let open = project(&[(
        "card.ofn",
        "Prefix(:=<http://example.com/>)
Ontology(<http://example.com/card>
Declaration(Class(:A))
Declaration(ObjectProperty(:p))
TransitiveObjectProperty(:p)
SubClassOf(:A ObjectMaxCardinality(1 :p))
)
",
    )]);
    let found = problems(&open, "owl.profile-violation");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("non-simple property") && found[0].contains("outside OWL 2 DL"),
        "{found:?}"
    );
    // A target DL says the same once, through this rule only.
    use api::language::TargetSide;
    let card = doc(&open, "card.ofn");
    open.core
        .set_language_targets(card, TargetSide::Ontology, &[], &["DL".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(problems(&open, "owl.profile-violation").len(), 1);
    assert!(problems(&open, "project.profile-exceeded").is_empty());
}

fn outside_import() -> Open {
    let dir = folder();
    let (project, lib) = (dir.path.join("project"), dir.path.join("lib"));
    for path in [&project, &lib] {
        fs::create_dir_all(path).unwrap();
    }
    fs::write(
        lib.join("lib.ofn"),
        "Prefix(:=<http://example.com/>)
Ontology(<http://example.com/lib>
Declaration(Class(:B))
Declaration(ObjectProperty(:q))
SubClassOf(:B ObjectAllValuesFrom(ObjectInverseOf(:q) :B))
SubClassOf(:B ObjectSomeValuesFrom(ObjectInverseOf(:q) :B))
)
",
    )
    .unwrap();
    fs::write(
        project.join("main.ofn"),
        INVERSE.replace(
            "<http://example.com/inv>",
            "<http://example.com/main>
Import(<http://example.com/lib>)",
        ),
    )
    .unwrap();
    fs::write(
        project.join("catalog-v001.xml"),
        CATALOG.replace("lib.ofn", "../lib/lib.ofn"),
    )
    .unwrap();
    open(&project, vec![dir])
}

#[test]
fn targets_say_whether_they_can_be_set() {
    use api::language::TargetSide;
    let open = outside_import();
    for (name, outside) in [("main.ofn", false), ("lib.ofn", true)] {
        let id = doc(&open, name);
        let reason = open.core.ontology_language(id).unwrap().target_unavailable;
        assert_eq!(reason.is_some(), outside);
        for side in [TargetSide::Ontology, TargetSide::Closure] {
            let details = open
                .core
                .language_details(id, side, &Default::default())
                .unwrap();
            assert_eq!(details.target_unavailable, reason);
            if outside {
                let error = open
                    .core
                    .set_language_targets(id, side, &[], &["EL".to_owned()])
                    .unwrap_err();
                assert_eq!(Some(error.message()), reason);
            }
        }
    }
}

#[test]
fn closure_target_reports_import_once() {
    use api::language::TargetSide;
    let open = outside_import();
    let main = doc(&open, "main.ofn");
    // Prime both caches before changing the target, as in an already open project.
    open.core.check().unwrap_or_else(|e| panic!("{e}"));
    let _ = open
        .core
        .problem_summary(&api::ProblemFilter::default())
        .unwrap_or_else(|e| panic!("{e}"));
    open.core
        .set_language_targets(main, TargetSide::Closure, &[], &["ALC".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    // The Problems window has them without a whole check: from the index as the task tells them.
    let start = Instant::now();
    let summary = loop {
        let summary = open
            .core
            .problem_summary(&api::ProblemFilter {
                text: Some("beyond the target ALC".to_owned()),
                ..api::ProblemFilter::default()
            })
            .unwrap_or_else(|e| panic!("{e}"));
        let n: usize = summary.groups.iter().map(|g| g.counts.warning).sum();
        if n >= 2 || start.elapsed() > Duration::from_secs(10) {
            break summary;
        }
        let _ = open.events.recv_timeout(Duration::from_millis(50));
    };
    assert_eq!(
        summary
            .groups
            .iter()
            .map(|g| g.counts.warning)
            .sum::<usize>(),
        2,
        "{summary:?}"
    );
    let found = problems(&open, "project.profile-exceeded");
    // One in main itself, one for the two axioms of the read-only import.
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found.iter().any(|m| m
            .starts_with("2 axioms are beyond the target ALC of the imports closure of main.ofn")),
        "{found:?}"
    );
}

#[test]
fn unusable_target() {
    let open = project(&[
        ("inv.ofn", INVERSE),
        (
            ".noesis/settings.toml",
            "[[language.target]]\nfile = \"gone.ofn\"\nontology = \"ALC\"\n\n[[language.target]]\nfile = \"inv.ofn\"\nontology = \"ALX\"\n",
        ),
    ]);
    let found = problems(&open, "project.target-unusable");
    assert_eq!(found.len(), 2, "{found:?}");
}

/// The views never wait: the Problems window gets what is there, the language findings follow on their task and
/// are told with `DiagnosticsChanged`.
#[test]
fn target_violations_come_without_waiting() {
    use api::language::TargetSide;
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    let warnings = |open: &Open| -> usize {
        open.core
            .problem_summary(&Default::default())
            .unwrap_or_else(|e| panic!("{e}"))
            .groups
            .iter()
            .map(|g| g.counts.warning)
            .sum()
    };
    // Settled without a target first: the whole check waits, the window then has it all.
    let before = problems(&open, "project.profile-exceeded").len();
    assert_eq!(before, 0);
    let start = Instant::now();
    let base = loop {
        let n = warnings(&open);
        if start.elapsed() > Duration::from_secs(2) {
            break n;
        }
        let _ = open.events.recv_timeout(Duration::from_millis(100));
    };
    open.core
        .set_language_targets(inv, TargetSide::Ontology, &[], &["ALC".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    while warnings(&open) <= base {
        assert!(start.elapsed() < Duration::from_secs(30), "never told");
        let _ = open.events.recv_timeout(Duration::from_millis(200));
    }
}

/// Targets chosen on others than the settings file holds by now write nothing, whether the change came before the
/// call or between its plan and the file; the other side's targets stay as they are in the file.
#[test]
fn targets_changed_elsewhere_are_not_overwritten() {
    use api::language::{TargetSide, TargetsSet};
    let settings = |ontology: &str| {
        format!(
            "[[language.target]]\nfile = \"inv.ofn\"\nontology = {ontology}\nclosure = \"DL\"\n"
        )
    };
    let open = project(&[
        ("inv.ofn", INVERSE),
        (".noesis/settings.toml", &settings("\"EL\"")),
    ]);
    let inv = doc(&open, "inv.ofn");
    let file = open.info.root.join(".noesis/settings.toml");
    let texts = |t: &[&str]| t.iter().map(|t| (*t).to_owned()).collect::<Vec<String>>();
    let set = |expected: &[&str], targets: &[&str]| {
        open.core
            .set_language_targets(inv, TargetSide::Ontology, &texts(expected), &texts(targets))
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let changed = |current: &[&str]| TargetsSet::Changed {
        current: texts(current),
    };
    // Added elsewhere, before the project reads the file again.
    let added = settings("[\"EL\", \"RL\"]");
    fs::write(&file, &added).unwrap();
    assert_eq!(set(&["EL"], &["EL", "QL"]), changed(&["EL", "RL"]));
    assert_eq!(fs::read_to_string(&file).unwrap(), added);
    // Removed elsewhere between the plan and the write.
    let hold = tasks::pause::hold("settings.planned");
    let removed = settings("\"RL\"");
    let answer = std::thread::scope(|scope| {
        let setting = scope.spawn(|| set(&["EL", "RL"], &["EL", "QL", "RL"]));
        assert!(hold.reached(Duration::from_secs(10)));
        fs::write(&file, &removed).unwrap();
        hold.release();
        setting.join().unwrap()
    });
    assert_eq!(answer, changed(&["RL"]));
    assert_eq!(fs::read_to_string(&file).unwrap(), removed);
    assert!(open.core.undo_state().unwrap().undo.is_none());
    // Confirmed on what is there now.
    assert!(matches!(set(&["RL"], &["QL", "RL"]), TargetsSet::Set { applied } if applied.effect));
    let written = fs::read_to_string(&file).unwrap();
    assert!(
        written.contains("ontology = [\"QL\", \"RL\"]") && written.contains("closure = \"DL\""),
        "{written}"
    );
}

/// Targets written with space around them are the ones shown: they can be changed.
#[test]
fn targets_written_with_space_can_be_changed() {
    use api::language::{TargetSide, TargetsSet};
    let open = project(&[
        ("inv.ofn", INVERSE),
        (
            ".noesis/settings.toml",
            "[[language.target]]\nfile = \"inv.ofn\"\nontology = [\" EL\", \"\"]\n",
        ),
    ]);
    let inv = doc(&open, "inv.ofn");
    let shown: Vec<String> = settled(&open, inv)
        .document_targets
        .into_iter()
        .map(|t| t.text)
        .collect();
    assert_eq!(shown, ["EL"]);
    let set = open
        .core
        .set_language_targets(inv, TargetSide::Ontology, &shown, &["QL".to_owned()])
        .unwrap();
    assert!(matches!(set, TargetsSet::Set { .. }), "{set:?}");
}

/// The details of the Language window for `doc`, once they are computed.
fn computed_details(open: &Open, doc: DocId) -> api::language_details::LanguageDetails {
    use api::language::TargetSide;
    let start = Instant::now();
    loop {
        let details = open
            .core
            .language_details(doc, TargetSide::Ontology, &Default::default())
            .unwrap_or_else(|e| panic!("{e}"));
        if !details.pending {
            return details;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "never computed");
        let _ = open.events.recv_timeout(Duration::from_millis(100));
    }
}

/// The page of a construct's group lists the axioms that use it; a letter that names no construct is refused.
#[test]
fn construct_group_page_lists_its_constructs() {
    use api::language::TargetSide;
    use api::language_details::{LanguageFilter, LanguageGroupKey};
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    let details = computed_details(&open, inv);
    let all = LanguageFilter::default();
    let inverse = LanguageGroupKey::Construct {
        letter: "I".to_owned(),
    };
    let page = open
        .core
        .language_page(inv, TargetSide::Ontology, &inverse, &all, 0, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.revision, details.revision);
    assert_eq!(page.total, 1);
    let row = page.items[0]
        .row
        .as_ref()
        .unwrap_or_else(|| panic!("{page:?}"));
    let text: String = row.tokens.iter().map(|t| t.text()).collect();
    assert!(text.contains("inverse"), "{text}");
    let unknown = LanguageGroupKey::Construct {
        letter: "S".to_owned(),
    };
    assert!(
        open.core
            .language_page(inv, TargetSide::Ontology, &unknown, &all, 0, 10)
            .is_err()
    );
}

/// The Language window: each construct with its axioms, each profile with its violations, paged and filtered to the
/// axioms of a view.
#[test]
fn details_paged_and_filtered() {
    use api::language::TargetSide;
    use api::language_details::{LanguageFilter, LanguageGroupKey};
    use api::view::ViewRef;
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    let all = LanguageFilter::default();
    let details = computed_details(&open, inv);
    assert_eq!(details.expressivity.as_deref(), Some("ALI"));
    let inverse = LanguageGroupKey::Construct {
        letter: "I".to_owned(),
    };
    let group = details
        .groups
        .iter()
        .find(|g| g.key == inverse)
        .unwrap_or_else(|| panic!("{:?}", details.groups));
    assert_eq!((group.count, group.total), (1, 1));
    let el = details
        .groups
        .iter()
        .find(|g| {
            matches!(
                g.key,
                LanguageGroupKey::Profile {
                    profile: ProfileDto::El
                }
            )
        })
        .unwrap_or_else(|| panic!("{:?}", details.groups));
    assert_eq!(el.met, Some(false));
    let page = open
        .core
        .language_page(inv, TargetSide::Ontology, &el.key, &all, 0, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.total, el.total);
    // A page says which revision it is of, as the details do: the window asks again for a page older than them.
    assert_eq!(page.revision, details.revision);
    assert!(
        page.items
            .iter()
            .all(|i| i.row.is_some() && i.message.is_some() && i.category.is_some())
    );
    // Searched: only the items whose axiom or sentence has the text, counted and paged alike.
    let inverse_text = LanguageFilter {
        text: Some("inverse".to_owned()),
        ..LanguageFilter::default()
    };
    let searched = open
        .core
        .language_details(inv, TargetSide::Ontology, &inverse_text)
        .unwrap_or_else(|e| panic!("{e}"));
    let el_searched = searched
        .groups
        .iter()
        .find(|g| g.key == el.key)
        .unwrap_or_else(|| panic!("{:?}", searched.groups));
    assert!(searched.filtered);
    assert!(
        el_searched.count >= 1 && el_searched.count < el.total,
        "{el_searched:?}"
    );
    let page = open
        .core
        .language_page(inv, TargetSide::Ontology, &el.key, &inverse_text, 0, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.total, el_searched.count);
    assert!(
        page.items.iter().any(|i| i
            .category
            .as_ref()
            .is_some_and(|c| c.english() == "Inverse Property")),
        "{page:?}"
    );
    // The view of an entity no axiom mentions: nothing passes, and it says so.
    let other = LanguageFilter {
        views: Some(vec![ViewRef::Entity {
            iri: "http://example.com/Other".into(),
        }]),
        ..LanguageFilter::default()
    };
    let filtered = open
        .core
        .language_details(inv, TargetSide::Ontology, &other)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(filtered.filtered);
    assert!(filtered.groups.iter().all(|g| g.count == 0));
}

/// The search of the Language window finds an axiom by the names its entities show and by how they are written.
#[test]
fn axioms_are_found_by_the_name_shown_and_by_the_short_name() {
    use api::language::TargetSide;
    use api::language_details::LanguageFilter;
    let text = INVERSE
        .replace(
            "Ontology(<",
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<",
        )
        .replace(
            "SubClassOf(:A ObjectAllValuesFrom(:p :A))",
            "AnnotationAssertion(rdfs:label :A \"Apple\")",
        );
    let open = project(&[("inv.ofn", &text)]);
    let inv = doc(&open, "inv.ofn");
    computed_details(&open, inv);
    let count = |text: &str| -> usize {
        let filter = LanguageFilter {
            text: Some(text.to_owned()),
            ..LanguageFilter::default()
        };
        open.core
            .language_details(inv, TargetSide::Ontology, &filter)
            .unwrap_or_else(|e| panic!("{e}"))
            .groups
            .iter()
            .map(|group| group.count)
            .sum()
    };
    let by_name = count("apple subclassof");
    assert!(by_name > 0);
    assert_eq!(count("A SubClassOf"), by_name);
    assert_eq!(count("pear"), 0);
}

/// Every problem shows in the view it leads to: for each place of each problem, the view of the place lists
/// the problem, once the views are told the findings are there.
/// `rule` `None` takes every problem; places without a view open their file as text and are left out.
fn shown_where_they_lead(open: &Open, rule: Option<&str>) -> Vec<String> {
    let check = open.core.check().unwrap_or_else(|e| panic!("{e}"));
    let mut missing = Vec::new();
    for d in check
        .diagnostics
        .iter()
        .filter(|d| rule.is_none_or(|r| d.rule == r))
    {
        for l in &d.locations {
            let Some(view) = &l.view else {
                if rule.is_some() {
                    missing.push(format!("{}: no view", d.id));
                }
                continue;
            };
            let start = Instant::now();
            loop {
                let shown = open
                    .core
                    .view_problems(view)
                    .unwrap_or_else(|e| panic!("{e}"));
                if shown.problems.iter().any(|p| p.id == d.id) {
                    break;
                }
                if start.elapsed() > Duration::from_secs(2) {
                    let ids: Vec<String> = shown.problems.iter().map(|p| p.id.clone()).collect();
                    let there: Vec<String> = open
                        .core
                        .diagnostics_by_id(&ids)
                        .unwrap()
                        .iter()
                        .map(|t| format!("{} {}", t.id, t.message.english()))
                        .collect();
                    missing.push(format!(
                        "{} ({}) not in {view:?}: {there:?}",
                        d.id,
                        d.message.english(),
                    ));
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    missing
}

#[test]
fn target_problems_show_where_they_lead() {
    use api::language::TargetSide;
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    open.core
        .set_language_targets(inv, TargetSide::Ontology, &[], &["EL".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!problems(&open, "project.profile-exceeded").is_empty());
    let missing = shown_where_they_lead(&open, Some("project.profile-exceeded"));
    assert!(missing.is_empty(), "{missing:#?}");
}

fn copy_dir(from: &Utf8Path, to: &Utf8Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&from.join(&name), &to.join(&name));
        } else {
            fs::copy(entry.path(), to.join(&name)).unwrap();
        }
    }
}

#[test]
fn every_problem_of_acme_mfg_shows_where_it_leads() {
    use api::language::TargetSide;
    let corpus = Utf8PathBuf::from_path_buf(testkit::corpus_dir()).unwrap();
    let project = folder();
    copy_dir(&corpus.join("acme-mfg"), &project.path);
    let path = project.path.clone();
    let open = open(&path, vec![project]);
    let docs: Vec<DocId> = open.info.documents.iter().map(|d| d.id).collect();
    for d in docs {
        for side in [TargetSide::Ontology, TargetSide::Closure] {
            let _ = open
                .core
                .set_language_targets(d, side, &[], &["ALC".to_owned()]);
        }
    }
    assert!(!problems(&open, "project.profile-exceeded").is_empty());
    // Every problem, whichever rule found it: with targets on each side of each ontology, in files inside and
    // outside the import closure of the current ontology.
    let missing = shown_where_they_lead(&open, None);
    assert!(
        missing.is_empty(),
        "{} missing: {missing:#?}",
        missing.len()
    );
}

/// Project info names every document, including those whose view has not been opened.
#[test]
fn project_info_names_every_document() {
    let corpus = Utf8PathBuf::from_path_buf(testkit::corpus_dir()).unwrap();
    let open = open(
        &api::absolute_path(&corpus.join("acme-mfg")).unwrap(),
        Vec::new(),
    );
    let info = open.core.project_info().unwrap_or_else(|e| panic!("{e}"));
    assert!(
        info.documents.iter().all(|d| !d.name.is_empty()),
        "{:?}",
        info.documents
    );
    let name = |file: &str| {
        info.documents
            .iter()
            .find(|d| d.path.path().file_name() == Some(file))
            .map(|d| d.name.clone())
            .unwrap_or_else(|| panic!("{file}"))
    };
    assert_eq!(name("bfo-core.owl"), "bfo");
    assert_eq!(name("mfg.ttl"), "mfg");
}

#[test]
fn language_details_place_a_punning_violation_in_scope() {
    use api::language::TargetSide;
    use api::language_details::{LanguageFilter, LanguageGroupKey};
    // An unrelated ontology declares the class X too; only the one asked about puns X as a class and a datatype.
    let open = project(&[
        (
            "a.ofn",
            "Prefix(:=<http://example.com/>)\nOntology(<http://example.com/a>\nDeclaration(Class(:X))\n)",
        ),
        (
            "b.ofn",
            "Prefix(:=<http://example.com/>)\nOntology(<http://example.com/b>\nDeclaration(Class(:X))\nDeclaration(Datatype(:X))\n)",
        ),
    ]);
    let b = doc(&open, "b.ofn");
    let all = LanguageFilter::default();
    let start = Instant::now();
    let details = loop {
        let details = open
            .core
            .language_details(b, TargetSide::Ontology, &all)
            .unwrap_or_else(|e| panic!("{e}"));
        if !details.pending {
            break details;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "never computed");
        let _ = open.events.recv_timeout(Duration::from_millis(100));
    };
    let dl = details
        .groups
        .iter()
        .find(|g| {
            matches!(
                g.key,
                LanguageGroupKey::Profile {
                    profile: ProfileDto::Dl
                }
            )
        })
        .unwrap_or_else(|| panic!("{:?}", details.groups));
    let page = open
        .core
        .language_page(b, TargetSide::Ontology, &dl.key, &all, 0, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    let at_iri: Vec<_> = page
        .items
        .iter()
        .filter(|i| i.row.is_none())
        .filter_map(|i| i.location.as_ref())
        .collect();
    assert!(!at_iri.is_empty(), "{page:?}");
    assert!(
        at_iri.iter().all(|l| l.file.file_name() == Some("b.ofn")),
        "the violation is placed in the ontology asked about: {at_iri:?}"
    );
}

#[test]
fn language_problem_of_a_punning_is_in_its_ontology() {
    // As the details: an unrelated ontology declares the class X too; the problem stays with the one that puns it.
    let open = project(&[
        (
            "a.ofn",
            "Prefix(:=<http://example.com/>)\nOntology(<http://example.com/a>\nDeclaration(Class(:X))\n)",
        ),
        (
            "b.ofn",
            "Prefix(:=<http://example.com/>)\nOntology(<http://example.com/b>\nDeclaration(Class(:X))\nDeclaration(Datatype(:X))\n)",
        ),
    ]);
    let check = open.core.check().unwrap_or_else(|e| panic!("{e}"));
    let found: Vec<_> = check
        .diagnostics
        .iter()
        .filter(|d| d.rule == "owl.profile-violation")
        .collect();
    assert!(!found.is_empty(), "{:?}", check.diagnostics);
    assert!(
        found
            .iter()
            .all(|d| d.locations[0].file.file_name() == Some("b.ofn")),
        "{found:?}"
    );
}

#[test]
fn language_page_does_not_count_removed_constructs_as_current() {
    use api::language::TargetSide;
    use api::language_details::LanguageGroupKey;
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    let key = LanguageGroupKey::Construct { letter: "I".into() };
    let page = || {
        open.core
            .language_page(inv, TargetSide::Ontology, &key, &Default::default(), 0, 10)
            .expect("page")
    };
    let before = computed_details(&open, inv);
    let initial = page();
    assert_eq!(initial.total, 1);
    let id = initial.items[0].location.as_ref().unwrap().axiom.unwrap();
    let change = open
        .core
        .execute(TransactionDto {
            label: api::foreign("Remove inverse"),
            expected: before.revision,
            commands: vec![CommandDto::RemoveComponent { id: id.into() }],
        })
        .unwrap();
    let first = page();
    let settled = computed_details(&open, inv);
    assert_eq!(settled.revision, change.revision);
    assert_eq!(page().total, 0);
    assert!(
        first.revision != change.revision || first.total == 0,
        "removed axiom counted on the current language page: {first:?}"
    );
}

#[test]
fn import_summary_counts_axioms_once_for_multiple_profile_violations() {
    use api::language::TargetSide;
    let dir = folder();
    let root = dir.path.join("project");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        dir.path.join("lib.ofn"),
        INVERSE
            .replace("example.com/inv", "example.com/lib")
            .replace("SubClassOf(:A ObjectAllValuesFrom(:p :A))", ""),
    )
    .unwrap();
    fs::write(
        root.join("catalog-v001.xml"),
        CATALOG.replace("lib.ofn", "../lib.ofn"),
    )
    .unwrap();
    fs::write(
        root.join("main.ofn"),
        "Ontology(<http://example.com/main> Import(<http://example.com/lib>))",
    )
    .unwrap();
    let open = open(&root, vec![dir]);
    let main = doc(&open, "main.ofn");
    open.core
        .set_language_targets(main, TargetSide::Closure, &[], &["EL".to_owned()])
        .unwrap();
    let found = problems(&open, "project.profile-exceeded");
    let snapshot = open.core.snapshots().latest();
    let lib = snapshot
        .documents()
        .find(|d| d.path().ends_with("lib.ofn"))
        .expect("import")
        .id();
    computed_details(&open, lib);
    let el = api::language_details::LanguageGroupKey::Profile {
        profile: ProfileDto::El,
    };
    let page = open
        .core
        .language_page(lib, TargetSide::Ontology, &el, &Default::default(), 0, 10)
        .unwrap();
    let ids: Vec<_> = page
        .items
        .iter()
        .map(|item| item.location.as_ref().unwrap().axiom.unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("1 axiom is beyond"),
        "one imported axiom counted multiple times: {found:?}"
    );
}

#[test]
fn language_page_pairs_the_replaced_axiom_with_its_current_violation() {
    use api::edit::{FieldEditDto, FieldTarget, FieldValueDto};
    use api::language::TargetSide;
    use api::language_details::LanguageGroupKey;
    let text = INVERSE.replace(
        "SubClassOf(:A ObjectAllValuesFrom(ObjectInverseOf(:p) :A))",
        "",
    );
    let open = project(&[("inv.ofn", &text)]);
    let doc = doc(&open, "inv.ofn");
    let group = LanguageGroupKey::Profile {
        profile: ProfileDto::El,
    };
    let page = || {
        open.core
            .language_page(
                doc,
                TargetSide::Ontology,
                &group,
                &Default::default(),
                0,
                10,
            )
            .unwrap()
    };
    let before = computed_details(&open, doc);
    let initial = page();
    assert_eq!(initial.total, 1);
    let id = initial.items[0].row.as_ref().unwrap().id;
    let change = open
        .core
        .edit_field(FieldEditDto {
            expected: before.revision,
            target: FieldTarget::Row {
                id,
                annotation: None,
                subject: Some("http://example.com/A".into()),
            },
            value: FieldValueDto::Text {
                text: "inverse p some A".into(),
            },
        })
        .unwrap();
    let first = page();
    let ready = computed_details(&open, doc);
    let last = page();
    assert_eq!(ready.revision, change.revision);
    assert_eq!(last.total, 1);
    assert_ne!(initial.items[0].message, last.items[0].message);
    if first.revision == ready.revision && !first.items.is_empty() {
        assert_eq!(first.items[0].row, last.items[0].row);
        assert_eq!(
            first.items[0].message, last.items[0].message,
            "new axiom paired with the old violation"
        );
    }
}

/// The items the Language window shows take the names of now while they are computed again; an axiom that states
/// something else, or is gone, gives none.
#[test]
fn shown_axioms_take_new_names_only_while_they_state_the_same() {
    use api::edit::{FieldEditDto, FieldTarget, FieldValueDto};
    use api::language::TargetSide;
    use api::language_details::{AxiomMark, LanguageGroupKey};
    let open = project(&[("inv.ofn", INVERSE)]);
    let inv = doc(&open, "inv.ofn");
    let details = computed_details(&open, inv);
    let key = LanguageGroupKey::Profile {
        profile: ProfileDto::El,
    };
    let page = open
        .core
        .language_page(inv, TargetSide::Ontology, &key, &Default::default(), 0, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut marks: Vec<AxiomMark> = page
        .items
        .iter()
        .filter_map(|item| {
            Some(AxiomMark {
                id: item.row.as_ref()?.id,
                mark: item.mark.clone()?,
            })
        })
        .collect();
    // An axiom can break the profile in more than one way.
    marks.dedup();
    assert_eq!(marks.len(), 2, "{page:?}");
    let now = || {
        let now = open
            .core
            .language_axioms_now(&marks)
            .unwrap_or_else(|e| panic!("{e}"));
        let texts: Vec<Option<String>> = now
            .axioms
            .iter()
            .map(|axiom| {
                let tokens = &axiom.as_ref()?.row.tokens;
                Some(tokens.iter().map(|t| t.text()).collect())
            })
            .collect();
        (now.revision, texts)
    };
    let run = |label: &'static str, expected, commands| {
        open.core
            .execute(TransactionDto {
                label: api::foreign(label),
                expected,
                commands,
            })
            .unwrap_or_else(|e| panic!("{e}"))
            .revision
    };
    let (_, before) = now();
    let both = run(
        "Name the prefix",
        details.revision,
        vec![CommandDto::SetPrefix {
            doc: inv.into(),
            prefix: "ex".to_owned(),
            namespace: "http://example.com/".to_owned(),
        }],
    );
    let named = run(
        "Remove the default prefix",
        both,
        vec![CommandDto::RemovePrefix {
            doc: inv.into(),
            prefix: String::new(),
        }],
    );
    // At once, however far the computing is.
    let (revision, after) = now();
    assert_eq!(revision, named);
    assert_ne!(before, after);
    assert!(
        after
            .iter()
            .all(|text| text.as_ref().is_some_and(|text| text.contains("ex:A"))),
        "{after:?}"
    );
    // The first states something else under the same key, the second goes.
    let edited = open
        .core
        .edit_field(FieldEditDto {
            expected: named,
            target: FieldTarget::Row {
                id: marks[0].id,
                annotation: None,
                subject: Some("http://example.com/A".into()),
            },
            value: FieldValueDto::Text {
                text: "ex:p some ex:A".into(),
            },
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let (_, one) = now();
    assert_eq!(one[0], None, "a changed axiom under an old sentence");
    assert_eq!(one[1], after[1]);
    run(
        "Remove",
        edited.revision,
        vec![CommandDto::RemoveComponent { id: marks[1].id }],
    );
    assert_eq!(now().1, [None, None]);
}

const TARGETS: &str = "language.target";

const OTHER: &str = "Ontology(<http://example.com/other>)";

/// The change of the targets of `file` in the settings; none on both sides remove its entry.
fn of_targets(file: &str, ontology: &[&str], closure: &[&str]) -> api::SettingChangeDto {
    of_sides(file, Some(ontology), Some(closure))
}

/// As [`of_targets`], a side that is `None` stays as it is.
fn of_sides(
    file: &str,
    ontology: Option<&[&str]>,
    closure: Option<&[&str]>,
) -> api::SettingChangeDto {
    let texts =
        |of: Option<&[&str]>| of.map(|of| of.iter().map(|text| (*text).to_owned()).collect());
    api::SettingChangeDto {
        layer: api::SettingLayer::Project,
        key: TARGETS.to_owned(),
        entry: Some(file.to_owned()),
        value: Some(api::SettingValueDto::Targets {
            ontology: texts(ontology),
            closure: texts(closure),
        }),
    }
}

fn change(open: &Open, changes: Vec<api::SettingChangeDto>) -> Result<(), api::ApiError> {
    open.core
        .change_settings(Some(&open.info.root), changes, &[])
        .map(|_| ())
}

/// A file with the targets of its ontology and closure, and what is wrong with the entry.
type ShownTargets = (String, Vec<String>, Vec<String>, Option<String>);

/// The targets as the settings dialog shows them.
fn shown_targets(open: &Open) -> Vec<ShownTargets> {
    let state = open.core.settings_state();
    let option = state.options.iter().find(|o| o.key == TARGETS).unwrap();
    option
        .entries
        .iter()
        .map(|entry| {
            let api::SettingValueDto::Targets { ontology, closure } = entry.value.clone() else {
                panic!("{entry:?}");
            };
            let why = option
                .problems
                .iter()
                .find(|problem| problem.entry.as_ref() == Some(&entry.name))
                .map(|problem| problem.message.id.to_string());
            let shown = |side: Option<Vec<String>>| side.unwrap_or_else(|| panic!("{entry:?}"));
            (entry.name.clone(), shown(ontology), shown(closure), why)
        })
        .collect()
}

/// The documents whose language the views are told to have changed, once for each event, until no more come.
fn told(open: &Open) -> Vec<api::dto::DocIdDto> {
    let start = Instant::now();
    let mut told = Vec::new();
    let mut last = start;
    let waiting = |told: &[_], last: Instant| match told {
        [] => start.elapsed() < Duration::from_secs(10),
        _ => last.elapsed() < Duration::from_secs(1),
    };
    while waiting(&told, last) {
        if let Ok(Event::LanguageChanged(changed)) =
            open.events.recv_timeout(Duration::from_millis(100))
        {
            told.push(changed.doc);
            last = Instant::now();
        }
    }
    told
}

/// Nothing computes and no event is left of what was before.
fn quiet(open: &Open, docs: &[DocId]) {
    for doc in docs {
        settled(open, *doc);
    }
    problems(open, "project.profile-exceeded");
    while open.events.recv_timeout(Duration::from_millis(500)).is_ok() {}
}

/// Whoever changes the targets, the views and the problems follow.
#[test]
fn targets_set_in_the_settings_check_the_ontology() {
    let open = project(&[("inv.ofn", INVERSE), ("other.ofn", OTHER)]);
    let docs = ["inv.ofn", "other.ofn"].map(|file| doc(&open, file));
    let inv = docs[0].into();
    let exceeded = |open: &Open| problems(open, "project.profile-exceeded").len();
    assert_eq!(exceeded(&open), 0);
    quiet(&open, &docs);

    change(&open, vec![of_targets("inv.ofn", &["ALC", "RL"], &[])]).unwrap();
    assert_eq!(told(&open), [inv], "of the change");
    assert_eq!(
        shown_targets(&open),
        [(
            "inv.ofn".to_owned(),
            vec!["RL".to_owned(), "ALC".to_owned()],
            vec![],
            None
        )]
    );
    assert!(exceeded(&open) > 0);
    quiet(&open, &docs);

    open.core.undo().unwrap();
    assert_eq!(told(&open), [inv], "of the undo");
    assert_eq!(exceeded(&open), 0);
    assert!(shown_targets(&open).is_empty());
}

#[test]
fn a_second_logic_is_refused() {
    let open = project(&[("inv.ofn", INVERSE)]);
    let refused = |file: &str, ontology: &[&str], closure: &[&str]| {
        change(&open, vec![of_targets(file, ontology, closure)])
            .err()
            .map(|err| err.message().id.to_string())
            .unwrap_or_else(|| panic!("{file} {ontology:?} {closure:?} is set"))
    };
    assert_eq!(
        refused("inv.ofn", &["ALC", "SHIQ"], &[]),
        "error-targets-with"
    );
    assert_eq!(refused("inv.ofn", &["EL"], &["ALX"]), "target-no-name");
    assert_eq!(refused("../inv.ofn", &["EL"], &[]), "error-outside-project");
    assert!(!open.info.root.join(".noesis/settings.toml").exists());
}

/// Entries that do not apply are listed with the reason and can be removed, whatever is wrong with them.
#[test]
fn targets_of_a_missing_file_can_be_removed() {
    let settings = "[[language.target]]\nfile = \"gone.ofn\"\nontology = \"ALC\"\n\n\
        [[language.target]]\nfile = \"../beside.ofn\"\n\n\
        [[language.target]]\nfile = \"inv.ofn\"\nontology = \"ALX\"\nclosure = \"EL\"\n";
    let open = project(&[("inv.ofn", INVERSE), (".noesis/settings.toml", settings)]);
    let found = shown_targets(&open);
    let why: Vec<Option<&str>> = found.iter().map(|(_, _, _, why)| why.as_deref()).collect();
    assert_eq!(
        why,
        [
            Some("target-no-file"),
            Some("target-no-file"),
            Some("target-no-name")
        ]
    );
    assert_eq!(found[2].1, ["ALX"], "as it is written, to correct it");
    let file = open.info.root.join(".noesis/settings.toml");
    for (name, ..) in &found {
        let removed = api::SettingChangeDto {
            value: None,
            ..of_targets(name, &[], &[])
        };
        change(&open, vec![removed]).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            shown_targets(&open).iter().all(|(left, ..)| left != name),
            "{name}: {}",
            fs::read_to_string(&file).unwrap()
        );
    }
    assert!(shown_targets(&open).is_empty());
    for _ in &found {
        open.core.undo().unwrap();
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), settings);
}

/// Both sides and another option are one step; what is not changed stays as it is written.
#[test]
fn targets_of_both_sides_change_in_one_step() {
    let settings = "version = 1\n\n[[language.target]]\nfile = \"other.ofn\" # theirs\nclosure = [\"DL\"]\n\n\
        [[language.target]]\nfile = \"inv.ofn\"\n# until spring\nontology = [ \" EL\" ] # simple\n";
    let open = project(&[
        ("inv.ofn", INVERSE),
        ("other.ofn", OTHER),
        (".noesis/settings.toml", settings),
    ]);
    let file = open.info.root.join(".noesis/settings.toml");
    let name = api::SettingChangeDto {
        layer: api::SettingLayer::Project,
        key: "project.name".to_owned(),
        entry: None,
        value: Some(api::SettingValueDto::Text("Inverse".to_owned())),
    };
    change(
        &open,
        vec![of_targets("inv.ofn", &["EL"], &["SHIQ", "DL"]), name],
    )
    .unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(
        written.contains("# until spring\nontology = [ \" EL\" ] # simple\n"),
        "{written}"
    );
    assert!(
        written.contains("closure = [\"DL\", \"SHIQ\"]"),
        "{written}"
    );
    assert!(
        written.contains("# theirs\nclosure = [\"DL\"]"),
        "{written}"
    );
    assert!(written.contains("name = \"Inverse\""), "{written}");
    open.core.undo().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), settings);
    assert!(open.core.undo_state().unwrap().undo.is_none());

    change(&open, vec![of_targets("inv.ofn", &["QL"], &["EL"])]).unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(
        written.contains("# until spring\nontology = \"QL\" # simple\n"),
        "{written}"
    );
}

#[test]
fn targets_taken_back_tell_the_views() {
    use api::language::TargetSide;
    let open = project(&[("inv.ofn", INVERSE), ("other.ofn", OTHER)]);
    let docs = ["inv.ofn", "other.ofn"].map(|file| doc(&open, file));
    let inv = docs[0];
    quiet(&open, &docs);
    open.core
        .set_language_targets(inv, TargetSide::Ontology, &[], &["ALC".to_owned()])
        .unwrap();
    assert_eq!(told(&open), [inv.into()], "of the change");
    quiet(&open, &docs);
    open.core.undo().unwrap();
    assert_eq!(told(&open), [inv.into()], "of the undo");
}

/// Targets another program writes into the settings file tell the views like those set here, and only of the ontologies
/// they are for.
#[test]
fn targets_written_elsewhere_tell_the_views() {
    let entry = |file: &str, ontology: &str| {
        format!("[[language.target]]\nfile = \"{file}\"\nontology = \"{ontology}\"\n\n")
    };
    let other = entry("other.ofn", "EL");
    let files = [
        ("inv.ofn", INVERSE),
        ("other.ofn", OTHER),
        (".noesis/settings.toml", &other),
    ];
    let open = project_with(&files, true);
    let docs = ["inv.ofn", "other.ofn"].map(|file| doc(&open, file));
    let inv = docs[0];
    assert!(problems(&open, "project.profile-exceeded").is_empty());
    quiet(&open, &docs);
    let file = open.info.root.join(".noesis/settings.toml");
    fs::write(&file, format!("{other}{}", entry("inv.ofn", "ALC"))).unwrap();
    assert_eq!(told(&open), [inv.into()], "written");
    assert_eq!(problems(&open, "project.profile-exceeded").len(), 1);
    assert_eq!(settled(&open, inv).document_targets[0].text, "ALC");
    quiet(&open, &docs);
    fs::write(&file, &other).unwrap();
    assert_eq!(told(&open), [inv.into()], "taken out");
    assert!(problems(&open, "project.profile-exceeded").is_empty());
}

/// Setting one side leaves the other as the file has it by now; removing the entry takes both.
#[test]
fn a_side_of_the_targets_changed_elsewhere_stays_when_the_other_is_set() {
    let settings = |closure: &str| {
        format!(
            "version = 1\n\n[[language.target]]\nfile = \"inv.ofn\"\nontology = \"EL\"\nclosure = {closure}\n"
        )
    };
    let open = project(&[
        ("inv.ofn", INVERSE),
        (".noesis/settings.toml", &settings("\"DL\"")),
    ]);
    let file = open.info.root.join(".noesis/settings.toml");
    let read = || fs::read_to_string(&file).unwrap();
    fs::write(&file, settings("[ \"RL\" ] # theirs")).unwrap();
    change(&open, vec![of_sides("inv.ofn", Some(&["QL"]), None)]).unwrap();
    let ql = settings("[ \"RL\" ] # theirs").replace("\"EL\"", "\"QL\"");
    assert_eq!(read(), ql);
    // None on one side clears that side alone.
    change(&open, vec![of_sides("inv.ofn", Some(&[]), None)]).unwrap();
    assert_eq!(read(), ql.replace("ontology = \"QL\"\n", ""));
    open.core.undo().unwrap();
    change(&open, vec![of_sides("inv.ofn", None, Some(&["EL"]))]).unwrap();
    assert!(
        read().contains("ontology = \"QL\"\nclosure = \"EL\" # theirs"),
        "{}",
        read()
    );
    change(&open, vec![of_sides("inv.ofn", None, None)]).unwrap();
    assert!(
        read().contains("ontology = \"QL\"\nclosure = \"EL\" # theirs"),
        "{}",
        read()
    );
    let removed = api::SettingChangeDto {
        value: None,
        ..of_sides("inv.ofn", None, None)
    };
    change(&open, vec![removed]).unwrap();
    assert!(!read().contains("inv.ofn"), "{}", read());
}
