//! What the settings `[new_entities]` make of a new entity: its IRI, its annotations and the ontology it goes to. The
//! preview shows what is made, and without entries nothing differs from the defaults.

mod common;

use std::collections::BTreeSet;
use std::fs;

use api::dto::{CommandDto, DocIdDto, TransactionDto};
use api::refactor::{Check, NewEntityDto, NewEntityPreview};
use api::view::EntityKindDto;
use api::{Core, DocId, OpenOptions, ProjectInfo};
use common::{Folder, folder};

const O: &str = "http://example.org/o#";

const O_TTL: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix : <http://example.org/o#> .

<http://example.org/o> a owl:Ontology .

:Tool a owl:Class .
:hasPart a owl:ObjectProperty .
";

/// Without a default prefix; it mentions `o#Tool2` without declaring it.
const O2_TTL: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o2> a owl:Ontology .

<http://example.org/o2#X> a owl:Class ; rdfs:subClassOf <http://example.org/o#Tool2> .
";

struct Open {
    core: Core,
    info: ProjectInfo,
    project: Folder,
    other: Folder,
}

/// A project of `files` (name, text), its settings among them, opened offline with the user's settings `user`; `o.ttl`
/// is the current ontology if there is one.
fn open_as(files: &[(&str, &str)], user: &str) -> Open {
    let (project, other) = (folder(), folder());
    for (name, text) in files {
        let path = project.path.join(name);
        fs::create_dir_all(path.parent().unwrap_or(&path)).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&path, text).unwrap_or_else(|e| panic!("{e}"));
    }
    fs::write(other.path.join("settings.toml"), user).unwrap_or_else(|e| panic!("{e}"));
    open_folder(project, other)
}

fn open_folder(project: Folder, other: Folder) -> Open {
    let core = Core::with(api::CoreOptions {
        user_settings: api::UserSettings::at(other.path.join("settings.toml")),
        ..api::CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let info = core
        .open_project(
            &project.path,
            &OpenOptions {
                offline: true,
                cache: Some(other.path.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("open: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let open = Open {
        core,
        info,
        project,
        other,
    };
    if let Some(o) = find(&open, "o.ttl") {
        set_current(&open, o);
    }
    open
}

/// The ontologies `o.ttl` and `o2.ttl` with the project's settings `settings`.
fn open(settings: &str) -> Open {
    open_as(
        &[
            ("o.ttl", O_TTL),
            ("o2.ttl", O2_TTL),
            (".noesis/settings.toml", settings),
        ],
        "",
    )
}

fn find(open: &Open, file: &str) -> Option<DocId> {
    let of_file = |d: &&api::DocumentInfo| d.path.path().file_name() == Some(file);
    open.info.documents.iter().find(of_file).map(|d| d.id)
}

fn doc(open: &Open, file: &str) -> DocId {
    find(open, file).unwrap_or_else(|| panic!("{file} not loaded: {:?}", open.info.documents))
}

fn set_current(open: &Open, doc: DocId) {
    open.core
        .execute(TransactionDto {
            label: api::foreign("Set Current Ontology"),
            commands: vec![CommandDto::SetCurrentOntology {
                doc: Some(DocIdDto::from(doc)),
            }],
            expected: open.core.snapshots().latest().revision().into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
}

fn named(kind: EntityKindDto, name: &str) -> NewEntityDto {
    NewEntityDto {
        kind,
        name: name.to_owned(),
        iri: None,
        parent: None,
        doc: None,
        created: None,
    }
}

fn class(name: &str) -> NewEntityDto {
    named(EntityKindDto::Class, name)
}

fn preview(open: &Open, request: &NewEntityDto) -> NewEntityPreview {
    open.core
        .preview_new_entity(request)
        .unwrap_or_else(|e| panic!("preview: {e}"))
}

/// The IRI `request` gets, which nothing blocks.
fn iri(open: &Open, request: &NewEntityDto) -> String {
    let shown = preview(open, request);
    assert_eq!(blockers(&shown), Vec::<String>::new());
    shown.iri.unwrap_or_default()
}

fn texts(shown: &NewEntityPreview, of: impl Fn(&Check) -> bool) -> Vec<String> {
    let found = shown.checks.iter().filter(|check| of(check));
    found.map(|check| check.message.english()).collect()
}

fn blockers(shown: &NewEntityPreview) -> Vec<String> {
    texts(shown, |check| check.blocker)
}

fn warnings(shown: &NewEntityPreview) -> Vec<String> {
    texts(shown, |check| !check.blocker)
}

/// Makes `request` as the dialog does, after its preview; the preview and the IRI made.
fn make(open: &Open, request: &NewEntityDto) -> (NewEntityPreview, String) {
    let shown = preview(open, request);
    let request = NewEntityDto {
        created: shown.created.clone(),
        ..request.clone()
    };
    let made = open
        .core
        .new_entity(&request, shown.revision, &shown.key)
        .unwrap_or_else(|e| panic!("{request:?}: {e}"));
    assert_eq!(Some(&made.iri), shown.iri.as_ref());
    (shown, made.iri)
}

/// The components of `doc`, sorted.
fn components(open: &Open, doc: DocId) -> BTreeSet<String> {
    let snapshot = open.core.snapshots().latest();
    let document = snapshot
        .document(doc)
        .unwrap_or_else(|| panic!("document loaded"));
    let all = document.store().iter();
    all.map(|(_, comp)| format!("{comp:?}")).collect()
}

#[test]
fn the_first_letter_follows_the_setting_of_each_kind() {
    let open = open(
        "[new_entities.name_case]\nclass = \"lower\"\nindividual = \"upper\"\nobject_property = \"as_typed\"\n",
    );
    for (kind, name, fragment) in [
        (EntityKindDto::Class, "Cutting tool", "cuttingTool"),
        (EntityKindDto::Class, "CNC tool", "cncTool"),
        (EntityKindDto::NamedIndividual, "press 7", "Press7"),
        (EntityKindDto::ObjectProperty, "Has part", "HasPart"),
        (EntityKindDto::ObjectProperty, "CNC part", "CNCPart"),
        (EntityKindDto::ObjectProperty, "holds part", "holdsPart"),
        // Without an entry as always.
        (EntityKindDto::DataProperty, "Serial number", "serialNumber"),
    ] {
        assert_eq!(iri(&open, &named(kind, name)), format!("{O}{fragment}"));
    }
}

#[test]
fn a_taken_name_gets_the_smallest_free_number() {
    let open = open("[new_entities]\ncollision = \"number\"\n");
    // `o2` mentions `Tool2`: it would be a second meaning.
    let shown = preview(&open, &class("tool"));
    assert_eq!(shown.iri, Some(format!("{O}Tool3")));
    assert_eq!(blockers(&shown), Vec::<String>::new());
    assert_eq!(
        warnings(&shown),
        ["Tool already exists in o; the new one becomes Tool3"]
    );
    let (_, made) = make(&open, &class("tool"));
    assert_eq!(made, format!("{O}Tool3"));
    let label = |c: &String| c.contains("Tool3") && c.contains("literal: \"Tool\"");
    assert!(components(&open, doc(&open, "o.ttl")).iter().any(label));
    assert_eq!(iri(&open, &class("tool")), format!("{O}Tool4"));
    // Only where it would block: a free name stays, and one of another kind.
    assert_eq!(iri(&open, &class("drill")), format!("{O}Drill"));
    let pun = named(EntityKindDto::NamedIndividual, "has part");
    assert_eq!(iri(&open, &pun), format!("{O}hasPart"));
}

#[test]
fn a_number_after_a_digit_is_set_apart() {
    let open = open("[new_entities]\ncollision = \"number\"\n");
    make(&open, &class("press 7"));
    assert_eq!(iri(&open, &class("press 7")), format!("{O}Press7_2"));
    make(&open, &class("press 7"));
    assert_eq!(iri(&open, &class("press 7")), format!("{O}Press7_3"));
}

#[test]
fn a_typed_iri_that_exists_blocks_whatever_the_setting() {
    let open = open("[new_entities]\ncollision = \"number\"\n");
    let typed = NewEntityDto {
        iri: Some(":Tool".to_owned()),
        ..class("tool")
    };
    let shown = preview(&open, &typed);
    assert_eq!(shown.iri, Some(format!("{O}Tool")));
    assert_eq!(blockers(&shown), ["Tool already exists in o"]);
    assert_eq!(warnings(&shown), Vec::<String>::new());
}
