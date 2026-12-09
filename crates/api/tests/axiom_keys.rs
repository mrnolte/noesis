//! Persistent axiom keys survive reopening and distinguish annotation variants.
//! Missing documents, components and invalid keys resolve to `None`.

mod common;

use common::Folder;
use std::fs;

use api::dto::AxiomIdDto;
use api::{Core, OpenOptions};
use camino::Utf8Path;

fn ontology(comment: &str) -> String {
    format!(
        "Prefix(:=<http://e/>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://e/o>
Declaration(Class(:A))
Declaration(Class(:B))
Declaration(Class(:C))
SubClassOf(Annotation(rdfs:comment \"{comment}\") :A :B)
SubClassOf(Annotation(rdfs:comment \"first\") :A :C)
SubClassOf(Annotation(rdfs:comment \"second\") :A :C)
)
"
    )
}

fn folder(text: &str) -> Folder {
    let made = common::folder();
    let path = made.path.clone();
    fs::create_dir_all(path.join("onto")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(path.join("onto/o.ofn"), text).unwrap_or_else(|e| panic!("{e}"));
    made
}

fn open(folder: &Utf8Path) -> Core {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    core.open_project(
        folder,
        &OpenOptions {
            offline: true,
            cache: Some(folder.join(".cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{folder}: {e}"));
    core
}

/// The ids of A's SubClassOf rows, in the view's order, with the text of each.
fn sub_class_rows(core: &Core) -> Vec<(AxiomIdDto, String)> {
    let view = core
        .view_entity("http://e/A")
        .unwrap_or_else(|e| panic!("{e}"));
    view.sections
        .iter()
        .flat_map(|s| &s.groups)
        .filter(|g| g.id == "class.subClassOf")
        .flat_map(|g| &g.rows)
        .map(|r| {
            let text: String = r.tokens.iter().map(|t| t.text()).collect();
            let comment = r
                .annotations
                .iter()
                .map(|a| a.cell.value.text.clone())
                .collect::<Vec<_>>()
                .join(",");
            (r.id, format!("{text} [{comment}]"))
        })
        .collect()
}

fn keys(core: &Core, ids: &[AxiomIdDto]) -> Vec<Option<String>> {
    core.axiom_keys(ids).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn axiom_key_ignores_annotations() {
    let f = folder(&ontology("old"));
    let core = open(&f.path);
    let rows = sub_class_rows(&core);
    let b = rows
        .iter()
        .find(|(_, text)| text.contains('B'))
        .unwrap_or_else(|| panic!("{rows:?}"));
    let before = keys(&core, &[b.0]);
    let key = before[0].clone().unwrap_or_else(|| panic!("no key"));
    assert!(key.starts_with("onto/o.ofn#"), "{key}");
    // Another annotation, the same axiom: the same key.
    drop(core);
    fs::write(f.path.join("onto/o.ofn"), ontology("new")).unwrap_or_else(|e| panic!("{e}"));
    let core = open(&f.path);
    let rows = sub_class_rows(&core);
    let b = rows
        .iter()
        .find(|(_, text)| text.contains('B'))
        .unwrap_or_else(|| panic!("{rows:?}"));
    assert_eq!(keys(&core, &[b.0]), before);
}

#[test]
fn axiom_key_survives_reload() {
    let f = folder(&ontology("x"));
    let first = open(&f.path);
    let rows = sub_class_rows(&first);
    let ids: Vec<AxiomIdDto> = rows.iter().map(|(id, _)| *id).collect();
    let saved: Vec<String> = keys(&first, &ids).into_iter().flatten().collect();
    assert_eq!(saved.len(), rows.len());
    drop(first);
    // A new session: the keys find the same rows.
    let second = open(&f.path);
    let found = second.find_axioms(&saved).unwrap_or_else(|e| panic!("{e}"));
    let now = sub_class_rows(&second);
    for ((_, text), id) in rows.iter().zip(&found) {
        let id = id.unwrap_or_else(|| panic!("{text} not found"));
        let again = now
            .iter()
            .find(|(row, _)| *row == id)
            .unwrap_or_else(|| panic!("{id:?} not a row"));
        assert_eq!(&again.1, text);
    }
}

#[test]
fn duplicate_components_counted() {
    let f = folder(&ontology("x"));
    let core = open(&f.path);
    let rows = sub_class_rows(&core);
    let c: Vec<AxiomIdDto> = rows
        .iter()
        .filter(|(_, text)| text.contains('C'))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(c.len(), 2, "{rows:?}");
    let saved: Vec<String> = keys(&core, &c).into_iter().flatten().collect();
    // Equal components (annotations aside): the second counts.
    let (plain, counted): (Vec<&String>, Vec<&String>) =
        saved.iter().partition(|k| !k.contains('~'));
    assert_eq!((plain.len(), counted.len()), (1, 1), "{saved:?}");
    assert!(counted[0].ends_with("~1"), "{saved:?}");
    assert_eq!(counted[0].trim_end_matches("~1"), plain[0].as_str());
    let found: Vec<Option<AxiomIdDto>> = core.find_axioms(&saved).unwrap_or_else(|e| panic!("{e}"));
    let mut found: Vec<AxiomIdDto> = found.into_iter().flatten().collect();
    let mut c = c;
    found.sort_by_key(|id| id.key);
    c.sort_by_key(|id| id.key);
    assert_eq!(found, c);
}

#[test]
fn unknown_key_is_none() {
    let f = folder(&ontology("x"));
    let core = open(&f.path);
    let rows = sub_class_rows(&core);
    let key = keys(&core, &[rows[0].0])[0]
        .clone()
        .unwrap_or_else(|| panic!("no key"));
    let hash = key
        .rsplit_once('#')
        .map(|(_, h)| h.to_owned())
        .unwrap_or_default();
    let found = core
        .find_axioms(&[
            "no key at all".to_owned(),
            format!("gone.ttl#{hash}"),
            "onto/o.ofn#00000000000000000000000000000000".to_owned(),
            format!("{key}~9"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found, vec![None, None, None, None]);
    // An id that names nothing has no key.
    let gone = AxiomIdDto {
        doc: rows[0].0.doc,
        key: u64::MAX,
    };
    assert_eq!(keys(&core, &[gone]), vec![None]);
}

#[test]
fn axiom_key_in_another_spelling_finds_its_axiom() {
    let f = folder(&ontology("x"));
    let core = open(&f.path);
    let rows = sub_class_rows(&core);
    let key = keys(&core, &[rows[0].0])[0]
        .clone()
        .unwrap_or_else(|| panic!("no key"));
    let rest = key
        .strip_prefix("onto/o.ofn")
        .unwrap_or_else(|| panic!("{key}"));
    let absolute = f.path.join("onto").join("o.ofn");
    let found = core
        .find_axioms(&[
            format!("onto/./o.ofn{rest}"),
            format!("x/../onto/o.ofn{rest}"),
            format!("{absolute}{rest}"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found, vec![Some(rows[0].0); 3]);
}
