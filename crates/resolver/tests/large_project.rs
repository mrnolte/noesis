//! The generated large project (`testkit::large_project`), which `benches/open.rs` measures.

mod common;

use common::Folder;
use resolver::{Origin, ProjectOptions, WebOptions, open};
use tasks::TaskManager;
use testkit::large_project::{CLOSURE_COMPONENTS, IMPORTS, MAIN_COMPONENTS};

/// Whether `n` is within 1 % of `expected`.
fn about(n: usize, expected: usize) -> bool {
    n.abs_diff(expected) * 100 <= expected
}

#[test]
fn project_has_expected_size() {
    let dir = Folder::new();
    let project = testkit::large_project::write(dir.path.as_std_path()).expect("written");
    let project = camino::Utf8PathBuf::from_path_buf(project).expect("UTF-8");
    let options = ProjectOptions {
        excluded: Default::default(),
        web: WebOptions {
            offline: true,
            ..WebOptions::default()
        },
        cache: Some(dir.path.join("cache")),
    };
    let tasks = TaskManager::new().expect("task manager");
    let group = tasks.group("Open", tasks::TaskKind::Load, true);
    let project = open(&project, &options, &group).expect("opens");

    assert!(project.problems.is_empty(), "{:?}", project.problems);
    assert_eq!(project.documents.len(), 1 + IMPORTS);
    let main: Vec<_> = project
        .documents
        .iter()
        .filter(|d| d.origin == Origin::Project)
        .collect();
    assert_eq!(main.len(), 1, "one ontology in the project");
    assert!(
        project
            .documents
            .iter()
            .all(|d| d.parsed.unmapped == model::Unmapped::default()),
        "every triple maps to OWL"
    );
    let in_main = main[0].parsed.components.len();
    let closure: usize = project
        .documents
        .iter()
        .map(|d| d.parsed.components.len())
        .sum();
    assert!(about(in_main, MAIN_COMPONENTS), "main: {in_main}");
    assert!(about(closure, CLOSURE_COMPONENTS), "closure: {closure}");
}
