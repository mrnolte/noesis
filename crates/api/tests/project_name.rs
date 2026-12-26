//! The project's display name: read from `.noesis/settings.toml`, renamed through the
//! core, changed on disk (e.g. by `git pull`); the folder name without one; a single file has none of its own.

use std::fs;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use api::{ApiError, Core, Event, OpenOptions, ProjectInfo};
use camino::{Utf8Path, Utf8PathBuf};

const ONTOLOGY: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://e/main> a owl:Ontology .
";

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

/// A temporary folder with `acme/main.ttl`.
struct Fixture {
    _dir: tempfile::TempDir,
    project: Utf8PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let path = api::absolute_path(&path).unwrap_or_else(|e| panic!("{e}"));
    let project = path.join("acme");
    fs::create_dir_all(&project).unwrap_or_else(|e| panic!("{e}"));
    fs::write(project.join("main.ttl"), ONTOLOGY).unwrap_or_else(|e| panic!("{e}"));
    Fixture { _dir: dir, project }
}

fn settings(project: &Utf8Path) -> Utf8PathBuf {
    project.join(".noesis/settings.toml")
}

fn write_settings(project: &Utf8Path, text: &str) {
    fs::create_dir_all(project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(settings(project), text).unwrap_or_else(|e| panic!("{e}"));
}

fn open(target: &Utf8Path, watch: bool) -> (Core, ProjectInfo, Receiver<Event>) {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    let info = core
        .open_project(
            target,
            &OpenOptions {
                offline: true,
                cache: Some(target.with_file_name("cache")),
                watch,
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    (core, info, events)
}

/// Waits for the event `ProjectRenamed` with `name`.
fn renamed(events: &Receiver<Event>, name: &str) -> bool {
    let end = Instant::now() + GUARD;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(Event::ProjectRenamed(event)) = events.recv_timeout(left)
            && event.name == name
        {
            return true;
        }
    }
    false
}

#[test]
fn project_info_has_display_name() {
    let f = fixture();
    let (core, info, _) = open(&f.project, false);
    assert_eq!(info.name, "acme");
    assert!(info.has_settings);
    drop(core);
    write_settings(&f.project, "[project]\nname = \"Acme Manufacturing\"\n");
    let (core, info, _) = open(&f.project, false);
    assert_eq!(info.name, "Acme Manufacturing");
    assert_eq!(
        core.project_info().unwrap_or_else(|e| panic!("{e}")).name,
        "Acme Manufacturing"
    );
    assert_eq!(api::project_display_name(&f.project), "Acme Manufacturing");
}

#[test]
fn rename_writes_settings_and_tells() {
    let f = fixture();
    let (core, _, events) = open(&f.project, false);
    let name = core
        .rename_project(Some("  Acme Manufacturing "))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(name, "Acme Manufacturing");
    assert!(renamed(&events, "Acme Manufacturing"));
    let text = fs::read_to_string(settings(&f.project)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        text,
        "version = 1\n\n[project]\nname = \"Acme Manufacturing\"\n"
    );
    // No name: the folder's again.
    let name = core.rename_project(None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(name, "acme");
    assert!(renamed(&events, "acme"));
    assert_eq!(
        core.project_info().unwrap_or_else(|e| panic!("{e}")).name,
        "acme"
    );
}

#[test]
fn single_file_rejects_project_settings() {
    use api::SuppressScope;
    use api::language::TargetSide;
    let f = fixture();
    let (core, info, _) = open(&f.project.join("main.ttl"), false);
    assert_eq!(info.name, "main.ttl");
    assert!(!info.has_settings);
    let refused = |what: &str, result: Result<(), ApiError>| {
        assert!(
            matches!(result, Err(ApiError::NoProjectSettings)),
            "{what}: {result:?}"
        );
    };
    refused("rename", core.rename_project(Some("Other")).map(drop));
    refused(
        "rule",
        core.set_diagnostic_rule("meta.no-license", false, None)
            .map(drop),
    );
    let diagnostic = core
        .check()
        .unwrap_or_else(|e| panic!("check: {e}"))
        .diagnostics
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("a problem to suppress"));
    refused(
        "suppress",
        core.suppress_diagnostic(&diagnostic.id, SuppressScope::File)
            .map(drop),
    );
    let shown = api::SuppressionDto {
        index: 0,
        rule: diagnostic.rule.to_string(),
        file: "a.ttl".to_owned(),
        at: None,
        place: api::message::foreign(""),
        stale: None,
    };
    refused(
        "unsuppress",
        core.change_settings(None, Vec::new(), &[shown]).map(drop),
    );
    let doc = info.documents[0].id;
    refused(
        "targets",
        core.set_language_targets(doc, TargetSide::Ontology, &[], &["EL".to_owned()])
            .map(drop),
    );
    assert!(
        core.suppressions()
            .unwrap_or_else(|e| panic!("{e}"))
            .is_empty()
    );
    assert!(!f.project.join(".noesis").exists());
}

#[test]
fn external_rename_emits_event() {
    let f = fixture();
    let (core, _, events) = open(&f.project, true);
    write_settings(&f.project, "[project]\nname = \"Pulled\"\n");
    assert!(renamed(&events, "Pulled"), "a name from outside");
    assert_eq!(
        core.project_info().unwrap_or_else(|e| panic!("{e}")).name,
        "Pulled"
    );
}

#[test]
fn open_task_is_named_after_the_project_setting() {
    let f = fixture();
    write_settings(&f.project, "[project]\nname = \"Acme Manufacturing\"\n");
    let (core, _, events) = open(&f.project, false);
    assert!(core.wait_for_task_events(), "task events forwarded");
    let titles: Vec<String> = events
        .try_iter()
        .filter_map(|event| match event {
            Event::TaskProgress(api::dto::TaskEventDto::Queued { status }) => {
                Some(status.title.english())
            }
            _ => None,
        })
        .collect();
    assert!(
        titles.iter().any(|t| t == "Open Acme Manufacturing"),
        "{titles:?}"
    );
    assert!(!titles.iter().any(|t| t == "Open acme"), "{titles:?}");
}
