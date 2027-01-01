//! The queries of the Entities and Project tool windows: entities by kind
//! with their asserted hierarchy, one level at a time, and the files of the project folder.

use std::fs;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use api::dto::{CommandDto, TransactionDto};
use api::files::{FileEntry, FileEntryKind};
use api::view::{EntityKindDto, EntityNode, OWL_THING};
use api::{ApiError, Core, Event, OpenOptions, ProjectInfo};
use camino::{Utf8Path, Utf8PathBuf};

const MAIN_TTL: &str = "@prefix : <http://e/main#> .
@prefix lib: <http://e/lib#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://e/main> a owl:Ontology ;
    owl:imports <http://e/lib> .

:A a owl:Class .
:B a owl:Class ; rdfs:subClassOf :A .
:C a owl:Class ; rdfs:subClassOf :A , lib:L .
:D a owl:Class ;
    rdfs:subClassOf [ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :A ] .
:X a owl:Class ; rdfs:subClassOf :Y .
:Y a owl:Class ; rdfs:subClassOf :X .
:pun a owl:Class , owl:NamedIndividual .
:a a owl:NamedIndividual .
:p a owl:ObjectProperty ; rdfs:subPropertyOf :q .
:q a owl:ObjectProperty ; rdfs:subPropertyOf owl:topObjectProperty .
:dp a owl:DatatypeProperty .
:ap a owl:AnnotationProperty .
:T a rdfs:Datatype .
";

const LIB_TTL: &str = "@prefix : <http://e/lib#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://e/lib> a owl:Ontology .

:L a owl:Class .
";

const OTHER_TTL: &str = "@prefix : <http://e/other#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://e/other> a owl:Ontology .
";

const CATALOG: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://e/lib" uri="../lib/lib.ttl"/>
</catalog>
"#;

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

/// A temporary folder with `project/` (main.ttl, a catalog, docs, a sub folder, skipped folders) and `lib/`
/// outside it: lib.ttl is read-only.
struct Fixture {
    _dir: tempfile::TempDir,
    project: Utf8PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let path = api::absolute_path(&path).unwrap_or_else(|e| panic!("{e}"));
    let project = path.join("project");
    for (name, text) in [
        ("project/main.ttl", MAIN_TTL),
        ("project/catalog-v001.xml", CATALOG),
        ("project/sub/other.ttl", OTHER_TTL),
        ("project/docs/Notes.md", "notes"),
        ("project/.git/config", "git"),
        ("project/target/out.ttl", OTHER_TTL),
        ("project/.noesis/trash/1/old.ttl", OTHER_TTL),
        ("lib/lib.ttl", LIB_TTL),
    ] {
        let file = path.join(name);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{parent}: {e}"));
        }
        fs::write(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
    }
    Fixture { _dir: dir, project }
}

fn open(target: &Utf8Path, watch: bool) -> (Core, ProjectInfo, Receiver<Event>) {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    let info = core
        .open_project(
            target,
            &OpenOptions {
                offline: true,
                cache: Some(target.with_file_name("cache")),
                watch,
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    (core, info, events)
}

fn names(nodes: &[EntityNode]) -> Vec<&str> {
    nodes.iter().map(|n| n.name.as_str()).collect()
}

fn children(core: &Core, kind: EntityKindDto, parent: Option<&str>) -> Vec<EntityNode> {
    core.entity_children_in(&api::view::EntityScope::default(), kind, parent, 0, 1000)
        .unwrap_or_else(|e| panic!("{e}"))
        .nodes
}

fn main(name: &str) -> String {
    format!("http://e/main#{name}")
}

#[test]
fn entity_kinds_count_declared_entities() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let kinds = core
        .entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let counts: Vec<(EntityKindDto, u32)> = kinds.kinds.iter().map(|k| (k.kind, k.count)).collect();
    assert_eq!(
        counts,
        vec![
            // A B C D X Y pun and lib's L; owl:Thing is not counted.
            (EntityKindDto::Class, 8),
            // p and q; owl:topObjectProperty is left out.
            (EntityKindDto::ObjectProperty, 2),
            (EntityKindDto::DataProperty, 1),
            (EntityKindDto::AnnotationProperty, 1),
            (EntityKindDto::NamedIndividual, 2),
            (EntityKindDto::Datatype, 1),
        ]
    );
}

#[test]
fn classes_without_superclass_under_thing() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let top = children(&core, EntityKindDto::Class, None);
    assert_eq!(names(&top), vec!["owl:Thing"]);
    assert_eq!(top[0].iri, OWL_THING);
    // D's superclass is a restriction; X and Y are a cycle without other parents: both are roots, as in Protege.
    let roots = children(&core, EntityKindDto::Class, Some(OWL_THING));
    assert_eq!(names(&roots), vec!["A", "D", "lib:L", "pun", "X", "Y"]);
    assert_eq!(top[0].children, 6);
    assert_eq!(roots[0].children, 2, "A has B and C");
    assert_eq!(roots[1].children, 0, "D is a leaf");
}

#[test]
fn class_with_two_parents_under_both() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let under_a = children(&core, EntityKindDto::Class, Some(&main("A")));
    assert_eq!(names(&under_a), vec!["B", "C"]);
    let under_l = children(&core, EntityKindDto::Class, Some("http://e/lib#L"));
    assert_eq!(names(&under_l), vec!["C"]);
}

#[test]
fn property_hierarchy_by_sub_property_axioms() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let roots = children(&core, EntityKindDto::ObjectProperty, None);
    assert_eq!(
        names(&roots),
        vec!["q"],
        "under the kind, without owl:topObjectProperty"
    );
    let under_q = children(&core, EntityKindDto::ObjectProperty, Some(&main("q")));
    assert_eq!(names(&under_q), vec!["p"]);
}

#[test]
fn individuals_and_datatypes_flat() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    assert_eq!(
        names(&children(&core, EntityKindDto::NamedIndividual, None)),
        vec!["a", "pun"]
    );
    assert_eq!(
        names(&children(&core, EntityKindDto::Datatype, None)),
        vec!["T"]
    );
}

#[test]
fn punned_iri_under_each_kind() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let roots = children(&core, EntityKindDto::Class, Some(OWL_THING));
    let individuals = children(&core, EntityKindDto::NamedIndividual, None);
    let pun = main("pun");
    assert!(
        roots
            .iter()
            .any(|n| n.iri == pun && n.kind == EntityKindDto::Class)
    );
    assert!(
        individuals
            .iter()
            .any(|n| n.iri == pun && n.kind == EntityKindDto::NamedIndividual)
    );
}

#[test]
fn imported_entity_marked() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let roots = children(&core, EntityKindDto::Class, Some(OWL_THING));
    let imported: Vec<(&str, bool)> = roots
        .iter()
        .map(|n| (n.name.as_str(), n.imported))
        .collect();
    assert_eq!(
        imported,
        vec![
            ("A", false),
            ("D", false),
            ("lib:L", true),
            ("pun", false),
            ("X", false),
            ("Y", false)
        ]
    );
}

#[test]
fn children_paged() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let page = core
        .entity_children_in(
            &api::view::EntityScope::default(),
            EntityKindDto::Class,
            Some(OWL_THING),
            1,
            2,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.total, 6);
    assert_eq!(page.offset, 1);
    assert_eq!(names(&page.nodes), vec!["D", "lib:L"]);
    let past = core
        .entity_children_in(
            &api::view::EntityScope::default(),
            EntityKindDto::Class,
            Some(OWL_THING),
            9,
            2,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(past.nodes.is_empty());
    let gone = core
        .entity_children_in(
            &api::view::EntityScope::default(),
            EntityKindDto::Class,
            Some("http://e/main#Gone"),
            0,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(gone.total, 0, "an unknown parent has no children");
}

#[test]
fn children_sorted_by_short_name() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    // Ignoring case: „pun“ between „L“ and „X“, as in the roots above; „a“ before „pun“.
    let roots = children(&core, EntityKindDto::Class, Some(OWL_THING));
    let mut sorted = names(&roots);
    sorted.sort_by_key(|n| n.to_lowercase());
    assert_eq!(names(&roots), sorted);
}

#[test]
fn cycle_terminates() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    assert_eq!(
        names(&children(&core, EntityKindDto::Class, Some(&main("X")))),
        vec!["Y"]
    );
    assert_eq!(
        names(&children(&core, EntityKindDto::Class, Some(&main("Y")))),
        vec!["X"]
    );
}

#[test]
fn filter_matches_substring_and_counts_all() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let all = core
        .entity_filter_in(&api::view::EntityScope::default(), "UN", 10, None)
        .unwrap_or_else(|e| panic!("{e}"));
    let found: Vec<(&str, EntityKindDto)> = all
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.kind))
        .collect();
    assert_eq!(
        found,
        vec![
            ("pun", EntityKindDto::Class),
            ("pun", EntityKindDto::NamedIndividual)
        ]
    );
    let capped = core
        .entity_filter_in(&api::view::EntityScope::default(), "un", 1, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((capped.total, capped.nodes.len()), (2, 1));
}

#[test]
fn index_follows_command() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    let view = core
        .view_entity(&main("B"))
        .unwrap_or_else(|e| panic!("{e}"));
    let id = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .filter(|g| g.id == "class.subClassOf")
        .flat_map(|g| &g.rows)
        .map(|r| r.id)
        .next()
        .unwrap_or_else(|| panic!("B SubClassOf A: {view:#?}"));
    core.execute(TransactionDto {
        label: api::foreign("Delete B SubClassOf A"),
        commands: vec![CommandDto::RemoveComponent { id }],
        expected: view.revision,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let roots = children(&core, EntityKindDto::Class, Some(OWL_THING));
    assert_eq!(names(&roots), vec!["A", "B", "D", "lib:L", "pun", "X", "Y"]);
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    let roots = children(&core, EntityKindDto::Class, Some(OWL_THING));
    assert_eq!(names(&roots), vec!["A", "D", "lib:L", "pun", "X", "Y"]);
}

const NAMED_TTL: &str = "@prefix : <http://e/named#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://e/named> a owl:Ontology .

:A a owl:Class ; rdfs:label \"Alpha\" ; rdfs:comment \"about A\" .
:B a owl:Class ; owl:disjointWith :A .
";

/// A project with `NAMED_TTL` alone, and its folder.
fn named() -> (tempfile::TempDir, Utf8PathBuf) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().join("project"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    fs::create_dir_all(&path).unwrap_or_else(|e| panic!("{e}"));
    fs::write(path.join("named.ttl"), NAMED_TTL).unwrap_or_else(|e| panic!("{e}"));
    (dir, path)
}

/// Removes the row of `iri` whose group id or text contains `text`.
fn remove_row(core: &Core, iri: &str, text: &str) {
    let view = core.view_entity(iri).unwrap_or_else(|e| panic!("{e}"));
    let id = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| g.rows.iter().map(move |r| (g, r)))
        .find(|(g, r)| format!("{}{:?}{:?}", g.id, r.tokens, r.annotation).contains(text))
        .map(|(_, r)| r.id)
        .unwrap_or_else(|| panic!("no row with {text}: {view:#?}"));
    core.execute(TransactionDto {
        label: api::foreign(format!("Delete {text}")),
        commands: vec![CommandDto::RemoveComponent { id }],
        expected: view.revision,
    })
    .unwrap_or_else(|e| panic!("{e}"));
}

/// How many „Index Entities“ tasks `core` queued among the events so far.
fn index_builds(core: &Core, events: &Receiver<Event>) -> usize {
    assert!(core.wait_for_task_events(), "task events forwarded");
    events
        .try_iter()
        .filter(|event| {
            matches!(event, Event::TaskProgress(api::dto::TaskEventDto::Queued { status }) if status.title.english() == "Index Entities")
        })
        .count()
}

/// A command that changes nothing the index reads (a comment, a disjointness) keeps it;
/// one that changes a label builds it anew.
#[test]
fn index_kept_after_command_it_does_not_read() {
    let (_dir, project) = named();
    let (core, _, events) = open(&project, false);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        core.entity_filter_in(&api::view::EntityScope::default(), "alpha", 10, None)
            .unwrap_or_else(|e| panic!("{e}"))
            .total,
        1
    );
    assert_eq!(index_builds(&core, &events), 1);
    remove_row(&core, "http://e/named#A", "about A");
    remove_row(&core, "http://e/named#B", "disjointWith");
    let kinds = core
        .entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        index_builds(&core, &events),
        0,
        "the index holds after the comment and the disjointness went"
    );
    assert_eq!(
        kinds.revision,
        core.project_info()
            .unwrap_or_else(|e| panic!("{e}"))
            .revision
    );
    remove_row(&core, "http://e/named#A", "Alpha");
    assert_eq!(
        core.entity_filter_in(&api::view::EntityScope::default(), "alpha", 10, None)
            .unwrap_or_else(|e| panic!("{e}"))
            .total,
        0
    );
    assert_eq!(index_builds(&core, &events), 1, "a label changes the names");
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        core.entity_filter_in(&api::view::EntityScope::default(), "alpha", 10, None)
            .unwrap_or_else(|e| panic!("{e}"))
            .total,
        1
    );
}

/// Requests at many revisions while the source texts arrive build one index at a time,
/// never several at once.
#[test]
fn one_index_build_at_a_time() {
    let f = fixture();
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    let hold = core.hold_source_mapping();
    core.open_project(
        &f.project,
        &OpenOptions {
            offline: true,
            cache: Some(f.project.with_file_name("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                core.entity_kinds_in(&api::view::EntityScope::default())
                    .unwrap_or_else(|e| panic!("{e}"))
            });
        }
        drop(hold);
        for _ in 0..6 {
            scope.spawn(|| {
                core.entity_kinds_in(&api::view::EntityScope::default())
                    .unwrap_or_else(|e| panic!("{e}"))
            });
        }
    });
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(core.wait_for_task_events(), "task events forwarded");
    let mut running = std::collections::BTreeSet::new();
    let mut most = 0;
    for event in events.try_iter() {
        match event {
            Event::TaskProgress(api::dto::TaskEventDto::Queued { status })
                if status.title.english() == "Index Entities" =>
            {
                running.insert(status.id);
                most = most.max(running.len());
            }
            Event::TaskProgress(api::dto::TaskEventDto::Finished { id, .. }) => {
                running.remove(&id);
            }
            _ => {}
        }
    }
    assert_eq!(most, 1, "one build at a time");
}

/// The class tree as Protégé builds it without reasoning: SOMA's `AnswerTask` is equivalent to
/// `IllocutionaryAct and (classifies only (…))` and shows below `IllocutionaryAct`; a named equivalent shows wherever
/// its partner is a child; equivalent classes without other parents are both roots.
#[test]
fn class_tree_as_protege() {
    const SOMA: &str = "@prefix : <http://e/main#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://e/main> a owl:Ontology .
:classifies a owl:ObjectProperty .
:Act a owl:Class .
:IllocutionaryAct a owl:Class ; rdfs:subClassOf :Act .
:CommandingTask a owl:Class .
:AnswerTask a owl:Class ;
    owl:equivalentClass [ a owl:Class ; owl:intersectionOf ( :IllocutionaryAct
        [ a owl:Restriction ; owl:onProperty :classifies ; owl:allValuesFrom :CommandingTask ] ) ] .
:Reply a owl:Class ; owl:equivalentClass :AnswerTask .
:Same a owl:Class ; owl:equivalentClass :Twin .
:Twin a owl:Class .
";
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().join("project"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    fs::create_dir_all(&path).unwrap_or_else(|e| panic!("{e}"));
    fs::write(path.join("main.ttl"), SOMA).unwrap_or_else(|e| panic!("{e}"));
    let (core, _, _) = open(&path, false);
    let roots = children(&core, EntityKindDto::Class, Some(OWL_THING));
    // AnswerTask has a parent outside its cycle with Reply, Reply has not: like Same and Twin, a root (as
    // Protégé's `TerminalElementFinder` decides), and below IllocutionaryAct too.
    assert_eq!(
        names(&roots),
        vec!["Act", "CommandingTask", "Reply", "Same", "Twin"]
    );
    let acts = children(&core, EntityKindDto::Class, Some(&main("Act")));
    assert_eq!(names(&acts), vec!["IllocutionaryAct"]);
    let answers = children(&core, EntityKindDto::Class, Some(&main("IllocutionaryAct")));
    assert_eq!(names(&answers), vec!["AnswerTask", "Reply"]);
    // The restriction makes no child of CommandingTask.
    assert!(children(&core, EntityKindDto::Class, Some(&main("CommandingTask"))).is_empty());
}

#[test]
fn select_in_entities_window_path() {
    let f = fixture();
    let (core, _, _) = open(&f.project, false);
    // C is below A and lib:L: the first place in the tree's order, from owl:Thing.
    let c = core
        .entity_path_in(&api::view::EntityScope::default(), &main("C"), None)
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("C is listed"));
    assert_eq!(c.kind, EntityKindDto::Class);
    assert_eq!(c.path, vec![OWL_THING.to_owned(), main("A"), main("C")]);
    // owl:Thing first of the kind, A first of its roots, C second of A's children (after B).
    assert_eq!(c.places, vec![0, 0, 1]);
    // A property below its superproperty; a cycle's member from its own root.
    let p = core
        .entity_path_in(&api::view::EntityScope::default(), &main("p"), None)
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("p is listed"));
    assert_eq!(
        (p.kind, p.path),
        (EntityKindDto::ObjectProperty, vec![main("q"), main("p")])
    );
    let y = core
        .entity_path_in(&api::view::EntityScope::default(), &main("Y"), None)
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("Y is listed"));
    assert_eq!(y.path.last(), Some(&main("Y")));
    // Not an entity of the tree.
    assert_eq!(
        core.entity_path_in(&api::view::EntityScope::default(), "http://e/none", None)
            .unwrap_or_else(|e| panic!("{e}")),
        None
    );
}

#[test]
fn an_entity_of_several_kinds_is_found_in_the_list_of_each() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let root = api::absolute_path(&root).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        root.join("main.ttl"),
        "@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://e/o> a owl:Ontology .
:Eagle a owl:Class , owl:NamedIndividual .
",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _, _) = open(&root, false);
    let kind = |only| {
        core.entity_path_in(&api::view::EntityScope::default(), "http://e/Eagle", only)
            .unwrap_or_else(|e| panic!("{e}"))
            .map(|found| found.kind)
    };
    assert_eq!(kind(None), Some(EntityKindDto::Class));
    for only in [EntityKindDto::Class, EntityKindDto::NamedIndividual] {
        assert_eq!(kind(Some(only)), Some(only));
    }
    assert_eq!(kind(Some(EntityKindDto::Datatype)), None);
}

#[test]
fn entity_path_follows_the_first_visible_occurrence() {
    // C is below A and below B, and B below A: depth first, A shows B before C, and B shows C.
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let root = api::absolute_path(&root).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        root.join("main.ttl"),
        "@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://e/o> a owl:Ontology .
:A a owl:Class .
:B a owl:Class ; rdfs:subClassOf :A .
:C a owl:Class ; rdfs:subClassOf :A , :B .
",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _, _) = open(&root, false);
    assert_eq!(
        names(&children(&core, EntityKindDto::Class, Some("http://e/A"))),
        vec!["B", "C"]
    );
    let c = core
        .entity_path_in(&api::view::EntityScope::default(), "http://e/C", None)
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("C is listed"));
    assert_eq!(
        c.path,
        vec![
            OWL_THING.to_owned(),
            "http://e/A".to_owned(),
            "http://e/B".to_owned(),
            "http://e/C".to_owned()
        ]
    );
    assert_eq!(c.places, vec![0, 0, 0, 0]);
}

#[test]
fn queries_without_project_fail_cleanly() {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    assert!(matches!(
        core.entity_kinds_in(&api::view::EntityScope::default()),
        Err(ApiError::NoProject)
    ));
    assert!(matches!(core.project_files(""), Err(ApiError::NoProject)));
}

fn entry<'a>(entries: &'a [FileEntry], name: &str) -> &'a FileEntry {
    entries
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no {name}: {entries:#?}"))
}

#[test]
fn files_classified() {
    let f = fixture();
    let (core, info, _) = open(&f.project, false);
    let list = core.project_files("").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(list.folder, "");
    let shown: Vec<(&str, FileEntryKind)> = list
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.kind))
        .collect();
    assert_eq!(
        shown,
        vec![
            ("docs", FileEntryKind::Folder),
            ("sub", FileEntryKind::Folder),
            ("catalog-v001.xml", FileEntryKind::Catalog),
            ("main.ttl", FileEntryKind::Ontology),
        ]
    );
    let main = entry(&list.entries, "main.ttl");
    let doc = info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some("main.ttl"))
        .map(|d| d.id);
    assert_eq!(main.doc, doc.map(Into::into));
    assert_eq!(main.path, "main.ttl");
    let sub = core.project_files("sub").unwrap_or_else(|e| panic!("{e}"));
    let other = entry(&sub.entries, "other.ttl");
    assert_eq!(other.path, "sub/other.ttl");
    assert!(
        other.doc.is_some(),
        "every ontology of the folder is loaded"
    );
    let docs = core.project_files("docs").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(entry(&docs.entries, "Notes.md").kind, FileEntryKind::Other);
    assert!(matches!(
        core.project_files("../lib"),
        Err(ApiError::OutsideProject(_))
    ));
    let gone = core.project_files("gone").unwrap_or_else(|e| panic!("{e}"));
    assert!(gone.entries.is_empty());
}

/// A folder opens only with something in it; skipped folders do not count.
#[test]
fn empty_folder_not_expandable() {
    let f = fixture();
    for folder in ["empty", "only-git/.git"] {
        fs::create_dir_all(f.project.join(folder)).unwrap_or_else(|e| panic!("{folder}: {e}"));
    }
    let (core, _, _) = open(&f.project, false);
    let list = core.project_files("").unwrap_or_else(|e| panic!("{e}"));
    assert!(entry(&list.entries, "docs").has_children);
    assert!(entry(&list.entries, "sub").has_children);
    assert!(!entry(&list.entries, "empty").has_children);
    assert!(!entry(&list.entries, "only-git").has_children);
    assert!(!entry(&list.entries, "main.ttl").has_children);
    fs::write(f.project.join("empty/a.txt"), "a").unwrap_or_else(|e| panic!("{e}"));
    let list = core.project_files("").unwrap_or_else(|e| panic!("{e}"));
    assert!(entry(&list.entries, "empty").has_children);
}

#[test]
fn files_skip_git_target_and_noesis() {
    let f = fixture();
    let (core, info, _) = open(&f.project, false);
    let list = core.project_files("").unwrap_or_else(|e| panic!("{e}"));
    assert!(
        list.entries
            .iter()
            .all(|e| e.name != ".git" && e.name != "target" && e.name != ".noesis")
    );
    // `.noesis/` holds the project's own data, never ontologies of the project.
    assert!(
        info.documents
            .iter()
            .all(|d| !d.path.path().as_str().contains(".noesis"))
    );
    let found = core
        .project_files_filter("TTL", 10)
        .unwrap_or_else(|e| panic!("{e}"));
    let paths: Vec<&str> = found.entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, vec!["main.ttl", "sub/other.ttl"]);
    assert_eq!(found.total, 2);
}

#[test]
fn files_mark_current_and_read_only() {
    let f = fixture();
    let (core, info, _) = open(&f.project, false);
    let list = core.project_files("").unwrap_or_else(|e| panic!("{e}"));
    let main = entry(&list.entries, "main.ttl");
    assert!(main.editable);
    assert_eq!(main.current, main.doc.is_some() && main.doc == info.current);
    let sub = core.project_files("sub").unwrap_or_else(|e| panic!("{e}"));
    let other = entry(&sub.entries, "other.ttl");
    assert_eq!(other.current, other.doc == info.current);
    assert_ne!(main.current, other.current, "one of the two is current");
}

#[test]
fn single_file_project_shows_its_folder() {
    let f = fixture();
    let (core, _, _) = open(&f.project.join("main.ttl"), false);
    let list = core.project_files("").unwrap_or_else(|e| panic!("{e}"));
    assert!(entry(&list.entries, "main.ttl").doc.is_some());
    let sub = core.project_files("sub").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        entry(&sub.entries, "other.ttl").doc,
        None,
        "not part of the project"
    );
}

#[test]
fn files_changed_event_on_create_and_delete() {
    let f = fixture();
    let (_core, _, events) = open(&f.project, true);
    let wait = |folder: &str| {
        let end = Instant::now() + GUARD;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            if let Ok(Event::FilesChanged(changed)) = events.recv_timeout(left)
                && changed.folders.iter().any(|f| f == folder)
            {
                return true;
            }
        }
        false
    };
    let new = f.project.join("docs/new.md");
    fs::write(&new, "new").unwrap_or_else(|e| panic!("{e}"));
    assert!(wait("docs"), "a new file");
    fs::remove_file(&new).unwrap_or_else(|e| panic!("{e}"));
    assert!(wait("docs"), "a deleted file");
}

/// The fixture opened by a user whose settings file holds `user`, with the cache folder `cache` (relative to the
/// project folder) of the settings unless `user` names one.
fn open_as(f: &Fixture, user: &str) -> (Core, Receiver<Event>) {
    let file = f.project.with_file_name("user.toml");
    fs::write(&file, user).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::with(api::CoreOptions {
        user_settings: api::UserSettings::at(file),
        ..api::CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let options = OpenOptions {
        offline: true,
        ..OpenOptions::default()
    };
    core.open_project(&f.project, &options)
        .unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    (core, events)
}

/// The settings with the cache folder `folder` that the tree shows or not.
fn with_cache(folder: &Utf8Path, show: bool) -> String {
    format!("cache.folder = '{folder}'\nfiles.show_cache_folder = {show}\n")
}

fn set(core: &Core, key: &str, value: Option<api::SettingValueDto>) {
    core.set_setting(api::Layer::User, key, value)
        .unwrap_or_else(|e| panic!("{key}: {e}"));
}

/// Makes a cache with a file in `folder`.
fn cached(folder: &Utf8Path) {
    fs::create_dir_all(folder.join("web")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(folder.join("web/cached.ttl"), OTHER_TTL).unwrap_or_else(|e| panic!("{e}"));
}

/// The paths of the tree: its folders level by level, as opening every folder shows them.
fn tree(core: &Core) -> Vec<String> {
    let mut open = vec![String::new()];
    let mut paths = Vec::new();
    while let Some(folder) = open.pop() {
        let list = core
            .project_files(&folder)
            .unwrap_or_else(|e| panic!("{folder}: {e}"));
        for entry in list.entries {
            if entry.has_children {
                open.push(entry.path.clone());
            }
            paths.push(entry.path);
        }
    }
    paths.sort();
    paths
}

fn filtered(core: &Core, text: &str) -> Vec<String> {
    let found = core
        .project_files_filter(text, 100)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found.total as usize, found.entries.len());
    found.entries.into_iter().map(|e| e.path).collect()
}

fn located(core: &Core, path: &str) -> bool {
    core.project_file_path(path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .is_some()
}

const CACHED: &str = "docs/caché 𝔘/web/cached.ttl";

#[test]
fn the_cache_folder_shows_by_default() {
    let f = fixture();
    let cache = f.project.join("docs/caché 𝔘");
    cached(&cache);
    let (core, _) = open_as(&f, &format!("cache.folder = '{cache}'\n"));
    assert!(tree(&core).iter().any(|path| path == CACHED));
    assert_eq!(filtered(&core, "cached"), [CACHED]);
    assert!(located(&core, CACHED));
}

#[test]
fn the_tree_leaves_out_the_cache_folder_in_every_way_when_it_is_off() {
    let f = fixture();
    let cache = f.project.join("docs/caché 𝔘");
    cached(&cache);
    // A folder of the same name elsewhere is no cache.
    cached(&f.project.join("sub/caché 𝔘"));
    let (core, _) = open_as(&f, &with_cache(&cache, false));
    let shown = tree(&core);
    assert!(
        !shown.iter().any(|p| p.starts_with("docs/caché 𝔘")),
        "{shown:?}"
    );
    assert!(shown.iter().any(|p| p == "docs/Notes.md"), "{shown:?}");
    assert_eq!(filtered(&core, "cached"), ["sub/caché 𝔘/web/cached.ttl"]);
    assert!(!located(&core, CACHED));
    assert!(!located(&core, "docs/caché 𝔘"));
    assert!(located(&core, "sub/caché 𝔘/web/cached.ttl"));
    // The folder is all there is in `docs`: it does not open.
    fs::remove_file(f.project.join("docs/Notes.md")).unwrap_or_else(|e| panic!("{e}"));
    let list = core.project_files("").unwrap_or_else(|e| panic!("{e}"));
    assert!(!entry(&list.entries, "docs").has_children);
}

#[cfg(windows)]
#[test]
fn the_cache_folder_is_left_out_however_the_settings_spell_it() {
    let f = fixture();
    cached(&f.project.join("Cache"));
    let spelt = f.project.join("docs/../CACHE");
    let (core, _) = open_as(&f, &with_cache(&spelt, false));
    assert!(!tree(&core).iter().any(|p| p.starts_with("Cache")));
    assert!(filtered(&core, "cached").is_empty());
    assert!(!located(&core, "Cache/web/cached.ttl"));
}

#[test]
fn a_cache_folder_outside_or_around_the_project_hides_nothing() {
    let f = fixture();
    let beside = f.project.with_file_name("cache");
    cached(&beside);
    cached(&f.project.join("cache"));
    let around = f.project.parent().unwrap_or(&f.project).to_owned();
    let (core, _) = open_as(&f, &with_cache(&beside, true));
    let all = tree(&core);
    assert!(all.iter().any(|p| p == "cache/web/cached.ttl"), "{all:?}");
    for folder in [beside, around, f.project.clone()] {
        let text = api::SettingValueDto::Text(folder.to_string());
        set(&core, "cache.folder", Some(text));
        set(
            &core,
            "files.show_cache_folder",
            Some(api::SettingValueDto::Bool(false)),
        );
        assert_eq!(tree(&core), all, "with the cache folder {folder}");
        assert_eq!(filtered(&core, "cached"), ["cache/web/cached.ttl"]);
        assert!(located(&core, "cache/web/cached.ttl"));
    }
}

/// The folders told by the events so far.
fn told(events: &Receiver<Event>) -> Vec<Vec<String>> {
    events
        .try_iter()
        .filter_map(|event| match event {
            Event::FilesChanged(changed) => Some(changed.folders),
            _ => None,
        })
        .collect()
}

#[test]
fn the_tree_hears_when_the_cache_folder_comes_or_goes() {
    let f = fixture();
    let cache = f.project.join("docs/web/cache");
    cached(&cache);
    let (core, events) = open_as(&f, &with_cache(&cache, true));
    told(&events);
    let show = |on| Some(api::SettingValueDto::Bool(on));
    let folder = |path: &Utf8Path| Some(api::SettingValueDto::Text(path.to_string()));
    set(&core, "files.show_cache_folder", show(false));
    // The level above the parent shows whether the parent opens.
    assert_eq!(told(&events), [["docs", "docs/web"]]);
    // Another folder is the cache: the one before comes back, the new one goes.
    set(&core, "cache.folder", folder(&f.project.join("sub/c")));
    assert_eq!(told(&events), [["", "docs", "docs/web", "sub"]]);
    set(
        &core,
        "cache.folder",
        folder(&f.project.with_file_name("c")),
    );
    assert_eq!(told(&events), [["", "sub"]]);
    // A cache outside the project folder changes nothing in the tree, neither does one that shows.
    set(&core, "files.show_cache_folder", show(true));
    set(&core, "cache.folder", folder(&cache));
    assert!(told(&events).is_empty());
    set(&core, "files.show_cache_folder", show(false));
    assert_eq!(told(&events), [["docs", "docs/web"]]);
    set(&core, "files.show_cache_folder", None);
    assert_eq!(told(&events), [["docs", "docs/web"]]);
}
