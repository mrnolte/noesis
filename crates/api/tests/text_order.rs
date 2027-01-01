//! The order in which the views show rows: the user's own or that of the documents, as the settings say, and
//! `move_in_text`, which changes that of a document.

mod common;

use common::{Folder, folder};
use std::fs;

use api::edit::{FieldEditDto, FieldTarget, FieldValueDto, TextItemDto};
use api::view::OntologyView;
use api::{
    Core, CoreOptions, DocId, Layer, OpenOptions, ProjectInfo, SettingValueDto, UserSettings,
};
use camino::Utf8PathBuf;

struct Open {
    core: Core,
    info: ProjectInfo,
    _cache: Folder,
}

/// Opens `target` with the rows in the order of the documents.
fn open(target: &Utf8PathBuf) -> Open {
    open_ordered(target, "document")
}

/// Opens `target` with the rows in the order `order`.
fn open_ordered(target: &Utf8PathBuf, order: &str) -> Open {
    open_with(target, &format!("[editor]\nrow_order = \"{order}\"\n"))
}

/// Opens `target` with the user's settings `settings`.
fn open_with(target: &Utf8PathBuf, settings: &str) -> Open {
    let cache = folder();
    let user = cache.path.join("settings.toml");
    fs::write(&user, settings).unwrap_or_else(|e| panic!("{user}: {e}"));
    let core = Core::with(CoreOptions {
        user_settings: UserSettings::at(user),
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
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
    // The entity the most axioms are about, its rows in either order.
    let most = store
        .iris()
        .max_by_key(|iri| store.by_iri(iri).count())
        .map(|iri| iri.to_string())
        .unwrap_or_else(|| panic!("no entity"));
    let [custom, placed] = ["custom", "document"].map(|order| {
        show(&project, order);
        let mut times = Vec::new();
        for _ in 0..6 {
            let start = Instant::now();
            let shown = project.core.view_entity(&most);
            times.push(start.elapsed());
            shown.unwrap_or_else(|e| panic!("{most}: {e}"));
        }
        // The first fills what the others take.
        median(times.split_off(1))
    });
    println!(
        "{most} in {} axioms: view_entity by the text {custom:?}, by the place {placed:?} (medians of 5)",
        store.by_iri(&model::iri(&most)).count()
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
fn rows_move_only_where_the_text_keeps_an_order() {
    let rdf_xml = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:owl="http://www.w3.org/2002/07/owl#">
  <owl:Ontology rdf:about="http://example.org/x"/>
</rdf:RDF>
"#;
    let cases = [
        ("o.ttl", TURTLE, true),
        ("x.owl", rdf_xml, true),
        (
            "n.nt",
            "<http://example.org/n> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2002/07/owl#Ontology> .\n",
            true,
        ),
        (
            "f.ofn",
            "Ontology(<http://example.org/f>\nAnnotation(<http://www.w3.org/2000/01/rdf-schema#label> \"B\")\nAnnotation(<http://www.w3.org/2000/01/rdf-schema#label> \"A\")\n)\n",
            false,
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
        if !reorder {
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
                err.to_string().contains(
                    "reordering needs Turtle or RDF/XML: Functional Syntax writes in canonical order"
                ),
                "{err}"
            );
        }
    }
}

/// Writes `value` for `key` into the user's settings, as the settings dialog does.
fn set(open: &Open, key: &str, value: SettingValueDto) {
    open.core
        .set_setting(Layer::User, key, Some(value))
        .unwrap_or_else(|e| panic!("{key}: {e}"));
}

fn show(open: &Open, order: &str) {
    set(
        open,
        "editor.row_order",
        SettingValueDto::Text(order.to_owned()),
    );
}

fn first(open: &Open, properties: &[&str]) {
    let entries = properties.iter().map(|p| (*p).to_owned()).collect();
    set(
        open,
        "editor.annotation_order",
        SettingValueDto::List(entries),
    );
}

/// A folder with the files `files` and a project of them in the default order.
fn project_of(files: &[(&str, &str)]) -> (Folder, Open) {
    let dir = folder();
    for (name, text) in files {
        fs::write(dir.path.join(name), text).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    let project = open_ordered(&dir.path, "custom");
    (dir, project)
}

/// Ontology annotations whose order in the text, by property and by text are all different.
const NOTES_TTL: &str = r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix skos: <http://www.w3.org/2004/02/skos/core#> .

<http://example.org/n> a owl:Ontology ;
    owl:versionInfo "1" ;
    skos:definition "defined" ;
    rdfs:label "b" ;
    rdfs:comment "noted" ;
    rdfs:label "a" .
"#;

const NOTES_OFN: &str = r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Prefix(skos:=<http://www.w3.org/2004/02/skos/core#>)
Ontology(<http://example.org/n>
Annotation(owl:versionInfo "1")
Annotation(skos:definition "defined")
Annotation(rdfs:label "b")
Annotation(rdfs:comment "noted")
Annotation(rdfs:label "a")
)
"#;

#[test]
fn annotations_show_in_the_order_of_the_settings() {
    for (file, text, in_document) in [
        ("n.ttl", NOTES_TTL, ["1", "defined", "b", "noted", "a"]),
        // Of its header the text tells no more than that they stand in it: by their text there.
        ("n.ofn", NOTES_OFN, ["1", "noted", "a", "b", "defined"]),
    ] {
        let (_dir, project) = project_of(&[(file, text)]);
        let n = doc(&project, file);
        let shown = || values(&view(&project, n));
        assert_eq!(shown(), ["a", "b", "noted", "defined", "1"], "{file}");
        // The language of the user interface changes no order.
        set(
            &project,
            "appearance.language",
            SettingValueDto::Text("de".to_owned()),
        );
        assert_eq!(shown(), ["a", "b", "noted", "defined", "1"], "{file}");
        show(&project, "document");
        assert_eq!(shown(), in_document, "{file}");
        show(&project, "custom");
        first(
            &project,
            &[
                "owl:versionInfo",
                "<http://www.w3.org/2000/01/rdf-schema#comment>",
            ],
        );
        assert_eq!(shown(), ["1", "noted", "a", "b", "defined"], "{file}");
        // None comes first: by their text.
        first(&project, &[]);
        assert_eq!(shown(), ["1", "noted", "a", "b", "defined"], "{file}");
    }
}

#[test]
fn an_invalid_property_in_the_order_leaves_the_others() {
    let dir = folder();
    fs::write(dir.path.join("n.ttl"), NOTES_TTL).unwrap_or_else(|e| panic!("{e}"));
    let project = open_with(
        &dir.path,
        "[editor]\nannotation_order = [\"nonsense\", \"rdfs:\", \"skos:definition\", \"not an iri\"]\n",
    );
    let n = doc(&project, "n.ttl");
    assert_eq!(values(&view(&project, n))[0], "defined");
    let state = project.core.settings_state();
    let option = state
        .options
        .iter()
        .find(|option| option.key == "editor.annotation_order")
        .unwrap_or_else(|| panic!("no such option"));
    let wrong: Vec<_> = option
        .problems
        .iter()
        .map(|p| (p.index, p.message.id.to_string()))
        .collect();
    let told = |at| (Some(at), "setting-names-no-property".to_owned());
    assert_eq!(wrong, [told(0), told(1), told(3)]);
}

#[test]
fn imports_prefixes_and_general_axioms_follow_the_setting_too() {
    let main = TURTLE.replace(
        "a owl:Ontology ;",
        "a owl:Ontology ;\n    owl:imports <http://example.org/z> , <http://example.org/b> ;",
    );
    let imported = |name: &str| {
        format!("<http://example.org/{name}> a <http://www.w3.org/2002/07/owl#Ontology> .\n")
    };
    let (z, b) = (imported("z"), imported("b"));
    let (_dir, project) = project_of(&[("o.ttl", &main), ("z.ttl", &z), ("b.ttl", &b)]);
    let o = doc(&project, "o.ttl");
    let shown = || {
        let v = view(&project, o);
        let imports: Vec<String> = v.imports.iter().map(|i| i.iri.clone()).collect();
        let gcas = v.general_class_axiom_ids.clone();
        // The rows and their ids stand in the same order.
        assert_eq!(
            gcas,
            v.general_class_axioms
                .iter()
                .map(|r| r.id)
                .collect::<Vec<_>>()
        );
        (
            imports,
            prefixes(&v),
            v.general_class_axioms.iter().map(plain).collect::<Vec<_>>(),
        )
    };
    let iris = |names: [&str; 2]| names.map(|n| format!("http://example.org/{n}")).to_vec();
    let (imports, names, gcas) = shown();
    assert_eq!(imports, iris(["b", "z"]));
    assert_eq!(names, ["", "owl", "rdfs"]);
    let mut sorted = gcas.clone();
    sorted.sort();
    assert_eq!(gcas, sorted);
    show(&project, "document");
    let (imports, names, gcas) = shown();
    assert_eq!(imports, iris(["z", "b"]));
    assert_eq!(names, ["rdfs", "owl", ""]);
    sorted.reverse();
    assert_eq!(gcas, sorted, "the text has them the other way round");
}

/// The text of a row.
fn plain(row: &api::view::Row) -> String {
    row.tokens.iter().map(|t| t.text()).collect()
}

#[test]
fn the_order_of_annotations_changes_no_file() {
    let owl = rdf_xml(
        r#"  <owl:Ontology rdf:about="http://example.org/x"><owl:versionInfo>1</owl:versionInfo><rdfs:label>a</rdfs:label></owl:Ontology>"#,
    );
    let files = [
        ("n.ttl", NOTES_TTL),
        ("n2.ofn", &NOTES_OFN.replace("/n>", "/n2>")),
        ("x.owl", &owl),
    ];
    let (dir, project) = project_of(&files);
    let revision = project.core.snapshots().latest().revision();
    for order in ["document", "custom", "document"] {
        show(&project, order);
        for (file, text) in files {
            let id = doc(&project, file);
            view(&project, id);
            let snapshot = project.core.snapshots().latest();
            assert!(
                !snapshot
                    .document(id)
                    .unwrap_or_else(|| panic!("{file}"))
                    .dirty()
            );
            assert_eq!(
                fs::read_to_string(dir.path.join(file)).ok().as_deref(),
                Some(text)
            );
        }
    }
    assert_eq!(project.core.snapshots().latest().revision(), revision);
    let undo = project.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(undo.undo, None);
}

/// An RDF/XML document with `content`.
fn rdf_xml(content: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
         xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\" \
         xmlns=\"http://example.org/o#\">\n{content}\n</rdf:RDF>\n"
    )
}

/// The annotations of `iri` as the group of its view shows them, and as its popup does.
fn annotations_of(open: &Open, iri: &str) -> (Vec<String>, Vec<String>) {
    let shown = open.core.view_entity(iri).unwrap_or_else(|e| panic!("{e}"));
    let group = shown
        .sections
        .iter()
        .flat_map(|section| &section.groups)
        .find(|group| group.id == "annotations")
        .unwrap_or_else(|| panic!("no annotations"));
    let rows = group.rows.iter().filter_map(|r| r.annotation.as_ref());
    let popup = open
        .core
        .view_reference(iri, None)
        .unwrap_or_else(|e| panic!("{e}"));
    (
        rows.map(|a| a.value.text.clone()).collect(),
        popup
            .annotations
            .iter()
            .map(|a| a.cell.value.text.clone())
            .collect(),
    )
}

#[test]
fn an_entity_orders_its_annotations_like_the_ontology() {
    // Its annotations stand in two places of one document, and in another one.
    let main = r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix : <http://example.org/o#> .

<http://example.org/o> a owl:Ontology ; owl:imports <http://example.org/p> .

:A a owl:Class ; owl:versionInfo "1" ; rdfs:comment "noted" .
:B a owl:Class .
:A rdfs:label "z" .
"#;
    let other = r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/p> a <http://www.w3.org/2002/07/owl#Ontology> .
<http://example.org/o#A> rdfs:seeAlso "beside" ; rdfs:label "a" .
"#;
    let (_dir, project) = project_of(&[("o.ttl", main), ("p.ttl", other)]);
    let shown = || annotations_of(&project, "http://example.org/o#A");
    let both = |texts: [&str; 5]| {
        (
            texts.map(str::to_owned).to_vec(),
            texts.map(str::to_owned).to_vec(),
        )
    };
    assert_eq!(shown(), both(["a", "z", "noted", "1", "beside"]));
    first(&project, &["rdfs:seeAlso"]);
    assert_eq!(shown(), both(["beside", "1", "noted", "a", "z"]));
    show(&project, "document");
    assert_eq!(shown(), both(["1", "noted", "z", "beside", "a"]));
}

#[test]
fn the_popup_of_a_deprecated_entity_begins_with_its_replacement() {
    const B: &str = "http://example.org/o#B";
    const C: &str = "http://example.org/o#C";
    let annotations = r#"rdfs:seeAlso "beside" ; owl:deprecated FLAG ; rdfs:label "a" ;
    obo:IAO_0100001 :C ; dcterms:isReplacedBy :B ; rdfs:comment "noted" ."#;
    let text = format!(
        r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix dcterms: <http://purl.org/dc/terms/> .
@prefix obo: <http://purl.obolibrary.org/obo/> .
@prefix : <http://example.org/o#> .

<http://example.org/o> a owl:Ontology .

dcterms:isReplacedBy a owl:AnnotationProperty .
obo:IAO_0100001 a owl:AnnotationProperty .

:B a owl:Class .
:C a owl:Class .
:Old a owl:Class ; {}
:Kept a owl:Class ; {}
"#,
        annotations.replace("FLAG", "true"),
        annotations.replace("FLAG", "false"),
    );
    let (_dir, project) = project_of(&[("o.ttl", &text)]);
    let old = || annotations_of(&project, "http://example.org/o#Old");
    let kept = || annotations_of(&project, "http://example.org/o#Kept");

    let (view, popup) = old();
    assert_eq!(popup, [B, C, "true", "a", "noted", "beside"]);
    assert_eq!(view[..2], ["a", "noted"], "the view follows the settings");
    let (view, popup) = kept();
    assert_eq!(popup, view, "not deprecated");
    assert_eq!(popup[..2], ["a", "noted"]);

    // Neither the list of the settings nor the order of the document comes before them.
    first(&project, &["rdfs:seeAlso", "owl:deprecated"]);
    let (view, popup) = old();
    assert_eq!(popup, [B, C, "true", "beside", "noted", "a"]);
    assert_eq!(view[..2], ["beside", "true"]);

    show(&project, "document");
    let (view, popup) = old();
    assert_eq!(popup, [B, C, "true", "beside", "a", "noted"]);
    assert_eq!(view, ["beside", "true", "a", C, B, "noted"]);
    let (view, popup) = kept();
    assert_eq!(popup, view, "not deprecated");
    assert_eq!(view, ["beside", "false", "a", C, B, "noted"]);
}

/// The same axiom with three annotations of the same value, one of them annotated, in every format that is edited.
fn annotated_axiom() -> Vec<(&'static str, String)> {
    let nt = |lines: &[(&str, &str, &str)]| -> String {
        lines
            .iter()
            .map(|(s, p, o)| format!("{s} {p} {o} .\n"))
            .collect()
    };
    let (rdf, rdfs, owl, e) = (
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "http://www.w3.org/2000/01/rdf-schema#",
        "http://www.w3.org/2002/07/owl#",
        "http://example.org/o#",
    );
    let iri = |base: &str, name: &str| format!("<{base}{name}>");
    let (a, b) = (iri(e, "A"), iri(e, "B"));
    vec![
        (
            "a.ttl",
            "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
             @prefix : <http://example.org/o#> .\n\n<http://example.org/o> a owl:Ontology .\n\n:A a owl:Class .\n\n\
             :B a owl:Class ;\n    rdfs:subClassOf :A . # stays\n\n[ a owl:Axiom ;\n    owl:annotatedSource :B ;\n    \
             owl:annotatedProperty rdfs:subClassOf ;\n    owl:annotatedTarget :A ;\n    owl:versionInfo \"same\" ;\n    \
             rdfs:label \"same\" ;\n    rdfs:comment \"same\"\n] .\n"
                .to_owned(),
        ),
        (
            "a.owl",
            rdf_xml(
                "  <owl:Ontology rdf:about=\"http://example.org/o\"/>\n  <owl:Class rdf:about=\"http://example.org/o#A\"/>\n  \
                 <!-- stays -->\n  <owl:Class rdf:about=\"http://example.org/o#B\">\n    \
                 <rdfs:subClassOf rdf:resource=\"http://example.org/o#A\"/>\n  </owl:Class>\n  <owl:Axiom>\n    \
                 <owl:annotatedSource rdf:resource=\"http://example.org/o#B\"/>\n    \
                 <owl:annotatedProperty rdf:resource=\"http://www.w3.org/2000/01/rdf-schema#subClassOf\"/>\n    \
                 <owl:annotatedTarget rdf:resource=\"http://example.org/o#A\"/>\n    \
                 <owl:versionInfo>same</owl:versionInfo>\n    <rdfs:label>same</rdfs:label>\n    \
                 <rdfs:comment>same</rdfs:comment>\n  </owl:Axiom>",
            ),
        ),
        (
            "a.ofn",
            "Prefix(:=<http://example.org/o#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
             Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\nOntology(<http://example.org/o>\nDeclaration(Class(:A))\n\
             Declaration(Class(:B))\n# stays\nSubClassOf(Annotation(owl:versionInfo \"same\") Annotation(rdfs:label \"same\") \
             Annotation(rdfs:comment \"same\") :B :A)\n)\n"
                .to_owned(),
        ),
        (
            "a.omn",
            "Prefix: : <http://example.org/o#>\nPrefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
             Prefix: owl: <http://www.w3.org/2002/07/owl#>\n\nOntology: <http://example.org/o>\n\n\
             AnnotationProperty: rdfs:label\n\nClass: :A\n\n# stays\nClass: :B\n    SubClassOf: \n        \
             Annotations: owl:versionInfo \"same\", rdfs:label \"same\", rdfs:comment \"same\"\n        :A\n"
                .to_owned(),
        ),
        (
            "a.nt",
            nt(&[
                ("<http://example.org/o>", &iri(rdf, "type"), &iri(owl, "Ontology")),
                (&a, &iri(rdf, "type"), &iri(owl, "Class")),
                (&b, &iri(rdf, "type"), &iri(owl, "Class")),
                (&b, &iri(rdfs, "subClassOf"), &a),
                ("_:x", &iri(rdf, "type"), &iri(owl, "Axiom")),
                ("_:x", &iri(owl, "annotatedSource"), &b),
                ("_:x", &iri(owl, "annotatedProperty"), &iri(rdfs, "subClassOf")),
                ("_:x", &iri(owl, "annotatedTarget"), &a),
                ("_:x", &iri(owl, "versionInfo"), "\"same\""),
                ("_:x", &iri(rdfs, "label"), "\"same\""),
                ("_:x", &iri(rdfs, "comment"), "\"same\""),
            ]),
        ),
    ]
}

/// The row of the only `SubClassOf` axiom of `http://example.org/o#B`.
fn annotated_row(open: &Open) -> (api::view::Row, api::dto::RevisionDto) {
    let shown = open
        .core
        .view_entity("http://example.org/o#B")
        .unwrap_or_else(|e| panic!("{e}"));
    let rows = shown
        .sections
        .iter()
        .flat_map(|section| &section.groups)
        .filter(|group| group.id == "class.subClassOf")
        .flat_map(|group| &group.rows);
    let row = rows.into_iter().next().unwrap_or_else(|| panic!("no row"));
    (row.clone(), shown.revision)
}

/// The annotations of `row` as they show: their properties and values, those inside them after them.
fn said(annotations: &[api::view::NestedAnnotation]) -> Vec<String> {
    annotations
        .iter()
        .flat_map(|a| {
            let own = format!("{} {}", a.cell.property.text(), a.cell.value.text);
            std::iter::once(own).chain(
                said(&a.annotations)
                    .into_iter()
                    .map(|text| format!("> {text}")),
            )
        })
        .collect()
}

#[test]
fn editing_a_nested_annotation_shown_in_another_order_changes_that_one() {
    for (file, text) in annotated_axiom() {
        let (dir, project) = project_of(&[(file, &text)]);
        let id = doc(&project, file);
        let now = || {
            let (_, sources) = project.core.snapshots().latest_with_sources();
            let source = sources.get(id).unwrap_or_else(|| panic!("{file}: no text"));
            source.text().to_string()
        };
        let (row, revision) = annotated_row(&project);
        assert_eq!(
            said(&row.annotations),
            [
                "rdfs:label same",
                "rdfs:comment same",
                "owl:versionInfo same"
            ],
            "{file}"
        );
        // The path says where each stands in the axiom, not where it shows.
        let mut paths: Vec<_> = row.annotations.iter().map(|a| a.path.clone()).collect();
        assert_ne!(paths, [[0], [1], [2]], "{file}");
        paths.sort();
        assert_eq!(paths, [[0], [1], [2]], "{file}");
        let edit = |target: FieldTarget, value: FieldValueDto, expected| {
            project
                .core
                .edit_field(FieldEditDto {
                    target,
                    value,
                    expected,
                })
                .unwrap_or_else(|e| panic!("{file}: {e}"));
        };
        let note = |property: Option<&str>, value: &str| FieldValueDto::Annotation {
            property: property.map(str::to_owned),
            value: Some(value.to_owned()),
            value_type: None,
        };
        let of = |row: &api::view::Row, at: usize| FieldTarget::Row {
            id: row.id,
            annotation: Some(row.annotations[at].mark.clone()),
            subject: None,
        };
        edit(of(&row, 1), note(None, "changed"), revision);
        let (row, revision) = annotated_row(&project);
        let changed = [
            "rdfs:label same",
            "rdfs:comment changed",
            "owl:versionInfo same",
        ];
        assert_eq!(said(&row.annotations), changed, "{file}");
        let once = now();
        assert!(once.contains("changed"), "{file}: {once}");
        // Another one in it, shown with it.
        edit(
            FieldTarget::AddAnnotation {
                id: row.id,
                annotation: Some(row.annotations[2].mark.clone()),
            },
            note(Some("rdfs:label"), "same"),
            revision,
        );
        let (row, _) = annotated_row(&project);
        let nested = [
            "rdfs:label same",
            "rdfs:comment changed",
            "owl:versionInfo same",
            "> rdfs:label same",
        ];
        assert_eq!(said(&row.annotations), nested, "{file}");
        // The other order only shows them otherwise: each where it stands in the axiom.
        let both = now();
        show(&project, "document");
        let (row, _) = annotated_row(&project);
        let paths: Vec<_> = row.annotations.iter().map(|a| a.path.clone()).collect();
        assert_eq!(paths, [[0], [1], [2]], "{file}");
        let mut said_so = said(&row.annotations);
        said_so.sort();
        let mut same = nested.map(str::to_owned).to_vec();
        same.sort();
        assert_eq!(said_so, same, "{file}");
        assert_eq!(now(), both, "{file}");
        show(&project, "custom");
        // Saved and read again, each says the same.
        project
            .core
            .save_all(&api::SaveRequest::default())
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let again = open_ordered(&dir.path, "custom");
        assert_eq!(said(&annotated_row(&again).0.annotations), nested, "{file}");
        // Undone, every byte is as before; done again too.
        for text in [&once, &text] {
            project
                .core
                .undo()
                .unwrap_or_else(|e| panic!("{file}: {e}"));
            assert_eq!(&now(), text, "{file}");
        }
        for text in [&once, &both] {
            project
                .core
                .redo()
                .unwrap_or_else(|e| panic!("{file}: {e}"));
            assert_eq!(&now(), text, "{file}");
        }
    }
}

#[test]
fn an_annotation_of_an_entity_said_all_over_the_file_changes_alone() {
    let ttl = r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix : <http://example.org/o#> .

<http://example.org/o> a owl:Ontology .

:A owl:versionInfo "same" ; # stays
    a owl:Class .
:B a owl:Class .
:A rdfs:comment "same" .
:C a owl:Class ; rdfs:comment "same" .
:A rdfs:label "same" , "other" .
"#;
    let ofn = r#"Prefix(:=<http://example.org/o#>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/o>
AnnotationAssertion(owl:versionInfo :A "same")
Declaration(Class(:A)) # stays
AnnotationAssertion(rdfs:comment :A "same")
AnnotationAssertion(rdfs:comment :C "same")
AnnotationAssertion(rdfs:label :A "same")
AnnotationAssertion(rdfs:label :A "other")
)
"#;
    let turtle_after = ttl.replacen("rdfs:comment \"same\"", "rdfs:comment \"changed\"", 1);
    let functional_after =
        ofn.replacen("rdfs:comment :A \"same\"", "rdfs:comment :A \"changed\"", 1);
    for (file, text, after) in [
        ("o.ttl", ttl, turtle_after),
        ("o.ofn", ofn, functional_after),
    ] {
        let (_dir, project) = project_of(&[(file, text)]);
        let id = doc(&project, file);
        let a = "http://example.org/o#A";
        assert_eq!(
            annotations_of(&project, a).0,
            ["other", "same", "same", "same"],
            "{file}"
        );
        let shown = project
            .core
            .view_entity(a)
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let row = shown
            .sections
            .iter()
            .flat_map(|section| &section.groups)
            .filter(|group| group.id == "annotations")
            .flat_map(|group| &group.rows)
            .nth(2)
            .unwrap_or_else(|| panic!("{file}: no row"));
        project
            .core
            .edit_field(FieldEditDto {
                target: FieldTarget::Row {
                    id: row.id,
                    annotation: None,
                    subject: Some(a.to_owned()),
                },
                value: FieldValueDto::Annotation {
                    property: None,
                    value: Some("changed".to_owned()),
                    value_type: None,
                },
                expected: shown.revision,
            })
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let now = || {
            let (_, sources) = project.core.snapshots().latest_with_sources();
            sources
                .get(id)
                .map(|source| source.text().to_string())
                .unwrap_or_default()
        };
        assert_eq!(now(), after, "{file}");
        project
            .core
            .undo()
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(now(), text, "{file}");
    }
}

/// The items of each group whose rows move, as `view` shows them.
fn movable(view: &OntologyView) -> [(&'static str, Vec<TextItemDto>); 4] {
    let rows = |rows: Vec<api::dto::AxiomIdDto>| {
        rows.into_iter()
            .map(|id| TextItemDto::Component { id })
            .collect()
    };
    let annotations = view.header.annotations.iter().map(|r| r.id).collect();
    let imports = view.imports.iter().map(|i| i.row.id).collect();
    let prefixes = prefixes(view)
        .into_iter()
        .map(|name| TextItemDto::Prefix { name })
        .collect();
    [
        ("annotations", rows(annotations)),
        ("imports", rows(imports)),
        ("prefixes", prefixes),
        (
            "general class axioms",
            rows(view.general_class_axiom_ids.clone()),
        ),
    ]
}

#[test]
fn rows_move_only_in_the_order_of_the_document() {
    let main = TURTLE.replace(
        "a owl:Ontology ;",
        "a owl:Ontology ;\n    owl:imports <http://example.org/z> , <http://example.org/b> ;",
    );
    let (_dir, project) = project_of(&[("o.ttl", &main)]);
    let o = doc(&project, "o.ttl");
    let text = || {
        let (_, sources) = project.core.snapshots().latest_with_sources();
        let source = sources.get(o).unwrap_or_else(|| panic!("no text"));
        source.text().to_string()
    };
    let patched = || {
        let patch = project.core.view_ontology_patch(o, &[]);
        patch.unwrap_or_else(|e| panic!("patch: {e}")).reorder
    };
    let mut moved = 0;
    for order in ["custom", "document"] {
        show(&project, order);
        let follows = order == "document";
        assert_eq!((view(&project, o).reorder, patched()), (follows, follows));
        for at in 0..4 {
            let shown = view(&project, o);
            let (group, items) = &movable(&shown)[at];
            let [first, .., last] = &items[..] else {
                panic!("one row alone in {group}")
            };
            let answer = project
                .core
                .move_in_text(o, last, Some(first), shown.revision);
            if follows {
                answer.unwrap_or_else(|e| panic!("{group}: {e}"));
                assert_ne!(text(), main, "{group}");
                moved += 1;
                // Undone in either order, every byte is as before.
                if at % 2 == 0 {
                    show(&project, "custom");
                }
                project
                    .core
                    .undo()
                    .unwrap_or_else(|e| panic!("{group}: {e}"));
                show(&project, "document");
            } else {
                let refused = answer.err().unwrap_or_else(|| panic!("{group} moved"));
                assert_eq!(
                    refused.message().id.to_string(),
                    "error-rows-in-own-order",
                    "{group}"
                );
            }
            assert_eq!(text(), main, "{group}");
        }
    }
    assert_eq!(moved, 4);
}

#[test]
fn a_change_of_the_order_is_told_once_and_only_then() {
    let (_dir, project) = project_of(&[("n.ttl", NOTES_TTL)]);
    let events = project.core.subscribe();
    let told = || {
        let mut told = 0;
        // Every change of the settings ends with its own event.
        while let Ok(event) = events.recv_timeout(std::time::Duration::from_secs(20)) {
            match event {
                api::Event::OrderChanged(_) => told += 1,
                api::Event::SettingsChanged(_) => break,
                _ => {}
            }
        }
        told
    };
    show(&project, "document");
    assert_eq!(told(), 1);
    // It counts only in the user's own order, but the settings name another one all the same.
    first(&project, &["skos:definition"]);
    assert_eq!(told(), 1);
    // The same property in other words.
    first(
        &project,
        &["http://www.w3.org/2004/02/skos/core#definition"],
    );
    assert_eq!(told(), 0);
    set(
        &project,
        "editor.wide_tables",
        SettingValueDto::Text("wrap".to_owned()),
    );
    assert_eq!(told(), 0);
}
