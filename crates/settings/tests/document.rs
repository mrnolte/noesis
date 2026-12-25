//! Every writer of the settings files changes only what it is asked to change, whatever valid TOML form the file
//! uses for its tables: hand-written inline tables, dotted keys and inline arrays of tables keep their other values
//! and take the form Noesis writes itself.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::fs;

use camino::{Utf8Path, Utf8PathBuf};
use settings::{
    Change, Checks, DiagnosticSettings, FileKey, LanguageTarget, MissingDeclarations,
    PROJECT_SETTINGS, RuleSetting, SUPPRESSIONS, Settings, Suppression, Value, options,
};

/// Sets `setting` in the file `path` as the app does: planned, then written over the bytes it was planned on.
fn write_setting<T: settings::SettingValue>(
    path: &Utf8Path,
    setting: &settings::Setting<T>,
    value: Option<&T>,
    policy: &atomic_file::Policy,
) -> Result<(), settings::SettingsError> {
    let written = settings::write_planned(path, &settings::plan(path, setting, value)?, policy)?;
    assert!(written, "{path} changed while it was written");
    Ok(())
}

fn key(root: &Utf8Path, file: &str) -> FileKey {
    FileKey::of(root, Utf8Path::new(file))
}

fn folder() -> (tempfile::TempDir, Utf8PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned()).unwrap();
    fs::create_dir_all(root.join(".noesis")).unwrap();
    (dir, root)
}

fn project_file(root: &Utf8Path, text: &str) {
    fs::write(root.join(PROJECT_SETTINGS), text).unwrap();
}

/// Writes what `plan` gives for the project in `root`, as the core does: nothing if it is the file as it is.
fn write(
    root: &Utf8Path,
    plan: Result<settings::Planned, settings::SettingsError>,
) -> Result<(), settings::SettingsError> {
    let bytes = plan?.after;
    let path = root.join(PROJECT_SETTINGS);
    if fs::read(&path).unwrap_or_default() != bytes {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
    }
    Ok(())
}

fn set_project_rule(
    root: &Utf8Path,
    rule: &str,
    setting: Option<&RuleSetting>,
) -> Result<(), settings::SettingsError> {
    write(root, settings::with_project_rule(root, rule, setting))
}

fn set_project_group(
    root: &Utf8Path,
    group: &str,
    on: Option<bool>,
) -> Result<(), settings::SettingsError> {
    let on = on.map(settings::Value::Bool);
    let change = settings::Change::entry(options::DIAGNOSTICS_GROUPS.key(), group, on);
    write(
        root,
        settings::plan_values(&root.join(PROJECT_SETTINGS), None, &[change]),
    )
}

fn read(root: &Utf8Path) -> Settings {
    Settings::read(None, Some(root), Checks::default())
}

fn name(root: &Utf8Path) -> Option<String> {
    read(root).get(&options::PROJECT_NAME)
}

fn languages(root: &Utf8Path) -> Vec<String> {
    read(root).get(&options::PROJECT_LANGUAGES)
}

fn excluded(root: &Utf8Path) -> Vec<FileKey> {
    read(root).excluded_files()
}

fn diagnostics(root: &Utf8Path) -> DiagnosticSettings {
    read(root).diagnostics()
}

fn set_name(root: &Utf8Path, name: Option<&str>) -> Result<(), settings::SettingsError> {
    write_setting(
        &root.join(PROJECT_SETTINGS),
        &options::PROJECT_NAME,
        name.map(|name| Some(name.to_owned())).as_ref(),
        &atomic_file::Policy::PROJECT_SETTINGS,
    )
}

fn set_user_missing_declarations(
    user: &Utf8Path,
    setting: MissingDeclarations,
) -> Result<(), settings::SettingsError> {
    write_setting(
        user,
        &options::WRITE_MISSING_DECLARATIONS,
        Some(&setting),
        &atomic_file::Policy::PRIVATE,
    )
}

fn project_text(root: &Utf8Path) -> String {
    fs::read_to_string(root.join(PROJECT_SETTINGS)).unwrap()
}

fn apply(root: &Utf8Path, file: &str, planned: settings::Planned) {
    fs::write(root.join(file), planned.after).unwrap();
}

#[test]
fn renaming_keeps_the_other_values_of_an_inline_project_table() {
    for form in [
        "# team\nproject = { name = \"Old\", languages = [\"de\"], exclude = [\"a.ttl\"], mine = 1 }\n",
        "# team\nproject.name = \"Old\"\nproject.languages = [\"de\"]\nproject.exclude = [\"a.ttl\"]\nproject.mine = 1\n",
    ] {
        let (_dir, root) = folder();
        project_file(&root, form);
        set_name(&root, Some("New")).unwrap();
        assert_eq!(name(&root).as_deref(), Some("New"), "{form}");
        assert_eq!(languages(&root), vec!["de".to_owned()], "{form}");
        assert_eq!(excluded(&root), ["a.ttl"], "{form}");
        let text = project_text(&root);
        assert!(text.contains("# team\n"), "{text}");
        assert!(
            text.contains("[project]") && text.contains("mine = 1"),
            "{text}"
        );
        set_name(&root, None).unwrap();
        assert_eq!(name(&root), None, "{form}");
        assert_eq!(languages(&root), vec!["de".to_owned()], "{form}");
    }
}

#[test]
fn excluding_a_file_keeps_the_other_values_of_an_inline_project_table() {
    let (_dir, root) = folder();
    project_file(
        &root,
        "project = { name = \"Old\", exclude = [\"a.ttl\"] }\n",
    );
    let bytes = settings::with_excluded_project_file(&root, &key(&root, "b.ttl")).unwrap();
    apply(&root, PROJECT_SETTINGS, bytes);
    assert_eq!(name(&root).as_deref(), Some("Old"));
    assert_eq!(excluded(&root), ["a.ttl", "b.ttl"]);
}

#[test]
fn resetting_a_rule_removes_a_key_with_surrounding_spaces() {
    let (_dir, root) = folder();
    project_file(&root, "[diagnostics.rules]\n\" owl.punning \" = false\n");
    assert!(diagnostics(&root).rules.contains_key("owl.punning"));
    set_project_rule(&root, "owl.punning", None).unwrap();
    assert!(
        !diagnostics(&root).rules.contains_key("owl.punning"),
        "reset must clear the effective rule"
    );
}

#[test]
fn moving_a_file_preserves_unrelated_duplicate_exclusions() {
    let (_dir, root) = folder();
    project_file(&root, "[project]\nexclude = ['c.ttl', './c.ttl']\n");
    let moves = [(key(&root, "a.ttl"), key(&root, "b.ttl"))];
    let plan = settings::with_file_moved(&root, &moves, &[key(&root, "b.ttl")]).unwrap();
    assert!(plan.is_empty(), "unrelated exclusions must stay intact");
}

/// Entries of rules and groups with an option beside them, all in one file.
fn entries_and_an_option() -> [Change; 4] {
    let entry = |name: &str, value| Change::entry("diagnostics.rules", name, value);
    [
        entry("import.unused", Some(Value::Bool(false))),
        entry("prefix.unused", Some(Value::Text("Error".to_owned()))),
        Change::entry("diagnostics.groups", "modeling", Some(Value::Bool(false))),
        Change::of("project.name", Some(Value::Text("New".to_owned()))),
    ]
}

#[test]
fn several_entries_and_options_change_in_one_plan() {
    let (_dir, root) = folder();
    let path = root.join(PROJECT_SETTINGS);
    let planned = settings::plan_values(&path, None, &entries_and_an_option()).unwrap();
    assert_eq!(planned.before, None);
    apply(&root, PROJECT_SETTINGS, planned);
    assert_eq!(name(&root).as_deref(), Some("New"));
    let found = diagnostics(&root);
    assert_eq!(
        found.rules.into_iter().collect::<Vec<_>>(),
        [
            ("import.unused".to_owned(), RuleSetting::Enabled(false)),
            (
                "prefix.unused".to_owned(),
                RuleSetting::Severity("Error".to_owned())
            ),
        ]
    );
    assert_eq!(found.groups.get("modeling"), Some(&false));
    // Removed again in one plan: only the version is left.
    let gone = entries_and_an_option().map(|change| Change {
        value: None,
        ..change
    });
    apply(
        &root,
        PROJECT_SETTINGS,
        settings::plan_values(&path, None, &gone).unwrap(),
    );
    assert_eq!(project_text(&root), "version = 1\n");
    assert!(
        settings::plan_values(&path, None, &gone)
            .unwrap()
            .changes_nothing()
    );
    // The entries set beside a reset of the whole option stay, in whatever order they come.
    let reset = [
        Change::entry("diagnostics.groups", "modeling", Some(Value::Bool(false))),
        Change::of("diagnostics.groups", None),
    ];
    project_file(&root, "[diagnostics]\ngroups = 3\n");
    apply(
        &root,
        PROJECT_SETTINGS,
        settings::plan_values(&path, None, &reset).unwrap(),
    );
    assert_eq!(diagnostics(&root).groups.get("modeling"), Some(&false));
}

#[test]
fn entries_changed_elsewhere_and_comments_stay() {
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n\n# Rules of the team\n[diagnostics.rules]\n# noisy\n\"prefix.unused\" = \"Info\" # for now\n\"owl.punning\" = false # theirs\n",
        "version = 1\n\n# Rules of the team\n[diagnostics.rules]\n# noisy\n\"prefix.unused\" = \"Error\" # for now\n\"owl.punning\" = false # theirs\n\"import.unused\" = false\n\n[diagnostics.groups]\nmodeling = false\n",
        |root| {
            settings::plan_values(
                &root.join(PROJECT_SETTINGS),
                None,
                &entries_and_an_option()[..3],
            )
            .unwrap()
        },
    );
}

#[test]
fn an_unknown_entry_can_be_removed() {
    let (_dir, root) = folder();
    project_file(
        &root,
        "[diagnostics.rules]\n\"no.rule\" = 7\n\"import.unused\" = false\n\n[diagnostics.groups]\n\" nothing \" = \"x\"\n",
    );
    let changes = [
        Change::entry("diagnostics.rules", "no.rule", None),
        Change::entry("diagnostics.groups", "nothing", None),
    ];
    let planned = settings::plan_values(&root.join(PROJECT_SETTINGS), None, &changes).unwrap();
    apply(&root, PROJECT_SETTINGS, planned);
    assert_eq!(
        project_text(&root),
        "version = 1\n[diagnostics.rules]\n\"import.unused\" = false\n"
    );
}

#[test]
fn several_suppressions_go_in_one_plan() {
    let (_dir, root) = folder();
    let entry = |rule: &str| format!("[[suppress]]\nrule = \"{rule}\"\nfile = \"a.ttl\"\n");
    let text = format!(
        "version = 1\n{}why = \"one\"\n{}{}why = \"two\"\n",
        entry("r"),
        entry("s"),
        entry("r")
    );
    fs::write(root.join(SUPPRESSIONS), &text).unwrap();
    let old = settings::read_suppressions(&root).unwrap();
    let gone = Suppression {
        rule: "gone".to_owned(),
        ..old[0].clone()
    };
    // Of two that are alike the one shown goes; one that is not there any more is no error.
    let shown = [(old[2].clone(), 2), (old[1].clone(), 0), (gone.clone(), 1)];
    let planned = settings::without_suppressions(&root, &shown).unwrap();
    assert_eq!(
        String::from_utf8(planned.after).unwrap(),
        format!("version = 1\n{}why = \"one\"\n", entry("r"))
    );
    let alike = [(old[0].clone(), 0), (old[2].clone(), 2)];
    let planned = settings::without_suppressions(&root, &alike).unwrap();
    assert_eq!(
        String::from_utf8(planned.after).unwrap(),
        format!("version = 1\n{}", entry("s"))
    );
    let nothing = settings::without_suppressions(&root, &[(gone, 0)]).unwrap();
    assert!(nothing.changes_nothing());
}

#[test]
fn resetting_a_group_reaches_it_under_a_dotted_table_name_with_spaces() {
    let (_dir, root) = folder();
    project_file(
        &root,
        "\"diagnostics.groups\" = { \" modeling \" = false, naming = false }\n",
    );
    assert_eq!(diagnostics(&root).groups.get("modeling"), Some(&false));
    set_project_group(&root, "modeling", None).unwrap();
    let found = diagnostics(&root);
    assert_eq!(found.groups.get("modeling"), None);
    assert_eq!(found.groups.get("naming"), Some(&false));
}

#[test]
fn resetting_a_rule_keeps_the_other_rules_of_an_inline_table() {
    let (_dir, root) = folder();
    project_file(
        &root,
        "[diagnostics]\nrules = { \"prefix.unused\" = false, \"import.unused\" = false }\ngroups = { modeling = false, naming = false }\n",
    );
    set_project_rule(&root, "prefix.unused", None).unwrap();
    set_project_group(&root, "modeling", None).unwrap();
    let found = diagnostics(&root);
    assert_eq!(found.rules.get("prefix.unused"), None);
    assert_eq!(
        found.rules.get("import.unused"),
        Some(&RuleSetting::Enabled(false))
    );
    assert_eq!(found.groups.get("modeling"), None);
    assert_eq!(found.groups.get("naming"), Some(&false));
    set_project_rule(&root, "class.cycle", Some(&RuleSetting::Enabled(false))).unwrap();
    set_project_group(&root, "imports", Some(false)).unwrap();
    let found = diagnostics(&root);
    assert_eq!(
        found.rules.get("import.unused"),
        Some(&RuleSetting::Enabled(false))
    );
    assert_eq!(
        found.rules.get("class.cycle"),
        Some(&RuleSetting::Enabled(false))
    );
    assert_eq!(found.groups.get("naming"), Some(&false));
    assert_eq!(found.groups.get("imports"), Some(&false));
}

#[test]
fn setting_a_target_keeps_the_others_of_an_inline_array_of_tables() {
    let (_dir, root) = folder();
    project_file(
        &root,
        "[language]\ntarget = [{ file = \"a.ttl\", ontology = \"EL\" }, { file = \"b.ttl\", ontology = \"QL\" }]\n",
    );
    let target = |file: &str, ontology: &str| LanguageTarget {
        file: key(&root, file),
        ontology: vec![ontology.to_owned()],
        closure: Vec::new(),
    };
    assert_eq!(
        read(&root).language_targets(),
        [target("a.ttl", "EL"), target("b.ttl", "QL")]
    );
    let bytes = settings::with_language_target(&root, &target("b.ttl", "RL")).unwrap();
    apply(&root, PROJECT_SETTINGS, bytes);
    assert_eq!(
        read(&root).language_targets(),
        [target("a.ttl", "EL"), target("b.ttl", "RL")]
    );
    assert!(
        project_text(&root).contains("[[language.target]]"),
        "{}",
        project_text(&root)
    );
}

#[test]
fn suppressing_keeps_the_entries_of_an_inline_array_of_tables() {
    let (_dir, root) = folder();
    fs::write(
        root.join(SUPPRESSIONS),
        "suppress = [{ rule = \"r\", file = \"f.ttl\" }]\n",
    )
    .unwrap();
    let old = Suppression {
        rule: "r".to_owned(),
        file: key(&root, "f.ttl"),
        at: None,
    };
    assert_eq!(
        settings::read_suppressions(&root).unwrap(),
        std::slice::from_ref(&old)
    );
    let new = Suppression {
        rule: "s".to_owned(),
        file: key(&root, "g.ttl"),
        at: Some("prefix:p".to_owned()),
    };
    let bytes = settings::with_suppression(&root, &new).unwrap();
    apply(&root, SUPPRESSIONS, bytes);
    assert_eq!(
        settings::read_suppressions(&root).unwrap(),
        [old.clone(), new.clone()]
    );
    let bytes = settings::without_suppressions(&root, &[(old.clone(), 0)]).unwrap();
    apply(&root, SUPPRESSIONS, bytes);
    assert_eq!(settings::read_suppressions(&root).unwrap(), [new]);
}

#[test]
fn remembering_a_decision_keeps_the_other_values_of_an_inline_user_table() {
    let (_dir, root) = folder();
    let user = root.join("settings.toml");
    fs::write(
        &user,
        "write = { missing_declarations = \"ask\", mine = 1 }\n",
    )
    .unwrap();
    set_user_missing_declarations(&user, MissingDeclarations::Add).unwrap();
    assert_eq!(
        Settings::read(Some(&user), None, Checks::default())
            .get(&options::WRITE_MISSING_DECLARATIONS),
        MissingDeclarations::Add
    );
    let text = fs::read_to_string(&user).unwrap();
    assert!(
        text.contains("[write]") && text.contains("mine = 1"),
        "{text}"
    );
}

#[test]
fn writing_where_a_table_holds_another_type_is_rejected() {
    let (_dir, root) = folder();
    let unchanged = |text: &str, write: &dyn Fn() -> bool| {
        project_file(&root, text);
        assert!(!write(), "{text}");
        assert_eq!(project_text(&root), text);
    };
    unchanged("project = \"x\"\n", &|| {
        set_name(&root, Some("New")).is_ok()
    });
    unchanged("project = \"x\"\n", &|| {
        settings::with_excluded_project_file(&root, &key(&root, "a.ttl")).is_ok()
    });
    unchanged("[project]\nexclude = 1\n", &|| {
        settings::with_excluded_project_file(&root, &key(&root, "a.ttl")).is_ok()
    });
    unchanged("diagnostics = 3\n", &|| {
        set_project_rule(&root, "r", Some(&RuleSetting::Enabled(false))).is_ok()
    });
    unchanged("[diagnostics]\nrules = \"x\"\n", &|| {
        set_project_rule(&root, "r", None).is_ok()
    });
    unchanged("language = \"x\"\n", &|| {
        settings::with_language_target(
            &root,
            &LanguageTarget {
                file: key(&root, "a.ttl"),
                ontology: vec!["EL".to_owned()],
                closure: Vec::new(),
            },
        )
        .is_ok()
    });
    let user = root.join("settings.toml");
    fs::write(&user, "write = 1\n").unwrap();
    assert!(set_user_missing_declarations(&user, MissingDeclarations::Add).is_err());
    assert_eq!(fs::read_to_string(&user).unwrap(), "write = 1\n");
}

#[test]
fn changing_a_value_keeps_the_comments_of_its_line() {
    let (_dir, root) = folder();
    project_file(
        &root,
        "[project]\n# shown in the title\nname = \"Old\" # not the folder\n",
    );
    set_name(&root, Some("New")).unwrap();
    assert_eq!(
        project_text(&root),
        "version = 1\n[project]\n# shown in the title\nname = \"New\" # not the folder\n"
    );
}

#[test]
fn removing_what_is_not_there_changes_no_file() {
    let (_dir, root) = folder();
    set_project_rule(&root, "r", None).unwrap();
    set_project_group(&root, "g", None).unwrap();
    set_name(&root, None).unwrap();
    assert!(!root.join(PROJECT_SETTINGS).exists());
    let inline = "project = { languages = [\"de\"] }\ndiagnostics = { rules = { a = false } }\n";
    project_file(&root, inline);
    set_project_rule(&root, "b", None).unwrap();
    set_project_group(&root, "g", None).unwrap();
    set_name(&root, None).unwrap();
    assert_eq!(project_text(&root), inline);
    let target = LanguageTarget {
        file: key(&root, "a.ttl"),
        ontology: Vec::new(),
        closure: Vec::new(),
    };
    let bytes = settings::with_language_target(&root, &target).unwrap();
    assert_eq!(String::from_utf8(bytes.after).unwrap(), inline);
}

#[test]
fn empty_inline_arrays_and_nested_inline_tables_take_entries() {
    let (_dir, root) = folder();
    project_file(
        &root,
        "diagnostics = { rules = { a = false } }\nlanguage = { target = [] }\n",
    );
    set_project_rule(&root, "b", Some(&RuleSetting::Enabled(false))).unwrap();
    let found = diagnostics(&root);
    assert_eq!(found.rules.get("a"), Some(&RuleSetting::Enabled(false)));
    assert_eq!(found.rules.get("b"), Some(&RuleSetting::Enabled(false)));
    let target = LanguageTarget {
        file: key(&root, "a.ttl"),
        ontology: vec!["EL".to_owned()],
        closure: Vec::new(),
    };
    let bytes = settings::with_language_target(&root, &target).unwrap();
    apply(&root, PROJECT_SETTINGS, bytes);
    assert_eq!(read(&root).language_targets(), [target]);

    fs::write(root.join(SUPPRESSIONS), "suppress = []\n").unwrap();
    let one = Suppression {
        rule: "r".to_owned(),
        file: key(&root, "f.ttl"),
        at: None,
    };
    let bytes = settings::with_suppression(&root, &one).unwrap();
    apply(&root, SUPPRESSIONS, bytes);
    assert_eq!(settings::read_suppressions(&root).unwrap(), [one]);
}

#[test]
fn a_file_with_crlf_keeps_crlf() {
    let (_dir, root) = folder();
    project_file(&root, "# team\r\n[project]\r\nname = \"Old\"\r\n");
    set_name(&root, Some("New")).unwrap();
    set_project_rule(&root, "r", Some(&RuleSetting::Enabled(false))).unwrap();
    let text = project_text(&root);
    assert!(text.contains("name = \"New\"\r\n"), "{text:?}");
    assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
}

#[cfg(unix)]
#[test]
fn settings_write_keeps_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, root) = folder();
    project_file(&root, "[project]\nname = \"Old\"\n");
    let path = root.join(PROJECT_SETTINGS);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    set_name(&root, Some("New")).unwrap();
    assert!(project_text(&root).contains("New"));
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[cfg(windows)]
#[test]
fn locked_settings_file_is_retried() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_dir, root) = folder();
    project_file(&root, "[project]\nname = \"Old\"\n");
    // Readable for others, but neither replaceable nor deletable while held, like a virus scanner holds it.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(root.join(PROJECT_SETTINGS))
        .unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(60));
        drop(held);
    });
    set_name(&root, Some("New")).unwrap();
    release.join().unwrap();
    assert!(project_text(&root).contains("New"));
}

/// Checks that `change` leaves `after` of the settings file `file` holding `before`, with either line end.
fn assert_changed(
    file: &str,
    before: &str,
    after: &str,
    change: impl Fn(&Utf8Path) -> settings::Planned,
) {
    for crlf in [false, true] {
        let text = |text: &str| match crlf {
            true => text.replace('\n', "\r\n"),
            false => text.to_owned(),
        };
        let (_dir, root) = folder();
        fs::write(root.join(file), text(before)).unwrap();
        let bytes = change(&root).after;
        assert_eq!(String::from_utf8(bytes).unwrap(), text(after), "{before}");
    }
}

#[test]
fn removing_an_entry_keeps_the_comments_above_it() {
    let rule = |root: &Utf8Path| settings::with_project_rule(root, "import.unused", None).unwrap();
    // The file ends up empty but for its head.
    assert_changed(
        PROJECT_SETTINGS,
        "# Rules of the team\n\n[diagnostics.rules]\n\"import.unused\" = false\n",
        "# Rules of the team\nversion = 1\n",
        rule,
    );
    // Also without a line end at the end of the file, and after a byte order mark.
    assert_changed(
        PROJECT_SETTINGS,
        "[diagnostics.rules]\n\"import.unused\" = false\n# end",
        "# end\nversion = 1\n",
        rule,
    );
    assert_changed(
        PROJECT_SETTINGS,
        "\u{FEFF}# Rules of the team\n\n[diagnostics.rules]\n\"import.unused\" = false\n",
        "# Rules of the team\nversion = 1\n",
        rule,
    );
    // The comments go on above the next entry, of the table or the file.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n\n# Rules\n[diagnostics.rules]\n# one\n\"import.unused\" = false # own\n# two\n\"prefix.unused\" = false\n",
        "version = 1\n\n# Rules\n[diagnostics.rules]\n# one\n\n# two\n\"prefix.unused\" = false\n",
        rule,
    );
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n\n# Rules\n[diagnostics.rules]\n# one\n\"import.unused\" = false\n\n[project]\nname = \"n\"\n# end\n",
        "version = 1\n\n# Rules\n# one\n\n[project]\nname = \"n\"\n# end\n",
        rule,
    );
    // An option, the last entry of the file.
    assert_changed(
        PROJECT_SETTINGS,
        "# Head\n\nversion = 1\n\n[project]\nname = \"n\"\n# languages = [\"de\"]\nlanguages = [\"en\"]\n",
        "# Head\n\nversion = 1\n\n[project]\nname = \"n\"\n# languages = [\"de\"]\n",
        |root| {
            settings::plan(
                &root.join(PROJECT_SETTINGS),
                &options::PROJECT_LANGUAGES,
                None,
            )
            .unwrap()
        },
    );
    // A language target.
    let none = LanguageTarget {
        file: key(Utf8Path::new("/p"), "a.ttl"),
        ontology: Vec::new(),
        closure: Vec::new(),
    };
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n\n# EL for the reasoner\n[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\"\n\n[project]\nname = \"n\"\n",
        "version = 1\n\n# EL for the reasoner\n\n[project]\nname = \"n\"\n",
        |root| settings::with_language_target(root, &none).unwrap(),
    );
    // A suppression.
    assert_changed(
        SUPPRESSIONS,
        "# Hidden findings\n\n[[suppress]]\nrule = \"r\"\nfile = \"a.ttl\"\n\n# why\n[[suppress]]\nrule = \"s\"\nfile = \"a.ttl\"\n",
        "# Hidden findings\nversion = 1\n\n# why\n[[suppress]]\nrule = \"s\"\nfile = \"a.ttl\"\n",
        |root| {
            let old = settings::read_suppressions(root).unwrap();
            settings::without_suppressions(root, &[(old[0].clone(), 0)]).unwrap()
        },
    );
}

#[test]
fn excluding_a_file_keeps_each_comment_with_its_entry() {
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[project]\nexclude = [\n    \"a.ttl\", # about a\n]\n",
        "version = 1\n[project]\nexclude = [\n    \"a.ttl\", # about a\n    \"b.ttl\",\n]\n",
        |root| settings::with_excluded_project_file(root, &key(root, "b.ttl")).unwrap(),
    );
    // Without a comma at the end.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[project]\nexclude = [\n    \"a.ttl\" # about a\n]\n",
        "version = 1\n[project]\nexclude = [\n    \"a.ttl\", # about a\n    \"b.ttl\"\n]\n",
        |root| settings::with_excluded_project_file(root, &key(root, "b.ttl")).unwrap(),
    );
}

#[test]
fn a_comment_above_an_inline_array_of_tables_stays_once() {
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[language]\n# for the reasoner\ntarget = [{ file = \"a.ttl\", ontology = \"EL\" }, { file = \"b.ttl\", ontology = \"QL\" }]\n",
        "version = 1\n[language]\n# for the reasoner\n[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\"\n\n[[language.target]]\nfile = \"b.ttl\"\nontology = \"RL\"\n",
        |root| {
            let target = LanguageTarget {
                file: key(root, "b.ttl"),
                ontology: vec!["RL".to_owned()],
                closure: Vec::new(),
            };
            settings::with_language_target(root, &target).unwrap()
        },
    );
    // An empty one has no table yet.
    assert_changed(
        SUPPRESSIONS,
        "version = 1\n# known\nsuppress = []\n",
        "version = 1\n# known\n\n[[suppress]]\nrule = \"r\"\nfile = \"f.ttl\"\n",
        |root| {
            let one = Suppression {
                rule: "r".to_owned(),
                file: key(root, "f.ttl"),
                at: None,
            };
            settings::with_suppression(root, &one).unwrap()
        },
    );
}

/// Plans `list` for the option `setting` of the project.
fn list_of(
    setting: &'static settings::Setting<Vec<String>>,
    list: &'static [&'static str],
) -> impl Fn(&Utf8Path) -> settings::Planned {
    move |root| {
        let list: Vec<String> = list.iter().map(|entry| (*entry).to_owned()).collect();
        settings::plan(&root.join(PROJECT_SETTINGS), setting, Some(&list)).unwrap()
    }
}

#[test]
fn a_list_changed_keeps_the_layout_and_comments_of_its_entries() {
    let names = |list| list_of(&options::RENDERING_NAMES, list);
    // One entry kept as it is spelled, one replaced at its place, one added behind it.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [ # in this order\n    # ours\n    'fragment', # short\n    \"iri\" # long\n    # end\n] # done\n",
        "version = 1\n[rendering]\nnames = [ # in this order\n    # ours\n    'fragment', # short\n    \"rdfs:label\", # long\n    \"prefixed\"\n    # end\n] # done\n",
        names(&["fragment", "rdfs:label", "prefixed"]),
    );
    // An entry that goes leaves its comments, as any entry of a settings file does.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [\n    # ours\n    \"fragment\", # short\n    \"iri\", # long\n]\n",
        "version = 1\n[rendering]\nnames = [\n    # ours\n    # short\n    \"iri\", # long\n]\n",
        names(&["iri"]),
    );
    // On one line it stays on one.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [ 'fragment', \"iri\" ] # done\n",
        "version = 1\n[rendering]\nnames = [ \"prefixed\", 'fragment', \"iri\" ] # done\n",
        names(&["prefixed", "fragment", "iri"]),
    );
    // Something else in place of a list gives way to it.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = \"iri\" # done\n",
        "version = 1\n[rendering]\nnames = [\"iri\"] # done\n",
        names(&["iri"]),
    );
}

#[test]
fn entries_that_change_places_take_their_comments_along() {
    let names = |list| list_of(&options::RENDERING_NAMES, list);
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [\n    \"fragment\", # short\n    # the long one\n    \"iri\"\n]\n",
        "version = 1\n[rendering]\nnames = [\n    # the long one\n    \"iri\",\n    \"fragment\" # short\n]\n",
        names(&["iri", "fragment"]),
    );
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [\"fragment\", \"iri\", 'prefixed']\n",
        "version = 1\n[rendering]\nnames = ['prefixed', \"fragment\", \"iri\"]\n",
        names(&["prefixed", "fragment", "iri"]),
    );
    // A comment behind the bracket is about the list and stays there.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [ # in this order\n    \"fragment\", # short\n    \"iri\", # long\n]\n",
        "version = 1\n[rendering]\nnames = [ # in this order\n    \"iri\", # long\n    \"fragment\", # short\n]\n",
        names(&["iri", "fragment"]),
    );
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [ # in this order\n    \"fragment\", # short\n    \"iri\", # long\n]\n",
        "version = 1\n[rendering]\nnames = [ # in this order\n    # short\n    \"iri\", # long\n]\n",
        names(&["iri"]),
    );
    // The comment above the first entry goes with it only.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [\n    # short\n    \"fragment\", \"iri\"\n]\n",
        "version = 1\n[rendering]\nnames = [\n    \"iri\",\n    # short\n    \"fragment\"\n]\n",
        names(&["iri", "fragment"]),
    );
    // The same entry twice: each keeps its own comment.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [\n    \"iri\", # one\n    \"fragment\",\n    \"iri\", # two\n]\n",
        "version = 1\n[rendering]\nnames = [\n    \"iri\", # one\n    \"iri\", # two\n    \"fragment\",\n]\n",
        names(&["iri", "iri", "fragment"]),
    );
    // Only the first shares its line with the bracket; a comment ends the line all the same.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[rendering]\nnames = [\"fragment\", \"iri\", # long\n    \"prefixed\"]\n",
        "version = 1\n[rendering]\nnames = [\"iri\", # long\n    \"fragment\",\n    \"prefixed\"]\n",
        names(&["iri", "fragment", "prefixed"]),
    );
}

#[test]
fn an_emptied_list_stays_as_an_empty_one() {
    let none = list_of(&options::PROJECT_EXCLUDE, &[]);
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[project]\nexclude = [\n    \"a.ttl\",\n]\n",
        "version = 1\n[project]\nexclude = []\n",
        &none,
    );
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[project]\nexclude = [\n    # drafts\n    \"a.ttl\", # old\n]\n",
        "version = 1\n[project]\nexclude = [\n    # drafts\n    # old\n]\n",
        &none,
    );
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[project]\nexclude = [ # drafts\n    \"a.ttl\",\n]\n",
        "version = 1\n[project]\nexclude = [ # drafts\n]\n",
        &none,
    );
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[project]\nexclude = [ # drafts\n]\n",
        "version = 1\n[project]\nexclude = [ # drafts\n    \"b.ttl\"\n]\n",
        list_of(&options::PROJECT_EXCLUDE, &["b.ttl"]),
    );
    // And takes entries again.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[project]\nexclude = [\n    # drafts\n]\n",
        "version = 1\n[project]\nexclude = [\n    # drafts\n    \"b.ttl\"\n]\n",
        list_of(&options::PROJECT_EXCLUDE, &["b.ttl"]),
    );
}

/// Plans `table` for the namespaces of the project.
fn namespaces(
    table: &'static [(&'static str, &'static str)],
) -> impl Fn(&Utf8Path) -> settings::Planned {
    move |root| {
        let table: Vec<(String, String)> = table
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let path = root.join(PROJECT_SETTINGS);
        settings::plan(&path, &options::NEW_ENTITIES_NAMESPACES, Some(&table)).unwrap()
    }
}

#[test]
fn a_table_changed_keeps_its_comments_and_takes_the_new_order() {
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n\n# Per file\n[new_entities.namespaces]\n# parts\n'a.ttl' = 'http://e/a#' # own\n\"b.ttl\" = \"http://e/b#\"\n\n[project]\nname = \"n\"\n",
        "version = 1\n\n# Per file\n[new_entities.namespaces]\n\"b.ttl\" = \"http://e/b#\"\n# parts\n'a.ttl' = 'http://e/a#' # own\n\"c.ttl\" = \"http://e/c#\"\n\n[project]\nname = \"n\"\n",
        namespaces(&[
            ("b.ttl", "http://e/b#"),
            ("a.ttl", "http://e/a#"),
            ("c.ttl", "http://e/c#"),
        ]),
    );
    // Another value, another name: the comments stay where they are.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[new_entities.namespaces]\n# parts\n\"a.ttl\" = \"http://e/a#\" # own\n\"b.ttl\" = \"http://e/b#\" # other\n",
        "version = 1\n[new_entities.namespaces]\n# parts\n\"a.ttl\" = \"http://e/x#\" # own\n\"c.ttl\" = \"http://e/b#\" # other\n",
        namespaces(&[("a.ttl", "http://e/x#"), ("c.ttl", "http://e/b#")]),
    );
}

#[test]
fn an_entry_that_goes_from_a_table_leaves_its_comments() {
    let before = "version = 1\n[new_entities.namespaces]\n# parts\n\"a.ttl\" = \"http://e/a#\" # own\n\"b.ttl\" = \"http://e/b#\" # other\n\n[project]\nname = \"n\"\n";
    assert_changed(
        PROJECT_SETTINGS,
        before,
        "version = 1\n[new_entities.namespaces]\n# parts\n# own\n\n\"b.ttl\" = \"http://e/b#\" # other\n\n[project]\nname = \"n\"\n",
        namespaces(&[("b.ttl", "http://e/b#")]),
    );
    assert_changed(
        PROJECT_SETTINGS,
        before,
        "version = 1\n# parts\n# own\n# other\n\n[project]\nname = \"n\"\n",
        namespaces(&[]),
    );
}

#[test]
fn entries_that_are_no_text_stay_at_their_place() {
    let names = |list| list_of(&options::RENDERING_NAMES, list);
    let before = "version = 1\n[rendering]\nnames = [\n    5, # five\n    \"fragment\",\n    { ns = \"x\" }, # table\n    \"iri\", # long\n]\n";
    let after = |list: &str| format!("version = 1\n[rendering]\nnames = [\n{list}]\n");
    assert_changed(
        PROJECT_SETTINGS,
        before,
        &after(
            "    5, # five\n    \"iri\", # long\n    \"fragment\",\n    { ns = \"x\" }, # table\n    \"prefixed\",\n",
        ),
        names(&["iri", "fragment", "prefixed"]),
    );
    // A new entry never takes their place, and they stay in a list emptied.
    assert_changed(
        PROJECT_SETTINGS,
        before,
        &after("    5, # five\n    { ns = \"x\" }, # table\n    # long\n"),
        names(&[]),
    );
    let before = "version = 1\n[new_entities.namespaces]\nport = 5 # five\n\"a.ttl\" = \"http://e/a#\"\nmore = { ns = \"x\" }\n";
    assert_changed(
        PROJECT_SETTINGS,
        before,
        "version = 1\n[new_entities.namespaces]\nport = 5 # five\n\"b.ttl\" = \"http://e/b#\"\nmore = { ns = \"x\" }\n\"c.ttl\" = \"http://e/c#\"\n",
        namespaces(&[("b.ttl", "http://e/b#"), ("c.ttl", "http://e/c#")]),
    );
    assert_changed(
        PROJECT_SETTINGS,
        before,
        "version = 1\n[new_entities.namespaces]\nport = 5 # five\nmore = { ns = \"x\" }\n",
        namespaces(&[]),
    );
    // Only a text under the same name replaces one.
    assert_changed(
        PROJECT_SETTINGS,
        before,
        "version = 1\n[new_entities.namespaces]\nport = \"http://e/p#\" # five\nmore = { ns = \"x\" }\n",
        namespaces(&[("port", "http://e/p#")]),
    );
}

#[test]
fn an_emptied_table_goes() {
    // An empty one says nothing: the entries of the layers before count beside its own.
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n[new_entities]\nseparator = \"-\"\n[new_entities.namespaces]\n# parts\n\"a.ttl\" = \"http://e/a#\"\n",
        "version = 1\n[new_entities]\nseparator = \"-\"\n# parts\n",
        namespaces(&[]),
    );
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]

    /// Whatever a list held and holds then, in whatever layout: it reads back as it was set, no comment is lost, the
    /// one behind the bracket stays there and each other one with its entry, and what is no text stays in its order.
    #[test]
    fn any_list_reads_back_as_it_was_written(
        before in proptest::collection::vec(("[a-c𝔘🦉\"\\\\#]{1,3}", 0..5u8), 0..5),
        after in proptest::collection::vec("[a-c𝔘🦉\"\\\\#]{1,3}", 0..5),
        head in proptest::bool::ANY,
        crlf in proptest::bool::ANY,
    ) {
        let (_dir, root) = folder();
        let mut text = "version = 1\n[project]\nexclude = [".to_owned();
        let mut comments = Vec::new();
        // The comment on the line of an entry, with the entry as written.
        let mut own: Vec<(String, String)> = Vec::new();
        if head {
            text += " # head\n";
            comments.push("# head".to_owned());
        }
        for (at, (entry, layout)) in before.iter().enumerate() {
            let written = toml_edit::Value::from(entry.as_str()).to_string();
            match layout {
                0 => text += &format!("{written}, "),
                1 => text += &format!("\n  {written},"),
                2 => text += &format!("\n  # c{at}\n  {written} , # d{at}\n"),
                3 => text += &format!("{written} # c{at}\n  ,"),
                _ => text += &format!("10{at}, "),
            }
            comments.extend(match layout {
                2 => vec![format!("# c{at}"), format!("# d{at}")],
                3 => vec![format!("# c{at}")],
                _ => Vec::new(),
            });
            let alone = before.iter().filter(|(other, _)| other == entry).count() == 1;
            if alone && matches!(layout, 2 | 3) && after.contains(entry) {
                own.push((comments.last().unwrap().clone(), written));
            }
        }
        text += "]\n";
        if crlf {
            text = text.replace('\n', "\r\n");
        }
        project_file(&root, &text);
        let path = root.join(PROJECT_SETTINGS);
        let planned = settings::plan(&path, &options::PROJECT_EXCLUDE, Some(&after)).unwrap();
        let new = String::from_utf8(planned.after).unwrap();
        fs::write(&path, &new).unwrap();
        let read = read(&root).get(&options::PROJECT_EXCLUDE);
        proptest::prop_assert_eq!(&read, &after, "{}\n{}", text, new);
        for comment in &comments {
            proptest::prop_assert_eq!(new.matches(comment.as_str()).count(), 1, "{}: {}\n{}", comment, text, new);
        }
        let line_of = |comment: &str| new.lines().find(|line| line.contains(comment)).unwrap_or_default();
        proptest::prop_assert!(!head || line_of("# head").starts_with("exclude = ["), "{}\n{}", text, new);
        for (comment, entry) in &own {
            proptest::prop_assert!(line_of(comment).contains(entry.as_str()), "{}: {}\n{}", comment, text, new);
        }
        let doc: toml_edit::DocumentMut = new.parse().unwrap();
        let numbers: Vec<i64> = doc["project"]["exclude"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(toml_edit::Value::as_integer)
            .collect();
        let had: Vec<i64> = (0i64..)
            .zip(&before)
            .filter(|(_, (_, layout))| *layout == 4)
            .map(|(at, _)| 100 + at)
            .collect();
        proptest::prop_assert_eq!(numbers, had, "{}\n{}", text, new);
        proptest::prop_assert!(!crlf || !new.replace("\r\n", "").contains('\n'), "{:?}", new);
    }
}

/// The targets of a file are an entry like a rule: they change in the same plan, and the others stay as written.
#[test]
fn a_language_target_changes_beside_other_options() {
    let entry = |name: &str, ontology: &[&str]| {
        let sides = settings::TargetSides {
            ontology: Some(ontology.iter().map(|text| (*text).to_owned()).collect()),
            closure: Some(Vec::new()),
        };
        Change::entry("language.target", name, Some(Value::TargetSides(sides)))
    };
    assert_changed(
        PROJECT_SETTINGS,
        "version = 1\n\n[[language.target]]\nfile = \"a.ttl\" # ours\nontology = [\n  \"EL\", # for now\n]\nclosure = \"DL\"\n\n[[language.target]]\nfile = \"empty.ttl\"\n\n[[language.target]]\nfile = \"b.ttl\"\nontology = \"QL\"\n",
        "version = 1\n\n[[language.target]]\nfile = \"a.ttl\" # ours\nontology = [\n  \"EL\", # for now\n]\n\n[[language.target]]\nfile = \"b.ttl\"\nontology = \"RL\"\n\n[project]\nname = \"New\"\n",
        |root| {
            let changes = [
                entry("a.ttl", &["EL"]),
                entry("sub/../b.ttl", &["RL"]),
                Change::entry("language.target", "empty.ttl", None),
                Change::of("project.name", Some(Value::Text("New".to_owned()))),
            ];
            settings::plan_values(&root.join(PROJECT_SETTINGS), Some(root), &changes).unwrap()
        },
    );
}

/// A side that is cleared goes even if it held no text; the entry goes with it only if the other side holds nothing.
#[test]
fn a_cleared_side_of_a_target_goes_whatever_it_held() {
    let sides = |ontology: Option<&[&str]>, closure: Option<&[&str]>| {
        let side = |texts: Option<&[&str]>| {
            texts.map(|texts| texts.iter().map(|text| (*text).to_owned()).collect())
        };
        settings::TargetSides {
            ontology: side(ontology),
            closure: side(closure),
        }
    };
    let no_ontology = sides(Some(&[]), None);
    let entry = "version = 1\n\n[[language.target]]\nfile = \"a.ttl\"\n";
    for (before, change, after) in [
        (
            "ontology = 5\nclosure = \"DL\"\n",
            &no_ontology,
            Some("closure = \"DL\"\n"),
        ),
        (
            "ontology = \"EL\"\nclosure = [7]\n",
            &no_ontology,
            Some("closure = [7]\n"),
        ),
        (
            "ontology = [7]\nclosure = 5\n",
            &no_ontology,
            Some("closure = 5\n"),
        ),
        ("ontology = 5\n", &no_ontology, None),
        ("ontology = \"EL\"\nclosure = [\"\"]\n", &no_ontology, None),
        (
            "ontology = \"EL\"\nclosure = [7]\n",
            &sides(Some(&[]), Some(&[])),
            None,
        ),
        (
            "ontology = \"EL\"\nclosure = [7]\n",
            &sides(Some(&["QL"]), None),
            Some("ontology = \"QL\"\nclosure = [7]\n"),
        ),
        // Written although it has the text already, since it holds something else besides.
        (
            "ontology = [\"EL\", 7]\n",
            &sides(Some(&["EL"]), None),
            Some("ontology = \"EL\"\n"),
        ),
    ] {
        let after = after.map_or("version = 1\n".to_owned(), |after| {
            format!("{entry}{after}")
        });
        assert_changed(
            PROJECT_SETTINGS,
            &format!("{entry}{before}"),
            &after,
            |root| {
                let value = Some(Value::TargetSides(change.clone()));
                let changes = [Change::entry("language.target", "a.ttl", value)];
                settings::plan_values(&root.join(PROJECT_SETTINGS), Some(root), &changes).unwrap()
            },
        );
    }
    // Also where the targets are changed as they are read.
    assert_changed(
        PROJECT_SETTINGS,
        &format!("{entry}ontology = \"EL\"\nclosure = [7]\n"),
        &format!("{entry}closure = [7]\n"),
        |root| {
            settings::with_language_target_changed(root, &key(root, "a.ttl"), |target| {
                target.ontology.clear();
                Ok::<_, settings::SettingsError>(())
            })
            .unwrap()
        },
    );
}

/// A text over several lines keeps no comment from staying; what looks like one in the text is none.
#[test]
fn comments_stay_beside_a_text_over_several_lines() {
    for quotes in ["\"\"\"", "'''"] {
        let name = format!("name = {quotes}\n# no comment\n\nend{quotes} # name\n");
        assert_changed(
            PROJECT_SETTINGS,
            &format!(
                "version = 1\n[project]\n{name}\n[diagnostics.rules]\n# why\n\"import.unused\" = false\n\"prefix.unused\" = false\n"
            ),
            &format!(
                "version = 1\n[project]\n{name}\n[diagnostics.rules]\n# why\n\n\"prefix.unused\" = false\n"
            ),
            |root| settings::with_project_rule(root, "import.unused", None).unwrap(),
        );
        // The text itself goes: only the comment that is one stays.
        assert_changed(
            PROJECT_SETTINGS,
            &format!("version = 1\n[project]\n# ours\n{name}exclude = [\"a.ttl\"]\n"),
            "version = 1\n[project]\n# ours\n\nexclude = [\"a.ttl\"]\n",
            |root| {
                let gone = [Change::of("project.name", None)];
                settings::plan_values(&root.join(PROJECT_SETTINGS), Some(root), &gone).unwrap()
            },
        );
    }
}
