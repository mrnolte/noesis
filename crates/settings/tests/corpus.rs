//! The settings files of the corpus, written by hand in every TOML form, read as they always did.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::fmt::Write as _;

use camino::{Utf8Path, Utf8PathBuf};
use settings::{Checks, Choice, Settings, options};

fn corpus() -> Utf8PathBuf {
    Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/settings")
}

/// Every value the settings give for the project in `root` and the user settings file `user`, one per line.
fn effective(root: &Utf8Path, user: &Utf8Path) -> String {
    let project = Settings::read(None, Some(root), Checks::default());
    let both = Settings::read(Some(user), Some(root), Checks::default());
    let mut out = String::new();
    let mut line = |key: &str, value: String| writeln!(out, "{key} = {value}").unwrap();
    line(
        "project.name",
        format!("{:?}", project.get(&options::PROJECT_NAME)),
    );
    let languages = project.get(&options::PROJECT_LANGUAGES);
    line(
        "project.languages",
        format!("{:?}", (!languages.is_empty()).then_some(languages)),
    );
    let excluded: Vec<String> = project
        .excluded_files()
        .iter()
        .map(ToString::to_string)
        .collect();
    line("project.exclude", format!("{excluded:?}"));
    line(
        "rendering.names",
        format!("{:?}", Some(project.get(&options::RENDERING_NAMES))),
    );
    line(
        "rendering.disambiguate",
        format!("{:?}", Some(project.get(&options::RENDERING_DISAMBIGUATE))),
    );
    line(
        "rendering.show_ambiguous",
        format!(
            "{:?}",
            Some(project.get(&options::RENDERING_SHOW_AMBIGUOUS))
        ),
    );
    let name = |choice: &dyn Fn() -> &'static str| format!("{:?}", Some(choice()));
    line(
        "new_entities.separator",
        name(&|| project.get(&options::NEW_ENTITIES_SEPARATOR).name()),
    );
    line(
        "new_entities.label_case",
        name(&|| project.get(&options::NEW_ENTITIES_LABEL_CASE).name()),
    );
    line(
        "new_entities.iri_display",
        name(&|| project.get(&options::NEW_ENTITIES_IRI_DISPLAY).name()),
    );
    line(
        "new_entities.namespace",
        format!("{:?}", Some(project.get(&options::NEW_ENTITIES_NAMESPACE))),
    );
    line(
        "new_entities.namespaces",
        format!("{:?}", project.get(&options::NEW_ENTITIES_NAMESPACES)),
    );
    let diagnostics = project.diagnostics();
    line("diagnostics.rules", format!("{:?}", diagnostics.rules));
    line("diagnostics.groups", format!("{:?}", diagnostics.groups));
    line(
        "diagnostics.exclude",
        format!("{:?}", Some(diagnostics.exclude)),
    );
    for target in project.language_targets() {
        line(
            "language.target",
            format!("{} {:?} {:?}", target.file, target.ontology, target.closure),
        );
    }
    for suppression in settings::read_suppressions(root).unwrap() {
        line(
            "suppress",
            format!(
                "{} {} {:?}",
                suppression.rule, suppression.file, suppression.at
            ),
        );
    }
    for (name, settings) in [("project only", &project), ("with user", &both)] {
        line(
            &format!("write.missing_declarations ({name})"),
            format!("{:?}", settings.get(&options::WRITE_MISSING_DECLARATIONS)),
        );
        line(
            &format!("write.read_back ({name})"),
            format!("{:?}", settings.get(&options::WRITE_READ_BACK)),
        );
        line(
            &format!("load.map_read_only_on_demand ({name})"),
            format!("{:?}", settings.get(&options::LOAD_MAP_READ_ONLY_ON_DEMAND)),
        );
    }
    line(
        "windows.unsaved_on_close",
        format!("{:?}", both.get(&options::WINDOWS_UNSAVED_ON_CLOSE)),
    );
    out
}

#[test]
fn existing_settings_read_as_before() {
    let root = corpus().join("project");
    let user = corpus().join("user/settings.toml");
    insta::assert_snapshot!(effective(&root, &user));
}
