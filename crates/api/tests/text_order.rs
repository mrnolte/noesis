//! Text reordering: the ontology view shows Turtle and
//! RDF/XML in the order of the text, and `move_in_text` changes it.

mod common;

use common::{Folder, folder};
use std::fs;

use api::edit::TextItemDto;
use api::view::OntologyView;
use api::{Core, DocId, OpenOptions, ProjectInfo};
use camino::Utf8PathBuf;

struct Open {
    core: Core,
    info: ProjectInfo,
    _cache: Folder,
}

fn open(target: &Utf8PathBuf) -> Open {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let cache = folder();
    let info = core
        .open_project(
            target,
            &OpenOptions {
                offline: true,
                cache: Some(cache.path.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("{target}: {e}"));
    Open {
        core,
        info,
        _cache: cache,
    }
}

fn doc(open: &Open, file: &str) -> DocId {
    open.info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded: {:?}", open.info.documents))
}

fn view(open: &Open, doc: DocId) -> OntologyView {
    open.core
        .view_ontology(doc)
        .unwrap_or_else(|e| panic!("view: {e}"))
}

/// The values of the ontology annotations, in the order of the view.
fn values(view: &OntologyView) -> Vec<String> {
    view.header
        .annotations
        .iter()
        .filter_map(|r| r.annotation.as_ref().map(|a| a.value.text.clone()))
        .collect()
}

fn prefixes(view: &OntologyView) -> Vec<String> {
    view.prefixes.iter().map(|p| p.name.clone()).collect()
}

const TURTLE: &str = r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix : <http://example.org/o#> .

<http://example.org/o> a owl:Ontology ;
    rdfs:label "Zulu" ;
    rdfs:comment "Alpha" ;
    owl:versionInfo "Mike" .

:p a owl:ObjectProperty .
:A a owl:Class .
:B a owl:Class .

[ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :B ] rdfs:subClassOf :A .

[ a owl:Restriction ; owl:onProperty :p ; owl:allValuesFrom :A ] rdfs:subClassOf :B .
"#;

#[test]
fn view_text_order() {
    let dir = folder();
    fs::write(dir.path.join("o.ttl"), TURTLE).unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path);
    let o = doc(&project, "o.ttl");
    let v = view(&project, o);
    assert_eq!(values(&v), ["Zulu", "Alpha", "Mike"]);
    assert_eq!(prefixes(&v), ["rdfs", "owl", ""]);
    let gcas: Vec<String> = v
        .general_class_axioms
        .iter()
        .map(|r| format!("{:?}", r.tokens))
        .collect();
    assert_eq!(gcas.len(), 2);
    assert!(
        gcas[0].contains("someValuesFrom") || gcas[0].contains("some"),
        "{gcas:?}"
    );

    // Move „Mike“ on top, then the default prefix on top.
    let mike = v.header.annotations[2].id;
    let zulu = v.header.annotations[0].id;
    project
        .core
        .move_in_text(
            o,
            &TextItemDto::Component { id: mike },
            Some(&TextItemDto::Component { id: zulu }),
            v.revision,
        )
        .unwrap_or_else(|e| panic!("move: {e}"));
    let v = view(&project, o);
    assert_eq!(values(&v), ["Mike", "Zulu", "Alpha"]);
    project
        .core
        .move_in_text(
            o,
            &TextItemDto::Prefix {
                name: String::new(),
            },
            Some(&TextItemDto::Prefix {
                name: "rdfs".to_owned(),
            }),
            v.revision,
        )
        .unwrap_or_else(|e| panic!("move: {e}"));
    let v = view(&project, o);
    assert_eq!(prefixes(&v), ["", "rdfs", "owl"]);
    let state = project
        .core
        .undo_state()
        .unwrap_or_else(|e| panic!("undo state: {e}"));
    assert_eq!(
        state.undo.map(|m| m.english()).as_deref(),
        Some("Move Prefix")
    );
}

/// Compares the cached text order with a full sort on ChEBI. Repeated views and views after prefix edits must
/// stay below 50 ms; the latter must also beat the full sort. A prefix edit no name is written with stays below
/// 200 ms: the text is not read anew. Needs `just fetch-all` and a release build.
#[test]
#[ignore = "measurement on ChEBI; run in release with --run-ignored only"]
fn gca_text_order_on_chebi_within_limits() {
    use std::time::{Duration, Instant};

    use api::dto::{CommandDto, RevisionDto, TransactionDto};

    let entry = testkit::entry("fetched/go/chebi_import.owl");
    testkit::require_present(std::slice::from_ref(&entry));
    let dir = folder();
    let path = dir.path.join("chebi_import.owl");
    fs::write(&path, entry.read()).unwrap_or_else(|e| panic!("{path}: {e}"));
    let project = open(&path);
    let chebi = doc(&project, "chebi_import.owl");

    let median = |mut times: Vec<Duration>| {
        times.sort();
        times[times.len() / 2]
    };

    // What the view did on every call before: look up the place of each axiom and sort.
    let (snapshot, sources) = project.core.snapshots().latest_with_sources();
    let document = snapshot
        .document(chebi)
        .unwrap_or_else(|| panic!("no document"));
    let source = sources
        .get(chebi)
        .filter(|source| syntax::reorder_text(source).is_ok())
        .unwrap_or_else(|| panic!("no source text that keeps the order"));
    let store = document.store();
    let gcas: Vec<model::AxiomKey> = [
        model::ComponentKind::SubClassOf,
        model::ComponentKind::EquivalentClasses,
    ]
    .into_iter()
    .flat_map(|kind| store.by_kind(kind))
    .filter(|key| {
        store
            .get(*key)
            .is_some_and(|comp| model::frame::is_general_class_axiom(&comp.component))
    })
    .collect();
    let mut sorts = Vec::new();
    for _ in 0..5 {
        let mut keys = gcas.clone();
        let start = Instant::now();
        keys.sort_by_cached_key(|key| {
            syntax::position(source, *key).unwrap_or((usize::MAX, usize::MAX))
        });
        sorts.push(start.elapsed());
    }
    let sort_time = median(sorts);

    let start = Instant::now();
    view(&project, chebi);
    let first = start.elapsed();
    let mut views = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        view(&project, chebi);
        views.push(start.elapsed());
    }
    let view_time = median(views);

    // A change of the text (a prefix declaration), then the view: the order is carried along.
    let (mut edits, mut edited) = (Vec::new(), Vec::new());
    for n in 0..5 {
        let revision: RevisionDto = project.core.snapshots().latest().revision().into();
        let start = Instant::now();
        project
            .core
            .execute(TransactionDto {
                label: api::foreign("Set prefix"),
                expected: revision,
                commands: vec![CommandDto::SetPrefix {
                    doc: chebi.into(),
                    prefix: "added".to_owned(),
                    namespace: format!("http://example.org/added/{n}#"),
                }],
            })
            .unwrap_or_else(|e| panic!("{e}"));
        edits.push(start.elapsed());
        let start = Instant::now();
        let shown = view(&project, chebi);
        edited.push(start.elapsed());
        assert_eq!(shown.general_class_axiom_ids.len(), gcas.len());
    }
    let (edit_time, edited_time) = (median(edits), median(edited));
    println!(
        "ChEBI: {} general class axioms; sorting them by the text {sort_time:?}; view_ontology first {first:?},          repeated {view_time:?}, after a change {edited_time:?} (the change {edit_time:?}; medians of 5)",
        gcas.len()
    );
    assert!(
        gcas.len() > 10_000,
        "only {} general class axioms",
        gcas.len()
    );
    assert!(
        edit_time < Duration::from_millis(200),
        "prefix edit {edit_time:?}"
    );
    for (what, time) in [("repeated", view_time), ("after a change", edited_time)] {
        assert!(time < Duration::from_millis(50), "view {what}: {time:?}");
    }
    // Without the sort, the view after a change takes less than the sort alone did.
    assert!(
        edited_time < sort_time,
        "view after a change {edited_time:?}, the sort alone {sort_time:?}"
    );
}

#[test]
fn rows_move_only_where_the_text_keeps_an_order_and_the_view_says_why() {
    use api::view::Reorder;
    let rdf_xml = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:owl="http://www.w3.org/2002/07/owl#">
  <owl:Ontology rdf:about="http://example.org/x"/>
</rdf:RDF>
"#;
    let cases = [
        ("o.ttl", TURTLE, Reorder::Keeps),
        ("x.owl", rdf_xml, Reorder::Keeps),
        (
            "n.nt",
            "<http://example.org/n> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2002/07/owl#Ontology> .\n",
            Reorder::Keeps,
        ),
        (
            "f.ofn",
            "Ontology(<http://example.org/f>\nAnnotation(<http://www.w3.org/2000/01/rdf-schema#label> \"B\")\nAnnotation(<http://www.w3.org/2000/01/rdf-schema#label> \"A\")\n)\n",
            Reorder::Canonical {
                format: "Functional Syntax".to_owned(),
            },
        ),
    ];
    for (file, text, reorder) in cases {
        let dir = folder();
        fs::write(dir.path.join(file), text).unwrap_or_else(|e| panic!("{e}"));
        let project = open(&dir.path);
        let id = doc(&project, file);
        let v = view(&project, id);
        assert_eq!(v.reorder, reorder, "{file}");
        let patch = project
            .core
            .view_ontology_patch(id, &[])
            .unwrap_or_else(|e| panic!("patch: {e}"));
        assert_eq!(patch.reorder, reorder, "{file}");
        if let Reorder::Canonical { format } = &reorder {
            let [first, second, ..] = &v.header.annotations[..] else {
                panic!("two annotations in {file}")
            };
            let err = project
                .core
                .move_in_text(
                    id,
                    &TextItemDto::Component { id: second.id },
                    Some(&TextItemDto::Component { id: first.id }),
                    v.revision,
                )
                .err()
                .unwrap_or_else(|| panic!("{file} moved"));
            assert!(
                err.to_string().contains(&format!(
                    "reordering needs Turtle or RDF/XML: {format} writes in canonical order"
                )),
                "{err}"
            );
        }
    }
}
