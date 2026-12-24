//! Long sections of a view: the view sends the order of all rows and the content
//! of the first ones; the UI asks for the others as they come into sight. ChEBI's 43 000 general class axioms were
//! 43 MB at once.

use std::fs;

use api::dto::{AxiomIdDto, CommandDto, TransactionDto};
use api::view::{FIRST, LONG, ViewRef};
use api::{Core, OpenOptions};
use camino::Utf8PathBuf;

/// An ontology with `n` general class axioms `A and Bi SubClassOf C`.
fn ontology(n: usize) -> String {
    let mut text = String::from(
        "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nDeclaration(Class(:A))\nDeclaration(Class(:C))\n",
    );
    for i in 0..n {
        text.push_str(&format!(
            "Declaration(Class(:B{i:05}))\nSubClassOf(ObjectIntersectionOf(:A :B{i:05}) :C)\n"
        ));
    }
    text.push_str(")\n");
    text
}

fn open(n: usize) -> (tempfile::TempDir, Core, api::DocId) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("{}", p.display()));
    fs::write(path.join("long.ofn"), ontology(n)).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(
            &path,
            &OpenOptions {
                offline: true,
                cache: Some(path.join(".cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let doc = info.documents[0].id;
    (dir, core, doc)
}

#[test]
fn long_list_sends_its_first_rows_and_the_order() {
    let (_dir, core, doc) = open(LONG + 100);
    let view = core.view_ontology(doc).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.general_class_axiom_ids.len(), LONG + 100);
    assert_eq!(view.general_class_axioms.len(), FIRST);
    let first: Vec<AxiomIdDto> = view.general_class_axioms.iter().map(|r| r.id).collect();
    assert_eq!(first, view.general_class_axiom_ids[..FIRST]);
    // The order is the text's: B00000 first.
    let text = |id: AxiomIdDto| {
        core.view_rows(&ViewRef::Ontology { doc: doc.into() }, &[id])
            .unwrap_or_else(|e| panic!("{e}"))
            .rows[0]
            .tokens
            .iter()
            .map(|t| format!("{t:?}"))
            .collect::<String>()
    };
    assert!(text(view.general_class_axiom_ids[0]).contains("B00000"));
    assert!(text(view.general_class_axiom_ids[LONG + 99]).contains("B01099"));

    // Rows further down on request, in the order asked; ids of other documents or no axiom are left out.
    let wanted = &view.general_class_axiom_ids[500..510];
    let rows = core
        .view_rows(&ViewRef::Ontology { doc: doc.into() }, wanted)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rows.revision, view.revision);
    assert_eq!(
        rows.rows.iter().map(|r| r.id).collect::<Vec<_>>(),
        wanted.to_vec()
    );
    let none = core
        .view_rows(
            &ViewRef::Ontology { doc: doc.into() },
            &[AxiomIdDto {
                doc: doc.into(),
                key: u64::MAX,
            }],
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(none.rows.is_empty());
}

#[test]
fn short_list_sends_all_rows() {
    let (_dir, core, doc) = open(20);
    let view = core.view_ontology(doc).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view.general_class_axioms.len(), 20);
    assert_eq!(view.general_class_axiom_ids.len(), 20);
}

#[test]
fn patch_of_a_long_list_has_the_rows_asked_for() {
    let (_dir, core, doc) = open(LONG + 100);
    let view = core.view_ontology(doc).unwrap_or_else(|e| panic!("{e}"));
    let far = view.general_class_axiom_ids[900];
    let gone = view.general_class_axiom_ids[901];
    core.execute(TransactionDto {
        label: api::foreign("Delete"),
        commands: vec![CommandDto::RemoveComponent { id: gone }],
        expected: view.revision,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let patch = core
        .view_ontology_patch(doc, &[far])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(patch.general_class_axioms.len(), LONG + 99);
    assert!(!patch.general_class_axioms.contains(&gone));
    assert_eq!(
        patch.rows.iter().map(|r| r.id).collect::<Vec<_>>(),
        vec![far]
    );
}

/// An ontology in which class `A` has `n` usages `Bi SubClassOf A`.
fn used(n: usize) -> String {
    let mut text =
        String::from("Prefix(:=<http://e/>)\nOntology(<http://e/u>\nDeclaration(Class(:A))\n");
    for i in 0..n {
        text.push_str(&format!(
            "Declaration(Class(:B{i:05}))\nSubClassOf(:B{i:05} :A)\n"
        ));
    }
    text.push_str(")\n");
    text
}

fn open_text(text: &str) -> (tempfile::TempDir, Core, api::DocId) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("{}", p.display()));
    fs::write(path.join("o.ofn"), text).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let info = core
        .open_project(
            &path,
            &OpenOptions {
                offline: true,
                cache: Some(path.join(".cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let doc = info.documents[0].id;
    (dir, core, doc)
}

const A: &str = "http://e/A";

/// A group of an entity view with more than `LONG` rows sends the ids of all and the
/// content of the first `FIRST`; short groups of the same view come whole.
#[test]
fn entity_group_pages() {
    let (_dir, core, _) = open_text(&used(LONG + 100));
    let view = core.view_entity(A).unwrap_or_else(|e| panic!("{e}"));
    let group = |id: &str| {
        view.sections
            .iter()
            .flat_map(|s| &s.groups)
            .find(|g| g.id == id)
            .unwrap_or_else(|| panic!("no group {id}"))
    };
    let usages = group("usages");
    assert_eq!(usages.ids.len(), LONG + 100);
    assert_eq!(usages.rows.len(), FIRST);
    let first: Vec<AxiomIdDto> = usages.rows.iter().map(|r| r.id).collect();
    assert_eq!(first, usages.ids[..FIRST]);
    assert!(
        usages.rows.iter().all(|r| !r.tokens.is_empty()),
        "the first rows have their content"
    );
    let declarations = group("declarations");
    assert_eq!(declarations.rows.len(), 1);
    assert_eq!(declarations.ids, vec![declarations.rows[0].id]);

    // A short view sends every row.
    let (_dir, core, _) = open_text(&used(20));
    let view = core.view_entity(A).unwrap_or_else(|e| panic!("{e}"));
    let usages = view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .find(|g| g.id == "usages")
        .unwrap_or_else(|| panic!("usages"));
    assert_eq!((usages.ids.len(), usages.rows.len()), (20, 20));
}

/// `view_rows` gives the rows asked for of an entity view and of an ontology view,
/// in the order asked; ids the view does not have are left out.
#[test]
fn view_rows_for_entity_and_ontology() {
    let (_dir, core, doc) = open_text(&used(LONG + 100));
    let view = core.view_entity(A).unwrap_or_else(|e| panic!("{e}"));
    let ids = &view
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .find(|g| g.id == "usages")
        .unwrap_or_else(|| panic!("usages"))
        .ids;
    let mut wanted = ids[700..705].to_vec();
    wanted.reverse();
    let entity = ViewRef::Entity { iri: A.into() };
    let mut asked = wanted.clone();
    asked.push(AxiomIdDto {
        doc: doc.into(),
        key: u64::MAX,
    });
    let rows = core
        .view_rows(&entity, &asked)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rows.revision, view.revision);
    assert_eq!(rows.rows.iter().map(|r| r.id).collect::<Vec<_>>(), wanted);
    assert!(rows.rows.iter().all(|r| !r.tokens.is_empty()));

    // The same ids are no general class axioms: the ontology view has none of them.
    let ontology = ViewRef::Ontology { doc: doc.into() };
    let none = core
        .view_rows(&ontology, &wanted)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(none.rows.is_empty());
}
