//! Deeply nested expressions are read or refused, never a stack overflow: an overflow aborts the whole process,
//! so each case runs in a child process (this test binary, filtered to the ignored `nested_case`).

mod common;

use std::fs;
use std::process::Command;

use api::edit::{FieldEditDto, FieldTarget, FieldValueDto};
use api::{ApiError, Core, OpenOptions};
use common::folder;

const MAIN: &str = "http://example.org/main#";

/// Deep enough to overflow any thread stack without a nesting limit.
const DEPTH: usize = 100_000;

fn functional() -> String {
    format!(
        "Prefix(:=<{MAIN}>)\nOntology(<http://example.org/main>\nDeclaration(Class(:A))\n\
         SubClassOf(:C :D)\nSubClassOf(:A {}:B{}))\n",
        "ObjectComplementOf(".repeat(DEPTH),
        ")".repeat(DEPTH)
    )
}

fn manchester() -> String {
    format!(
        "Prefix: : <{MAIN}>\nOntology: <http://example.org/main>\nClass: :C\n    SubClassOf: :D\n\
         Class: :A\n    SubClassOf: {}:B{}\n",
        "not (".repeat(DEPTH),
        ")".repeat(DEPTH)
    )
}

/// One case, run by [`deep_nesting_is_refused_not_a_crash`] in a child process; prints what happened.
#[test]
#[ignore = "run in a child process"]
fn nested_case() {
    let case = std::env::var("NESTED_CASE").unwrap_or_default();
    let dir = folder();
    let project = dir.path.join("project");
    fs::create_dir_all(&project).unwrap_or_else(|e| panic!("{e}"));
    let (file, text) = match case.as_str() {
        "open-functional" => ("main.ofn", functional()),
        "open-manchester" => ("main.omn", manchester()),
        _ => (
            "main.omn",
            format!(
                "Prefix: : <{MAIN}>\nOntology: <http://example.org/main>\n\
                 Class: :A\n    SubClassOf: :B\nClass: :B\n"
            ),
        ),
    };
    fs::write(project.join(file), text).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let cache = folder();
    core.open_project(
        &project,
        &OpenOptions {
            offline: true,
            cache: Some(cache.path.join("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    if case.starts_with("open") {
        let view = core
            .view_entity(&format!("{MAIN}C"))
            .unwrap_or_else(|e| panic!("{e}"));
        let read = view.sections.iter().flat_map(|s| &s.groups).any(|g| {
            g.id == "class.subClassOf"
                && g.rows
                    .iter()
                    .any(|r| r.tokens.iter().map(|t| t.text()).collect::<String>() == "D")
        });
        println!("OUTCOME opened, sibling read: {read}");
        return;
    }
    let view = core
        .view_entity(&format!("{MAIN}A"))
        .unwrap_or_else(|e| panic!("{e}"));
    let id = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .filter(|g| g.id == "class.subClassOf")
        .flat_map(|g| &g.rows)
        .map(|r| r.id)
        .next()
        .unwrap_or_else(|| panic!("no subclass row"));
    let typed = format!("{}B{}", "not (".repeat(DEPTH), ")".repeat(DEPTH));
    let result = core.edit_field(FieldEditDto {
        target: FieldTarget::Row {
            id,
            path: Vec::new(),
            subject: Some(format!("{MAIN}A")),
        },
        value: FieldValueDto::Text { text: typed },
        expected: view.revision,
    });
    match result {
        Err(ApiError::Field(field)) => println!("OUTCOME field error: {}", field.message),
        Err(err) => println!("OUTCOME error: {err}"),
        Ok(_) => println!("OUTCOME accepted"),
    }
}

fn run(case: &str) -> String {
    let exe = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
    let out = Command::new(exe)
        .args(["nested_case", "--exact", "--ignored", "--nocapture"])
        .env("NESTED_CASE", case)
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "{case}: {}\n{stdout}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
        .lines()
        .find_map(|l| l.strip_prefix("OUTCOME "))
        .unwrap_or_else(|| panic!("{case}: no outcome in\n{stdout}"))
        .to_owned()
}

#[test]
fn deep_nesting_is_refused_not_a_crash() {
    for case in ["open-functional", "open-manchester"] {
        assert_eq!(run(case), "opened, sibling read: true", "{case}");
    }
    let field = run("field");
    assert_eq!(field, "field error: Nested more than 128 levels deep");
}
