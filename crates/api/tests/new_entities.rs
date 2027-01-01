//! What the settings `[new_entities]` make of a new entity: its IRI, its annotations and the ontology it goes to. The
//! preview shows what is made, and without entries nothing differs from the defaults.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::time::{Duration, Instant};

use api::dto::{AxiomIdDto, CommandDto, DocIdDto, TransactionDto};
use api::edit::{FieldEditDto, FieldTarget, FieldValueDto, OntologyGroup};
use api::refactor::{Check, CheckCode, NewEntityDto, NewEntityPreview};
use api::view::{EntityKindDto, ValueTypeDto};
use api::{ApiError, Core, DocId, OpenOptions, ProjectInfo, SaveRequest, SettingValueDto};
use common::{Folder, folder};
use model::AxiomId;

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
    let (project, other) = folders(files, user);
    open_with(project, other, false)
}

/// The project folder with `files` and the folder with the user's settings `user`.
fn folders(files: &[(&str, &str)], user: &str) -> (Folder, Folder) {
    let (project, other) = (folder(), folder());
    for (name, text) in files {
        let path = project.path.join(name);
        fs::create_dir_all(path.parent().unwrap_or(&path)).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&path, text).unwrap_or_else(|e| panic!("{e}"));
    }
    fs::write(other.path.join("settings.toml"), user).unwrap_or_else(|e| panic!("{e}"));
    (project, other)
}

fn open_with(project: Folder, other: Folder, watch: bool) -> Open {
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
                watch,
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
            label: api::foreign("Set Working Ontology"),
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
        [
            "<http://example.org/o#Tool> already exists in o; the new one becomes <http://example.org/o#Tool3>"
        ]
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
    assert_eq!(
        blockers(&shown),
        ["<http://example.org/o#Tool> already exists in o"]
    );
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

const ME: &str = "https://orcid.org/0000-0002-1825-0097";
const DCTERMS: &str = "http://purl.org/dc/terms/";

/// The user adds themself and the date.
fn signing() -> String {
    format!("[new_entities]\ncreator = true\ncreated = true\ncreator_iri = \"{ME}\"\n")
}

#[test]
fn without_labels_only_the_declaration_is_made() {
    let open = open("[new_entities]\nlabel = false\n");
    let (shown, _) = make(&open, &class("drill"));
    assert_eq!(shown.axioms.len(), 1, "{shown:?}");
    assert_eq!(warnings(&shown), Vec::<String>::new());
    let all = components(&open, doc(&open, "o.ttl"));
    let of_it: Vec<&String> = all.iter().filter(|c| c.contains("#Drill")).collect();
    assert_eq!(of_it.len(), 1, "{of_it:?}");
}

#[test]
fn the_label_takes_the_language_of_the_setting() {
    let open =
        open("[project]\nlanguages = [\"de\"]\n\n[new_entities]\nlabel_language = \"en-GB\"\n");
    make(&open, &class("drill"));
    let all = components(&open, doc(&open, "o.ttl"));
    // A Turtle document reads tags in lower case.
    let label = |c: &String| c.contains("\"Drill\"") && c.contains("lang: \"en-gb\"");
    assert!(all.iter().any(label), "{all:#?}");
}

#[test]
fn a_number_without_a_label_warns_that_the_name_is_lost() {
    let open = numbered(&format!("{NUMBERED}label = false\n"), "", "");
    let shown = preview(&open, &class("drill"));
    assert_eq!(warnings(&shown), ["The name is not kept: labels are off"]);
    assert_eq!(blockers(&shown), Vec::<String>::new());
    let unnamed = preview(&open, &class(""));
    assert_eq!(warnings(&unnamed), Vec::<String>::new());
}

#[test]
fn creator_and_date_are_added_as_previewed() {
    let open = open_as(&[("o.ttl", O_TTL)], &signing());
    let o = doc(&open, "o.ttl");
    let before = components(&open, o);
    let (shown, _) = make(&open, &class("drill"));
    // The class, its label, both annotations and the declarations of their properties.
    assert_eq!(shown.axioms.len(), 6, "{shown:#?}");
    let all = components(&open, o);
    let new: Vec<&String> = all.difference(&before).collect();
    assert_eq!(new.len(), 6, "{new:#?}");
    let at = shown.created.unwrap_or_default();
    let has = |parts: &[&str]| {
        let all_of = |c: &&&String| parts.iter().all(|part| c.contains(part));
        new.iter().find(all_of).is_some()
    };
    assert!(has(&["#Drill", "terms/creator", ME]), "{new:#?}");
    let date = ["#Drill", "terms/created", &at, "XMLSchema#dateTime"];
    assert!(!at.is_empty() && has(&date), "{new:#?}");
    // One step for all of it, the declarations too.
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(components(&open, o), before);
}

#[test]
fn the_time_shown_is_the_time_written() {
    let open = open_as(&[("o.ttl", O_TTL)], &signing());
    let now = preview(&open, &class("drill")).created.unwrap_or_default();
    assert!(now.len() == 20 && now.ends_with('Z'), "{now}");
    // However late it is made.
    let early = NewEntityDto {
        created: Some("2024-02-29T23:59:59Z".to_owned()),
        ..class("drill")
    };
    let shown = preview(&open, &early);
    assert_eq!(shown.created, early.created);
    open.core
        .new_entity(&early, shown.revision, &shown.key)
        .unwrap_or_else(|e| panic!("{e}"));
    let all = components(&open, doc(&open, "o.ttl"));
    assert!(all.iter().any(|c| c.contains("\"2024-02-29T23:59:59Z\"")));
    for wrong in [
        "",
        "today",
        "2025-02-29T00:00:00Z",
        "2025-02-28",
        "2025-02-28T00:00:00",
        "2025-02-28T00:00:00.5Z",
        "2025-02-28T00:00:00+01:00",
        " 2025-02-28T00:00:00Z",
    ] {
        let request = NewEntityDto {
            created: Some(wrong.to_owned()),
            ..class("saw")
        };
        let refused = open.core.preview_new_entity(&request);
        assert!(
            matches!(refused, Err(ApiError::Invalid(_))),
            "{wrong}: {refused:?}"
        );
    }
    // Without the option there is no time to send along.
    let plain = self::open("");
    assert_eq!(preview(&plain, &class("drill")).created, None);
}

#[test]
fn a_creator_without_an_iri_warns_and_is_left_out() {
    let open = open_as(&[("o.ttl", O_TTL)], "[new_entities]\ncreator = true\n");
    let shown = preview(&open, &class("drill"));
    assert_eq!(blockers(&shown), Vec::<String>::new());
    assert_eq!(
        warnings(&shown),
        ["No creator is added: your settings have no IRI for you"]
    );
    assert_eq!(shown.axioms.len(), 2);
}

/// A creator or a language that does not fit is reported by the settings; an entity never gets it.
#[test]
fn a_creator_and_a_language_that_do_not_fit_are_left_out() {
    let settings =
        "[project]\nlanguages = [\"de\"]\n\n[new_entities]\nlabel_language = \"en_GB\"\n";
    let files = [("o.ttl", O_TTL), (".noesis/settings.toml", settings)];
    let user = "[new_entities]\ncreator = true\ncreator_iri = \"me\"\n";
    let open = open_as(&files, user);
    let (shown, _) = make(&open, &class("drill"));
    assert_eq!(
        warnings(&shown),
        ["No creator is added: your settings have no IRI for you"]
    );
    assert_eq!(shown.axioms.len(), 2, "{shown:?}");
    let all = components(&open, doc(&open, "o.ttl"));
    let label = |c: &String| c.contains("\"Drill\"") && c.contains("lang: \"de\"");
    assert!(all.iter().any(label), "{all:#?}");
}

#[test]
fn the_project_switches_the_creator_off_for_everyone() {
    let settings = "[new_entities]\ncreator = false\ncreated = false\n";
    let files = [("o.ttl", O_TTL), (".noesis/settings.toml", settings)];
    let shown = preview(&open_as(&files, &signing()), &class("drill"));
    assert_eq!((shown.axioms.len(), shown.created), (2, None));
    assert_eq!(shown.checks, []);
}

/// `o.ttl` that imports `o2.ttl`, which says `more`.
fn importing(more: &str) -> Open {
    let importing = "a owl:Ontology ; owl:imports <http://example.org/o2>";
    let o = O_TTL.replace("a owl:Ontology", importing);
    let o2 = format!("{O2_TTL}\n{more}");
    open_as(&[("o.ttl", &o), ("o2.ttl", &o2)], &signing())
}

/// How many annotation properties with `iri` in their IRI `o.ttl` declares.
fn declarations_of(open: &Open, iri: &str) -> usize {
    let snapshot = open.core.snapshots().latest();
    let document = snapshot
        .document(doc(open, "o.ttl"))
        .unwrap_or_else(|| panic!("loaded"));
    let declared = document.store().declared_iris();
    declared
        .filter(|(kind, of)| *kind == model::EntityKind::AnnotationProperty && of.contains(iri))
        .count()
}

#[test]
fn a_property_nobody_declares_is_declared_along() {
    let open = open_as(&[("o.ttl", O_TTL)], &signing());
    for (name, axioms) in [("a", 6), ("b", 4)] {
        assert_eq!(make(&open, &class(name)).0.axioms.len(), axioms);
        assert_eq!(declarations_of(&open, DCTERMS), 2);
    }
    // The property itself as the new entity is declared once.
    let open = open_as(&[("o.ttl", O_TTL)], &signing());
    let itself = NewEntityDto {
        iri: Some(format!("{DCTERMS}creator")),
        ..named(EntityKindDto::AnnotationProperty, "creator")
    };
    assert_eq!(make(&open, &itself).0.axioms.len(), 5);
    assert_eq!(declarations_of(&open, DCTERMS), 2);
}

#[test]
fn a_property_an_import_declares_is_not_declared_again() {
    let both = format!(
        "<{DCTERMS}creator> a owl:AnnotationProperty .\n<{DCTERMS}created> a owl:AnnotationProperty .\n"
    );
    let open = importing(&both);
    let (shown, _) = make(&open, &class("a"));
    assert_eq!(shown.axioms.len(), 4, "{shown:?}");
    assert_eq!(declarations_of(&open, DCTERMS), 0);
    // Loaded, but not imported, it does not count.
    let o2 = format!("{O2_TTL}\n{both}");
    let open = open_as(&[("o.ttl", O_TTL), ("o2.ttl", &o2)], &signing());
    make(&open, &class("a"));
    assert_eq!(declarations_of(&open, DCTERMS), 2);
}

#[test]
fn a_property_declared_as_another_kind_warns() {
    let open = importing(&format!("<{DCTERMS}creator> a owl:ObjectProperty .\n"));
    let shown = preview(&open, &class("a"));
    let found: Vec<CheckCode> = shown.checks.iter().map(|check| check.code).collect();
    assert_eq!(found, [CheckCode::Punning], "{shown:?}");
    // It is made all the same, as shown.
    assert_eq!(make(&open, &class("a")).0.axioms.len(), 6);
    let text = shown.checks[0].message.english();
    assert!(
        text.contains("terms/creator") && text.contains(" in o2 "),
        "{text}"
    );
}

/// The file its format's writer changed reads back to the same components with the reader that opens it.
#[test]
fn creator_and_date_read_back_in_every_format() {
    let owl = "http://www.w3.org/2002/07/owl#";
    let rdf = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    let empty = [
        (
            "o.ttl",
            format!("@prefix owl: <{owl}> .\n\n<http://example.org/o> a owl:Ontology .\n"),
        ),
        (
            "o.nt",
            format!("<http://example.org/o> <{rdf}type> <{owl}Ontology> .\n"),
        ),
        (
            "o.owl",
            format!(
                "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"{rdf}\" xmlns:owl=\"{owl}\">\n  <owl:Ontology rdf:about=\"http://example.org/o\"/>\n</rdf:RDF>\n"
            ),
        ),
        ("o.omn", "Ontology: <http://example.org/o>\n".to_owned()),
        ("o.ofn", "Ontology(<http://example.org/o>\n)\n".to_owned()),
        (
            "o.owx",
            format!(
                "<?xml version=\"1.0\"?>\n<Ontology xmlns=\"{owl}\" ontologyIRI=\"http://example.org/o\">\n</Ontology>\n"
            ),
        ),
        ("o.obo", "format-version: 1.2\nontology: o\n".to_owned()),
    ];
    for (file, text) in &empty {
        // OBO has no place for the language of a label.
        let language = if *file == "o.obo" {
            ""
        } else {
            "label_language = \"en-GB\"\n"
        };
        let settings = format!("{NUMBERED}{language}");
        let files = [(*file, text.as_str()), (".noesis/settings.toml", &settings)];
        let open = open_as(&files, &signing());
        let o = doc(&open, file);
        set_current(&open, o);
        let before = components(&open, o);
        for kind in [
            EntityKindDto::Class,
            EntityKindDto::ObjectProperty,
            EntityKindDto::NamedIndividual,
        ] {
            make(&open, &named(kind, "drill"));
        }
        let made = components(&open, o);
        assert_eq!(made.len(), before.len() + 3 * 4 + 2, "{file}: {made:#?}");
        let request = SaveRequest {
            allow_rewrite: true,
        };
        let saved = open
            .core
            .save(&[o], &request)
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let written = fs::read_to_string(open.project.path.join(file)).unwrap_or_default();
        assert!(written.contains(ME), "{file}: {saved:?}\n{written}");
        let Open {
            core,
            project,
            other,
            ..
        } = open;
        drop(core);
        let again = open_with(project, other, false);
        let read = components(&again, doc(&again, file));
        // OBO says the ID of every term besides.
        let lost: Vec<&String> = made.difference(&read).collect();
        assert!(lost.is_empty(), "{file}: {lost:#?}\n{written}");
        assert!(*file == "o.obo" || read == made, "{file}: {read:#?}");
    }
}

const TARGETS: &str = "[new_entities.targets]\nclass = \"o2\"\nindividual = \"http://example.org/o2\"\nobject_property = \"o2.ttl\"\n";

#[test]
fn each_kind_goes_to_its_ontology() {
    let open = open(TARGETS);
    for (kind, file) in [
        (EntityKindDto::Class, "o2.ttl"),
        (EntityKindDto::NamedIndividual, "o2.ttl"),
        (EntityKindDto::ObjectProperty, "o2.ttl"),
        (EntityKindDto::DataProperty, "o.ttl"),
    ] {
        let shown = preview(&open, &named(kind, "drill"));
        assert_eq!(shown.doc, Some(doc(&open, file).into()), "{kind:?}");
    }
    make(&open, &class("drill"));
    let there = components(&open, doc(&open, "o2.ttl"));
    assert!(there.iter().any(|c| c.contains("o2#Drill")), "{there:#?}");
}

#[test]
fn a_choice_in_the_dialog_wins_over_the_setting() {
    let open = open(TARGETS);
    let o = doc(&open, "o.ttl");
    // The current ontology too, once it is chosen.
    let chosen = NewEntityDto {
        doc: Some(o.into()),
        ..class("drill")
    };
    let shown = preview(&open, &chosen);
    assert_eq!(shown.doc, Some(o.into()));
    assert_eq!(shown.iri, Some(format!("{O}Drill")));
}

#[test]
fn a_target_that_names_no_single_ontology_blocks() {
    let same = O2_TTL.replace("example.org/o2>", "example.org/o3>");
    for target in ["gone.ttl", "o2"] {
        let settings = format!("[new_entities.targets]\nclass = \"{target}\"\n");
        let files = [
            ("o.ttl", O_TTL),
            ("o2.ttl", O2_TTL),
            ("sub/o2.ttl", &same),
            (".noesis/settings.toml", &settings),
        ];
        let open = open_as(&files, "");
        let shown = preview(&open, &class("drill"));
        assert_eq!(
            blockers(&shown),
            [format!(
                "{target} in the settings names no single loaded ontology; choose one"
            )]
        );
        assert_eq!((&shown.doc, &shown.iri), (&None, &None));
        let made = open
            .core
            .new_entity(&class("drill"), shown.revision, &shown.key);
        assert!(made.is_err());
        let chosen = NewEntityDto {
            doc: Some(doc(&open, "o.ttl").into()),
            ..class("drill")
        };
        assert_eq!(iri(&open, &chosen), format!("{O}Drill"));
    }
}

#[test]
fn the_target_gives_namespace_and_first_id() {
    let settings = format!("{NUMBERED}\n[new_entities.first_ids]\no2 = \"T_10\"\n\n{TARGETS}");
    let open = numbered(&settings, "", "");
    assert_eq!(iri(&open, &class("x")), "http://example.org/o2#T_10");
    let data = named(EntityKindDto::DataProperty, "x");
    assert_eq!(iri(&open, &data), id("0000001"));
}

#[test]
fn a_target_set_after_the_preview_asks_again() {
    let open = open("");
    let shown = preview(&open, &class("drill"));
    let to = vec![("class".to_owned(), "o2".to_owned())];
    let value = Some(SettingValueDto::Map(to));
    open.core
        .set_setting(api::Layer::Project, "new_entities.targets", value)
        .unwrap_or_else(|e| panic!("{e}"));
    let made = open
        .core
        .new_entity(&class("drill"), shown.revision, &shown.key);
    assert!(matches!(made, Err(ApiError::PreviewChanged)), "{made:?}");
    let shown = preview(&open, &class("drill"));
    assert_eq!(shown.doc, Some(doc(&open, "o2.ttl").into()));
}

/// Locked, it cannot be written; excluded, it is not there.
#[test]
fn a_target_that_is_locked_or_excluded_blocks() {
    for (list, code) in [
        ("locked", CheckCode::ReadOnly),
        ("exclude", CheckCode::Settings),
    ] {
        let settings =
            format!("[project]\n{list} = [\"o2.ttl\"]\n\n[new_entities.targets]\nclass = \"o2\"\n");
        let open = self::open(&settings);
        let shown = preview(&open, &class("drill"));
        let found: Vec<CheckCode> = shown
            .checks
            .iter()
            .filter(|check| check.blocker)
            .map(|check| check.code)
            .collect();
        assert_eq!(found, [code], "{list}: {shown:?}");
        let made = open
            .core
            .new_entity(&class("drill"), shown.revision, &shown.key);
        assert!(made.is_err(), "{list}");
        // Another kind goes where it always does.
        let individual = named(EntityKindDto::NamedIndividual, "drill");
        assert_eq!(iri(&open, &individual), format!("{O}drill"));
    }
}

#[test]
fn first_ids_targets_and_namespaces_follow_a_renamed_file() {
    let settings = format!(
        "version = 1\n{NUMBERED}\n[new_entities.first_ids]\n# of the tools\n\"o2.ttl\" = \"TOOL_00100\" # agreed\n\n\
         [new_entities.namespaces]\no2 = \"http://example.org/tools#\"\n\n[new_entities.targets]\nclass = \"o2\"\n"
    );
    let files = [
        ("o.ttl", O_TTL),
        ("o2.ttl", O2_TTL),
        (".noesis/settings.toml", &settings),
    ];
    let (project, other) = folders(&files, "");
    let open = open_with(project, other, true);
    let expected = "http://example.org/tools#TOOL_00100";
    assert_eq!(iri(&open, &class("x")), expected);
    let (from, to) = (
        open.project.path.join("o2.ttl"),
        open.project.path.join("tools.ttl"),
    );
    fs::rename(&from, &to).unwrap_or_else(|e| panic!("{e}"));
    let followed = settings
        .replace("\"o2.ttl\" =", "\"tools.ttl\" =")
        .replace("\no2 =", "\ntools =")
        .replace("= \"o2\"", "= \"tools\"");
    let written = || {
        fs::read_to_string(open.project.path.join(".noesis/settings.toml"))
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let until = Instant::now() + Duration::from_secs(60);
    while written() != followed {
        assert!(Instant::now() < until, "{}", written());
        std::thread::sleep(Duration::from_millis(20));
    }
    // And they count once they are read again.
    while preview(&open, &class("x")).iri.as_deref() != Some(expected) {
        assert!(Instant::now() < until, "{:?}", preview(&open, &class("x")));
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The table counts in the project's file alone: elsewhere the settings report it, and it says nothing of numbers.
#[test]
fn first_ids_where_they_do_not_belong_change_nothing() {
    for wrong in [
        "[new_entities.first_ids]\no = \"X_1\"\n",
        "[new_entities]\nfirst_ids = 5\n",
    ] {
        for (user, local) in [(wrong, ""), ("", wrong)] {
            let files = [
                ("o.ttl", O_TTL),
                (".noesis/settings.toml", NUMBERED),
                (".noesis/settings.local.toml", local),
            ];
            let open = open_as(&files, user);
            assert_eq!(iri(&open, &class("x")), id("0000001"), "{user}|{local}");
        }
    }
}

/// The fix of `open` that gives a property the inverse it lacks: the problem and the key of the fix.
fn create_inverse(open: &Open) -> (String, String) {
    let found = open.core.check().unwrap_or_else(|e| panic!("{e}"));
    let problem = found
        .diagnostics
        .iter()
        .find(|d| d.rule == "modeling.missing-inverse")
        .unwrap_or_else(|| panic!("{:#?}", found.diagnostics));
    let fix = &problem.fixes[0];
    assert!(fix.title.english().starts_with("Create Inverse"));
    (problem.id.clone(), fix.key.clone())
}

#[test]
fn the_inverse_made_by_a_fix_follows_the_rules_of_new_entities() {
    let files = [("o.ttl", O_TTL), (".noesis/settings.toml", NUMBERED)];
    let open = open_as(&files, &signing());
    let o = doc(&open, "o.ttl");
    let before = components(&open, o);
    let (problem, fix) = create_inverse(&open);
    let shown = open
        .core
        .preview_quick_fix(&problem, &fix, None)
        .unwrap_or_else(|e| panic!("{e}"));
    // What was shown is written, also when the clock went on.
    std::thread::sleep(Duration::from_millis(1100));
    open.core
        .apply_quick_fix(&problem, &fix, None, &shown.key)
        .unwrap_or_else(|e| panic!("{e}"));
    let after = components(&open, o);
    let new: Vec<&String> = after.difference(&before).collect();
    // The property, its label, creator and date with the declarations of their properties, and the inverse.
    assert_eq!((new.len(), shown.added.len()), (7, 7), "{new:#?}");
    let has = |parts: &[&str]| {
        new.iter()
            .any(|c| parts.iter().all(|part| c.contains(part)))
    };
    for parts in [
        ["DeclareObjectProperty", "#MFG_0000001"],
        ["#MFG_0000001", "\"Is Part Of\""],
        ["#MFG_0000001", ME],
        ["#MFG_0000001", "terms/created"],
        ["InverseObjectProperties", "#MFG_0000001"],
    ] {
        assert!(has(&parts), "{parts:?}: {new:#?}");
    }
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(components(&open, o), before);
}

#[test]
fn an_inverse_the_rules_do_not_allow_is_refused_with_the_reason() {
    let open = numbered("[new_entities]\nauto_id = true\n", "", "");
    let (problem, fix) = create_inverse(&open);
    let refused = open.core.preview_quick_fix(&problem, &fix, None);
    let why = refused.map(|_| ()).map_err(|e| e.message().english());
    assert_eq!(why, Err("The settings name no first ID for o".to_owned()));
}

/// What the check of a new entity warns of, the fix that makes one says as well, before it applies.
#[test]
fn the_preview_of_an_inverse_shows_what_the_rules_warn_of() {
    let more = format!("{O_TTL}:isPartOf a owl:ObjectProperty .\n");
    let settings = "[new_entities]\ncollision = \"number\"\ncreator = true\n";
    let open = open_as(&[("o.ttl", &more), (".noesis/settings.toml", settings)], "");
    let found = open.core.check().unwrap_or_else(|e| panic!("{e}"));
    let missing = |d: &&api::Diagnostic| d.rule == "modeling.missing-inverse";
    let problem = found
        .diagnostics
        .iter()
        .filter(missing)
        .find(|d| d.fixes[0].title.english().contains("isPartOf"))
        .unwrap_or_else(|| panic!("{:#?}", found.diagnostics));
    let shown = open
        .core
        .preview_quick_fix(&problem.id, &problem.fixes[0].key, None)
        .unwrap_or_else(|e| panic!("{e}"));
    let warned: Vec<String> = shown.warnings.iter().map(|w| w.english()).collect();
    assert_eq!(warned.len(), 2, "{warned:?}");
    assert!(warned[0].contains("isPartOf2"), "{warned:?}");
    assert!(warned[1].contains("creator"), "{warned:?}");
    assert!(shown.confirm);
    open.core
        .apply_quick_fix(&problem.id, &problem.fixes[0].key, None, &shown.key)
        .unwrap_or_else(|e| panic!("{e}"));
}

/// The label of an inverse comes from the label of its property, in the language it is written in if there is one; its
/// IRI from the property's, as the title of the fix says.
#[test]
fn the_label_of_an_inverse_follows_the_label_of_its_property() {
    let english = "[project]\nlanguages = [\"en\"]\n";
    let cases = [
        ("BFO_0000051", "", "Inverse Of BFO 0000051"),
        ("BFO_0000051", "\"has part\"@en", "is part of"),
        ("BFO_0000050", "\"is part of\"", "has part"),
        ("BFO_0000050", "\"Part of\"@en", "inverse of Part of"),
        (
            "BFO_0000051",
            "\"a\"@de, \"has part\"@en, \"b\"",
            "is part of",
        ),
        ("BFO_0000051", "\"Has Part\"@de", "Is Part of"),
        ("BFO_0000051", "\"  \"@en", "Inverse Of BFO 0000051"),
        // One in another language only where the name of the property has no words of its own.
        ("BFO_0000051", "\"hat Teil\"@de", "inverse of hat Teil"),
        ("P51", "\"hat Teil\"@de", "inverse of hat Teil"),
        ("hasPart", "\"hat Teil\"@de", "Is Part Of"),
        (
            "hasPart",
            "\"hat Teil\"@de, \"has a part\"@en-GB",
            "is a part of",
        ),
        ("hasPart", "\"hat Teil\"@de, \"has a part\"", "is a part of"),
        // As it is written, whatever the names of new entities look like.
        (
            "BFO_0000051",
            "\"has part (e.g. DNA-binding, pH 7.4)\"@en",
            "is part (e.g. DNA-binding, pH 7.4) of",
        ),
        (
            "BFO_0000051",
            "\"in_vitro test\"@en",
            "inverse of in_vitro test",
        ),
    ]
    .map(|case| (english, case));
    // Without a language for the new label none is another language: one without a language comes first, then one in
    // English, as the added words are, then the one that shows.
    let of_no_language = [
        ("partOf", "\"is part of\"@en", "has part"),
        ("hasPart", "\"has part\"@en", "is part of"),
        (
            "hasPart",
            "\"hat Teil\"@de, \"has a part\"@en-GB",
            "is a part of",
        ),
        ("hasPart", "\"has a part\"@en, \"has part\"", "is part of"),
        ("hasPart", "\"hat Teil\"@de", "inverse of hat Teil"),
        ("hasPart", "", "Is Part Of"),
    ]
    .map(|case| ("", case));
    for (settings, (name, label, expected)) in cases.into_iter().chain(of_no_language) {
        let labelled = match label {
            "" => String::new(),
            label => format!(" ; <http://www.w3.org/2000/01/rdf-schema#label> {label}"),
        };
        let text = O_TTL.replace(
            ":hasPart a owl:ObjectProperty",
            &format!(":{name} a owl:ObjectProperty{labelled}"),
        );
        let open = open_as(&[("o.ttl", &text), (".noesis/settings.toml", settings)], "");
        let o = doc(&open, "o.ttl");
        let before = components(&open, o);
        let (problem, fix) = create_inverse(&open);
        let shown = open
            .core
            .preview_quick_fix(&problem, &fix, None)
            .unwrap_or_else(|e| panic!("{e}"));
        open.core
            .apply_quick_fix(&problem, &fix, None, &shown.key)
            .unwrap_or_else(|e| panic!("{e}"));
        let after = components(&open, o);
        let new: Vec<&String> = after.difference(&before).collect();
        let has = |part: &str| new.iter().any(|c| c.contains(part));
        assert!(has(&format!("\"{expected}\"")), "{name} {label}: {new:#?}");
        let iri = match name {
            "hasPart" => "o#isPartOf",
            "partOf" => "o#inverseOfPartOf",
            "P51" => "o#inverseOfP51",
            _ => "o#inverseOfBFO",
        };
        assert!(has(iri), "{name} {label}: {new:#?}");
    }
}

/// The IRI of an inverse keeps the escapes of its property's, as the title of the fix shows it; its label has none.
#[test]
fn the_iri_of_an_inverse_keeps_the_escapes_of_its_property() {
    let underscore = "[new_entities]\nseparator = \"underscore\"\n";
    let german = "\"hat Teil\"@de";
    let english = "[project]\nlanguages = [\"en\"]\n";
    for (settings, name, label, inverse, inverse_label) in [
        (
            "",
            "ratio%2FInput",
            "",
            "inverseOfRatio%2FInput",
            "Inverse Of Ratio/input",
        ),
        (
            "",
            "ratio%2fInput",
            "",
            "inverseOfRatio%2fInput",
            "Inverse Of Ratio/input",
        ),
        (
            underscore,
            "ratio%2FInput",
            "",
            "inverse_Of_Ratio%2F_Input",
            "Inverse Of Ratio/input",
        ),
        (
            "",
            "hasGr%C3%B6%C3%9Fe",
            "",
            "isGr%C3%B6%C3%9FeOf",
            "Is Größe Of",
        ),
        ("", "isTeil%20EinsOf", "", "hasTeil%20Eins", "Has Teil Eins"),
        (
            "",
            "part%23Of",
            "",
            "inverseOfPart%23Of",
            "Inverse Of Part#of",
        ),
        // Whether the name has words of its own is seen without escapes.
        (
            english,
            "%C3%A4",
            german,
            "inverseOf%C3%A4",
            "inverse of hat Teil",
        ),
        (
            english,
            "%48%61%74",
            german,
            "inverseOf%48%61%74",
            "Inverse Of Hat",
        ),
    ] {
        let labelled = match label {
            "" => String::new(),
            label => format!(" ; <http://www.w3.org/2000/01/rdf-schema#label> {label}"),
        };
        let text = O_TTL.replace(
            ":hasPart a owl:ObjectProperty",
            &format!("<{O}{name}> a owl:ObjectProperty{labelled}"),
        );
        let open = open_as(&[("o.ttl", &text), (".noesis/settings.toml", settings)], "");
        let o = doc(&open, "o.ttl");
        let before = components(&open, o);
        let (problem, fix) = create_inverse(&open);
        let shown = open
            .core
            .preview_quick_fix(&problem, &fix, None)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        open.core
            .apply_quick_fix(&problem, &fix, None, &shown.key)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let after = components(&open, o);
        let new: Vec<&String> = after.difference(&before).collect();
        let has = |part: String| new.iter().any(|c| c.contains(&part));
        assert!(has(format!("\"{O}{inverse}\"")), "{name}: {new:#?}");
        assert!(has(format!("\"{inverse_label}\"")), "{name}: {new:#?}");
    }
}

/// Content languages and the language of the setting are written as they are spelt, where the format keeps that.
#[test]
fn the_label_keeps_the_spelling_of_its_language() {
    let ofn = "Ontology(<http://example.org/o>\n)\n";
    for settings in [
        "[project]\nlanguages = [\"de-CH\"]\n",
        "[new_entities]\nlabel_language = \"de-CH\"\n",
    ] {
        for (file, text, tag) in [("o.ofn", ofn, "de-CH"), ("o.ttl", O_TTL, "de-ch")] {
            let open = open_as(&[(file, text), (".noesis/settings.toml", settings)], "");
            let o = doc(&open, file);
            set_current(&open, o);
            make(&open, &class("drill"));
            let all = components(&open, o);
            let tag = format!("lang: \"{tag}\"");
            assert!(all.iter().any(|c| c.contains(&tag)), "{settings}{all:#?}");
        }
    }
}

/// RDF reads language tags in small letters: every way into an RDF document takes them so, and a document of another
/// format keeps how they are spelt.
#[test]
fn a_language_tag_with_capitals_goes_into_every_rdf_document() {
    let owl = "http://www.w3.org/2002/07/owl#";
    let rdf = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    let source = "Prefix(:=<http://example.org/s#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/s>\nDeclaration(Class(:A))\n\
         AnnotationAssertion(rdfs:label :A \"Colour\"@en-GB)\n\
         AnnotationAssertion(Annotation(rdfs:comment \"why\"@de-CH) rdfs:comment :A \"Grey\"@en-GB)\n)\n";
    for (file, text) in [
        (
            "o.ttl",
            format!("@prefix owl: <{owl}> .\n\n<http://example.org/o> a owl:Ontology .\n"),
        ),
        (
            "o.nt",
            format!("<http://example.org/o> <{rdf}type> <{owl}Ontology> .\n"),
        ),
        (
            "o.owl",
            format!(
                "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"{rdf}\" xmlns:owl=\"{owl}\">\n  <owl:Ontology rdf:about=\"http://example.org/o\"/>\n</rdf:RDF>\n"
            ),
        ),
    ] {
        let settings = "[new_entities]\nlabel_language = \"en-GB\"\n";
        let files = [
            (file, text.as_str()),
            ("s.ofn", source),
            (".noesis/settings.toml", settings),
        ];
        let open = open_as(&files, "");
        let (o, s) = (doc(&open, file), doc(&open, "s.ofn"));
        set_current(&open, o);
        let latest = || open.core.snapshots().latest().revision().into();
        let tagged = || -> Vec<AxiomIdDto> {
            let snapshot = open.core.snapshots().latest();
            let document = snapshot.document(s).unwrap_or_else(|| panic!("loaded"));
            let store = document.store().iter();
            store
                .filter(|(_, comp)| format!("{comp:?}").contains("en-GB"))
                .map(|(key, _)| AxiomId { doc: s, key }.into())
                .collect()
        };
        let ids = tagged();
        assert_eq!(ids.len(), 2);
        let popup = |tag: &str, target| {
            open.core.edit_field(FieldEditDto {
                target,
                value: FieldValueDto::Annotation {
                    property: Some("http://www.w3.org/2000/01/rdf-schema#comment".to_owned()),
                    value: Some("Centre".to_owned()),
                    value_type: Some(ValueTypeDto::Language {
                        tag: tag.to_owned(),
                    }),
                },
                expected: latest(),
            })
        };
        let to_ontology = || FieldTarget::AddToOntology {
            doc: o.into(),
            group: OntologyGroup::Annotations,
        };
        let empty = components(&open, o);
        let ways: [(&str, &dyn Fn()); 4] = [
            ("popup", &|| {
                popup("en-GB", to_ontology()).unwrap_or_else(|e| panic!("{file}: {e}"));
            }),
            ("copy", &|| {
                open.core
                    .copy_to_current(&ids, latest())
                    .unwrap_or_else(|e| panic!("{file}: {e}"));
            }),
            ("move", &|| {
                open.core
                    .move_axioms(&ids, o, false, latest())
                    .unwrap_or_else(|e| panic!("{file}: {e}"));
            }),
            ("label", &|| drop(make(&open, &class("drill")))),
        ];
        for (way, go) in ways {
            let kept = components(&open, s);
            go();
            let there = components(&open, o);
            assert!(there.iter().any(|c| c.contains("en-gb")), "{file} {way}");
            assert!(!there.iter().any(|c| c.contains("en-GB")), "{file} {way}");
            open.core
                .undo()
                .unwrap_or_else(|e| panic!("{file} {way}: {e}"));
            assert_eq!(components(&open, o), empty, "{file} {way}");
            assert_eq!(components(&open, s), kept, "{file} {way}");
        }
        // The same tag in other letters is no change.
        let added = popup("en-GB", to_ontology()).unwrap_or_else(|e| panic!("{file}: {e}"));
        let row = || FieldTarget::Row {
            id: added.created[0],
            annotation: None,
            subject: None,
        };
        let again = popup("EN-gb", row()).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(!again.effect, "{file}");
        // Nor are axioms with it new to a document that has them.
        let ids = tagged();
        open.core
            .copy_to_current(&ids, latest())
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let none = open.core.copy_to_current(&ids, latest());
        assert!(
            matches!(none, Err(ApiError::Invalid(_))),
            "{file}: {none:?}"
        );
        let shown = open
            .core
            .preview_move(&ids, o)
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!((shown.moved.len(), shown.removed.len()), (0, 2), "{file}");
        // Written and read again it is the same.
        let there = components(&open, o);
        let request = SaveRequest {
            allow_rewrite: true,
        };
        let saved = open
            .core
            .save(&[o], &request)
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(saved.failed.len(), 0, "{file}: {saved:?}");
        let Open {
            core,
            project,
            other,
            ..
        } = open;
        drop(core);
        let again = open_with(project, other, false);
        assert_eq!(components(&again, doc(&again, file)), there, "{file}");
    }
}

/// Neither the language of a new label nor its words depend on the language of the interface.
#[test]
fn a_new_label_does_not_follow_the_language_of_the_interface() {
    let text = O_TTL.replace(
        ":hasPart a owl:ObjectProperty",
        ":BFO_0000051 a owl:ObjectProperty ; \
         <http://www.w3.org/2000/01/rdf-schema#label> \"hat Teil\"@de , \"contient\"@es",
    );
    for language in ["en", "de"] {
        let settings = "[project]\nlanguages = [\"fr\"]\n";
        let open = open_as(
            &[("o.ttl", &text), (".noesis/settings.toml", settings)],
            &format!("[appearance]\nlanguage = \"{language}\"\n"),
        );
        let o = doc(&open, "o.ttl");
        let before = components(&open, o);
        let (problem, fix) = create_inverse(&open);
        let shown = open
            .core
            .preview_quick_fix(&problem, &fix, None)
            .unwrap_or_else(|e| panic!("{e}"));
        open.core
            .apply_quick_fix(&problem, &fix, None, &shown.key)
            .unwrap_or_else(|e| panic!("{e}"));
        let after = components(&open, o);
        let new: Vec<&String> = after.difference(&before).collect();
        assert!(
            new.iter().any(|c| c.contains("\"inverse of contient\"")),
            "{language}: {new:#?}"
        );
    }
}
