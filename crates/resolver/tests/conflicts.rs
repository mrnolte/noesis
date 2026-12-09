//! Project catalog conflicts.

mod common;

use common::{Folder, ontology};
use resolver::{ProblemKind, ProjectOptions, WebOptions};
use tasks::TaskManager;

fn catalog(entries: &str) -> String {
    format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{entries}</catalog>")
}

#[test]
fn catalog_conflicts_keep_first_mapping() {
    let f = Folder::new();
    f.write("main.ttl", &ontology("http://e/main", &["http://e/import"]));
    f.write("a.ttl", &ontology("http://e/import", &[]));
    f.write("b.ttl", &ontology("http://e/other", &[]));
    f.write("catalog-v001.xml", &catalog(
        "<uri name=\"http://e/import\" uri=\"a.ttl\"/>\n<uri name=\"http://e/import\" uri=\"b.ttl\"/>\n"
    ));
    f.write(
        "sub/catalog-v001.xml",
        &catalog("<uri name=\"http://e/import\" uri=\"../b.ttl\"/>\n"),
    );
    let tasks = TaskManager::new().expect("tasks");
    let group = tasks.group("Open", tasks::TaskKind::Load, true);
    let project = resolver::open(
        &f.path,
        &ProjectOptions {
            excluded: Default::default(),
            web: WebOptions {
                offline: true,
                ..WebOptions::default()
            },
            cache: Some(f.path.join("cache")),
        },
        &group,
    )
    .expect("open");
    assert!(
        project
            .problems
            .iter()
            .any(|p| matches!(p.kind, ProblemKind::CatalogDuplicate { .. }))
    );
    assert!(
        project
            .problems
            .iter()
            .any(|p| matches!(p.kind, ProblemKind::CatalogConflict { .. }))
    );
    assert!(
        project
            .problems
            .iter()
            .any(|p| matches!(p.kind, ProblemKind::CatalogIriMismatch { .. }))
    );
    let import = project
        .imports
        .iter()
        .find(|i| i.iri == "http://e/import")
        .expect("import");
    assert!(
        matches!(&import.resolution, resolver::Resolution::Catalog { file, .. } if file.ends_with("a.ttl"))
    );
}

#[test]
fn equal_catalog_mappings_are_not_conflicts() {
    let f = Folder::new();
    f.write("main.ttl", &ontology("http://e/main", &[]));
    f.write(
        "a.ttl",
        &ontology("http://e/import", &[]).replace(
            "a owl:Ontology",
            "a owl:Ontology ; owl:versionIRI <http://e/import/1.0>",
        ),
    );
    f.write("catalog-v001.xml", &catalog(
        "<uri name=\"http://e/import\" uri=\"a.ttl\"/>\n<uri name=\"http://e/import\" uri=\"a.ttl\"/>\n<uri name=\"http://e/import/1.0\" uri=\"a.ttl\"/>\n"
    ));
    let tasks = TaskManager::new().expect("tasks");
    let group = tasks.group("Open", tasks::TaskKind::Load, true);
    let project = resolver::open(
        &f.path,
        &ProjectOptions {
            excluded: Default::default(),
            web: WebOptions {
                offline: true,
                ..WebOptions::default()
            },
            cache: Some(f.path.join("cache")),
        },
        &group,
    )
    .expect("open");
    assert!(!project.problems.iter().any(|p| matches!(
        p.kind,
        ProblemKind::CatalogDuplicate { .. }
            | ProblemKind::CatalogConflict { .. }
            | ProblemKind::CatalogIriMismatch { .. }
    )));
}

#[test]
fn repeated_catalog_entry_is_reported_once() {
    let f = Folder::new();
    f.write("main.ttl", &ontology("http://e/main", &["http://e/import"]));
    f.write("a.ttl", &ontology("http://e/import", &[]));
    // Each repeated entry reports its own location and refers back to the first mapping.
    f.write(
        "catalog-v001.xml",
        &catalog(
            "<uri name=\"http://e/import\" uri=\"a.ttl\"/>\n<uri name=\"http://e/import\" uri=\"a.ttl\"/>\n<uri name=\"http://e/import\" uri=\"a.ttl\"/>\n",
        ),
    );
    let tasks = TaskManager::new().expect("tasks");
    let group = tasks.group("Open", tasks::TaskKind::Load, true);
    let project = resolver::open(
        &f.path,
        &ProjectOptions {
            excluded: Default::default(),
            web: WebOptions {
                offline: true,
                ..WebOptions::default()
            },
            cache: Some(f.path.join("cache")),
        },
        &group,
    )
    .expect("open");
    let repeated: Vec<_> = project
        .problems
        .iter()
        .filter(|p| matches!(p.kind, ProblemKind::CatalogRepeated { .. }))
        .collect();
    assert_eq!(repeated.len(), 2, "{:?}", project.problems);
    assert_eq!(repeated[0].line, Some(3));
    assert!(matches!(
        &repeated[0].kind,
        ProblemKind::CatalogRepeated { other_line: 2, .. }
    ));
    assert!(
        !project
            .problems
            .iter()
            .any(|p| matches!(p.kind, ProblemKind::CatalogDuplicate { .. }))
    );
}
