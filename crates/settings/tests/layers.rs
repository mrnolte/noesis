//! Settings in layers: each file read once against the schema, what does not fit a problem at its place, the value
//! of the layer before or the default in its stead.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::fs;

use camino::{Utf8Path, Utf8PathBuf};
use settings::{
    Checks, FileKey, LOCAL_SETTINGS, Layer, MissingDeclarations, PROJECT_SETTINGS, ProblemKind,
    RuleSetting, Settings, options,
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

fn folder() -> (tempfile::TempDir, Utf8PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned()).unwrap();
    fs::create_dir_all(root.join(".noesis")).unwrap();
    (dir, root)
}

fn write(path: &Utf8Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(file: &Utf8Path, root: &Utf8Path) -> Settings {
    Settings::read(Some(file), Some(root), Checks::default())
}

/// The problems of `settings` as `line:column kind message`.
fn problems(settings: &Settings) -> Vec<String> {
    settings
        .problems()
        .map(|p| {
            format!(
                "{}:{} {:?} {}",
                p.line.unwrap_or(0),
                p.column.unwrap_or(0),
                p.kind,
                p.wrong
            )
        })
        .collect()
}

#[test]
fn later_layer_overrides_earlier_and_names_its_origin() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    let settings = || read(&user, &root);
    assert!(settings().get(&options::WRITE_READ_BACK));
    assert_eq!(settings().origin(&options::WRITE_READ_BACK), Layer::Default);
    write(&user, "[write]\nread_back = false\n");
    assert!(!settings().get(&options::WRITE_READ_BACK));
    assert_eq!(settings().origin(&options::WRITE_READ_BACK), Layer::User);
    write(&root.join(PROJECT_SETTINGS), "[write]\nread_back = true\n");
    assert!(settings().get(&options::WRITE_READ_BACK));
    assert_eq!(settings().origin(&options::WRITE_READ_BACK), Layer::Project);
    // Tables of rules merge entry by entry; the local layer comes last.
    write(
        &root.join(PROJECT_SETTINGS),
        "[diagnostics.rules]\n\"import.unused\" = false\n\"prefix.unused\" = \"Error\"\n",
    );
    write(
        &root.join(LOCAL_SETTINGS),
        "[diagnostics.rules]\n\"prefix.unused\" = true\n",
    );
    let rules = settings().get(&options::DIAGNOSTICS_RULES);
    assert_eq!(
        rules.get("import.unused"),
        Some(&RuleSetting::Enabled(false))
    );
    assert_eq!(
        rules.get("prefix.unused"),
        Some(&RuleSetting::Enabled(true))
    );
    assert_eq!(
        settings().origin(&options::DIAGNOSTICS_RULES),
        Layer::ProjectLocal
    );
}

#[test]
fn document_layer_applies_only_to_its_file() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    write(
        &root.join(PROJECT_SETTINGS),
        "[documents.\"a.ttl\".write]\nread_back = false\n",
    );
    let settings = read(&user, &root);
    let a = FileKey::of(&root, Utf8Path::new("a.ttl"));
    let b = FileKey::of(&root, Utf8Path::new("b.ttl"));
    // No option allows the layer yet: the entry is a problem and counts for no file.
    assert!(settings.get_for(&options::WRITE_READ_BACK, &a));
    assert!(settings.get_for(&options::WRITE_READ_BACK, &b));
    assert_eq!(
        problems(&settings),
        ["2:1 Invalid `write.read_back` cannot be set for a single document."]
    );
}

#[test]
fn value_at_a_layer_it_does_not_allow_is_a_problem() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    write(&user, "[project]\nname = \"Mine\"\n");
    write(
        &root.join(PROJECT_SETTINGS),
        "[windows]\nunsaved_on_close = \"project_window\"\n",
    );
    let settings = read(&user, &root);
    assert_eq!(settings.get(&options::PROJECT_NAME), None);
    assert_eq!(
        settings.get(&options::WINDOWS_UNSAVED_ON_CLOSE),
        settings::UnsavedOnClose::EachWindow
    );
    assert_eq!(
        problems(&settings),
        [
            "2:1 Invalid `project.name` cannot be set in the user settings.",
            "2:1 Invalid `windows.unsaved_on_close` cannot be set in the project settings.",
        ]
    );
}

#[test]
fn invalid_value_is_a_problem_at_its_place_and_falls_back() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    write(&user, "[write]\nmissing_declarations = \"add\"\n");
    write(
        &root.join(PROJECT_SETTINGS),
        concat!(
            "[write]\n",
            "missing_declarations = \"always\"\n",
            "read_back = \"no\"\n",
            "[project]\n",
            "languages = [\"de\", 3]\n",
            "[diagnostics.rules]\n",
            "\"a.b\" = \"Loud\"\n",
            "[[language.target]]\n",
            "ontology = \"EL\"\n",
        ),
    );
    let settings = read(&user, &root);
    assert_eq!(
        settings.get(&options::WRITE_MISSING_DECLARATIONS),
        MissingDeclarations::Add,
        "the user's value, as the project's does not count"
    );
    assert!(settings.get(&options::WRITE_READ_BACK), "the default");
    assert_eq!(settings.get(&options::PROJECT_LANGUAGES), ["de"]);
    assert!(settings.get(&options::DIAGNOSTICS_RULES).is_empty());
    assert!(settings.language_targets().is_empty());
    assert_eq!(
        problems(&settings),
        [
            "2:24 Invalid `write.missing_declarations` must be one of `ask` or `add`.",
            "3:13 Invalid `write.read_back` must be true or false.",
            "5:20 Invalid The entries of `project.languages` must be texts.",
            "7:9 Invalid `a.b` in `diagnostics.rules` must be false, true or a severity (`Error`, `Warning`, \
             `WeakWarning` or `Info`).",
            "9:1 Invalid An entry of `language.target` needs a `file`.",
        ]
    );
}

#[test]
fn unknown_key_is_a_problem_of_its_own_kind() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    write(&user, "[write]\nreed_back = false\n[nothing]\nx = 1\n");
    let settings = read(&user, &root);
    let kinds: Vec<ProblemKind> = settings.problems().map(|p| p.kind).collect();
    assert_eq!(kinds, [ProblemKind::Unknown, ProblemKind::Unknown]);
    assert_eq!(
        problems(&settings),
        [
            "2:1 Unknown Noesis has no setting `write.reed_back`.",
            "3:2 Unknown Noesis has no setting `nothing`.",
        ]
    );
}

#[test]
fn broken_file_is_one_problem_and_its_layer_counts_empty() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    write(&user, "[write]\nread_back = false\n");
    let project = root.join(PROJECT_SETTINGS);
    let check = |text: &[u8], expected: &str| {
        write(&project, text);
        let settings = read(&user, &root);
        assert!(
            !settings.get(&options::WRITE_READ_BACK),
            "the user's value counts: {expected}"
        );
        let found = problems(&settings);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(expected), "{found:?} for {expected}");
    };
    // The place after characters beyond U+FFFF and CRLF counts in characters and lines.
    check(
        "[project]\r\nname = \"𝔄𝔅\" \"x\"\r\n[write]\r\nread_back = true\r\n".as_bytes(),
        "2:13 Invalid The settings file is no valid TOML",
    );
    check(
        "\u{feff}[write]\nread_back = true\n[write\n".as_bytes(),
        "3:7 Invalid The settings file is no valid TOML",
    );
    check(
        b"[write]\nread_back = true\nname = \"\xff\"\n",
        "0:0 Invalid The settings file is no UTF-8 text",
    );
    // A byte order mark alone is no problem.
    write(&project, "\u{feff}[write]\r\nread_back = true\r\n");
    let settings = read(&user, &root);
    assert!(settings.get(&options::WRITE_READ_BACK));
    assert!(problems(&settings).is_empty(), "{:?}", problems(&settings));
}

#[test]
fn newer_version_reads_but_refuses_writes() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    let project = root.join(PROJECT_SETTINGS);
    let text = "version = 7\n[write]\nread_back = false\n[future]\nthing = 1\n";
    write(&project, text);
    let settings = read(&user, &root);
    assert!(
        !settings.get(&options::WRITE_READ_BACK),
        "what it knows counts"
    );
    assert!(settings.project().is_some());
    assert_eq!(
        problems(&settings),
        [
            "1:11 Unknown The settings file is of version 7, written by a newer Noesis; what this one knows \
             counts, and it does not change the file.",
            "4:2 Unknown Noesis has no setting `future`.",
        ]
    );
    let refused = write_setting(
        &project,
        &options::WRITE_READ_BACK,
        Some(&true),
        &atomic_file::Policy::PROJECT_SETTINGS,
    );
    assert!(
        matches!(
            refused,
            Err(settings::SettingsError::Newer { version: 7, .. })
        ),
        "{refused:?}"
    );
    assert_eq!(fs::read_to_string(&project).unwrap(), text);
}

#[test]
fn first_change_writes_the_version() {
    let (_dir, root) = folder();
    let project = root.join(PROJECT_SETTINGS);
    let policy = atomic_file::Policy::PROJECT_SETTINGS;
    write_setting(&project, &options::WRITE_READ_BACK, Some(&false), &policy).unwrap();
    assert_eq!(
        fs::read_to_string(&project).unwrap(),
        "version = 1\n\n[write]\nread_back = false\n"
    );
    // A file of version 1 without the entry gets it with its first change, before what was there.
    write(
        &project,
        "# team\n[load]\nmap_read_only_on_demand = false\n",
    );
    write_setting(&project, &options::WRITE_READ_BACK, Some(&false), &policy).unwrap();
    assert_eq!(
        fs::read_to_string(&project).unwrap(),
        "version = 1\n# team\n[load]\nmap_read_only_on_demand = false\n\n[write]\nread_back = false\n"
    );
    // A comment that heads the file stays first.
    write(
        &project,
        "# Settings of the team\n\n[load]\nmap_read_only_on_demand = false\n",
    );
    write_setting(&project, &options::WRITE_READ_BACK, Some(&false), &policy).unwrap();
    assert_eq!(
        fs::read_to_string(&project).unwrap(),
        "# Settings of the team\nversion = 1\n\n[load]\nmap_read_only_on_demand = false\n\n[write]\nread_back = false\n"
    );
    write(&project, "# team\r\n\r\nname = 1\r\n");
    write_setting(&project, &options::WRITE_READ_BACK, Some(&false), &policy).unwrap();
    assert!(
        fs::read_to_string(&project)
            .unwrap()
            .starts_with("# team\r\nversion = 1\r\n\r\nname = 1\r\n"),
        "{:?}",
        fs::read_to_string(&project).unwrap()
    );
    // Planning no change gives the file as it is, without a version.
    write(&project, "[load]\nmap_read_only_on_demand = false\n");
    let planned = settings::plan(&project, &options::WRITE_READ_BACK, None).unwrap();
    assert!(planned.changes_nothing());
    assert_eq!(planned.after, b"[load]\nmap_read_only_on_demand = false\n");
}

#[test]
fn reset_removes_the_key_at_that_layer_only() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    let project = root.join(PROJECT_SETTINGS);
    write(&user, "[write]\nread_back = false\n");
    write(
        &project,
        "version = 1\n[write]\nread_back = true\nmissing_declarations = \"add\"\n",
    );
    write_setting(
        &project,
        &options::WRITE_READ_BACK,
        None,
        &atomic_file::Policy::PROJECT_SETTINGS,
    )
    .unwrap();
    let settings = read(&user, &root);
    assert!(!settings.get(&options::WRITE_READ_BACK), "the user's again");
    assert_eq!(settings.origin(&options::WRITE_READ_BACK), Layer::User);
    assert_eq!(
        fs::read_to_string(&project).unwrap(),
        "version = 1\n[write]\nmissing_declarations = \"add\"\n"
    );
}

#[test]
fn reset_and_set_reach_the_option_in_every_spelling_read_for_it() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    let project = root.join(PROJECT_SETTINGS);
    write(&user, "[write]\nread_back = false\n");
    let spellings = [
        "\"write.read_back\" = true\n",
        "write.read_back = true\n",
        "write = { read_back = true }\n",
        "[write]\n\"read_back\" = true\n",
        "\"write.read_back\" = true\n[write]\nread_back = true\n",
    ];
    let policy = atomic_file::Policy::PROJECT_SETTINGS;
    for text in spellings {
        write(&project, text);
        assert_eq!(
            read(&user, &root).origin(&options::WRITE_READ_BACK),
            Layer::Project,
            "{text}"
        );
        write_setting(&project, &options::WRITE_READ_BACK, None, &policy).unwrap();
        let settings = read(&user, &root);
        let now = fs::read_to_string(&project).unwrap();
        assert!(!settings.get(&options::WRITE_READ_BACK), "{text} -> {now}");
        assert_eq!(
            settings.origin(&options::WRITE_READ_BACK),
            Layer::User,
            "{text} -> {now}"
        );

        write(&project, text);
        write_setting(&project, &options::WRITE_READ_BACK, Some(&false), &policy).unwrap();
        let settings = read(&user, &root);
        let now = fs::read_to_string(&project).unwrap();
        assert!(!settings.get(&options::WRITE_READ_BACK), "{text} -> {now}");
        assert_eq!(
            settings.origin(&options::WRITE_READ_BACK),
            Layer::Project,
            "{text} -> {now}"
        );
        assert_eq!(now.matches("read_back").count(), 1, "{text} -> {now}");
    }
}

#[test]
fn planned_change_keeps_comments_inline_tables_and_neighbours() {
    let (_dir, root) = folder();
    let project = root.join(PROJECT_SETTINGS);
    write(
        &project,
        "version = 1\n# ours\nwrite = { read_back = true, missing_declarations = \"add\" } # inline\n[load]\nmap_read_only_on_demand = false # why\n",
    );
    let bytes = settings::plan(&project, &options::WRITE_READ_BACK, Some(&false))
        .unwrap()
        .after;
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("# ours"), "{text}");
    assert!(text.contains("missing_declarations = \"add\""), "{text}");
    assert!(text.contains("read_back = false"), "{text}");
    assert!(
        text.contains("map_read_only_on_demand = false # why"),
        "{text}"
    );
    assert_eq!(text.matches("version = 1").count(), 1, "{text}");
}

#[test]
fn writing_a_broken_file_is_refused() {
    let (_dir, root) = folder();
    let project = root.join(PROJECT_SETTINGS);
    let text = "[write\nread_back = true\n";
    write(&project, text);
    let refused = write_setting(
        &project,
        &options::WRITE_READ_BACK,
        Some(&false),
        &atomic_file::Policy::PROJECT_SETTINGS,
    );
    assert!(
        matches!(refused, Err(settings::SettingsError::Syntax { .. })),
        "{refused:?}"
    );
    assert_eq!(fs::read_to_string(&project).unwrap(), text);
}

#[test]
fn checks_of_the_core_are_problems_at_the_entry() {
    let (_dir, root) = folder();
    write(
        &root.join(PROJECT_SETTINGS),
        "[rendering]\nnames = [\"fragment\", \"label\"]\n",
    );
    fn names(value: &settings::Value) -> Vec<(settings::At, settings::Wrong)> {
        match value {
            settings::Value::List(list) => list
                .iter()
                .enumerate()
                .filter(|(_, entry)| *entry == "label")
                .map(|(at, _)| {
                    (
                        settings::At::Index(at),
                        settings::Wrong::NoNameSource("label".to_owned()),
                    )
                })
                .collect(),
            _ => Vec::new(),
        }
    }
    let settings = Settings::read(None, Some(&root), Checks(&[("rendering.names", names)]));
    assert_eq!(
        problems(&settings),
        [format!(
            "2:22 Invalid {}",
            settings::Wrong::NoNameSource("label".to_owned())
        )]
    );
    assert_eq!(
        settings.get(&options::RENDERING_NAMES),
        ["fragment", "label"]
    );
}

#[test]
fn rules_and_groups_count_entry_by_entry_from_the_user_on() {
    let (_dir, root) = folder();
    let user = root.join("user/settings.toml");
    write(
        &user,
        "[diagnostics.rules]\na = false\nb = \"Error\"\nc = \"Error\"\n[diagnostics.groups]\ng = false\nh = false\n",
    );
    let project =
        "[diagnostics.rules]\nb = \"Info\"\nc = \"Info\"\n[diagnostics.groups]\nh = true\n";
    write(&root.join(PROJECT_SETTINGS), project);
    write(
        &root.join(LOCAL_SETTINGS),
        "[diagnostics.rules]\nc = true\n",
    );
    let rules = |settings: &Settings| -> Vec<(String, RuleSetting)> {
        settings.diagnostics().rules.into_iter().collect()
    };
    let severity = |name: &str| RuleSetting::Severity(name.to_owned());
    let settings = read(&user, &root);
    assert_eq!(settings.problems().count(), 0);
    let of_all = [
        ("a".to_owned(), RuleSetting::Enabled(false)),
        ("b".to_owned(), severity("Info")),
        ("c".to_owned(), RuleSetting::Enabled(true)),
    ];
    assert_eq!(rules(&settings), of_all);
    let groups: Vec<_> = settings.diagnostics().groups.into_iter().collect();
    assert_eq!(groups, [("g".to_owned(), false), ("h".to_owned(), true)]);
    // So does what they say of the empty prefix.
    let allowed = |settings: &Settings| {
        settings.get(&settings::options::DIAGNOSTICS_ALLOW_UNUSED_EMPTY_PREFIX)
    };
    let prefixes = root.join("prefixes/settings.toml");
    write(
        &prefixes,
        "[diagnostics]\nallow_unused_empty_prefix = true\n",
    );
    assert!(allowed(&read(&prefixes, &root)));
    for (of_project, expected) in [("", false), ("allow_unused_empty_prefix = true\n", true)] {
        write(
            &root.join(PROJECT_SETTINGS),
            format!("[diagnostics]\nuser_rules = false\n{of_project}"),
        );
        assert_eq!(allowed(&read(&prefixes, &root)), expected);
    }
    // The project leaves out what its users say; folders are a matter of the project alone.
    write(
        &root.join(PROJECT_SETTINGS),
        format!("[diagnostics]\nuser_rules = false\n{project}"),
    );
    let without = read(&user, &root);
    assert_eq!(rules(&without), of_all[1..]);
    assert_eq!(without.diagnostics().groups.len(), 1);
    assert_eq!(
        without.changed(&settings),
        [
            "diagnostics.user_rules",
            "diagnostics.rules",
            "diagnostics.groups"
        ]
    );
    write(
        &user,
        "[diagnostics]\nexclude = [\"x\"]\nuser_rules = false\n",
    );
    assert_eq!(read(&user, &root).problems().count(), 2);
}
