//! Names of entities: which label, in which language, the fragment and the
//! prefixed name after them, names told apart, the settings, where it shows (Entities tool window, entity view,
//! context popup), and that it follows commands.

mod common;

use common::Folder;
use std::fs;
use std::time::{Duration, Instant};

use api::dto::{CommandDto, TransactionDto};
use api::view::{
    EntityKindDto, EntityNames, EntityNode, EntityScope, NameDto, OWL_THING, ScopeMode,
};
use api::{Core, CoreOptions, OpenOptions, SettingValueDto, UserSettings};
use camino::Utf8Path;

const MAIN_TTL: &str = r#"@prefix : <http://e/main#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix skos: <http://www.w3.org/2004/02/skos/core#> .

<http://e/main> a owl:Ontology .
skos:prefLabel a owl:AnnotationProperty .

:A a owl:Class ; rdfs:label "Zelle"@de , "cell"@en , "cellule"@fr .
:B a owl:Class ; rdfs:subClassOf :A ; rdfs:label "plain membrane" , "Membran"@de .
:Q a owl:Class ; rdfs:subClassOf :A ; skos:prefLabel "Apical part"@en .
:D a owl:Class ; rdfs:subClassOf :A .
:E a owl:Class ; rdfs:label "zeta"@fr , "alpha"@fr , "beta"@af .
:F a owl:Class ; rdfs:subClassOf :E ; rdfs:label "membrane"@en .
:G a owl:Class ; rdfs:subClassOf :E ; rdfs:label "a membrane part"@en .
"#;

/// A project folder with `main.ttl` and, if given, `languages` in its settings.
fn folder(languages: Option<&str>) -> Folder {
    let settings = languages.map(|languages| format!("[project]\nlanguages = {languages}\n"));
    folder_with(MAIN_TTL, settings.as_deref())
}

/// A project folder with `text` as `main.ttl` and `settings` as its settings.
fn folder_with(text: &str, settings: Option<&str>) -> Folder {
    let made = common::folder();
    let path = made.path.clone();
    fs::write(path.join("main.ttl"), text).unwrap_or_else(|e| panic!("{e}"));
    if let Some(settings) = settings {
        fs::create_dir_all(path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(path.join(".noesis/settings.toml"), settings).unwrap_or_else(|e| panic!("{e}"));
    }
    made
}

fn open(folder: &Utf8Path, system: &[&str]) -> Core {
    open_as(folder, system, &UserSettings::none())
}

/// As [`open`], for the user with the settings `user`.
fn open_as(folder: &Utf8Path, system: &[&str], user: &UserSettings) -> Core {
    let core = Core::with(CoreOptions {
        user_settings: user.clone(),
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(folder.join(".cache")),
        system_languages: system.iter().map(|s| (*s).to_owned()).collect(),
        ..OpenOptions::default()
    };
    core.open_project(folder, &options)
        .unwrap_or_else(|e| panic!("{folder}: {e}"));
    // Mapping a source text publishes a revision of its own: until then an expected revision can go stale.
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("{folder}: {e}"));
    core
}

fn main(name: &str) -> String {
    format!("http://e/main#{name}")
}

/// `shown` with the English words of its source, to compare with [`name`].
fn in_english(shown: NameDto) -> NameDto {
    NameDto {
        source: api::foreign(shown.source.english()),
        ..shown
    }
}

fn label(core: &Core, name: &str) -> NameDto {
    in_english(
        core.view_entity(&main(name))
            .unwrap_or_else(|e| panic!("{e}"))
            .shown,
    )
}

fn text(core: &Core, name: &str) -> String {
    label(core, name).text
}

/// The names the tool window shows.
fn shown(nodes: &[EntityNode]) -> Vec<&str> {
    nodes.iter().map(|n| n.shown.text.as_str()).collect()
}

fn name(text: &str, source: &'static str) -> NameDto {
    NameDto {
        text: text.to_owned(),
        source: api::foreign(source),
        ambiguous: None,
    }
}

#[test]
fn label_prefers_project_languages_then_untagged() {
    let f = folder(Some(r#"["de", "en"]"#));
    // The project's languages come first, before the system's.
    let core = open(&f.path, &["fr-FR"]);
    assert_eq!(label(&core, "A"), name("Zelle", "From rdfs:label@de"));
    assert_eq!(text(&core, "B"), "Membran");

    let f = folder(Some(r#"["en"]"#));
    let core = open(&f.path, &[]);
    assert_eq!(text(&core, "A"), "cell");
    // No English label: the one without a tag.
    assert_eq!(text(&core, "B"), "plain membrane");
    // Only other languages: they do not count, so the fragment names it.
    assert_eq!(label(&core, "E"), name("E", "From the IRI Fragment"));
}

#[test]
fn system_languages_without_setting() {
    let f = folder(None);
    let core = open(&f.path, &["fr-FR", "de-DE"]);
    // The label without a tag first, then the language of the interface, which is German here as Noesis speaks no
    // French, then the system's languages; `fr-FR` stands for `fr` too.
    assert_eq!(text(&core, "B"), "plain membrane");
    assert_eq!(text(&core, "A"), "Zelle");
    assert_eq!(text(&core, "E"), "alpha");
}

#[test]
fn label_falls_back_to_pref_label_and_fragment() {
    let f = folder(Some(r#"["en"]"#));
    let core = open(&f.path, &[]);
    assert_eq!(
        label(&core, "Q"),
        name("Apical part", "From skos:prefLabel@en")
    );
    let d = core
        .view_entity(&main("D"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        (in_english(d.shown), d.name.as_str()),
        (name("D", "From the IRI Fragment"), "D")
    );
    // The context popup names it the same way.
    let popup = core
        .view_reference(&main("Q"), None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(popup.shown.text, "Apical part");
}

#[test]
fn label_choice_is_stable_across_reload() {
    let f = folder(Some(r#"["en"]"#));
    let first = open(&f.path, &[]);
    let before: Vec<_> = ["A", "B", "Q", "E"].map(|n| label(&first, n)).into();
    drop(first);
    // The same file with its statements in another order.
    let reordered: String = {
        let mut lines: Vec<&str> = MAIN_TTL.lines().collect();
        let body = lines.split_off(7);
        lines.extend(body.iter().rev());
        lines.join("\n")
    };
    fs::write(f.path.join("main.ttl"), reordered).unwrap_or_else(|e| panic!("{e}"));
    let second = open(&f.path, &[]);
    let after: Vec<_> = ["A", "B", "Q", "E"].map(|n| label(&second, n)).into();
    assert_eq!(before, after);
}

#[test]
fn entities_filter_matches_labels() {
    let f = folder(Some(r#"["en"]"#));
    let core = open(&f.path, &[]);
    let found = core
        .entity_filter_in(&api::view::EntityScope::default(), "MEMBRANE", 10, None)
        .unwrap_or_else(|e| panic!("{e}"));
    // The exact name first, then names that start with the text, then the others (GO: „membrane“ among 2 400).
    assert_eq!(
        shown(&found.nodes),
        vec!["membrane", "a membrane part", "plain membrane"]
    );
    assert_eq!(found.nodes[2].name, "B");
    // The short name still finds it.
    let by_short = core
        .entity_filter_in(&api::view::EntityScope::default(), "q", 10, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(shown(&by_short.nodes), vec!["Apical part"]);
}

#[test]
fn children_sorted_by_shown_name() {
    let f = folder(Some(r#"["en"]"#));
    let core = open(&f.path, &[]);
    let roots = core
        .entity_children_in(
            &api::view::EntityScope::default(),
            EntityKindDto::Class,
            Some(OWL_THING),
            0,
            50,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(shown(&roots.nodes), vec!["cell", "E"]);
    let children = core
        .entity_children_in(
            &api::view::EntityScope::default(),
            EntityKindDto::Class,
            Some(&main("A")),
            0,
            50,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    // „D“ has no label and sorts by its fragment.
    assert_eq!(
        shown(&children.nodes),
        vec!["Apical part", "D", "plain membrane"]
    );
}

#[test]
fn label_follows_command() {
    let f = folder(Some(r#"["en"]"#));
    let core = open(&f.path, &[]);
    let view = core
        .view_entity(&main("A"))
        .unwrap_or_else(|e| panic!("{e}"));
    let english = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.rows)
        .find(|r| {
            r.annotation
                .as_ref()
                .is_some_and(|a| a.value.text == "cell")
        })
        .map(|r| r.id)
        .unwrap_or_else(|| panic!("no English label: {view:#?}"));
    core.execute(TransactionDto {
        label: api::foreign("Delete Label"),
        commands: vec![CommandDto::RemoveComponent { id: english }],
        expected: view.revision,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    // No English label left, none without a tag either: the fragment.
    assert_eq!(text(&core, "A"), "A");
    let roots = core
        .entity_children_in(
            &api::view::EntityScope::default(),
            EntityKindDto::Class,
            Some(OWL_THING),
            0,
            50,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(shown(&roots.nodes), vec!["A", "E"]);
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(&core, "A"), "cell");
}

const STATES_TTL: &str = r#"@prefix soma: <http://e/soma#> .
@prefix dul: <http://e/dul#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://e/main> a owl:Ontology .
<http://e/p> a owl:AnnotationProperty .

soma:State a owl:Class ; rdfs:label "State" ; <http://e/p> "a SOMA state"@en .
dul:State a owl:Class ; rdfs:label "State" .
soma:Event a owl:Class ; rdfs:label "Event" .
"#;

fn state(core: &Core, prefix: &str) -> NameDto {
    in_english(
        core.view_entity(&format!("http://e/{prefix}#State"))
            .unwrap_or_else(|e| panic!("{e}"))
            .shown,
    )
}

/// Two entities with the same name each take the next source that tells them apart, with
/// the shared name in parentheses; the views take that name once the index is there.
#[test]
fn shared_names_told_apart() {
    let f = folder_with(STATES_TTL, None);
    let core = open(&f.path, &[]);
    // Before the index, a view names it without telling it apart.
    assert_eq!(state(&core, "soma").text, "State");
    let roots = core
        .entity_children_in(
            &api::view::EntityScope::default(),
            EntityKindDto::Class,
            Some(OWL_THING),
            0,
            50,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        shown(&roots.nodes),
        vec!["dul:State (State)", "Event", "soma:State (State)"]
    );
    assert_eq!(roots.nodes[0].shown.ambiguous.as_deref(), Some("State"));
    assert_eq!(roots.nodes[1].shown.ambiguous, None);
    assert_eq!(
        state(&core, "soma"),
        NameDto {
            text: "soma:State (State)".to_owned(),
            source: api::foreign("From the Short Name with Prefix soma:"),
            ambiguous: Some("State".to_owned()),
        }
    );
    // The filter finds them by the shared name too.
    let found = core
        .entity_filter_in(&api::view::EntityScope::default(), "state", 10, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found.total, 2);
}

#[test]
fn rendering_from_settings() {
    // Without parentheses.
    let f = folder_with(STATES_TTL, Some("[rendering]\nshow_ambiguous = false\n"));
    let core = open(&f.path, &[]);
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state(&core, "soma").text, "soma:State");
    // Not told apart.
    let f = folder_with(STATES_TTL, Some("[rendering]\ndisambiguate = false\n"));
    let core = open(&f.path, &[]);
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state(&core, "dul").text, "State");
    // Another property in any language first, then the fragment; the index reads that property.
    let f = folder_with(
        STATES_TTL,
        Some("[rendering]\nnames = [\"<http://e/p>@*\", \"fragment\"]\n"),
    );
    let core = open(&f.path, &[]);
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        state(&core, "soma"),
        name("a SOMA state", "From <http://e/p>")
    );
    assert_eq!(state(&core, "dul"), name("State", "From the IRI Fragment"));
}

fn change_setting(core: &Core, key: &str, value: SettingValueDto) {
    core.set_setting(api::Layer::Project, key, Some(value))
        .unwrap_or_else(|e| panic!("{key}: {e}"));
}

/// Changed rules for names reach the trees and the filter, over all documents and over chosen ones, though no
/// document changed.
#[test]
fn changed_naming_rules_reach_the_trees_and_the_filter() {
    let f = folder_with(STATES_TTL, None);
    let core = open(&f.path, &[]);
    let doc = core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents[0]
        .id;
    let current = EntityScope {
        mode: ScopeMode::Current,
        current: Some(doc.into()),
        ..EntityScope::default()
    };
    let names = |scope: &EntityScope| {
        let page = core
            .entity_children_in(scope, EntityKindDto::Class, Some(OWL_THING), 0, 50)
            .unwrap_or_else(|e| panic!("{e}"));
        page.nodes
            .iter()
            .map(|n| n.shown.text.clone())
            .collect::<Vec<_>>()
    };
    let scopes = [EntityScope::default(), current];
    for scope in &scopes {
        assert_eq!(
            names(scope),
            vec!["dul:State (State)", "Event", "soma:State (State)"]
        );
    }
    let events = core.subscribe();
    let told = |what: &str| {
        let named = |event: &api::Event| matches!(event, api::Event::NamesChanged(_));
        assert_eq!(events.try_iter().filter(named).count(), 1, "{what}");
    };
    change_setting(
        &core,
        "rendering.disambiguate",
        SettingValueDto::Bool(false),
    );
    told("names not told apart");
    for scope in &scopes {
        assert_eq!(names(scope), vec!["Event", "State", "State"], "{scope:?}");
    }
    change_setting(
        &core,
        "rendering.names",
        SettingValueDto::List(vec!["<http://e/p>@*".to_owned(), "fragment".to_owned()]),
    );
    told("other names");
    for scope in &scopes {
        assert_eq!(names(scope), vec!["a SOMA state", "Event", "State"]);
        let found = core
            .entity_filter_in(scope, "SOMA state", 10, None)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(found.total, 1, "{scope:?}");
    }
}

/// Once the entity index is built, the core says so; a view opened before it gets the name
/// that tells shared names apart with a patch without rows.
#[test]
fn index_ready_event_refreshes_names() {
    let f = folder_with(STATES_TTL, None);
    let core = open(&f.path, &[]);
    let events = core.subscribe();
    let soma = "http://e/soma#State";
    assert_eq!(state(&core, "soma").text, "State", "before the index");
    let kinds = core
        .entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let ready: Vec<api::EntityIndexReady> = events
        .try_iter()
        .filter_map(|event| match event {
            api::Event::EntityIndexReady(ready) => Some(ready),
            _ => None,
        })
        .collect();
    assert_eq!(
        ready,
        vec![api::EntityIndexReady {
            revision: kinds.revision
        }]
    );
    let patch = core
        .view_entity_patch(soma, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(patch.shown.text, "soma:State (State)");
    assert!(patch.rows.is_empty());
    // Asked again, the index is there: no second event.
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !events
            .try_iter()
            .any(|event| matches!(event, api::Event::EntityIndexReady(_)))
    );
}

/// The names of `iris` as texts, once the core has settled them.
fn settled_names(core: &Core, iris: &[&str]) -> Vec<Option<String>> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let names = names(core, iris);
        if names.settled {
            return texts(&names);
        }
        assert!(Instant::now() < end, "the names never settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn names(core: &Core, iris: &[&str]) -> EntityNames {
    let iris: Vec<String> = iris.iter().map(|iri| (*iri).to_owned()).collect();
    core.entity_names(&iris).unwrap_or_else(|e| panic!("{e}"))
}

fn texts(names: &EntityNames) -> Vec<Option<String>> {
    names
        .names
        .iter()
        .map(|name| name.own.then(|| name.text.clone()))
        .collect()
}

fn some(texts: &[&str]) -> Vec<Option<String>> {
    texts.iter().map(|text| Some((*text).to_owned())).collect()
}

/// One question names many entities, in its order, as the settings say; other settings name them otherwise.
#[test]
fn names_of_entities_follow_the_settings() {
    let f = folder(Some(r#"["de", "en"]"#));
    let core = open(&f.path, &[]);
    let iris = ["http://e/main#A", "http://e/main#D", "http://e/main#F"];
    assert_eq!(
        settled_names(&core, &iris),
        some(&["Zelle", "D", "membrane"])
    );
    change_setting(
        &core,
        "rendering.names",
        SettingValueDto::List(vec!["iri".to_owned()]),
    );
    assert_eq!(settled_names(&core, &iris), some(&iris));
}

/// The first answer does not wait for the index: it names each entity by itself and says that names may still be told
/// apart. Asking has the index built, though no window lists entities.
#[test]
fn names_come_before_the_index_and_settle_after_it() {
    let f = folder_with(STATES_TTL, None);
    let core = open(&f.path, &[]);
    let events = core.subscribe();
    let iris = ["http://e/soma#State", "http://e/dul#State"];
    let first = names(&core, &iris);
    assert!(!first.settled);
    assert_eq!(texts(&first), some(&["State", "State"]));
    assert_eq!(
        settled_names(&core, &iris),
        some(&["soma:State (State)", "dul:State (State)"])
    );
    // What a search finds them by besides.
    let short: Vec<String> = names(&core, &[iris[0], "http://e/x#None"])
        .names
        .into_iter()
        .map(|name| name.short)
        .collect();
    assert_eq!(short, ["soma:State", "<http://e/x#None>"]);
    let ready = |event: &api::Event| matches!(event, api::Event::EntityIndexReady(_));
    assert_eq!(events.try_iter().filter(ready).count(), 1);
}

/// Other settings during a build of the index throw it away: names asked for meanwhile have another one built, and
/// nobody has to ask again for that.
#[test]
fn names_settle_after_settings_changed_during_a_build() {
    let f = folder_with(STATES_TTL, None);
    let core = open(&f.path, &[]);
    let events = core.subscribe();
    let iris = ["http://e/soma#State", "http://e/dul#State"];
    let hold = tasks::pause::hold("entity_index.reserved");
    assert!(!names(&core, &iris).settled);
    assert!(hold.reached(Duration::from_secs(20)));
    change_setting(
        &core,
        "rendering.show_ambiguous",
        SettingValueDto::Bool(false),
    );
    assert!(!names(&core, &iris).settled);
    hold.release();
    index_ready(&events);
    let now = names(&core, &iris);
    assert!(now.settled);
    assert_eq!(texts(&now), some(&["soma:State", "dul:State"]));
}

/// Waits until the core says that the entity index is there.
fn index_ready(events: &std::sync::mpsc::Receiver<api::Event>) {
    let end = Instant::now() + Duration::from_secs(20);
    while let Ok(event) = events.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if matches!(event, api::Event::EntityIndexReady(_)) {
            return;
        }
    }
    panic!("no index");
}

/// After a change a question about no entity at all has the index built if it does not fit any more: an entity nobody
/// asked for can take the name of another one, or give it back.
#[test]
fn a_question_after_a_change_tells_new_and_former_namesakes_apart() {
    let other = "http://e/dul#Event";
    let text = format!("{STATES_TTL}dul:Event a owl:Class ; rdfs:label \"Occasion\" .\n");
    let f = folder_with(&text, None);
    let core = open(&f.path, &[]);
    let event = ["http://e/soma#Event"];
    assert_eq!(settled_names(&core, &event), some(&["Event"]));
    let events = core.subscribe();
    let view = core.view_entity(other).unwrap_or_else(|e| panic!("{e}"));
    let label = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| &g.rows)
        .find(|row| row.annotation.is_some())
        .unwrap_or_else(|| panic!("no label: {view:#?}"))
        .id;
    // Without its label, its fragment names it.
    core.execute(TransactionDto {
        label: api::foreign("Delete Label"),
        commands: vec![CommandDto::RemoveComponent { id: label }],
        expected: view.revision,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    names(&core, &[]);
    index_ready(&events);
    assert_eq!(settled_names(&core, &event), some(&["soma:Event (Event)"]));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    names(&core, &[]);
    index_ready(&events);
    assert_eq!(settled_names(&core, &event), some(&["Event"]));
    // It fits: nothing is built.
    names(&core, &[]);
    let ready = |event: &api::Event| matches!(event, api::Event::EntityIndexReady(_));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(events.try_iter().filter(ready).count(), 0);
}

/// What no document declares and no label names has no name of its own: what shows it keeps its short form, and a
/// message, which is written in none, shows the one the answer has.
#[test]
fn an_undeclared_iri_keeps_its_short_name() {
    let text = format!("{STATES_TTL}\n<http://e/x#Told> rdfs:label \"told\" .\n");
    let f = folder_with(&text, None);
    let core = open(&f.path, &[]);
    let iris = [
        "http://www.w3.org/2000/01/rdf-schema#label",
        "http://www.w3.org/2002/07/owl#Thing",
        "http://e/x#Unknown",
        "http://e/x#Told",
        "no iri at all",
    ];
    let expected = vec![None, None, None, Some("told".to_owned()), None];
    let first = names(&core, &iris);
    assert_eq!(texts(&first), expected, "before the index");
    let shown: Vec<&str> = first.names.iter().map(|name| name.text.as_str()).collect();
    let short = [
        "rdfs:label",
        "owl:Thing",
        "<http://e/x#Unknown>",
        "told",
        "<no iri at all>",
    ];
    assert_eq!(shown, short, "what a message shows");
    assert_eq!(settled_names(&core, &iris), expected);
}

/// A label without a word names nothing: the next source of the settings does. The label itself stays a row.
#[test]
fn a_label_without_text_names_nothing() {
    let text = r#"@prefix : <http://e/main#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix skos: <http://www.w3.org/2004/02/skos/core#> .

<http://e/main> a owl:Ontology .
skos:prefLabel a owl:AnnotationProperty .

:Same a owl:Class ; rdfs:label ""@en , "cell"@en .
:Next a owl:Class ; rdfs:label ""@en , "plain" .
:Other a owl:Class ; rdfs:label " \t\n"@en , "\u00A0" ; skos:prefLabel "membrane"@en .
:Alone a owl:Class ; rdfs:label ""@en .
:Blank a owl:Class ; rdfs:label "" ; rdfs:subClassOf :Alone .
:Padded a owl:Class ; rdfs:label " nucleus"@en .
<http://e/x#Undeclared> rdfs:label ""@en .
"#;
    let f = folder_with(text, Some("[project]\nlanguages = [\"en\"]\n"));
    let core = open(&f.path, &[]);
    let declared = ["Same", "Next", "Other", "Alone", "Blank", "Padded"].map(main);
    let mut iris: Vec<&str> = declared.iter().map(String::as_str).collect();
    iris.push("http://e/x#Undeclared");
    let expected = vec![
        Some("cell".to_owned()),
        Some("plain".to_owned()),
        Some("membrane".to_owned()),
        Some("Alone".to_owned()),
        Some("Blank".to_owned()),
        Some(" nucleus".to_owned()),
        None,
    ];
    let first = names(&core, &iris);
    assert_eq!(texts(&first), expected, "before the index");
    assert!(first.names.iter().all(|name| !name.text.trim().is_empty()));
    assert_eq!(settled_names(&core, &iris), expected, "from the index");
    assert_eq!(
        label(&core, "Alone"),
        name("Alone", "From the IRI Fragment")
    );
    let view = core
        .view_entity(&main("Alone"))
        .unwrap_or_else(|e| panic!("{e}"));
    let rows = serde_json::to_string(&view.sections).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        rows.contains("\\\"\\\""),
        "the empty label is a row: {rows}"
    );
}

/// The text of `iri` in a list, in the popup and at the head of its view: one name everywhere.
fn everywhere(core: &Core, iri: &str) -> String {
    let named = names(core, &[iri]).names[0].text.clone();
    let popup = core
        .view_reference(iri, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(popup.shown.text, named, "{iri}: popup");
    let view = core.view_entity(iri).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.shown.text, named, "{iri}: view");
    named
}

const SHARED_TTL: &str = r#"@prefix PREFIX: <http://e/dul#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://e/NAME> a owl:Ontology .
PREFIX:State a owl:Class ; rdfs:label "State" .
"#;

/// A file that can be changed gives the prefix of a name, whichever file was read first and whoever declares the
/// entity; among files alike, one that declares it, then the alphabetically first prefix.
#[test]
fn a_prefix_comes_from_a_file_that_can_be_changed() {
    let shared =
        |name: &str, prefix: &str| SHARED_TTL.replace("PREFIX", prefix).replace("NAME", name);
    let uses = |name: &str, prefix: &str| {
        format!(
            "@prefix {prefix}: <http://e/dul#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<http://e/{name}> a owl:Ontology .\n"
        )
    };
    let own = "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
               <http://e/main#State> a <http://www.w3.org/2002/07/owl#Class> ; rdfs:label \"State\" .\n";
    let state = "http://e/dul#State";
    let named = |files: &[(&str, String)]| {
        let f = folder_with(
            own,
            Some("[project]\nlocked = [\"a-locked.ttl\", \"z-locked.ttl\"]\n"),
        );
        for (file, text) in files {
            fs::write(f.path.join(file), text).unwrap_or_else(|e| panic!("{e}"));
        }
        let core = open(&f.path, &[]);
        settled_names(&core, &[state]);
        everywhere(&core, state)
    };
    // The import alone names it.
    let import = |file| (file, shared("import", "a"));
    assert_eq!(named(&[import("a-locked.ttl")]), "a:State (State)");
    for file in ["a-locked.ttl", "z-locked.ttl"] {
        let only_used = ("m.ttl", uses("m", "used"));
        assert_eq!(
            named(&[import(file), only_used.clone()]),
            "used:State (State)",
            "{file}"
        );
        // One that declares it goes before one that only could write it.
        assert_eq!(
            named(&[import(file), only_used, ("n.ttl", shared("n", "x"))]),
            "x:State (State)",
            "{file}"
        );
        let two = [("b.ttl", shared("b", "y")), ("c.ttl", shared("c", "x"))];
        assert_eq!(
            named(&[import(file), two[0].clone(), two[1].clone()]),
            "x:State (State)",
            "{file}"
        );
    }
}

/// The prefix of a file goes before the one of a file it imports, though both can be changed and only the imported one
/// declares the entity; also through a file between them, and before the one of a file that no other has to do with.
/// Without the import it is the one of the file that declares it.
#[test]
fn a_prefix_comes_from_the_importing_file_before_the_imported_one() {
    let importing = |name: &str, prefix: &str, import: &str| {
        format!(
            "@prefix {prefix}: <http://e/dul#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<http://e/{name}> a owl:Ontology ; owl:imports <http://e/{import}> .\n"
        )
    };
    let own = "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
               <http://e/main#State> a <http://www.w3.org/2002/07/owl#Class> ; rdfs:label \"State\" .\n";
    let state = "http://e/dul#State";
    let f = folder_with(own, None);
    for (file, text) in [
        (
            "dul.ttl",
            SHARED_TTL.replace("PREFIX", "a").replace("NAME", "dul"),
        ),
        (
            "alone.ttl",
            SHARED_TTL.replace("PREFIX", "c").replace("NAME", "alone"),
        ),
        ("between.ttl", importing("between", "b", "dul")),
        ("top.ttl", importing("top", "z", "between")),
    ] {
        fs::write(f.path.join(file), text).unwrap_or_else(|e| panic!("{e}"));
    }
    let core = open(&f.path, &[]);
    settled_names(&core, &[state]);
    assert_eq!(everywhere(&core, state), "z:State (State)");
    for (file, expected) in [
        ("top.ttl", "b:State (State)"),
        ("between.ttl", "a:State (State)"),
    ] {
        let info = core.project_info().unwrap_or_else(|e| panic!("{e}"));
        let doc = info
            .documents
            .iter()
            .find(|d| d.path.path().file_name() == Some(file));
        let doc = doc.unwrap_or_else(|| panic!("{file}")).id;
        let view = core.view_ontology(doc).unwrap_or_else(|e| panic!("{e}"));
        core.execute(TransactionDto {
            label: api::foreign("Delete Import"),
            commands: vec![CommandDto::RemoveComponent {
                id: view.imports[0].row.id,
            }],
            expected: view.revision,
        })
        .unwrap_or_else(|e| panic!("{e}"));
        settled_names(&core, &[state]);
        assert_eq!(
            everywhere(&core, state),
            expected,
            "without the import of {file}"
        );
    }
}

const PROPERTIES_TTL: &str = r#"@prefix : <http://e/main#> .
@prefix dc: <http://purl.org/dc/elements/1.1/> .
@prefix dcterms: <http://purl.org/dc/terms/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix skos: <http://www.w3.org/2004/02/skos/core#> .

<http://e/main> a owl:Ontology ; skos:note "told" .
skos:definition a owl:AnnotationProperty .
dc:license a owl:AnnotationProperty .
dcterms:license a owl:AnnotationProperty .
:safetyNote a owl:AnnotationProperty ; rdfs:label "Sicherheitshinweis" .
:reviewNote a owl:AnnotationProperty .
<http://e/x#origin> a owl:AnnotationProperty .
skos:Concept a owl:Class .
skos:both a owl:AnnotationProperty , owl:Class .
skos:related a owl:ObjectProperty .
:A a owl:Class ; skos:definition "a" ; rdfs:label "a" .
"#;

const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";

/// An annotation property without a label shows its short form, which says whose vocabulary it is of, and needs no
/// parentheses; with a label it shows that, and without a prefix the end of its IRI. Other entities keep theirs.
#[test]
fn annotation_properties_without_a_label_show_their_prefix() {
    let skos = |name: &str| format!("{SKOS}{name}");
    let expected = [
        (skos("definition"), "skos:definition"),
        (
            "http://purl.org/dc/elements/1.1/license".to_owned(),
            "dc:license",
        ),
        (
            "http://purl.org/dc/terms/license".to_owned(),
            "dcterms:license",
        ),
        (main("safetyNote"), "Sicherheitshinweis"),
        // The default prefix says nothing.
        (main("reviewNote"), "reviewNote"),
        ("http://e/x#origin".to_owned(), "origin"),
        // Used, but declared nowhere.
        (skos("note"), "skos:note"),
        // Also a class: still one name, the one its annotations are read by.
        (skos("both"), "skos:both"),
        (skos("Concept"), "Concept"),
        (skos("related"), "related"),
    ];
    let f = folder_with(PROPERTIES_TTL, None);
    let core = open(&f.path, &[]);
    for round in ["before the index", "from the index"] {
        for (iri, text) in &expected {
            assert_eq!(everywhere(&core, iri), *text, "{round}");
        }
        settled_names(&core, &[]);
    }
    let listed = core
        .entity_children_in(
            &EntityScope::default(),
            EntityKindDto::AnnotationProperty,
            None,
            0,
            50,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        shown(&listed.nodes),
        [
            "dc:license",
            "dcterms:license",
            "origin",
            "reviewNote",
            "Sicherheitshinweis",
            "skos:both",
            "skos:definition"
        ]
    );
    assert_eq!(
        in_english(listed.nodes[0].shown.clone()),
        name("dc:license", "From the Short Name with Prefix dc:")
    );
}

/// Whoever put the sources in an order of their own gets names by that; the default list written out is the default.
#[test]
fn a_list_of_ones_own_names_annotation_properties_too() {
    let f = folder_with(
        PROPERTIES_TTL,
        Some("[rendering]\nnames = [\"rdfs:label\", \"fragment\", \"prefixed\"]\n"),
    );
    let core = open(&f.path, &[]);
    let definition = format!("{SKOS}definition");
    settled_names(&core, &[]);
    assert_eq!(everywhere(&core, &definition), "definition");
    let default = settings::options::RENDERING_NAMES.default_value();
    let default = SettingValueDto::List(default);
    change_setting(&core, "rendering.names", default);
    settled_names(&core, &[]);
    assert_eq!(everywhere(&core, &definition), "skos:definition");
}

/// A user whose interface speaks `language`, a value of the setting.
fn user(folder: &Folder, language: &str) -> UserSettings {
    let file = folder.path.join("user.toml");
    let text = format!("[appearance]\nlanguage = \"{language}\"\n");
    fs::write(&file, text).unwrap_or_else(|e| panic!("{e}"));
    UserSettings::at(file)
}

fn speak(core: &Core, language: &str) {
    let value = SettingValueDto::Text(language.to_owned());
    core.set_setting(api::Layer::User, "appearance.language", Some(value))
        .unwrap_or_else(|e| panic!("{language}: {e}"));
}

/// The content languages, no language, the interface's, the system's, English: each counts once those before it have
/// no label, and a `skos:prefLabel` after all of them.
#[test]
fn each_language_names_an_entity_in_its_turn() {
    let labels = [
        ("@fr", "contenu"),
        ("", "plain"),
        ("@de", "Oberfläche"),
        ("@es", "sistema"),
        ("@en", "english"),
        // Counts for nothing.
        ("@pt", "outra"),
    ];
    for property in ["rdfs:label", "skos:prefLabel"] {
        let mut text = format!("{PROPERTIES_TTL}skos:prefLabel a owl:AnnotationProperty .\n");
        for from in 0..labels.len() {
            // Written from the last to the first: the order in the file does not count.
            let has: Vec<String> = labels[from..]
                .iter()
                .rev()
                .map(|(lang, name)| format!("\"{name} {from}\"{lang}"))
                .collect();
            text += &format!(":N{from} a owl:Class ; {property} {} .\n", has.join(" , "));
        }
        text += ":Both a owl:Class ; rdfs:label \"english\"@en ; skos:prefLabel \"contenu\"@fr .\n";
        let f = folder_with(&text, Some("[project]\nlanguages = [\"fr\"]\n"));
        let core = open_as(&f.path, &["es-ES"], &user(&f, "de"));
        for round in ["before the index", "from the index"] {
            for (from, (_, name)) in labels.iter().enumerate() {
                let fragment = format!("N{from}");
                let expected = match *name {
                    "outra" => fragment.clone(),
                    name => format!("{name} {from}"),
                };
                assert_eq!(
                    everywhere(&core, &main(&fragment)),
                    expected,
                    "{property}, {round}"
                );
            }
            settled_names(&core, &[]);
        }
        assert_eq!(text_of(&core, "Both"), "english", "{property}");
    }
}

/// The language of the interface counts as the system speaks it, its regions in their order, before the language alone
/// and before the other languages of the system.
#[test]
fn a_region_of_the_system_goes_before_the_language_of_the_interface_alone() {
    let labels = [
        ("de-CH", "Velo"),
        ("de-AT", "Radl"),
        ("de", "Fahrrad"),
        ("fr-CH", "vélo"),
        ("de-LI", "Anderswo"),
    ];
    let mut text = PROPERTIES_TTL.to_owned();
    for from in 0..labels.len() {
        let has: Vec<String> = labels[from..]
            .iter()
            .rev()
            .map(|(lang, name)| format!("\"{name}\"@{lang}"))
            .collect();
        text += &format!(":N{from} a owl:Class ; rdfs:label {} .\n", has.join(" , "));
    }
    let f = folder_with(&text, None);
    let core = open_as(&f.path, &["fr-CH", "de-CH", "de-AT"], &user(&f, "de"));
    for (from, (_, name)) in labels.iter().enumerate().take(4) {
        assert_eq!(text_of(&core, &format!("N{from}")), *name);
    }
    // A region the system does not speak counts for nothing.
    assert_eq!(text_of(&core, "N4"), "N4");
}

fn text_of(core: &Core, name: &str) -> String {
    everywhere(core, &main(name))
}

const TWO_LANGUAGES_TTL: &str = r#"@prefix : <http://e/main#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://e/main> a owl:Ontology .
:One a owl:Class ; rdfs:label "Apfel"@de , "ring"@en , "zèbre"@fr .
:Two a owl:Class ; rdfs:label "Zange"@de , "anvil"@en , "abeille"@fr .
"#;

/// Another language of the interface names all anew in every open project: names, their order, the search, the groups
/// of the problems. No file is read again for it.
#[test]
fn names_follow_the_language_of_the_interface() {
    let f = folder_with(TWO_LANGUAGES_TTL, None);
    let settings = user(&f, "en");
    let first = open_as(&f.path, &["de-DE"], &settings);
    let second = open_as(&f.path, &["de-DE"], &settings);
    let listed = |core: &Core| {
        let scope = EntityScope::default();
        let page = core
            .entity_children_in(&scope, EntityKindDto::Class, Some(OWL_THING), 0, 50)
            .unwrap_or_else(|e| panic!("{e}"));
        shown(&page.nodes).join(", ")
    };
    let found = |core: &Core, text: &str| {
        core.entity_filter_in(&EntityScope::default(), text, 10, None)
            .unwrap_or_else(|e| panic!("{e}"))
            .total
    };
    let groups = |core: &Core| {
        let filter = api::ProblemFilter::default();
        let all = [api::ProblemSource::All];
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let groups = core
                .problem_groups(&filter, &all, api::ProblemOrder::Entity, None)
                .unwrap_or_else(|e| panic!("{e}"));
            if !groups.partial {
                let groups = groups.groups.unwrap_or_else(|| panic!("no groups"));
                let names = groups.into_iter().filter_map(|group| group.entity);
                return names.collect::<Vec<_>>().join(", ");
            }
            assert!(Instant::now() < end, "no whole check");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    for core in [&first, &second] {
        assert_eq!(listed(core), "anvil, ring");
        assert_eq!(groups(core), "anvil, ring");
    }
    // Seen only if the files were read again.
    fs::write(f.path.join("main.ttl"), MAIN_TTL).unwrap_or_else(|e| panic!("{e}"));
    let events = [first.subscribe(), second.subscribe()];
    for (language, names, german) in [
        ("de", "Apfel, Zange", 1),
        ("en", "anvil, ring", 0),
        // As the system: German, which Noesis speaks.
        ("system", "Apfel, Zange", 1),
    ] {
        speak(&first, language);
        for (core, events) in [&first, &second].into_iter().zip(&events) {
            let told = events
                .try_iter()
                .filter(|event| matches!(event, api::Event::NamesChanged(_)))
                .count();
            assert_eq!(told, 1, "{language}");
            assert_eq!(listed(core), names, "{language}");
            assert_eq!(found(core, "zang"), german, "{language}");
            assert_eq!(found(core, "anvil"), 1 - german, "{language}");
            assert_eq!(
                text_of(core, "One"),
                names
                    .split(", ")
                    .find(|n| ["Apfel", "ring"].contains(n))
                    .unwrap_or_default()
            );
            assert_eq!(groups(core), names, "{language}");
        }
    }
    // From one setting to another that means the same language.
    speak(&first, "de");
    assert!(
        !events[1]
            .try_iter()
            .any(|event| matches!(event, api::Event::NamesChanged(_)))
    );
}

/// Where Noesis does not speak the language of the system, the interface is English, and so are the names, before those
/// in the language of the system; a list of one's own stays as it is stored, and the interface has no say in it.
#[test]
fn a_list_of_ones_own_keeps_its_languages() {
    let f = folder_with(TWO_LANGUAGES_TTL, None);
    let core = open_as(&f.path, &["fr-FR"], &user(&f, "system"));
    assert_eq!(text_of(&core, "One"), "ring");
    let own =
        "[rendering]\nnames = [\"rdfs:label@project\", \"rdfs:label@system\", \"fragment\"]\n";
    let f = folder_with(TWO_LANGUAGES_TTL, Some(own));
    let core = open_as(&f.path, &["fr-FR"], &user(&f, "system"));
    assert_eq!(text_of(&core, "One"), "zèbre");
    let events = core.subscribe();
    speak(&core, "de");
    assert_eq!(text_of(&core, "One"), "zèbre");
    assert!(
        !events
            .try_iter()
            .any(|event| matches!(event, api::Event::NamesChanged(_)))
    );
    let stored = fs::read_to_string(f.path.join(".noesis/settings.toml"));
    assert_eq!(stored.unwrap_or_default(), own);
}
