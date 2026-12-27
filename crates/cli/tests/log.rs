//! `--log`: what the command line tells on stderr about its work, while stdout stays as it is.

use std::process::{Command, Output};

const ONTOLOGY: &str = "@prefix : <http://example.org/a#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/a> a owl:Ontology ; owl:imports <http://example.org/nowhere> .

:A a owl:Class ; rdfs:label \"zq7 label\" .
";

fn noesis(folder: &tempfile::TempDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_noesis"))
        .arg("--profile")
        .arg(folder.path().join("profile"))
        .args(args)
        // The variable of the app does not reach the command line.
        .env("NOESIS_LOG", "trace")
        .output()
        .unwrap_or_else(|e| panic!("noesis starts: {e}"))
}

fn folder() -> (tempfile::TempDir, String) {
    let folder = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let project = folder.path().join("project");
    std::fs::create_dir(&project).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(project.join("a.ttl"), ONTOLOGY).unwrap_or_else(|e| panic!("{e}"));
    let project = project.to_string_lossy().into_owned();
    (folder, project)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_level_changes_stderr_and_nothing_else() {
    let (folder, project) = folder();
    let check = |log: &[&str]| {
        let mut args = vec!["check", project.as_str(), "--offline"];
        args.extend(log);
        noesis(&folder, &args)
    };
    let plain = check(&[]);
    assert!(!plain.stdout.is_empty());
    let mut lines = Vec::new();
    for level in ["error", "warn", "info", "debug", "trace"] {
        let run = check(&["--log", level]);
        assert_eq!(run.stdout, plain.stdout, "{level}");
        assert_eq!(run.status.code(), plain.status.code(), "{level}");
        assert!(!stderr(&run).contains("zq7"), "{}", stderr(&run));
        lines.push(stderr(&run).lines().count());
    }
    assert!(lines.is_sorted(), "{lines:?}");
    assert!(lines[2] > lines[1] && lines[3] > lines[2], "{lines:?}");
    let info = stderr(&check(&["--log", "info"]));
    assert!(info.contains("file loaded file="), "{info}");
    // Without the option, warnings are told as with `warn`.
    assert_eq!(stderr(&plain).lines().count(), lines[1]);
}

#[test]
fn an_unknown_level_is_refused_with_the_known_ones() {
    let (folder, project) = folder();
    let run = noesis(&folder, &["--log", "loud", "check", &project]);
    assert_eq!(run.status.code(), Some(2));
    assert!(run.stdout.is_empty());
    let said = stderr(&run);
    assert!(said.contains("'loud'"), "{said}");
    assert!(said.contains("error, warn, info, debug, trace"), "{said}");
}
