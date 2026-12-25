//! What the settings `[new_entities]` make of a new entity: its IRI, its annotations and the ontology it goes to. The
//! preview shows what is made, and without entries nothing differs from the defaults.

mod common;

use std::collections::BTreeSet;
use std::fs;

use api::dto::{CommandDto, DocIdDto, TransactionDto};
use api::refactor::{Check, NewEntityDto, NewEntityPreview};
use api::view::EntityKindDto;
use api::{ApiError, Core, DocId, OpenOptions, ProjectInfo};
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

const NUMBERED: &str = "[new_entities]\nauto_id = true\nfirst_id = \"MFG_0000001\"\n";

/// `o.ttl` with the settings `settings` and `local` of this computer, and `more` in `o2.ttl`, which nobody imports.
fn numbered(settings: &str, local: &str, more: &str) -> Open {
    let o2 = format!("{O2_TTL}\n{more}");
    open_as(
        &[
            ("o.ttl", O_TTL),
            ("o2.ttl", &o2),
            (".noesis/settings.toml", settings),
            (".noesis/settings.local.toml", local),
        ],
        "",
    )
}

fn range(range: &str) -> String {
    format!("[new_entities]\nid_range = \"{range}\"\n")
}

fn id(number: &str) -> String {
    format!("{O}MFG_{number}")
}

/// The class `iri`, in Turtle.
fn declared(iri: &str) -> String {
    format!("<{iri}> a owl:Class .\n")
}

#[test]
fn counting_starts_at_the_first_id() {
    let open = numbered(NUMBERED, "", "");
    let shown = preview(&open, &class("cutting tool"));
    assert_eq!(shown.iri, Some(id("0000001")));
    assert_eq!(shown.generated_shown.as_deref(), Some(":MFG_0000001"));
    assert_eq!(warnings(&shown), Vec::<String>::new());
    // The number shows before there is a name, which stays asked for.
    let unnamed = preview(&open, &class(""));
    assert_eq!(unnamed.iri, Some(id("0000001")));
    assert_eq!(blockers(&unnamed), ["Enter a name"]);
    make(&open, &class("cutting tool"));
    let all = components(&open, doc(&open, "o.ttl"));
    let label = |c: &String| c.contains("MFG_0000001") && c.contains("\"Cutting Tool\"");
    assert!(all.iter().any(label), "{all:#?}");
    // A first ID with a later start and fewer digits.
    let late = "[new_entities]\nauto_id = true\nfirst_id = \"T250\"\n";
    let open = numbered(late, "", "");
    assert_eq!(iri(&open, &class("x")), format!("{O}T250"));
}

#[test]
fn the_next_number_follows_the_highest_in_every_loaded_document() {
    let more = [declared(&id("0000007")), declared(&id("0000003"))].concat();
    let open = numbered(NUMBERED, "", &more);
    assert_eq!(iri(&open, &class("x")), id("0000008"));
}

#[test]
fn deprecated_and_merely_mentioned_iris_take_their_numbers() {
    let more = format!(
        "{}<{}> owl:deprecated true .\n<http://example.org/o2#X> rdfs:seeAlso <{}> .\n",
        declared(&id("0000004")),
        id("0000004"),
        id("0000009")
    );
    let open = numbered(NUMBERED, "", &more);
    assert_eq!(iri(&open, &class("x")), id("0000010"));
}

#[test]
fn numbers_of_another_prefix_or_namespace_do_not_count() {
    let more: String = [
        "http://example.org/o#OTHER_0000050",
        "http://example.org/o2#MFG_0000051",
        "http://example.org/o#MFG_0000052a",
        "http://example.org/o#MFG_",
        "http://example.org/o#mfg_0000053",
        // Digits of another script are no number of the scheme.
        "http://example.org/o#MFG_٥٤",
    ]
    .into_iter()
    .map(declared)
    .collect();
    let open = numbered(NUMBERED, "", &more);
    assert_eq!(iri(&open, &class("x")), id("0000001"));
}

#[test]
fn numbers_too_long_for_the_digits_do_not_count() {
    // 12 is taken, written shorter or longer than the scheme writes it; a number the seven digits cannot hold is not,
    // however long it is.
    let more: String = [
        "0000003",
        "11",
        "000000000000000000000000000012",
        "10000000",
        "99999999999999999999999999999999",
    ]
    .iter()
    .map(|number| declared(&id(number)))
    .collect();
    let open = numbered(NUMBERED, "", &more);
    assert_eq!(iri(&open, &class("x")), id("0000013"));
}

#[test]
fn each_ontology_has_its_first_id() {
    let settings = format!(
        "{NUMBERED}\n[new_entities.first_ids]\n\"http://example.org/o2\" = \"TOOL_00100\"\n"
    );
    let open = numbered(&settings, "", "");
    let into = NewEntityDto {
        doc: Some(doc(&open, "o2.ttl").into()),
        ..class("x")
    };
    assert_eq!(iri(&open, &into), "http://example.org/o2#TOOL_00100");
    assert_eq!(iri(&open, &class("x")), id("0000001"));
}

#[test]
fn without_a_first_id_nothing_is_numbered() {
    let none = ["The settings name no first ID for o"];
    let open = numbered("[new_entities]\nauto_id = true\n", "", "");
    let shown = preview(&open, &class("x"));
    assert_eq!(blockers(&shown), none);
    assert_eq!(shown.iri, None);
    let made = open
        .core
        .new_entity(&class("x"), shown.revision, &shown.key);
    assert!(made.is_err());
    // A typed IRI needs no number.
    let typed = NewEntityDto {
        iri: Some(":Typed".to_owned()),
        ..class("x")
    };
    assert_eq!(iri(&open, &typed), format!("{O}Typed"));
    // One that does not read is none, also where another would step in for it.
    let wrong = "[new_entities]\nauto_id = true\nfirst_id = \"MFG_\"\n";
    let open = numbered(wrong, "", "");
    assert_eq!(blockers(&preview(&open, &class("x"))), none);
    let wrong = format!("{NUMBERED}\n[new_entities.first_ids]\no = \"MACHINE\"\n");
    let open = numbered(&wrong, "", "");
    assert_eq!(blockers(&preview(&open, &class("x"))), none);
}

#[test]
fn a_range_gives_only_its_own_numbers() {
    let more = ["0001999", "0007777", "0002004"].map(|n| declared(&id(n)));
    let more = more.concat();
    let next = |settings: &str, own: &str| {
        let open = numbered(settings, &range(own), &more);
        iri(&open, &class("x"))
    };
    assert_eq!(next(NUMBERED, "2000-2999"), id("0002005"));
    // None of it taken yet: its beginning, or the first ID where that comes later.
    assert_eq!(next(NUMBERED, "3000 - 3999"), id("0003000"));
    let late = NUMBERED.replace("0000001", "0004500");
    assert_eq!(next(&late, "4000-4999"), id("0004500"));
}

#[test]
fn a_full_range_blocks() {
    for (settings, text) in [
        // The last one is taken, though others are free.
        (NUMBERED.to_owned(), "2000-2999"),
        // It does not fit in the digits.
        (NUMBERED.to_owned(), "10000000-20000000"),
        // It ends before the first ID.
        (NUMBERED.replace("0000001", "0005000"), "4000-4999"),
    ] {
        let open = numbered(&settings, &range(text), &declared(&id("0002999")));
        let shown = preview(&open, &class("x"));
        assert_eq!(
            blockers(&shown),
            [format!("No number is left in your range {text}")]
        );
        assert_eq!(shown.iri, None);
    }
}

#[test]
fn used_up_digits_block() {
    let open = numbered(NUMBERED, "", &declared(&id("9999999")));
    assert_eq!(
        blockers(&preview(&open, &class("x"))),
        ["No number is left after MFG_9999999; the first ID needs more digits"]
    );
    // The most digits there are.
    let most = NUMBERED.replace("0000001", "999999999999999998");
    let open = numbered(&most, "", "");
    assert_eq!(make(&open, &class("a")).1, id("999999999999999998"));
    assert_eq!(make(&open, &class("b")).1, id("999999999999999999"));
    assert_eq!(blockers(&preview(&open, &class("c"))).len(), 1);
}

#[test]
fn a_range_that_does_not_read_blocks() {
    let unread = ["Your range of numbers cannot be read; check the settings"];
    for local in [
        "[new_entities]\nid_range = \"3000-2000\"\n",
        "[new_entities]\nid_range = 5\n",
        "[new_entities]\nid_range = \"2000-\"\n",
        "new_entities = 5\n",
        "[new_entities\n",
    ] {
        let open = numbered(NUMBERED, local, "");
        let shown = preview(&open, &class("x"));
        assert_eq!(blockers(&shown), unread, "{local}");
        assert_eq!(shown.iri, None);
    }
    // For everybody, it is the range of nobody.
    let shared = format!("{NUMBERED}id_range = \"2000-2999\"\n");
    let open = numbered(&shared, "", "");
    assert_eq!(blockers(&preview(&open, &class("x"))), unread);
    // Names need no range.
    let open = numbered("", "[new_entities\n", "");
    assert_eq!(iri(&open, &class("x")), format!("{O}X"));
}

#[test]
fn entities_made_one_after_the_other_get_the_next_numbers() {
    let open = numbered(NUMBERED, &range("2000-2999"), "");
    for number in ["0002000", "0002001", "0002002"] {
        assert_eq!(make(&open, &class("the same name")).1, id(number));
    }
}

/// Two windows show the same number; the second one to make its entity is asked again.
#[test]
fn a_number_shown_twice_is_given_once() {
    let open = numbered(NUMBERED, "", "");
    let (one, two) = (preview(&open, &class("a")), preview(&open, &class("b")));
    assert_eq!(one.iri, two.iri);
    open.core
        .new_entity(&class("a"), one.revision, &one.key)
        .unwrap_or_else(|e| panic!("{e}"));
    let late = open.core.new_entity(&class("b"), two.revision, &two.key);
    assert!(matches!(late, Err(ApiError::PreviewChanged)), "{late:?}");
    assert_eq!(make(&open, &class("b")).1, id("0000002"));
}

#[test]
fn undo_frees_the_number_and_redo_brings_the_same_iri_back() {
    let open = numbered(NUMBERED, "", "");
    let o = doc(&open, "o.ttl");
    make(&open, &class("a"));
    make(&open, &class("b"));
    let made = components(&open, o);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(iri(&open, &class("c")), id("0000002"));
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(components(&open, o), made);
    assert_eq!(iri(&open, &class("c")), id("0000003"));
}
