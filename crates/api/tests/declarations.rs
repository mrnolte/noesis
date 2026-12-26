//! A change into a document whose format needs declarations the change lacks: the core asks, adds them in the same
//! undo step when the user agrees, and remembers the decision in the user settings.

mod common;

use std::fs;

use api::dto::{AxiomIdDto, CommandDto, DocIdDto, ErrorCode, ErrorDto, TransactionDto};
use api::{ApiError, Core, DocId, OpenOptions, ProjectInfo};
use camino::Utf8PathBuf;
use common::{Folder, folder};
use model::{ComponentKind, Kinded};

const SOURCE_OFN: &str = "Prefix(:=<http://example.org/s#>)\nOntology(<http://example.org/s>\n\
    Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\n\
    SubClassOf(:A ObjectSomeValuesFrom(:r :B))\nSubClassOf(:C ObjectSomeValuesFrom(:t :B))\n)\n";

const TARGET_TTL: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n\
    <http://example.org/t> a owl:Ontology .\n";

struct Open {
    core: Core,
    info: ProjectInfo,
    user: Utf8PathBuf,
    _folders: (Folder, Folder),
}

fn open() -> Open {
    open_with(SOURCE_OFN)
}

fn open_with(source: &str) -> Open {
    let project = folder();
    fs::write(project.path.join("s.ofn"), source).unwrap_or_else(|e| panic!("{e}"));
    fs::write(project.path.join("t.ttl"), TARGET_TTL).unwrap_or_else(|e| panic!("{e}"));
    let other = folder();
    let user = other.path.join("config/noesis/settings.toml");
    let core = Core::with(api::CoreOptions {
        user_settings: api::UserSettings::at(user.clone()),
        ..api::CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(
            &project.path,
            &OpenOptions {
                offline: true,
                cache: Some(other.path.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    Open {
        core,
        info,
        user,
        _folders: (project, other),
    }
}

fn doc(open: &Open, file: &str) -> DocId {
    open.info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded"))
}

/// The subclass axiom of `s.ofn` whose subclass is `name`.
fn axiom(open: &Open, name: &str) -> AxiomIdDto {
    let source = doc(open, "s.ofn");
    let snapshot = open.core.snapshots().latest();
    let document = snapshot
        .document(source)
        .unwrap_or_else(|| panic!("no s.ofn"));
    let key = document
        .store()
        .iter()
        .find(|(_, comp)| {
            comp.kind() == ComponentKind::SubClassOf
                && format!("{:?}", comp.component).contains(&format!("s#{name}\""))
        })
        .map(|(key, _)| key)
        .unwrap_or_else(|| panic!("no axiom of {name}"));
    AxiomIdDto {
        doc: DocIdDto::from(source),
        key: key.raw(),
    }
}

fn move_to_turtle(open: &Open, name: &str) -> Result<api::dto::AppliedDto, ApiError> {
    move_all_to_turtle(open, &[name])
}

fn move_all_to_turtle(open: &Open, names: &[&str]) -> Result<api::dto::AppliedDto, ApiError> {
    open.core.execute(TransactionDto {
        label: api::foreign("Move"),
        commands: vec![CommandDto::MoveComponents {
            ids: names.iter().map(|name| axiom(open, name)).collect(),
            to: DocIdDto::from(doc(open, "t.ttl")),
        }],
        expected: open.core.snapshots().latest().revision().into(),
    })
}

fn turtle(open: &Open) -> String {
    let (_, sources) = open.core.snapshots().latest_with_sources();
    sources
        .get(doc(open, "t.ttl"))
        .map(|source| source.text().to_string())
        .unwrap_or_default()
}

#[test]
fn missing_declarations_are_asked_for_then_added_in_one_undo_step_and_remembered() {
    let open = open();
    let before = turtle(&open);
    let error = ErrorDto::from(move_to_turtle(&open, "A").err().unwrap_or_else(|| {
        panic!("moving an axiom with an undeclared property into Turtle did not ask")
    }));
    assert_eq!(error.code, ErrorCode::MissingDeclarations);
    let declarations = error
        .declarations
        .unwrap_or_else(|| panic!("no declarations"));
    assert_eq!(declarations.iris, vec!["http://example.org/s#r".to_owned()]);
    let token = declarations.token.unwrap_or_else(|| panic!("no token"));
    // Nothing changed while the question is open.
    assert_eq!(turtle(&open), before);

    open.core
        .add_declarations(token, true)
        .unwrap_or_else(|e| panic!("{e}"));
    let after = turtle(&open);
    assert!(after.contains("owl:ObjectProperty"), "{after}");
    assert!(after.contains("owl:someValuesFrom"), "{after}");
    let settings = fs::read_to_string(&open.user).unwrap_or_default();
    assert!(
        settings.contains("missing_declarations = \"add\""),
        "{settings}"
    );
    // The token is used up.
    assert!(open.core.add_declarations(token, false).is_err());

    // One undo step takes the axiom and its declaration back.
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(turtle(&open), before);
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(turtle(&open), after);

    // Remembered: the next one is added without asking.
    move_to_turtle(&open, "C").unwrap_or_else(|e| panic!("{e}"));
    assert!(turtle(&open).contains("s#t"), "{}", turtle(&open));
}

#[test]
fn a_failed_settings_write_allows_adding_without_remembering() {
    let open = open();
    let before = turtle(&open);
    let error = ErrorDto::from(
        move_to_turtle(&open, "A")
            .err()
            .unwrap_or_else(|| panic!("did not ask")),
    );
    let token = error
        .declarations
        .and_then(|d| d.token)
        .unwrap_or_else(|| panic!("no token"));
    // A directory in place of the settings file also blocks writes with elevated privileges.
    fs::create_dir_all(&open.user).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        open.core.add_declarations(token, true),
        Err(ApiError::Settings(_))
    ));
    assert_eq!(turtle(&open), before);
    open.core
        .add_declarations(token, false)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(turtle(&open).contains("owl:someValuesFrom"));
    assert!(open.core.add_declarations(token, false).is_err());
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(turtle(&open), before);
}

#[test]
fn a_change_waiting_for_declarations_ends_with_its_project() {
    let open = open();
    let error = ErrorDto::from(
        move_to_turtle(&open, "A")
            .err()
            .unwrap_or_else(|| panic!("did not ask")),
    );
    let token = error
        .declarations
        .and_then(|d| d.token)
        .unwrap_or_else(|| panic!("no token"));
    open.core
        .close_project(&api::CloseOptions {
            discard_unsaved: true,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(open.core.add_declarations(token, true).is_err());
    // Nothing was remembered either.
    assert!(!open.user.exists());
}

#[test]
fn an_iri_needed_as_two_kinds_is_asked_for_once() {
    let open = open_with(
        "Prefix(:=<http://example.org/s#>)
Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
         Ontology(<http://example.org/s>
Declaration(Class(:A))
Declaration(Class(:B))
Declaration(Class(:C))
         SubClassOf(:A ObjectSomeValuesFrom(:r :B))
SubClassOf(:C DataSomeValuesFrom(:r xsd:integer))
)
",
    );
    let error = ErrorDto::from(
        move_all_to_turtle(&open, &["A", "C"])
            .err()
            .unwrap_or_else(|| panic!("did not ask")),
    );
    let iris = error.declarations.map(|d| d.iris).unwrap_or_default();
    assert_eq!(iris, vec!["http://example.org/s#r".to_owned()]);
}
