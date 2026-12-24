//! Every writer of the settings files changes only what it is asked to change, whatever valid TOML form the file
//! uses for its tables: hand-written inline tables, dotted keys and inline arrays of tables keep their other values
//! and take the form Noesis writes itself.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::fs;

use camino::{Utf8Path, Utf8PathBuf};
use settings::{
    Checks, DiagnosticSettings, FileKey, LanguageTarget, MissingDeclarations, PROJECT_SETTINGS,
    RuleSetting, SUPPRESSIONS, Settings, Suppression, options,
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
    write(root, settings::with_project_group(root, group, on))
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
    let plan = settings::with_file_moved(&root, &moves).unwrap();
    assert!(plan.is_empty(), "unrelated exclusions must stay intact");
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
    let bytes = settings::without_suppression(&root, &old, 0).unwrap();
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
            settings::without_suppression(root, &old[0], 0).unwrap()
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
