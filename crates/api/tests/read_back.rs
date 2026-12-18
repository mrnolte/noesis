//! A change into Turtle that RDF would read back as other axioms: refused with a quick fix that takes what RDF reads,
//! or taken at once as the settings say.

mod common;

use std::fs;

use api::dto::{AxiomIdDto, CommandDto, DocIdDto, ErrorCode, ErrorDto, TransactionDto};
use api::{ApiError, Core, DocId, OpenOptions, ProjectInfo, QuickFixKind};
use camino::Utf8PathBuf;
use common::{Folder, folder};
use model::{ComponentKind, Kinded};

const SOURCE_OFN: &str = "Prefix(:=<http://example.org/t#>)\nOntology(<http://example.org/s>\n\
    Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\n\
    EquivalentClasses(:A :B :C)\n)\n";

const TARGET_TTL: &str = "@prefix : <http://example.org/t#> .\n\
    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n\
    <http://example.org/t> a owl:Ontology .\n\n\
    :A a owl:Class .\n\n:B a owl:Class .\n\n:C a owl:Class .\n";

struct Open {
    core: Core,
    info: ProjectInfo,
    _folders: (Folder, Folder),
}

fn open(user_settings: Option<&str>) -> Open {
    let project = folder();
    fs::write(project.path.join("s.ofn"), SOURCE_OFN).unwrap_or_else(|e| panic!("{e}"));
    fs::write(project.path.join("t.ttl"), TARGET_TTL).unwrap_or_else(|e| panic!("{e}"));
    let other = folder();
    let user: Utf8PathBuf = other.path.join("config/noesis/settings.toml");
    if let Some(text) = user_settings {
        if let Some(parent) = user.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::write(&user, text).unwrap_or_else(|e| panic!("{e}"));
    }
    let core = Core::with(api::CoreOptions {
        user_settings: api::UserSettings::at(user),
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

/// The equivalence of `s.ofn`.
fn equivalence(open: &Open) -> AxiomIdDto {
    let source = doc(open, "s.ofn");
    let snapshot = open.core.snapshots().latest();
    let key = snapshot
        .document(source)
        .and_then(|d| {
            d.store()
                .iter()
                .find(|(_, comp)| comp.kind() == ComponentKind::EquivalentClasses)
                .map(|(key, _)| key)
        })
        .unwrap_or_else(|| panic!("no equivalence in s.ofn"));
    AxiomIdDto {
        doc: DocIdDto::from(source),
        key: key.raw(),
    }
}

fn move_to_turtle(open: &Open) -> Result<api::dto::AppliedDto, ApiError> {
    open.core.execute(TransactionDto {
        label: "Move".to_owned(),
        commands: vec![CommandDto::MoveComponents {
            ids: vec![equivalence(open)],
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

/// The equivalences of `t.ttl`.
fn equivalences(open: &Open) -> usize {
    let snapshot = open.core.snapshots().latest();
    snapshot
        .document(doc(open, "t.ttl"))
        .map(|d| {
            d.store()
                .iter()
                .filter(|(_, comp)| comp.kind() == ComponentKind::EquivalentClasses)
                .count()
        })
        .unwrap_or_default()
}

/// The token of the quick fix that keeps what RDF reads, offered first at the refusal.
fn offered(error: &ErrorDto) -> u64 {
    assert_eq!(error.code, ErrorCode::Rejected, "{}", error.message);
    let fix = error
        .diagnostics
        .first()
        .and_then(|d| d.fixes.first())
        .unwrap_or_else(|| panic!("no quick fix: {error:?}"));
    assert_eq!(fix.title.plain(|p| p.to_string()), "Keep What RDF Reads");
    match fix.kind {
        QuickFixKind::AcceptReadBack { token } => token,
        _ => panic!("{fix:?}"),
    }
}

#[test]
fn rejected_read_back_is_kept_and_accepted_in_one_undo_step() {
    let open = open(None);
    let before = turtle(&open);
    let error = ErrorDto::from(
        move_to_turtle(&open)
            .err()
            .unwrap_or_else(|| panic!("an equivalence of three classes was written into Turtle")),
    );
    let token = offered(&error);
    assert_eq!(turtle(&open), before);
    // A token is valid only for its kind of decision.
    assert!(open.core.add_declarations(token, false).is_err());

    open.core
        .accept_read_back(token)
        .unwrap_or_else(|e| panic!("{e}"));
    let after = turtle(&open);
    assert_eq!(equivalences(&open), 2, "{after}");
    // The statement of `:A` holds both equivalences, in whichever order.
    let a = after
        .split(" .\n")
        .find(|s| s.trim_start().starts_with(":A "))
        .unwrap_or_else(|| panic!("{after}"));
    assert!(
        a.contains("owl:equivalentClass") && a.contains(":B") && a.contains(":C"),
        "{after}"
    );
    // The token is used up.
    assert!(open.core.accept_read_back(token).is_err());

    // One undo step takes both back and returns the equivalence to `s.ofn`.
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(turtle(&open), before);
    equivalence(&open);
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(turtle(&open), after);
}

#[test]
fn reads_differently_setting_accepts_without_asking() {
    let open = open(Some("[write]\nreads_differently = \"accept\"\n"));
    move_to_turtle(&open).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(equivalences(&open), 2, "{}", turtle(&open));
}

#[test]
fn a_change_waiting_for_read_back_ends_with_its_project() {
    let open = open(None);
    let error = ErrorDto::from(
        move_to_turtle(&open)
            .err()
            .unwrap_or_else(|| panic!("not refused")),
    );
    let token = offered(&error);
    open.core
        .close_project(&api::CloseOptions {
            discard_unsaved: true,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(open.core.accept_read_back(token).is_err());
}

const TWO_OFN: &str = "Prefix(:=<http://example.org/t#>)\nOntology(<http://example.org/s>\n\
    Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\n\
    Declaration(Class(:D))\nDeclaration(Class(:E))\nDeclaration(Class(:F))\n\
    EquivalentClasses(:A :B :C)\nEquivalentClasses(:D :E :F)\n)\n";

const U_TTL: &str = "@prefix : <http://example.org/t#> .\n\
    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n\
    <http://example.org/u> a owl:Ontology .\n\n\
    :D a owl:Class .\n\n:E a owl:Class .\n\n:F a owl:Class .\n";

/// `s.ofn` with an equivalence of three classes for each of the Turtle files `t.ttl` and `u.ttl`, with the user
/// settings `user_settings`.
fn open_two(user_settings: Option<&str>) -> Open {
    let open = open(user_settings);
    let root = open.info.root.clone();
    fs::write(root.join("s.ofn"), TWO_OFN).unwrap_or_else(|e| panic!("{e}"));
    fs::write(root.join("u.ttl"), U_TTL).unwrap_or_else(|e| panic!("{e}"));
    let paths = [root.join("s.ofn"), root.join("u.ttl")];
    open.core
        .reload(&paths, &api::ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    open.core
        .wait_for_sources()
        .unwrap_or_else(|e| panic!("{e}"));
    let info = open.core.project_info().unwrap_or_else(|e| panic!("{e}"));
    Open { info, ..open }
}

/// The equivalences of `s.ofn`, in the order of the store.
fn source_equivalences(open: &Open) -> Vec<AxiomIdDto> {
    let source = doc(open, "s.ofn");
    let snapshot = open.core.snapshots().latest();
    snapshot
        .document(source)
        .map(|d| {
            d.store()
                .iter()
                .filter(|(_, comp)| comp.kind() == ComponentKind::EquivalentClasses)
                .map(|(key, _)| AxiomIdDto {
                    doc: DocIdDto::from(source),
                    key: key.raw(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One equivalence of `s.ofn` into `t.ttl`, the other into `u.ttl`, in one transaction.
fn move_both(open: &Open) -> Result<api::dto::AppliedDto, ApiError> {
    let ids = source_equivalences(open);
    assert_eq!(ids.len(), 2);
    open.core.execute(TransactionDto {
        label: "Move".to_owned(),
        commands: vec![
            CommandDto::MoveComponents {
                ids: vec![ids[0]],
                to: DocIdDto::from(doc(open, "t.ttl")),
            },
            CommandDto::MoveComponents {
                ids: vec![ids[1]],
                to: DocIdDto::from(doc(open, "u.ttl")),
            },
        ],
        expected: open.core.snapshots().latest().revision().into(),
    })
}

fn text_of(open: &Open, file: &str) -> String {
    let (_, sources) = open.core.snapshots().latest_with_sources();
    sources
        .get(doc(open, file))
        .map(|source| source.text().to_string())
        .unwrap_or_default()
}

#[test]
fn a_refusal_names_every_target_and_keeping_takes_what_it_named() {
    let open = open_two(None);
    let before = (text_of(&open, "t.ttl"), text_of(&open, "u.ttl"));
    let error = ErrorDto::from(
        move_both(&open)
            .err()
            .unwrap_or_else(|| panic!("not refused")),
    );
    let token = offered(&error);
    let named: Vec<_> = error
        .diagnostics
        .iter()
        .flat_map(|d| d.locations.iter().filter_map(|l| l.doc))
        .collect();
    for file in ["t.ttl", "u.ttl"] {
        assert!(
            named.contains(&doc(&open, file)),
            "{file} not named: {error:?}"
        );
    }
    assert_eq!((text_of(&open, "t.ttl"), text_of(&open, "u.ttl")), before);
    open.core
        .accept_read_back(token)
        .unwrap_or_else(|e| panic!("{e}"));
    for file in ["t.ttl", "u.ttl"] {
        assert!(
            text_of(&open, file).contains("owl:equivalentClass"),
            "{file}"
        );
    }
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((text_of(&open, "t.ttl"), text_of(&open, "u.ttl")), before);
    assert_eq!(source_equivalences(&open).len(), 2);
}

/// The user's setting takes what every document reads back, without asking.
#[test]
fn the_setting_takes_the_readings_back_of_every_target() {
    let open = open_two(Some("[write]\nreads_differently = \"accept\"\n"));
    move_both(&open).unwrap_or_else(|e| panic!("{e}"));
    for file in ["t.ttl", "u.ttl"] {
        assert!(
            text_of(&open, file).contains("owl:equivalentClass"),
            "{file}"
        );
    }
}

/// Changed after the refusal, the refused axioms are not taken as they were shown.
#[test]
fn keeping_after_a_change_to_the_refused_axioms_takes_nothing() {
    let open = open_two(None);
    let before = (text_of(&open, "t.ttl"), text_of(&open, "u.ttl"));
    let error = ErrorDto::from(
        move_both(&open)
            .err()
            .unwrap_or_else(|| panic!("not refused")),
    );
    let token = offered(&error);
    let second = source_equivalences(&open)[1];
    open.core
        .execute(TransactionDto {
            label: "Remove".to_owned(),
            commands: vec![CommandDto::RemoveComponent { id: second }],
            expected: open.core.snapshots().latest().revision().into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(open.core.accept_read_back(token).is_err());
    assert_eq!((text_of(&open, "t.ttl"), text_of(&open, "u.ttl")), before);
}

#[test]
fn a_dismissed_refusal_takes_nothing() {
    let open = open_two(None);
    let before = (text_of(&open, "t.ttl"), text_of(&open, "u.ttl"));
    let error = ErrorDto::from(
        move_both(&open)
            .err()
            .unwrap_or_else(|| panic!("not refused")),
    );
    let token = offered(&error);
    open.core.discard_declarations(token);
    assert!(open.core.accept_read_back(token).is_err());
    assert_eq!((text_of(&open, "t.ttl"), text_of(&open, "u.ttl")), before);
}
