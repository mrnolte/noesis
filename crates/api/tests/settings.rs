//! Settings in the core: read once into the project's session, changed in one way, and in effect without a restart;
//! what a settings file gets wrong shows as a problem in it.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use api::{
    Core, CoreOptions, Event, Layer, NameLangDto, NameSourceDto, OpenOptions, SettingChangeDto,
    SettingLayer, SettingValueDto, SettingsChanged, SettingsStateDto, UserSettings, options,
};
use camino::{Utf8Path, Utf8PathBuf};
#[path = "../../resolver/tests/common/mod.rs"]
mod web_common;

const ONTOLOGY: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://e/main> a owl:Ontology .
";

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

struct Fixture {
    _dir: tempfile::TempDir,
    project: Utf8PathBuf,
    user: Utf8PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let path = api::absolute_path(&path).unwrap_or_else(|e| panic!("{e}"));
    let project = path.join("acme");
    fs::create_dir_all(project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::create_dir_all(project.join("vendor")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(project.join("main.ttl"), ONTOLOGY).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        project.join("vendor/other.ttl"),
        ONTOLOGY.replace("main", "other"),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    Fixture {
        user: path.join("config/settings.toml"),
        _dir: dir,
        project,
    }
}

fn project_settings(project: &Utf8Path) -> Utf8PathBuf {
    project
        .join(api::workspace::WORKSPACE_FILE)
        .with_file_name("settings.toml")
}

fn write(path: &Utf8Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap_or(path)).unwrap_or_else(|e| panic!("{e}"));
    fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
}

fn core_with(settings: UserSettings) -> (Core, Receiver<Event>) {
    let core = Core::with(CoreOptions {
        user_settings: settings,
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    (core, events)
}

fn open(core: &Core, target: &Utf8Path, watch: bool) {
    core.open_project(
        target,
        &OpenOptions {
            offline: true,
            cache: Some(target.with_file_name("cache")),
            watch,
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{target}: {e}"));
    // Mapping the source texts changes documents too; the tests watch what the settings change.
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
}

/// The next `SettingsChanged`, or `None` if none comes within `wait`.
fn settings_changed(events: &Receiver<Event>, wait: Duration) -> Option<SettingsChanged> {
    let end = Instant::now() + wait;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(Event::SettingsChanged(event)) = events.recv_timeout(left) {
            return Some(event);
        }
    }
    None
}

/// The keys of the next `SettingsChanged`, or `None` if none comes within `wait`.
fn changed_keys(events: &Receiver<Event>, wait: Duration) -> Option<Vec<String>> {
    settings_changed(events, wait).map(|event| event.keys)
}

/// Forgets the events so far.
fn drain(events: &Receiver<Event>) {
    while events.try_recv().is_ok() {}
}

/// The rules and places of the problems of `core` in `file`.
fn problems_in(core: &Core, file: &Utf8Path) -> Vec<(String, Option<usize>)> {
    let deadline = Instant::now() + GUARD;
    loop {
        let check = core.check().unwrap_or_else(|e| panic!("{e}"));
        if !check.partial || Instant::now() > deadline {
            return check
                .diagnostics
                .iter()
                .filter(|d| d.location().is_some_and(|l| &*l.file == file))
                .map(|d| (d.rule.to_owned(), d.location().and_then(|l| l.line)))
                .collect();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn changing_a_settings_file_sends_the_changed_keys() {
    let f = fixture();
    let (core, events) = core_with(UserSettings::none());
    open(&core, &f.project, true);
    drain(&events);
    write(
        &project_settings(&f.project),
        "[write]\nread_back = false\nmissing_declarations = \"add\"\n",
    );
    assert_eq!(
        changed_keys(&events, GUARD),
        Some(vec![
            "write.missing_declarations".to_owned(),
            "write.read_back".to_owned()
        ])
    );
    assert!(!core.settings().get(&options::WRITE_READ_BACK));
}

#[test]
fn unchanged_values_send_no_event() {
    let f = fixture();
    write(
        &project_settings(&f.project),
        "[write]\nread_back = false\n",
    );
    let (core, events) = core_with(UserSettings::none());
    open(&core, &f.project, true);
    drain(&events);
    // Another form of the same values, and a comment.
    write(
        &project_settings(&f.project),
        "# ours\nwrite = { read_back = false }\n",
    );
    assert_eq!(changed_keys(&events, Duration::from_secs(2)), None);
}

#[test]
fn setting_written_through_the_core_sends_one_event_and_undoes() {
    let f = fixture();
    let (core, events) = core_with(UserSettings::none());
    open(&core, &f.project, true);
    drain(&events);
    core.set_setting(
        Layer::Project,
        options::WRITE_READ_BACK.key(),
        Some(SettingValueDto::Bool(false)),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        changed_keys(&events, GUARD),
        Some(vec!["write.read_back".to_owned()])
    );
    // The watcher sees the same file: it changes nothing more.
    assert_eq!(changed_keys(&events, Duration::from_secs(2)), None);
    assert!(!core.settings().get(&options::WRITE_READ_BACK));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        changed_keys(&events, GUARD),
        Some(vec!["write.read_back".to_owned()])
    );
    assert!(core.settings().get(&options::WRITE_READ_BACK));
    // A value of another kind, a layer the option does not allow, no option: refused.
    for (layer, key, value) in [
        (
            Layer::Project,
            "write.read_back",
            SettingValueDto::Text("no".to_owned()),
        ),
        (
            Layer::Project,
            "windows.unsaved_on_close",
            SettingValueDto::Text("each_window".to_owned()),
        ),
        (Layer::Project, "write.nothing", SettingValueDto::Bool(true)),
    ] {
        assert!(core.set_setting(layer, key, Some(value)).is_err(), "{key}");
    }
}

#[test]
fn an_option_set_while_another_changes_the_file_keeps_their_change() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let file = project_settings(&f.project);
    write(&file, "# ours\n[load]\nmap_read_only_on_demand = false\n");
    let planned = tasks::pause::hold("settings.planned");
    let setting = {
        let core = core.clone();
        std::thread::spawn(move || {
            core.set_setting(
                Layer::Project,
                options::WRITE_READ_BACK.key(),
                Some(SettingValueDto::Bool(false)),
            )
        })
    };
    assert!(planned.reached(GUARD));
    // Someone else changes another option between planning and writing.
    let theirs =
        "# ours\n[load]\nmap_read_only_on_demand = false\n\n[project]\nname = \"Theirs\"\n";
    write(&file, theirs);
    planned.release();
    setting
        .join()
        .unwrap_or_else(|_| panic!("setting panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    let text = fs::read_to_string(&file).unwrap_or_default();
    assert!(text.contains("name = \"Theirs\""), "{text}");
    assert!(text.contains("read_back = false"), "{text}");
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), theirs);
}

#[test]
fn undoing_a_new_settings_file_keeps_a_change_made_to_it_since() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let file = project_settings(&f.project);
    assert!(!file.exists());
    core.set_setting(
        Layer::Project,
        options::WRITE_READ_BACK.key(),
        Some(SettingValueDto::Bool(false)),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let theirs = format!(
        "{}[project]\nname = \"Theirs\"\n",
        fs::read_to_string(&file).unwrap_or_default()
    );
    write(&file, &theirs);
    assert!(matches!(core.undo(), Err(api::ApiError::Conflict(_))));
    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), theirs);
}

#[test]
fn undoing_a_setting_over_a_change_made_after_its_check_keeps_their_change() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let file = project_settings(&f.project);
    write(&file, "# ours\n");
    core.set_setting(
        Layer::Project,
        options::WRITE_READ_BACK.key(),
        Some(SettingValueDto::Bool(false)),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let checked = tasks::pause::hold("file_step.checked");
    let undo = {
        let core = core.clone();
        std::thread::spawn(move || core.undo())
    };
    assert!(checked.reached(GUARD));
    // Someone else changes the file after the step looked at it, before it is written.
    let theirs = format!(
        "{}[project]\nname = \"Theirs\"\n",
        fs::read_to_string(&file).unwrap_or_default()
    );
    write(&file, &theirs);
    checked.release();
    let undone = undo.join().unwrap_or_else(|_| panic!("undo panicked"));
    assert!(
        matches!(undone, Err(api::ApiError::Conflict(_))),
        "{undone:?}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), theirs);
}

#[test]
fn a_user_option_set_while_another_changes_the_file_keeps_their_change() {
    let f = fixture();
    let user = UserSettings::at(f.user.clone());
    write(&f.user, "# mine\n");
    let planned = tasks::pause::hold("user_settings.planned");
    let setting = {
        let user = user.clone();
        std::thread::spawn(move || {
            user.set_value("popups.tooltip", Some(SettingValueDto::Int(1234)))
        })
    };
    assert!(planned.reached(GUARD));
    // Someone else changes another option in the file between planning and writing.
    let theirs = "# mine\n[popups]\nhover_open = 4321\n";
    write(&f.user, theirs);
    planned.release();
    setting
        .join()
        .unwrap_or_else(|_| panic!("setting panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    let text = fs::read_to_string(&f.user).unwrap_or_default();
    assert!(text.contains("hover_open = 4321"), "{text}");
    assert!(text.contains("tooltip = 1234"), "{text}");
    let ui = UserSettings::at(f.user.clone()).ui();
    assert_eq!((ui.hover_open_ms, ui.tooltip_ms), (4321, 1234));
}

#[test]
fn a_user_option_changed_by_another_on_every_try_gives_up_and_keeps_their_change() {
    let f = fixture();
    let user = UserSettings::at(f.user.clone());
    write(&f.user, "# mine\n");
    let holds: Vec<_> = (0..3)
        .map(|_| tasks::pause::hold("user_settings.planned"))
        .collect();
    let setting = {
        let user = user.clone();
        std::thread::spawn(move || {
            user.set_value("popups.tooltip", Some(SettingValueDto::Int(1234)))
        })
    };
    let mut theirs = String::new();
    for (round, planned) in holds.into_iter().enumerate() {
        assert!(planned.reached(GUARD), "round {round}");
        theirs = format!("# mine\n[popups]\nhover_open = {}\n", 4000 + round);
        write(&f.user, &theirs);
        planned.release();
    }
    let result = setting
        .join()
        .unwrap_or_else(|_| panic!("setting panicked"));
    assert!(
        matches!(result, Err(api::ApiError::Conflict(_))),
        "{result:?}"
    );
    assert_eq!(fs::read_to_string(&f.user).unwrap_or_default(), theirs);
}

#[test]
fn user_settings_written_by_one_core_reach_another() {
    let f = fixture();
    let user = UserSettings::at(f.user.clone());
    user.watch();
    let (first, _) = core_with(user.clone());
    let (second, events) = core_with(user);
    open(&first, &f.project, false);
    open(&second, &f.project, false);
    drain(&events);
    first
        .set_setting(
            Layer::User,
            options::WRITE_MISSING_DECLARATIONS.key(),
            Some(SettingValueDto::Text("add".to_owned())),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        changed_keys(&events, GUARD),
        Some(vec!["write.missing_declarations".to_owned()])
    );
    assert_eq!(
        second.settings().get(&options::WRITE_MISSING_DECLARATIONS),
        api::options::MissingDeclarations::Add
    );
    // On disk, as another program writes it: the watcher reads it.
    write(&f.user, "[write]\nmissing_declarations = \"ask\"\n");
    assert_eq!(
        changed_keys(&events, GUARD),
        Some(vec!["write.missing_declarations".to_owned()])
    );
}

#[test]
fn invalid_settings_appear_as_problems_in_their_file() {
    let f = fixture();
    write(&f.user, "[write]\nreed_back = false\n");
    let settings = project_settings(&f.project);
    write(&settings, "[write]\nread_back = \"no\"\n");
    let (core, events) = core_with(UserSettings::at(f.user.clone()));
    open(&core, &f.project, true);
    assert_eq!(
        problems_in(&core, &settings),
        [("settings.invalid".to_owned(), Some(2))]
    );
    assert_eq!(
        problems_in(&core, &f.user),
        [("settings.unknown".to_owned(), Some(2))]
    );
    assert!(
        core.settings().get(&options::WRITE_READ_BACK),
        "the default"
    );
    // Fixed on disk: the problem goes.
    drain(&events);
    write(&settings, "[write]\nread_back = true\n");
    let end = Instant::now() + GUARD;
    while !problems_in(&core, &settings).is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(problems_in(&core, &settings).is_empty());
}

/// Whether a `ModelChanged` that changed documents came, of the events so far.
fn documents_changed(events: &Receiver<Event>) -> bool {
    events.try_iter().any(
        |event| matches!(event, Event::ModelChanged(changed) if !changed.changed_docs.is_empty()),
    )
}

#[test]
fn only_options_that_need_it_reload_the_project() {
    let f = fixture();
    let (core, events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    // Changed on disk, unseen: only loading again reads it.
    write(
        &f.project.join("main.ttl"),
        &format!("{ONTOLOGY}<http://e/A> a owl:Class .\n"),
    );
    drain(&events);
    core.set_setting(
        Layer::Project,
        options::WRITE_READ_BACK.key(),
        Some(SettingValueDto::Bool(false)),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(!documents_changed(&events), "nothing is loaded again");
    // Excluding a file loads the project again without it.
    core.set_setting(
        Layer::Project,
        options::PROJECT_EXCLUDE.key(),
        Some(SettingValueDto::List(vec!["vendor/other.ttl".to_owned()])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(documents_changed(&events), "loaded again");
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    assert!(
        info.documents.iter().all(|d| !d.key.ends_with("other.ttl")),
        "{:?}",
        info.documents.iter().map(|d| &d.key).collect::<Vec<_>>()
    );
}

#[test]
fn locked_files_are_read_only() {
    let f = fixture();
    write(
        &project_settings(&f.project),
        "[project]\nlocked = [\"vendor\"]\n",
    );
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let editable = |name: &str| {
        let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
        let doc = info
            .documents
            .iter()
            .find(|d| d.key.ends_with(name))
            .unwrap_or_else(|| panic!("{name}"))
            .id;
        core.snapshots()
            .latest()
            .document(doc)
            .map(|d| d.editable())
            .unwrap_or_else(|| panic!("{name}"))
    };
    assert!(editable("other.ttl").contains(model::ReadOnlyReason::LockedBySetting));
    assert!(editable("main.ttl").is_editable());
    // Unlocked without a restart; locked again by its file name.
    core.set_setting(Layer::Project, options::PROJECT_LOCKED.key(), None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(editable("other.ttl").is_editable());
    core.set_setting(
        Layer::ProjectLocal,
        options::PROJECT_LOCKED.key(),
        Some(SettingValueDto::List(vec!["main.ttl".to_owned()])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(editable("main.ttl").contains(model::ReadOnlyReason::LockedBySetting));
    let ignore = fs::read_to_string(f.project.join(".noesis/.gitignore")).unwrap_or_default();
    assert!(ignore.contains("settings.local.toml"), "{ignore}");
}

#[test]
fn settings_of_a_closed_project_do_not_reach_the_next() {
    let f = fixture();
    write(
        &project_settings(&f.project),
        "[write]\nread_back = false\n",
    );
    let other = f.project.with_file_name("other");
    write(&other.join("main.ttl"), ONTOLOGY);
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    assert!(!core.settings().get(&options::WRITE_READ_BACK));
    core.close_project(&api::CloseOptions {
        discard_unsaved: true,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        core.settings().get(&options::WRITE_READ_BACK),
        "no project: defaults"
    );
    open(&core, &other, false);
    assert!(core.settings().get(&options::WRITE_READ_BACK));
    assert_eq!(
        core.settings().origin(&options::WRITE_READ_BACK),
        Layer::Default
    );
}

#[test]
fn project_without_user_settings_reads_no_user_file() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    assert!(core.settings().user().is_none());
    assert!(
        core.set_setting(
            Layer::User,
            options::WRITE_READ_BACK.key(),
            Some(SettingValueDto::Bool(false))
        )
        .is_err()
    );
}

/// The subjects of the problems `missing-label` of `core`, by the end of their message.
fn missing_labels(core: &Core) -> Vec<String> {
    let deadline = Instant::now() + GUARD;
    loop {
        let check = core.check().unwrap_or_else(|e| panic!("{e}"));
        if !check.partial || Instant::now() > deadline {
            let mut found: Vec<String> = check
                .diagnostics
                .iter()
                .filter(|d| d.rule == "annotation.missing-label")
                .map(|d| format!("{:?}", d.message))
                .collect();
            found.sort();
            return found;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn label_rules_follow_the_rendering_names() {
    let f = fixture();
    write(
        &f.project.join("main.ttl"),
        &format!(
            "{ONTOLOGY}@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
             <http://e/name> a owl:AnnotationProperty .\n\
             <http://e/Named> a owl:Class ; <http://e/name> \"Named\" .\n\
             <http://e/Labelled> a owl:Class ; rdfs:label \"Labelled\" .\n"
        ),
    );
    write(
        &project_settings(&f.project),
        "[rendering]\nnames = [\"<http://e/name>\", \"fragment\"]\n[diagnostics.rules]\n\"annotation.missing-label\" = true\n",
    );
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let missing = missing_labels(&core);
    assert!(
        missing.len() == 1 && missing[0].contains("Labelled"),
        "the property the names come from counts: {missing:?}"
    );
    core.set_setting(Layer::Project, options::RENDERING_NAMES.key(), None)
        .unwrap_or_else(|e| panic!("{e}"));
    let missing = missing_labels(&core);
    assert!(
        missing.len() == 1 && missing[0].contains("Named"),
        "by default rdfs:label counts: {missing:?}"
    );
}

#[test]
fn schema_export_is_current() {
    let schema =
        serde_json::to_string_pretty(&api::settings_schema()).unwrap_or_else(|e| panic!("{e}"));
    insta::assert_snapshot!(schema);
}

#[test]
fn rules_export_is_current() {
    let rules =
        serde_json::to_string_pretty(&api::rule_catalog()).unwrap_or_else(|e| panic!("{e}"));
    insta::assert_snapshot!(rules);
}

#[test]
fn pages_export_is_current() {
    let pages =
        serde_json::to_string_pretty(&api::settings_pages()).unwrap_or_else(|e| panic!("{e}"));
    insta::assert_snapshot!(pages);
}

fn set_user(core: &Core, key: &str, value: Option<SettingValueDto>) {
    core.set_setting(Layer::User, key, value)
        .unwrap_or_else(|e| panic!("{key}: {e}"));
}

fn undo_len(core: &Core) -> usize {
    core.undo_state().unwrap_or_else(|e| panic!("{e}")).undo_len
}

#[test]
fn undo_depth_follows_the_setting() {
    let f = fixture();
    let (core, events) = core_with(UserSettings::at(f.user.clone()));
    // Without a project, too.
    set_user(
        &core,
        options::EDITOR_UNDO_DEPTH.key(),
        Some(SettingValueDto::Int(2)),
    );
    assert_eq!(
        changed_keys(&events, GUARD),
        Some(vec!["editor.undo_depth".to_owned()])
    );
    open(&core, &f.project, false);
    for name in ["One", "Two", "Three"] {
        core.rename_project(Some(name))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert_eq!(undo_len(&core), 2);
    set_user(
        &core,
        options::EDITOR_UNDO_DEPTH.key(),
        Some(SettingValueDto::Int(1)),
    );
    assert_eq!(undo_len(&core), 1);
    set_user(&core, options::EDITOR_UNDO_DEPTH.key(), None);
    for name in ["Four", "Five"] {
        core.rename_project(Some(name))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert_eq!(undo_len(&core), 3);
}

#[test]
fn idle_follows_the_setting() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    assert_eq!(core.task_idle(), options::TASKS_IDLE.default_value());
    set_user(
        &core,
        options::TASKS_IDLE.key(),
        Some(SettingValueDto::Int(40)),
    );
    assert_eq!(core.task_idle(), Duration::from_millis(40));
    open(&core, &f.project, false);
    set_user(
        &core,
        options::TASKS_IDLE.key(),
        Some(SettingValueDto::Int(900)),
    );
    assert_eq!(core.task_idle(), Duration::from_millis(900));
    core.close_project(&api::CloseOptions {
        discard_unsaved: true,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(core.task_idle(), Duration::from_millis(900));
}

#[test]
fn pushed_values_apply_when_the_core_starts() {
    let f = fixture();
    write(&f.user, "[tasks]\nidle = 70\n\n[editor]\nundo_depth = 1\n");
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    assert_eq!(core.task_idle(), Duration::from_millis(70));
    open(&core, &f.project, false);
    for name in ["One", "Two"] {
        core.rename_project(Some(name))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert_eq!(undo_len(&core), 1);
}

#[test]
fn user_change_without_project_sends_settings_changed() {
    let f = fixture();
    let (core, events) = core_with(UserSettings::at(f.user.clone()));
    set_user(
        &core,
        options::WRITE_READ_BACK.key(),
        Some(SettingValueDto::Bool(false)),
    );
    assert_eq!(
        changed_keys(&events, GUARD),
        Some(vec!["write.read_back".to_owned()])
    );
    assert!(!core.settings().get(&options::WRITE_READ_BACK));
}

#[test]
fn defaults_of_the_parts_are_the_schema_defaults() {
    // The parts that do not read settings keep a default of their own for use outside the core.
    assert_eq!(
        options::EDITOR_UNDO_DEPTH.default_value() as usize,
        commands::DEFAULT_UNDO_DEPTH
    );
    assert_eq!(options::TASKS_IDLE.default_value(), tasks::DEFAULT_IDLE);
    assert_eq!(
        options::CACHE_TIMEOUT.default_value(),
        resolver::DEFAULT_TIMEOUT
    );
    assert_eq!(
        Duration::from_secs(u64::from(options::CACHE_MAX_AGE_DAYS.default_value()) * 24 * 60 * 60),
        resolver::DEFAULT_MAX_AGE
    );
}

#[test]
fn closing_leaves_the_user_settings_in_effect() {
    let f = fixture();
    write(
        &project_settings(&f.project),
        "[write]\nread_back = false\n",
    );
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    open(&core, &f.project, false);
    assert!(!core.settings().get(&options::WRITE_READ_BACK));
    core.close_project(&api::CloseOptions {
        discard_unsaved: true,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(core.settings().get(&options::WRITE_READ_BACK));
    assert!(core.settings().project().is_none());
}

/// A web server that answers every request with an ontology named by its URL.
fn ontology_server() -> testkit::http::Server {
    testkit::http::Server::start(|request| {
        let host = request.headers.get("host").cloned().unwrap_or_default();
        testkit::http::Reply::ok(
            "text/turtle",
            &web_common::ontology(&format!("http://{host}{}", request.path), &[]),
        )
    })
}

/// The requests `server` had for `path`.
fn requests(server: &testkit::http::Server, path: &str) -> usize {
    server.requests().iter().filter(|r| r.path == path).count()
}

/// Writes `main.ttl` importing `imports`.
fn import(project: &Utf8Path, imports: &[&str]) {
    write(
        &project.join("main.ttl"),
        &web_common::ontology("http://e/main", imports),
    );
}

/// The user settings of `f` with the cache in its folder and `more` besides. The folder is a TOML literal string:
/// backslashes stay as they are.
fn web_user(f: &Fixture, more: &str) {
    let cache = f.project.with_file_name("web-cache");
    assert!(!cache.as_str().contains('\''), "{cache}");
    write(&f.user, &format!("[cache]\nfolder = '{cache}'\n{more}"));
}

/// Opens `target` as the app does: offline and timeout as the settings say.
fn open_as_the_app(core: &Core, target: &Utf8Path) {
    core.open_project(target, &OpenOptions::default())
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
}

fn loaded(core: &Core, iri: &str) -> bool {
    let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
    info.documents
        .iter()
        .any(|d| matches!(&d.origin, api::Origin::Web { iri: web, .. } if web == iri))
}

fn go_online(core: &Core, online: bool) {
    set_user(
        core,
        options::CACHE_OFFLINE.key(),
        Some(SettingValueDto::Bool(!online)),
    );
}

#[test]
fn offline_setting_makes_no_request() {
    let f = fixture();
    let server = ontology_server();
    let a = server.url("/a");
    import(&f.project, &[&a]);
    web_user(&f, "offline = true\n");
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    open_as_the_app(&core, &f.project);
    assert!(server.requests().is_empty());
    assert!(!loaded(&core, &a));
}

#[test]
fn cached_import_after_server_error_reports_the_request_accurately() {
    let f = fixture();
    let calls = AtomicUsize::new(0);
    let server = testkit::http::Server::start(move |_| {
        match calls.fetch_add(1, Ordering::SeqCst) {
            0 => {}
            1 => return testkit::http::Reply::status(304),
            _ => return testkit::http::Reply::status(503),
        }
        testkit::http::Reply::ok("text/turtle", &web_common::ontology("urn:test:import", &[]))
            .header("ETag", "\"v1\"")
    });
    let a = server.url("/a");
    write(
        &f.project.join("main.ttl"),
        &web_common::ontology("urn:test:main", &[&a]),
    );
    let detail = |offline: bool| {
        web_user(&f, &format!("max_age_days = 0\noffline = {offline}\n"));
        let (core, _events) = core_with(UserSettings::at(f.user.clone()));
        open_as_the_app(&core, &f.project);
        assert!(loaded(&core, &a));
        core.check()
            .expect("project diagnostics")
            .diagnostics
            .into_iter()
            .find(|d| d.rule == api::rules::CATALOG_NO_LOCAL_COPY)
            .expect("web import diagnostic")
            .detail
            .map(|detail| detail.english())
            .unwrap_or_default()
    };
    assert!(detail(false).contains("fetched now"));
    assert_eq!(requests(&server, "/a"), 1);
    let offline = detail(true);
    assert!(offline.contains("cached"));
    assert!(!offline.contains("confirmed by the server"));
    assert_eq!(requests(&server, "/a"), 1);
    assert!(detail(false).contains("confirmed by the server"));
    assert_eq!(requests(&server, "/a"), 2);
    let fallback = detail(false);
    assert_eq!(requests(&server, "/a"), 3);
    assert_eq!(server.requests()[2].headers["if-none-match"], "\"v1\"");
    assert_eq!(server.requests()[1].headers["if-none-match"], "\"v1\"");
    assert!(fallback.contains("cached"));
    assert!(!fallback.contains("confirmed by the server"));
    assert!(
        !fallback.contains("not asked"),
        "denied the recorded revalidation request: {fallback}"
    );
}

#[test]
fn going_online_loads_only_missing_web_imports() {
    let f = fixture();
    let server = ontology_server();
    let (a, b) = (server.url("/a"), server.url("/b"));
    // `a` is in the cache, but too old to be used without asking when online.
    import(&f.project, &[&a]);
    web_user(&f, "max_age_days = 0\n");
    {
        let (core, _events) = core_with(UserSettings::at(f.user.clone()));
        open_as_the_app(&core, &f.project);
        assert!(loaded(&core, &a));
    }
    import(&f.project, &[&a, &b]);
    web_user(&f, "max_age_days = 0\noffline = true\n");
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    open_as_the_app(&core, &f.project);
    let asked_a = requests(&server, "/a");
    assert!(loaded(&core, &a));
    assert!(!loaded(&core, &b));
    assert_eq!(requests(&server, "/b"), 0);
    go_online(&core, true);
    assert!(loaded(&core, &b), "loaded once online");
    assert_eq!(requests(&server, "/a"), asked_a, "the loaded import stays");
}

#[test]
fn going_online_while_opening_loads_the_missing_web_imports() {
    let f = fixture();
    let server = ontology_server();
    let b = server.url("/b");
    import(&f.project, &[&b]);
    web_user(&f, "offline = true\n");
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    let hold = tasks::pause::hold("load.settings_read");
    let opening = {
        let core = core.clone();
        let target = f.project.clone();
        std::thread::spawn(move || open_as_the_app(&core, &target))
    };
    assert!(hold.reached(GUARD));
    // The project reads its files under the settings it was opened with: offline.
    go_online(&core, true);
    hold.release();
    opening.join().unwrap_or_else(|_| panic!("opens"));
    assert!(loaded(&core, &b));
}

#[test]
fn going_offline_reloads_nothing() {
    let f = fixture();
    let server = ontology_server();
    let a = server.url("/a");
    import(&f.project, &[&a]);
    web_user(&f, "");
    let (core, events) = core_with(UserSettings::at(f.user.clone()));
    open_as_the_app(&core, &f.project);
    assert!(loaded(&core, &a));
    let asked = server.requests().len();
    let revision = core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .revision;
    drain(&events);
    go_online(&core, false);
    assert_eq!(
        changed_keys(&events, GUARD),
        Some(vec!["cache.offline".to_owned()])
    );
    // The change took effect before writing it returned: what it would load is loaded by now.
    assert_eq!(server.requests().len(), asked);
    assert_eq!(
        core.project_info()
            .unwrap_or_else(|e| panic!("{e}"))
            .revision,
        revision
    );
    assert!(loaded(&core, &a));
}

#[test]
fn going_online_probes_the_ontology_iris_again() {
    let f = fixture();
    let server = testkit::http::Server::start(|_| testkit::http::Reply::status(404));
    let iri = server.url("/o");
    write(
        &f.project.join("main.ttl"),
        &web_common::ontology(&iri, &[]),
    );
    web_user(&f, "offline = true\n");
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    open_as_the_app(&core, &f.project);
    // The probes run beside a check, which shows their answers once they are in.
    let not_on_web = |core: &Core| {
        let deadline = Instant::now() + GUARD;
        loop {
            let shown = core
                .check()
                .unwrap_or_else(|e| panic!("check: {e}"))
                .diagnostics
                .iter()
                .any(|d| d.rule == api::rules::MODELING_NOT_ON_WEB);
            if shown || Instant::now() > deadline {
                return shown;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    core.check().unwrap_or_else(|e| panic!("check: {e}"));
    let deadline = Instant::now() + GUARD;
    while core
        .tasks()
        .tasks
        .iter()
        .any(|task| task.title.english() == "Check Ontology IRIs on the Web")
    {
        assert!(Instant::now() < deadline, "the offline probe ends");
        std::thread::sleep(Duration::from_millis(20));
    }
    let shown = core
        .check()
        .unwrap_or_else(|e| panic!("check: {e}"))
        .diagnostics
        .iter()
        .any(|d| d.rule == api::rules::MODELING_NOT_ON_WEB);
    assert!(!shown, "offline the cache cannot answer");
    assert!(server.requests().is_empty());
    go_online(&core, true);
    assert!(not_on_web(&core), "asked once online");
}

#[test]
fn going_online_with_nothing_to_load_still_shows_new_problems() {
    let f = fixture();
    web_user(&f, "offline = true\n");
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    open_as_the_app(&core, &f.project);
    assert!(problems_in(&core, &f.user).is_empty());
    // One edit: online, and a folder the check refuses.
    write(&f.user, "[cache]\noffline = false\nfolder = \"relative\"\n");
    core.set_setting(Layer::User, options::CACHE_MAX_AGE_DAYS.key(), None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        problems_in(&core, &f.user),
        [("settings.invalid".to_owned(), Some(3))]
    );
}

#[test]
fn changes_at_the_same_time_all_reach_the_user_file() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let file = Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let user = UserSettings::at(file.clone());
    // Each thread changes its own option, as two windows do at once.
    let keys = [
        "popups.hover_open",
        "popups.hover_close",
        "popups.tooltip",
        "notifications.info_duration",
    ];
    std::thread::scope(|scope| {
        for key in keys {
            let user = &user;
            scope.spawn(move || {
                for value in 1000..1020 {
                    user.set_value(key, Some(SettingValueDto::Int(value)))
                        .unwrap_or_else(|e| panic!("{key} = {value}: {e}"));
                }
            });
        }
    });
    let again = UserSettings::at(file).ui();
    assert_eq!(
        (
            again.hover_open_ms,
            again.hover_close_ms,
            again.tooltip_ms,
            again.info_ms
        ),
        (1019, 1019, 1019, 1019)
    );
}

#[test]
fn ui_changes_reach_the_options_they_belong_to() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let file = Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let user = UserSettings::at(file.clone());
    for theme in [api::Theme::Dark, api::Theme::Light, api::Theme::System] {
        user.change_ui(api::UiSettingChange::Theme(theme))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(UserSettings::at(file.clone()).ui().theme, theme);
    }
    for language in [
        api::LanguageChoice::German,
        api::LanguageChoice::English,
        api::LanguageChoice::System,
    ] {
        user.change_ui(api::UiSettingChange::Language(language))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(UserSettings::at(file.clone()).ui().language, language);
    }
    for answer in [
        Some(api::ExternalDrop::CopyIntoProject),
        Some(api::ExternalDrop::OpenAsProject),
        None,
    ] {
        user.change_ui(api::UiSettingChange::ExternalDrop(answer))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(UserSettings::at(file.clone()).ui().external_drop, answer);
    }
    for offline in [true, false] {
        user.change_ui(api::UiSettingChange::Offline(offline))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(UserSettings::at(file.clone()).ui().offline, offline);
    }
    let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !text.contains("external_drop"),
        "asking again leaves the default: {text}"
    );
}

#[test]
fn ui_settings_follow_wide_tables_compact_and_marking() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let file = Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let user = UserSettings::at(file.clone());
    let defaults = user.ui();
    assert_eq!(defaults.wide_tables, api::WideTables::Scroll);
    assert!(defaults.compact_empty_sections);
    assert!(defaults.mark_declared);
    assert!(defaults.animations, "the app moves unless told not to");
    let heard = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&heard);
    let _listening = user.on_change(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    for mode in [
        api::WideTables::Wrap,
        api::WideTables::Whole,
        api::WideTables::Scroll,
    ] {
        user.change_ui(api::UiSettingChange::WideTables(mode))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(UserSettings::at(file.clone()).ui().wide_tables, mode);
    }
    assert_eq!(defaults.row_order, api::RowOrder::Custom);
    user.change_ui(api::UiSettingChange::RowOrder(api::RowOrder::Document))
        .unwrap_or_else(|e| panic!("{e}"));
    user.change_ui(api::UiSettingChange::CompactEmptySections(false))
        .unwrap_or_else(|e| panic!("{e}"));
    user.change_ui(api::UiSettingChange::MarkDeclared(false))
        .unwrap_or_else(|e| panic!("{e}"));
    let again = UserSettings::at(file.clone()).ui();
    assert_eq!(again.row_order, api::RowOrder::Document);
    assert!(!again.compact_empty_sections);
    assert!(!again.mark_declared);
    assert_eq!(user.ui(), again, "the handle reads its own change");
    assert_eq!(heard.load(Ordering::SeqCst), 6, "each change is told once");
    user.set_value(
        "appearance.animations",
        Some(api::SettingValueDto::Bool(false)),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(!user.ui().animations);
    let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        text.contains("wide_tables = \"scroll\"")
            && text.contains("row_order = \"document\"")
            && text.contains("compact_empty_sections = false")
            && text.contains("mark_declared = false"),
        "{text}"
    );
}

#[test]
fn what_the_popup_of_a_problem_shows_is_kept_option_by_option() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let file = Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let user = UserSettings::at(file.clone());
    let shown = |settings: &api::UiSettingsDto| {
        [
            settings.problem_title,
            settings.problem_explanation,
            settings.problem_fixes,
        ]
    };
    for (change, now) in [
        (
            api::UiSettingChange::ProblemTitle(false),
            [false, true, true],
        ),
        (
            api::UiSettingChange::ProblemExplanation(false),
            [false, false, true],
        ),
        (
            api::UiSettingChange::ProblemFixes(false),
            [false, false, false],
        ),
        (
            api::UiSettingChange::ProblemTitle(true),
            [true, false, false],
        ),
    ] {
        user.change_ui(change).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(shown(&user.ui()), now);
        assert_eq!(shown(&UserSettings::at(file.clone()).ui()), now, "kept");
    }
}

#[test]
fn a_settings_file_without_the_options_of_problems_shows_everything() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let file = Utf8PathBuf::from_path_buf(dir.path().join("settings.toml"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let before = "[popups]\nhover_open = 100\n";
    fs::write(&file, before).unwrap_or_else(|e| panic!("{e}"));
    let ui = UserSettings::at(file.clone()).ui();
    assert!(ui.problem_title && ui.problem_explanation && ui.problem_fixes);
    assert_eq!(ui.hover_open_ms, 100);
    let kept = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(kept, before, "reading changes nothing");
}

#[test]
fn user_settings_file_is_created_empty_once() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let file = Utf8PathBuf::from_path_buf(dir.path().join("config").join("settings.toml"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let user = UserSettings::at(file.clone());
    assert_eq!(user.file().unwrap_or_else(|e| panic!("{e}")), file);
    assert_eq!(
        fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}")),
        "",
        "a missing file is created empty, with its folder"
    );
    fs::write(&file, "[cache]\noffline = true\n").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(user.file().unwrap_or_else(|e| panic!("{e}")), file);
    assert_eq!(
        fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}")),
        "[cache]\noffline = true\n",
        "a file that is there stays"
    );
    assert!(
        UserSettings::none().file().is_err(),
        "without user settings there is no file"
    );
}

#[test]
fn ui_settings_follow_the_user_file() {
    let f = fixture();
    let user = UserSettings::at(f.user.clone());
    let defaults = user.ui();
    assert_eq!(defaults.theme, api::Theme::System);
    assert_eq!(defaults.language, api::LanguageChoice::System);
    assert_eq!(defaults.external_drop, None);
    assert_eq!(
        defaults.auto_save,
        api::AutoSave {
            on_focus_loss: true,
            after_idle: None
        }
    );
    assert!(!defaults.offline);
    assert!(!defaults.preview_on_select);
    assert_eq!(
        defaults.hover_open_ms,
        u32::try_from(options::POPUPS_HOVER_OPEN.default_value().as_millis()).unwrap_or(0)
    );
    for (key, value) in [
        ("appearance.theme", SettingValueDto::Text("dark".to_owned())),
        (
            "appearance.language",
            SettingValueDto::Text("de".to_owned()),
        ),
        (
            "editor.external_drop",
            SettingValueDto::Text("open_as_project".to_owned()),
        ),
        ("save.after_idle", SettingValueDto::Bool(true)),
        ("cache.offline", SettingValueDto::Bool(true)),
        ("popups.hover_open", SettingValueDto::Int(100)),
        ("popups.hover_close", SettingValueDto::Int(200)),
        ("popups.tooltip", SettingValueDto::Int(300)),
        ("notifications.info_duration", SettingValueDto::Int(4000)),
        ("editor.preview_on_select", SettingValueDto::Bool(true)),
    ] {
        user.set_value(key, Some(value))
            .unwrap_or_else(|e| panic!("{key}: {e}"));
    }
    let set = user.ui();
    assert_eq!(set.theme, api::Theme::Dark);
    assert_eq!(set.language, api::LanguageChoice::German);
    assert_eq!(set.external_drop, Some(api::ExternalDrop::OpenAsProject));
    assert_eq!(set.auto_save.after_idle, Some(15));
    assert!(set.offline);
    assert_eq!(
        (
            set.hover_open_ms,
            set.hover_close_ms,
            set.tooltip_ms,
            set.info_ms
        ),
        (100, 200, 300, 4000)
    );
    assert!(set.preview_on_select);
    // A key of the project's layer only, a value the schema does not allow, an unknown key.
    assert!(
        user.set_value("project.name", Some(SettingValueDto::Text("x".to_owned())))
            .is_err()
    );
    assert!(
        user.set_value("popups.tooltip", Some(SettingValueDto::Int(-1)))
            .is_err()
    );
    assert!(user.set_value("no.such", None).is_err());
}

#[test]
fn problems_outside_catalogs_lead_to_their_file_by_its_name() {
    let f = fixture();
    write(
        &project_settings(&f.project),
        "[write]\nread_back = \"no\"\nreed_back = false\n\n[[language.target]]\nfile = \"gone.ttl\"\nontology = \"EL\"\n",
    );
    let (core, _) = core_with(UserSettings::at(f.user.clone()));
    open(&core, &f.project, false);
    let found = core.check().unwrap_or_else(|e| panic!("{e}")).diagnostics;
    let titles = |rule: &str| -> Vec<String> {
        found
            .iter()
            .filter(|d| d.rule == rule)
            .flat_map(|d| &d.fixes)
            .map(|fix| fix.title.english())
            .collect()
    };
    for (rule, expected) in [
        ("settings.invalid", &["Go to Setting"][..]),
        ("settings.unknown", &["Go to Setting"]),
        ("project.target-unusable", &["Remove Target", "Go to File"]),
    ] {
        assert_eq!(titles(rule), expected, "{rule}: {found:#?}");
    }
}

#[test]
fn a_relative_cache_folder_is_refused_when_set() {
    let f = fixture();
    let user = UserSettings::at(f.user.clone());
    let refused = user
        .set_value(
            options::CACHE_FOLDER.key(),
            Some(SettingValueDto::Text("cache".to_owned())),
        )
        .map_err(|e| e.message())
        .err()
        .unwrap_or_else(|| panic!("a relative folder is set"));
    assert_eq!(refused.id, "setting-relative-cache-folder");
    // The option is an argument, so that the dialog can say its title.
    assert!(refused.args.get("key").is_some(), "{refused:?}");
    assert!(!f.user.exists());
    // An empty one leaves the user's.
    user.set_value(
        options::CACHE_FOLDER.key(),
        Some(SettingValueDto::Text(String::new())),
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_name_source_that_names_nothing_is_refused_when_set() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let names = |list: &[&str]| {
        let list = list.iter().map(|name| (*name).to_owned()).collect();
        core.set_setting(
            Layer::Project,
            options::RENDERING_NAMES.key(),
            Some(SettingValueDto::List(list)),
        )
    };
    assert_eq!(
        names(&["fragment", "no source"]).map_err(|e| e.message().id.to_string()),
        Err("setting-no-name-source".to_owned())
    );
    assert!(!project_settings(&f.project).exists());
    names(&["fragment", "rdfs:label@en"]).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_name_source_of_the_file_shows_in_its_parts() {
    let f = fixture();
    write(
        &f.user,
        "[rendering]\nnames = [\"RDFS:label@de\", \"rdfs:label@DE\", \"skos:prefLabel@*\", \"<http://e/a@b>\", \"Iri\"]\n",
    );
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    let state = core.settings_state();
    let names = option(&state, options::RENDERING_NAMES.key());
    assert_eq!(
        names.value,
        Some(SettingValueDto::Names(vec![
            NameSourceDto::Unread("RDFS:label@de".to_owned()),
            NameSourceDto::Label(NameLangDto::Tag("de".to_owned())),
            NameSourceDto::PrefLabel(NameLangDto::Any),
            NameSourceDto::Property {
                iri: "http://e/a@b".to_owned(),
                lang: NameLangDto::Untagged,
            },
            NameSourceDto::Iri,
        ]))
    );
    // The entry that names nothing is told by its place.
    let at: Vec<_> = names
        .problems
        .iter()
        .map(|p| (p.index, p.message.id.to_string()))
        .collect();
    assert_eq!(at, [(Some(0), "setting-no-name-source".to_owned())]);
}

#[test]
fn names_and_lists_keep_their_order_and_characters_beyond_the_bmp() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    write(
        &project_settings(&f.project),
        "version = 1\n[rendering]\nnames = [\n    \"rdfs:label@de-CH\", # Swiss\n    \"fragment\",\n]\n",
    );
    open(&core, &f.project, false);
    let property = NameSourceDto::Property {
        iri: "http://e/𝔘@名".to_owned(),
        lang: NameLangDto::Tag("en".to_owned()),
    };
    let names = SettingValueDto::Names(vec![
        NameSourceDto::Fragment,
        NameSourceDto::Label(NameLangDto::Tag("de-ch".to_owned())),
        property,
    ]);
    let files = SettingValueDto::List(vec!["z/𝔘.ttl".to_owned(), "a.ttl".to_owned()]);
    let table = SettingValueDto::Map(vec![
        ("🦉.ttl".to_owned(), "http://e/z#".to_owned()),
        ("a.ttl".to_owned(), "http://e/a#".to_owned()),
    ]);
    let keys = [
        options::RENDERING_NAMES.key(),
        options::PROJECT_LOCKED.key(),
        options::NEW_ENTITIES_NAMESPACES.key(),
    ];
    let values = [names, files, table];
    let changes = keys
        .iter()
        .zip(&values)
        .map(|(key, value)| change(SettingLayer::Project, key, Some(value.clone())))
        .collect();
    core.change_settings(Some(&f.project), changes, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let state = core.settings_state();
    for (key, value) in keys.iter().zip(&values) {
        assert_eq!(option(&state, key).value.as_ref(), Some(value), "{key}");
    }
    // What the file has already stays as it is spelled.
    let text = fs::read_to_string(project_settings(&f.project)).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        text.contains("names = [\n    \"fragment\",\n    \"rdfs:label@de-CH\", # Swiss\n"),
        "{text}"
    );
}

#[test]
fn an_empty_list_is_set_and_a_reset_removes_it() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let key = options::PROJECT_LANGUAGES.key();
    let set = |value| {
        core.set_setting(Layer::Project, key, value)
            .unwrap_or_else(|e| panic!("{e}"));
        let state = core.settings_state();
        option(&state, key).clone()
    };
    let list = |list: &[&str]| {
        SettingValueDto::List(list.iter().map(|entry| (*entry).to_owned()).collect())
    };
    // An empty entry is none.
    assert_eq!(set(Some(list(&["de", " "]))).value, Some(list(&["de"])));
    let empty = set(Some(list(&[])));
    assert_eq!(empty.value, Some(list(&[])));
    assert_eq!(empty.origin, SettingLayer::Project);
    assert_eq!(set(None).origin, SettingLayer::Default);
}

/// The places and message ids of what does not fit.
fn faults(key: &str, value: SettingValueDto) -> Vec<(Option<u32>, String)> {
    api::check_setting(key, value)
        .faults
        .into_iter()
        .map(|fault| (fault.index, fault.message.id.to_string()))
        .collect()
}

#[test]
fn each_entry_that_does_not_fit_is_named_by_its_place() {
    let list = |list: &[&str]| {
        SettingValueDto::List(list.iter().map(|entry| (*entry).to_owned()).collect())
    };
    let at = |found: &[(u32, &str)]| -> Vec<(Option<u32>, String)> {
        found
            .iter()
            .map(|(at, id)| (Some(*at), (*id).to_owned()))
            .collect()
    };
    let languages = options::PROJECT_LANGUAGES.key();
    assert_eq!(faults(languages, list(&["de", "zh-Hant"])), []);
    // Counted as given, also behind an empty entry.
    assert_eq!(
        faults(languages, list(&["de_DE", "", "en", "𝔘"])),
        at(&[(0, "setting-no-language"), (3, "setting-no-language")])
    );
    let property = |iri: &str| NameSourceDto::Property {
        iri: iri.to_owned(),
        lang: NameLangDto::Untagged,
    };
    let tag = |tag: &str| NameSourceDto::Label(NameLangDto::Tag(tag.to_owned()));
    let names = options::RENDERING_NAMES.key();
    assert_eq!(
        faults(
            names,
            SettingValueDto::Names(vec![
                property(" "),
                property("label"),
                property("http://e/p"),
                property("http://e/p@en"),
                tag(""),
                tag("d"),
                tag(" de "),
            ])
        ),
        at(&[
            (0, "setting-property-missing"),
            (1, "setting-no-property"),
            (4, "setting-language-missing"),
            (5, "setting-no-language"),
        ])
    );
    let unread = NameSourceDto::Unread("nothing".to_owned());
    assert_eq!(
        faults(
            names,
            SettingValueDto::Names(vec![NameSourceDto::Fragment, unread])
        ),
        at(&[(1, "setting-no-name-source")])
    );
    // What fits in no source and what names none are told at once, in the order of the entries.
    let unread = || NameSourceDto::Unread("nothing".to_owned());
    assert_eq!(
        faults(
            names,
            SettingValueDto::Names(vec![unread(), tag("d"), tag("de"), unread(), property(" ")])
        ),
        at(&[
            (0, "setting-no-name-source"),
            (1, "setting-no-language"),
            (3, "setting-no-name-source"),
            (4, "setting-property-missing"),
        ])
    );
    // A value of another kind does not fit as a whole.
    let whole = vec![(None, "error-setting-value".to_owned())];
    assert_eq!(faults(languages, SettingValueDto::Bool(true)), whole);
    assert_eq!(faults(languages, SettingValueDto::Names(Vec::new())), whole);
}

#[test]
fn a_value_checked_is_the_one_the_file_then_gives() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let own = |text: &&str| (*text).to_owned();
    let list = |list: &[&str]| SettingValueDto::List(list.iter().map(own).collect());
    let tag = |tag: &str| NameLangDto::Tag(tag.to_owned());
    let property = |iri: &str, lang| NameSourceDto::Property {
        iri: iri.to_owned(),
        lang,
    };
    for (key, value, normal) in [
        (
            options::RENDERING_NAMES.key(),
            SettingValueDto::Names(vec![
                NameSourceDto::Label(tag(" de-CH ")),
                property("<http://e/p>", tag("EN")),
                property(
                    " http://www.w3.org/2000/01/rdf-schema#label ",
                    NameLangDto::Any,
                ),
                property(
                    "<http://www.w3.org/2004/02/skos/core#prefLabel>",
                    NameLangDto::Untagged,
                ),
                property("tag:example.org,2020:label", NameLangDto::System),
                property("<e:p>", NameLangDto::Project),
                NameSourceDto::Fragment,
            ]),
            SettingValueDto::Names(vec![
                NameSourceDto::Label(tag("de-ch")),
                property("http://e/p", tag("en")),
                NameSourceDto::Label(NameLangDto::Any),
                NameSourceDto::PrefLabel(NameLangDto::Untagged),
                property("tag:example.org,2020:label", NameLangDto::System),
                property("<e:p>", NameLangDto::Project),
                NameSourceDto::Fragment,
            ]),
        ),
        (
            options::PROJECT_LANGUAGES.key(),
            list(&[" de-CH ", ""]),
            list(&["de-CH"]),
        ),
        (
            options::NEW_ENTITIES_NAMESPACES.key(),
            SettingValueDto::Map(vec![(" a.ttl ".to_owned(), " x: ".to_owned())]),
            SettingValueDto::Map(vec![("a.ttl".to_owned(), "x:".to_owned())]),
        ),
        (
            options::NEW_ENTITIES_NAMESPACE.key(),
            SettingValueDto::Text(" x: ".to_owned()),
            SettingValueDto::Text("x:".to_owned()),
        ),
    ] {
        let checked = api::check_setting(key, value.clone());
        assert_eq!(checked.faults, [], "{key}");
        assert_eq!(checked.value.as_ref(), Some(&normal), "{key}");
        core.set_setting(Layer::Project, key, Some(value))
            .unwrap_or_else(|e| panic!("{key}: {e}"));
        let state = core.settings_state();
        assert_eq!(option(&state, key).value.as_ref(), Some(&normal), "{key}");
        // The normal form is its own.
        assert_eq!(api::check_setting(key, normal.clone()).value, Some(normal));
    }
}

#[test]
fn a_namespace_that_can_be_none_is_named_before_it_is_used() {
    let one = options::NEW_ENTITIES_NAMESPACE.key();
    let table = options::NEW_ENTITIES_NAMESPACES.key();
    for (value, fits) in [
        ("ontology", true),
        ("http://e/a#", true),
        ("urn:e:", true),
        ("tag:example.org,2020:", true),
        ("x:", true),
        ("doi:", true),
        ("SOMA", true),
        (":", true),
        ("x-𝔘:", true),
        ("foo bar", false),
        ("http://e/a b#", false),
        ("http//e/a#", false),
        ("1x:", false),
        ("x:y", false),
    ] {
        let expected = |index| -> Vec<(Option<u32>, String)> {
            match fits {
                true => Vec::new(),
                false => vec![(index, "setting-no-namespace".to_owned())],
            }
        };
        let text = SettingValueDto::Text(value.to_owned());
        assert_eq!(faults(one, text), expected(None), "{value}");
        let entries = [("a.ttl", "x:"), ("b.ttl", value)];
        let map = entries.map(|(name, text)| (name.to_owned(), text.to_owned()));
        let map = SettingValueDto::Map(map.to_vec());
        assert_eq!(faults(table, map), expected(Some(1)), "{value}");
    }
}

#[test]
fn a_table_with_a_name_twice_or_without_one_is_refused() {
    let table = |entries: &[(&str, &str)]| {
        let own = |text: &&str| (*text).to_owned();
        SettingValueDto::Map(entries.iter().map(|(a, b)| (own(a), own(b))).collect())
    };
    let key = options::NEW_ENTITIES_NAMESPACES.key();
    let bad = table(&[
        ("a.ttl", "x:"),
        (" a.ttl ", "y:"),
        ("", "z:"),
        ("b.ttl", " "),
    ]);
    let expected = [
        (1, "setting-entry-twice"),
        (2, "setting-entry-nameless"),
        (3, "setting-entry-empty"),
    ];
    assert_eq!(
        faults(key, bad.clone()),
        expected.map(|(at, id)| (Some(at), id.to_owned()))
    );
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let refused = core.set_setting(Layer::Project, key, Some(bad));
    assert_eq!(
        refused.map_err(|e| e.message().id.to_string()).err(),
        Some("setting-entry-twice".to_owned())
    );
    assert!(!project_settings(&f.project).exists());
}

#[test]
fn a_language_that_is_none_is_a_problem_and_does_not_count() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    write(
        &project_settings(&f.project),
        "[project]\nlanguages = [\"de_DE\", \"fr\"]\n",
    );
    open(&core, &f.project, false);
    let state = core.settings_state();
    let problems = &option(&state, options::PROJECT_LANGUAGES.key()).problems;
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].index, Some(0));
    assert_eq!(problems[0].message.id, "setting-no-language");
    let languages = api::view::Languages::new(
        Some(core.settings().get(&options::PROJECT_LANGUAGES)),
        &["en-US".to_owned()],
    );
    assert_eq!(languages.content(), ["fr"]);
}

fn change(layer: SettingLayer, key: &str, value: Option<SettingValueDto>) -> SettingChangeDto {
    SettingChangeDto {
        layer,
        key: key.to_owned(),
        entry: None,
        value,
    }
}

/// Two options of the project: one set, one removed.
fn two_of_the_project() -> Vec<SettingChangeDto> {
    vec![
        change(
            SettingLayer::Project,
            options::WRITE_READ_BACK.key(),
            Some(SettingValueDto::Bool(false)),
        ),
        change(
            SettingLayer::Project,
            options::WRITE_MISSING_DECLARATIONS.key(),
            None,
        ),
    ]
}

const COMMENTED: &str = "# ours\r\n[project]\r\nname = \"Acme\" # shown\r\n\r\n[write]\r\n# asked too often\r\nmissing_declarations = \"add\"\r\n";

#[test]
fn several_options_change_a_file_in_one_step() {
    let f = fixture();
    let user = UserSettings::at(f.user.clone());
    let (core, events) = core_with(user);
    write(&project_settings(&f.project), COMMENTED);
    open(&core, &f.project, false);
    drain(&events);
    let mut changes = two_of_the_project();
    changes.extend([
        change(
            SettingLayer::User,
            options::POPUPS_TOOLTIP.key(),
            Some(SettingValueDto::Int(1234)),
        ),
        change(
            SettingLayer::User,
            options::CACHE_OFFLINE.key(),
            Some(SettingValueDto::Bool(true)),
        ),
    ]);
    let applied = core
        .change_settings(Some(&f.project), changes, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        applied.label.map(|label| label.id.to_string()),
        Some("undo-change-settings".to_owned())
    );
    assert_eq!(undo_len(&core), 1);
    // One event for each file.
    let changed = |wait| changed_keys(&events, wait);
    assert_eq!(
        changed(GUARD),
        Some(vec![
            "cache.offline".to_owned(),
            "popups.tooltip".to_owned()
        ])
    );
    assert_eq!(
        changed(GUARD),
        Some(vec![
            "write.missing_declarations".to_owned(),
            "write.read_back".to_owned()
        ])
    );
    assert_eq!(changed(Duration::from_millis(300)), None);
    let settings = core.settings();
    assert!(!settings.get(&options::WRITE_READ_BACK));
    assert!(settings.get(&options::CACHE_OFFLINE));
}

#[test]
fn one_undo_takes_back_all_options_of_a_change() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    let file = project_settings(&f.project);
    write(&file, COMMENTED);
    open(&core, &f.project, false);
    core.change_settings(Some(&f.project), two_of_the_project(), &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let after = fs::read(&file).unwrap_or_default();
    assert_ne!(after, COMMENTED.as_bytes());
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fs::read(&file).unwrap_or_default(), COMMENTED.as_bytes());
    assert!(core.settings().get(&options::WRITE_READ_BACK));
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fs::read(&file).unwrap_or_default(), after);
}

#[test]
fn comments_and_other_options_stay_when_several_change() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    let file = project_settings(&f.project);
    write(&file, COMMENTED);
    open(&core, &f.project, false);
    core.change_settings(Some(&f.project), two_of_the_project(), &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let text = fs::read_to_string(&file).unwrap_or_default();
    for kept in [
        "# ours\r\n",
        "name = \"Acme\" # shown\r\n",
        "# asked too often\r\n",
        "read_back = false\r\n",
    ] {
        assert!(text.contains(kept), "{kept}: {text}");
    }
    assert!(!text.contains("missing_declarations"), "{text}");
    assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
    // Read back.
    let read = settings::Settings::read(None, Some(&f.project), settings::Checks::default());
    assert_eq!(read.problems().count(), 0);
    assert_eq!(read.get(&options::PROJECT_NAME), Some("Acme".to_owned()));
}

/// The files are compared byte for byte, so that no reader has to be trusted. A byte order mark means nothing in TOML
/// and is not written again; undo brings it back.
#[test]
fn characters_beyond_the_bmp_stay_and_undo_brings_a_mark_at_the_start_back() {
    let f = fixture();
    write(
        &f.user,
        "\u{FEFF}# 𝔘𝔫𝔦 🦉\r\n[appearance]\r\ntheme = \"dark\" # 🌙\r\n",
    );
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    let file = project_settings(&f.project);
    let before = "\u{FEFF}# 🦉 ours\r\n[project]\r\nname = \"𝔄cme 🏭\" # 𝔰hown\r\n\r\n[write]\r\nmissing_declarations = \"add\" # 🙃\r\n";
    write(&file, before);
    open(&core, &f.project, false);
    let mut changes = two_of_the_project();
    changes.push(change(
        SettingLayer::Project,
        options::NEW_ENTITIES_NAMESPACE.key(),
        Some(SettingValueDto::Text("https://e.org/𝔫#".to_owned())),
    ));
    changes.push(change(
        SettingLayer::User,
        options::APPEARANCE_THEME.key(),
        Some(SettingValueDto::Text("light".to_owned())),
    ));
    core.change_settings(Some(&f.project), changes, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let read = |path: &Utf8Path| fs::read_to_string(path).unwrap_or_default();
    assert_eq!(
        read(&file),
        "version = 1\r\n# 🦉 ours\r\n[project]\r\nname = \"𝔄cme 🏭\" # 𝔰hown\r\n\r\n[write]\r\nread_back = false\r\n\r\n[new_entities]\r\nnamespace = \"https://e.org/𝔫#\"\r\n"
    );
    assert_eq!(
        read(&f.user),
        "version = 1\r\n# 𝔘𝔫𝔦 🦉\r\n[appearance]\r\ntheme = \"light\" # 🌙\r\n"
    );
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(read(&file), before);
}

/// Two options of the project and one of the user.
fn on_both_layers() -> Vec<SettingChangeDto> {
    let mut changes = two_of_the_project();
    changes.push(change(
        SettingLayer::User,
        options::CACHE_OFFLINE.key(),
        Some(SettingValueDto::Bool(true)),
    ));
    changes
}

#[test]
fn a_file_that_cannot_be_changed_keeps_the_others_as_they_are() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    let file = project_settings(&f.project);
    open(&core, &f.project, false);
    // Newer, no TOML, another thing where the change goes; the project has not read any of it.
    for text in ["version = 99\n", "[write\n", "write = 1\n"] {
        write(&file, text);
        assert!(
            core.change_settings(Some(&f.project), on_both_layers(), &[])
                .is_err(),
            "{text}"
        );
        assert!(!f.user.exists(), "{text}");
        assert_eq!(fs::read_to_string(&file).unwrap_or_default(), text);
    }
}

#[test]
fn what_was_written_before_a_file_failed_stays_and_counts() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    let file = project_settings(&f.project);
    open(&core, &f.project, false);
    let hold = tasks::pause::hold("user_settings.planned");
    let changing = {
        let (core, project) = (core.clone(), f.project.clone());
        std::thread::spawn(move || core.change_settings(Some(&project), on_both_layers(), &[]))
    };
    assert!(hold.reached(GUARD));
    // Broken after every file was looked at.
    write(&file, "[write\n");
    hold.release();
    let failed = changing.join().unwrap_or_else(|_| panic!("panicked"));
    assert!(failed.is_err());
    assert!(core.settings().get(&options::CACHE_OFFLINE));
    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), "[write\n");
    assert_eq!(undo_len(&core), 0);
}

#[test]
fn a_change_never_reaches_a_project_opened_meanwhile() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    let other = f.project.with_file_name("other");
    write(&other.join("main.ttl"), ONTOLOGY);
    let several = |core: &Core, project: &Utf8Path| {
        core.change_settings(Some(project), two_of_the_project(), &[])
            .map(drop)
    };
    let one = |core: &Core, _: &Utf8Path| {
        core.set_setting(
            Layer::Project,
            options::WRITE_READ_BACK.key(),
            Some(SettingValueDto::Bool(false)),
        )
        .map(drop)
    };
    for set in [several as fn(&Core, &Utf8Path) -> _, one] {
        open(&core, &f.project, false);
        write(&project_settings(&f.project), COMMENTED);
        let hold = tasks::pause::hold("settings.planned");
        let changing = {
            let (core, project) = (core.clone(), f.project.clone());
            std::thread::spawn(move || set(&core, &project))
        };
        assert!(hold.reached(GUARD));
        core.close_project(&api::CloseOptions {
            discard_unsaved: true,
        })
        .unwrap_or_else(|e| panic!("{e}"));
        open(&core, &other, false);
        hold.release();
        let refused = changing.join().unwrap_or_else(|_| panic!("panicked"));
        assert_eq!(
            refused.map_err(|e| e.message().id.to_string()),
            Err("error-other-project".to_owned())
        );
        assert_eq!(
            fs::read_to_string(project_settings(&f.project)).unwrap_or_default(),
            COMMENTED
        );
        assert!(!project_settings(&other).exists());
        assert_eq!(undo_len(&core), 0);
        core.close_project(&api::CloseOptions {
            discard_unsaved: true,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn one_invalid_option_writes_nothing() {
    let f = fixture();
    let (core, events) = core_with(UserSettings::at(f.user.clone()));
    open(&core, &f.project, false);
    drain(&events);
    for (layer, key, value) in [
        (
            SettingLayer::User,
            options::CACHE_FOLDER.key(),
            SettingValueDto::Text("relative".to_owned()),
        ),
        (
            SettingLayer::User,
            options::POPUPS_TOOLTIP.key(),
            SettingValueDto::Int(-1),
        ),
        (
            SettingLayer::Project,
            options::APPEARANCE_THEME.key(),
            SettingValueDto::Text("dark".to_owned()),
        ),
        (
            SettingLayer::Default,
            options::WRITE_READ_BACK.key(),
            SettingValueDto::Bool(true),
        ),
        (
            SettingLayer::User,
            "write.nothing",
            SettingValueDto::Bool(true),
        ),
    ] {
        let mut changes = two_of_the_project();
        changes.push(change(
            SettingLayer::User,
            options::CACHE_OFFLINE.key(),
            Some(SettingValueDto::Bool(true)),
        ));
        changes.push(change(layer, key, Some(value)));
        assert!(
            core.change_settings(Some(&f.project), changes, &[])
                .is_err(),
            "{key}"
        );
    }
    assert!(!f.user.exists());
    assert!(!project_settings(&f.project).exists());
    assert_eq!(changed_keys(&events, Duration::from_millis(300)), None);
}

#[test]
fn a_change_for_a_project_no_longer_open_is_refused() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    let user_too = || {
        let mut changes = two_of_the_project();
        changes.push(change(
            SettingLayer::User,
            options::CACHE_OFFLINE.key(),
            Some(SettingValueDto::Bool(true)),
        ));
        changes
    };
    assert!(matches!(
        core.change_settings(Some(&f.project), user_too(), &[]),
        Err(api::ApiError::NoProject)
    ));
    let other = f.project.with_file_name("other");
    write(&other.join("main.ttl"), ONTOLOGY);
    open(&core, &other, false);
    for project in [Some(f.project.as_path()), None] {
        let refused = core.change_settings(project, user_too(), &[]);
        assert_eq!(
            refused.map(|_| ()).map_err(|e| e.message().id.to_string()),
            Err("error-other-project".to_owned())
        );
    }
    // Nothing was written, not even for the user.
    assert!(!f.user.exists());
    assert!(!project_settings(&f.project).exists());
    assert!(!project_settings(&other).exists());
    // The user's options belong to no project.
    core.change_settings(
        Some(&f.project),
        vec![change(
            SettingLayer::User,
            options::CACHE_OFFLINE.key(),
            Some(SettingValueDto::Bool(true)),
        )],
        &[],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(core.settings().get(&options::CACHE_OFFLINE));
}

/// What `state` says of the option `key`.
fn option<'a>(state: &'a SettingsStateDto, key: &str) -> &'a api::SettingStateDto {
    state
        .options
        .iter()
        .find(|option| option.key == key)
        .unwrap_or_else(|| panic!("{key}"))
}

/// Why nothing can be set on the layer `layer`, by the id of the message.
fn locked(state: &SettingsStateDto, layer: SettingLayer) -> Option<String> {
    state
        .files
        .iter()
        .find(|file| file.layer == layer)
        .unwrap_or_else(|| panic!("{layer:?}"))
        .locked
        .as_ref()
        .map(|why| why.id.to_string())
}

#[test]
fn the_state_names_the_origin_and_the_value_of_each_layer() {
    let f = fixture();
    write(
        &f.user,
        "[write]\nread_back = false\n[popups]\ntooltip = 700\n",
    );
    write(&project_settings(&f.project), "[write]\nread_back = true\n");
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    let state = core.settings_state();
    assert_eq!(state.project, None);
    assert_eq!(locked(&state, SettingLayer::User), None);
    assert_eq!(
        locked(&state, SettingLayer::Project),
        Some("settings-without-project".to_owned())
    );
    let read_back = option(&state, "write.read_back");
    assert_eq!(read_back.value, Some(SettingValueDto::Bool(false)));
    assert_eq!(read_back.origin, SettingLayer::User);

    open(&core, &f.project, false);
    let state = core.settings_state();
    assert_eq!(state.project.as_deref(), Some(f.project.as_str()));
    assert_eq!(locked(&state, SettingLayer::Project), None);
    assert_eq!(state.options.len(), api::settings_schema().len());
    let read_back = option(&state, "write.read_back");
    assert_eq!(read_back.value, Some(SettingValueDto::Bool(true)));
    assert_eq!(read_back.origin, SettingLayer::Project);
    let set: Vec<_> = read_back
        .set
        .iter()
        .map(|at| (at.layer, at.value.clone()))
        .collect();
    assert_eq!(
        set,
        [
            (SettingLayer::User, SettingValueDto::Bool(false)),
            (SettingLayer::Project, SettingValueDto::Bool(true))
        ]
    );
    let theme = option(&state, "appearance.theme");
    assert_eq!(theme.origin, SettingLayer::Default);
    assert!(theme.set.is_empty());
    assert_eq!(option(&state, "diagnostics.rules").value, None);

    // A single file has no settings of its own.
    core.close_project(&api::CloseOptions {
        discard_unsaved: true,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    open(&core, &f.project.join("main.ttl"), false);
    let state = core.settings_state();
    assert_eq!(state.project, None);
    assert_eq!(
        locked(&state, SettingLayer::Project),
        Some("settings-of-single-file".to_owned())
    );
}

#[test]
fn a_broken_file_blocks_its_layer_with_the_reason() {
    let f = fixture();
    write(&f.user, "version = 99\n[popups]\ntooltip = 700\n");
    write(&project_settings(&f.project), "[write\n");
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    open(&core, &f.project, false);
    let state = core.settings_state();
    assert_eq!(
        locked(&state, SettingLayer::User),
        Some("setting-newer".to_owned())
    );
    assert_eq!(
        locked(&state, SettingLayer::Project),
        Some("setting-no-toml".to_owned())
    );
    // What a newer file says still counts.
    assert_eq!(
        option(&state, "popups.tooltip").value,
        Some(SettingValueDto::Int(700))
    );
    for layer in [SettingLayer::User, SettingLayer::Project] {
        let refused = core.change_settings(
            Some(&f.project),
            vec![change(
                layer,
                options::WRITE_READ_BACK.key(),
                Some(SettingValueDto::Bool(false)),
            )],
            &[],
        );
        assert!(refused.is_err(), "{layer:?}");
    }
}

#[test]
fn an_invalid_value_shows_with_its_option() {
    let f = fixture();
    write(&f.user, "[write]\nread_back = false\n");
    write(
        &project_settings(&f.project),
        "[write]\nread_back = \"no\"\n",
    );
    let (core, _events) = core_with(UserSettings::at(f.user.clone()));
    open(&core, &f.project, false);
    let state = core.settings_state();
    let read_back = option(&state, "write.read_back");
    // The layer before counts.
    assert_eq!(read_back.value, Some(SettingValueDto::Bool(false)));
    assert_eq!(read_back.origin, SettingLayer::User);
    let problems: Vec<_> = read_back
        .problems
        .iter()
        .map(|problem| (problem.layer, problem.message.id.to_string()))
        .collect();
    assert_eq!(
        problems,
        [(SettingLayer::Project, "setting-form".to_owned())]
    );
    assert_eq!(locked(&state, SettingLayer::Project), None);
    // Removing it takes the problem away.
    core.change_settings(
        Some(&f.project),
        vec![change(
            SettingLayer::Project,
            options::WRITE_READ_BACK.key(),
            None,
        )],
        &[],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        option(&core.settings_state(), "write.read_back")
            .problems
            .is_empty()
    );
}

#[test]
fn a_user_value_below_a_project_value_is_told() {
    let f = fixture();
    write(&project_settings(&f.project), "[write]\nread_back = true\n");
    let user = UserSettings::at(f.user.clone());
    user.watch();
    let (core, events) = core_with(user);
    open(&core, &f.project, false);
    drain(&events);
    let below = SettingsChanged {
        keys: Vec::new(),
        layers: vec!["write.read_back".to_owned()],
    };
    set_user(
        &core,
        options::WRITE_READ_BACK.key(),
        Some(SettingValueDto::Bool(false)),
    );
    assert_eq!(settings_changed(&events, GUARD), Some(below));
    // A file that cannot be changed any more is told for every option of its layer.
    write(&f.user, "[write\n");
    let broken = settings_changed(&events, GUARD).unwrap_or_else(|| panic!("nothing told"));
    assert!(broken.keys.is_empty(), "{:?}", broken.keys);
    assert!(broken.layers.contains(&"cache.offline".to_owned()));
    assert!(!broken.layers.contains(&"project.name".to_owned()));
}

/// The dialog offers no change of a file that cannot be changed, also of that of this computer.
#[test]
fn a_locked_file_of_this_computer_is_told() {
    let f = fixture();
    let local = project_settings(&f.project).with_file_name("settings.local.toml");
    let locked = |core: &Core| {
        let files = core.settings_state().files;
        let file = files
            .into_iter()
            .find(|file| file.layer == SettingLayer::ProjectLocal)
            .unwrap_or_else(|| panic!("the file of this computer"));
        (
            file.path.map(Utf8PathBuf::from),
            file.locked.map(|why| why.id.to_string()),
        )
    };
    let (core, _events) = core_with(UserSettings::none());
    assert_eq!(
        locked(&core),
        (None, Some("settings-without-project".to_owned()))
    );
    write(&local, "version = 99\n");
    open(&core, &f.project, false);
    let (path, why) = locked(&core);
    assert_eq!(path.as_ref(), Some(&local));
    assert!(why.is_some());
    write(&local, "version = 1\n");
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    assert_eq!(locked(&core).1, None);
}

/// Each side of a target that is wrong is told by itself, so that the dialog can say which one is mended.
#[test]
fn a_wrong_side_of_a_target_is_told_with_its_entry() {
    let f = fixture();
    write(
        &project_settings(&f.project),
        "[[language.target]]\nfile = \"main.ttl\"\nontology = \"ALX\"\nclosure = [\"NO\", \"EL\"]\n\n\
         [[language.target]]\nfile = \"gone.ttl\"\nontology = \"EL\"\nclosure = 5\n",
    );
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let state = core.settings_state();
    let mut told: Vec<_> = option(&state, options::LANGUAGE_TARGETS.key())
        .problems
        .iter()
        .map(|p| {
            (
                p.entry.as_deref().unwrap_or(""),
                p.side.map(|side| format!("{side:?}")),
                &*p.message.id,
            )
        })
        .collect();
    told.sort();
    let side = |name: &str| Some(name.to_owned());
    assert_eq!(
        told,
        [
            ("gone.ttl", None, "target-no-file"),
            ("gone.ttl", side("Closure"), "setting-entry"),
            ("main.ttl", side("Closure"), "target-no-name"),
            ("main.ttl", side("Ontology"), "target-no-name"),
        ]
    );
    let unusable = |d: &&api::Diagnostic| d.rule == "project.target-unusable";
    let found = core.check().unwrap_or_else(|e| panic!("{e}")).diagnostics;
    assert_eq!(found.iter().filter(unusable).count(), 2, "{found:#?}");
}

#[test]
fn entries_of_file_lists_tell_whether_the_project_has_a_file() {
    let f = fixture();
    write(
        &f.project.join("sub/c.ttl"),
        "<http://e/c> a <http://www.w3.org/2002/07/owl#Ontology> .",
    );
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let there = |option: &str, entries: &[&str]| {
        let entries: Vec<_> = entries.iter().map(|entry| (*entry).to_owned()).collect();
        core.entries_with_file(option, &entries)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    // An excluded file is one file; the others are also folders, or names anywhere.
    assert_eq!(
        there(
            options::PROJECT_EXCLUDE.key(),
            &["sub/c.ttl", "./sub/c.ttl", "c.ttl", "sub"]
        ),
        [true, true, false, false]
    );
    for option in [
        options::PROJECT_LOCKED.key(),
        options::DIAGNOSTICS_EXCLUDE.key(),
    ] {
        assert_eq!(
            there(
                option,
                &["sub/c.ttl", "c.ttl", "sub", "sub/", "su", "x/c.ttl", ""]
            ),
            [true, true, true, true, false, false, false],
            "{option}"
        );
    }
}

/// The numbers of one person stay on their computer.
#[test]
fn a_range_goes_to_the_local_file_and_stays_out_of_git() {
    let f = fixture();
    let (core, _events) = core_with(UserSettings::none());
    open(&core, &f.project, false);
    let key = options::NEW_ENTITIES_ID_RANGE.key();
    let set = |layer| SettingChangeDto {
        layer,
        key: key.to_owned(),
        entry: None,
        value: Some(SettingValueDto::Text("2000-2999".to_owned())),
    };
    for layer in [SettingLayer::Project, SettingLayer::User] {
        let refused = core.change_settings(Some(&f.project), vec![set(layer)], &[]);
        assert!(refused.is_err(), "{layer:?}: {refused:?}");
    }
    core.change_settings(Some(&f.project), vec![set(SettingLayer::ProjectLocal)], &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let local = f.project.join(".noesis/settings.local.toml");
    let text = fs::read_to_string(&local).unwrap_or_default();
    assert!(text.contains("id_range = \"2000-2999\""), "{text}");
    assert!(!project_settings(&f.project).exists());
    let ignore = fs::read_to_string(f.project.join(".noesis/.gitignore")).unwrap_or_default();
    assert!(ignore.contains("settings.local.toml"), "{ignore}");
    let range = || core.settings().get(&options::NEW_ENTITIES_ID_RANGE);
    assert_eq!(range().as_deref(), Some("2000-2999"));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(range(), None);
}

/// What the options of new entities take, and what not, is the same when a file is read, a value typed and one set.
#[test]
fn each_new_check_holds_for_reading_and_setting() {
    let text = |text: &str| SettingValueDto::Text(text.to_owned());
    let entry = |name: &str, of: &str| SettingValueDto::Map(vec![(name.to_owned(), of.to_owned())]);
    let (project, local, user) = (Layer::Project, Layer::ProjectLocal, Layer::User);
    for (layer, key, good, wrong) in [
        (project, "first_id", text("MFG_01"), text("MFG_")),
        (project, "first_id", text("a1"), text("a b1")),
        (project, "first_ids", entry("o", "M1"), entry("o", "M")),
        (local, "id_range", text("7 - 7"), text("3-2")),
        (
            project,
            "name_case",
            entry("class", "lower"),
            entry("classes", "lower"),
        ),
        (
            project,
            "name_case",
            entry("datatype", "as_typed"),
            entry("class", "Lower"),
        ),
        (
            project,
            "targets",
            entry("individual", "a.ttl"),
            entry("thing", "a.ttl"),
        ),
        (project, "label_language", text("en-GB"), text("en_GB")),
        (user, "creator_iri", text("https://e.org/me"), text("me")),
    ] {
        let key = format!("new_entities.{key}");
        for (value, fits) in [(good, true), (wrong, false)] {
            let checked = api::check_setting(&key, value.clone());
            assert_eq!(checked.faults.is_empty(), fits, "{key}: {checked:?}");
            // Setting.
            let f = fixture();
            let (core, _events) = core_with(UserSettings::at(f.user.clone()));
            open(&core, &f.project, false);
            let set = core.set_setting(layer, &key, Some(value.clone()));
            assert_eq!(set.is_ok(), fits, "{key}: {set:?}");
            // Reading.
            let written = match &value {
                SettingValueDto::Map(map) => {
                    format!("version = 1\n[{key}]\n{} = \"{}\"\n", map[0].0, map[0].1)
                }
                SettingValueDto::Text(text) => format!("version = 1\n{key} = \"{text}\"\n"),
                _ => String::new(),
            };
            let f = fixture();
            let file = match layer {
                Layer::User => f.user.clone(),
                Layer::ProjectLocal => f.project.join(".noesis/settings.local.toml"),
                _ => project_settings(&f.project),
            };
            write(&file, &written);
            let (core, _events) = core_with(UserSettings::at(f.user.clone()));
            open(&core, &f.project, false);
            let state = core.settings_state();
            let problems = &option(&state, &key).problems;
            assert_eq!(problems.is_empty(), fits, "{key}: {problems:?}");
            if fits {
                assert_eq!(option(&state, &key).value, checked.value, "{key}");
            }
        }
    }
}
