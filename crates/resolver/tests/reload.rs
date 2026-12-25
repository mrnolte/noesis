//! Reloading a project after its files changed: only
//! changed files are read again, imports are resolved anew, ontologies nothing imports any more go.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use camino::{Utf8Path, Utf8PathBuf};
use common::{Folder, ontology};
use resolver::{
    Known, Origin, Previous, ProblemKind, Project, ProjectOptions, Reload, WebOptions, open, reload,
};
use tasks::TaskManager;

fn options(cache: &Utf8Path) -> ProjectOptions {
    ProjectOptions {
        excluded: Default::default(),
        web: WebOptions {
            offline: true,
            timeout: Duration::from_secs(5),
            ..WebOptions::default()
        },
        cache: Some(cache.to_owned()),
    }
}

/// A project folder, a folder outside it and a cache.
struct Setup {
    project: Folder,
    outside: Folder,
    cache: Folder,
    tasks: TaskManager,
}

impl Setup {
    fn new() -> Setup {
        Setup {
            project: Folder::new(),
            outside: Folder::new(),
            cache: Folder::new(),
            tasks: TaskManager::new().unwrap_or_else(|e| panic!("task manager: {e}")),
        }
    }

    fn open(&self) -> Project {
        let group = self.tasks.group("Open", tasks::TaskKind::Load, true);
        open(&self.project.path, &options(&self.cache.path), &group)
            .unwrap_or_else(|e| panic!("open: {e}"))
    }

    /// Reloads after `changed`, from what `project` loaded.
    fn reload(&self, project: &Project, changed: &[&Utf8Path]) -> Reload {
        let changed: BTreeSet<Utf8PathBuf> = changed.iter().map(|p| (*p).to_owned()).collect();
        let group = self.tasks.group("Reload", tasks::TaskKind::Load, true);
        reload(
            previous(project),
            &changed,
            &options(&self.cache.path),
            &group,
        )
        .unwrap_or_else(|e| panic!("reload: {e}"))
    }
}

/// What `project` loaded, as reloading needs it.
fn previous(project: &Project) -> Previous {
    Previous {
        root: project.root.clone(),
        single_file: None,
        known: project
            .documents
            .iter()
            .map(|doc| Known {
                path: doc.path.clone(),
                origin: doc.origin.clone(),
                parsed: Arc::new(doc.parsed.clone()),
            })
            .collect(),
        imports: project.imports.clone(),
        refreshed: BTreeMap::new(),
        catalogs: project.catalogs.iter().map(|c| c.path.clone()).collect(),
        failed: project
            .problems
            .iter()
            .filter(|p| matches!(p.kind, ProblemKind::LoadFailed { .. }))
            .map(|p| p.file.clone())
            .collect(),
        reread: BTreeSet::new(),
        keep: BTreeSet::new(),
        held: BTreeSet::new(),
        open: BTreeSet::new(),
    }
}

fn paths(docs: &[resolver::LoadedDocument]) -> Vec<&Utf8Path> {
    docs.iter().map(|d| d.path.as_path()).collect()
}

fn classes(doc: &resolver::LoadedDocument) -> usize {
    doc.parsed
        .components
        .iter()
        .filter(|c| matches!(c.component, model::Component::DeclareClass(_)))
        .count()
}

/// `ontology(iri, imports)` with a second class.
fn two_classes(iri: &str, imports: &[&str]) -> String {
    format!("{}<{iri}#D> a owl:Class .\n", ontology(iri, imports))
}

#[test]
fn reload_reads_only_changed_files() {
    let s = Setup::new();
    let a = s
        .project
        .write("a.ttl", &ontology("http://e/a", &["http://e/b"]));
    s.project.write("b.ttl", &ontology("http://e/b", &[]));
    let project = s.open();
    s.project
        .write("a.ttl", &two_classes("http://e/a", &["http://e/b"]));
    let reload = s.reload(&project, &[&a]);
    assert_eq!(paths(&reload.changed), vec![a.as_path()]);
    assert_eq!(classes(&reload.changed[0]), 2);
    assert!(
        reload.changed[0].source.is_some(),
        "Turtle comes with its text"
    );
    assert!(reload.added.is_empty() && reload.removed.is_empty() && reload.moved.is_empty());
    assert_eq!(reload.imports, project.imports);
}

#[test]
fn unchanged_bytes_are_not_read_again() {
    let s = Setup::new();
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let project = s.open();
    // Written again with the same bytes: an own write or a touch.
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let reload = s.reload(&project, &[&a]);
    assert!(reload.changed.is_empty());
}

#[test]
fn reread_reads_unchanged_bytes() {
    let s = Setup::new();
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let project = s.open();
    let mut previous = previous(&project);
    previous.reread.insert(a.clone());
    let group = s.tasks.group("Reload", tasks::TaskKind::Load, true);
    let reload = reload(previous, &BTreeSet::new(), &options(&s.cache.path), &group)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(paths(&reload.changed), vec![a.as_path()]);
}

#[test]
fn kept_file_is_not_read_again() {
    let s = Setup::new();
    let ext = s.outside.write("ext.ttl", &ontology("http://e/ext", &[]));
    let iri = resolver::file_iri(&ext);
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[&iri]));
    let project = s.open();
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let mut previous = previous(&project);
    previous.keep.insert(a.clone());
    let group = s.tasks.group("Reload", tasks::TaskKind::Load, true);
    let changed = BTreeSet::from([a]);
    let reload = reload(previous, &changed, &options(&s.cache.path), &group)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(reload.changed.is_empty());
    assert!(reload.removed.is_empty(), "its imports resolve as before");
}

#[test]
fn import_added_loads_new_ontology() {
    let s = Setup::new();
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let ext = s.outside.write("ext.ttl", &ontology("http://e/ext", &[]));
    let project = s.open();
    let iri = resolver::file_iri(&ext);
    s.project.write("a.ttl", &ontology("http://e/a", &[&iri]));
    let reload = s.reload(&project, &[&a]);
    assert_eq!(paths(&reload.changed), vec![a.as_path()]);
    assert_eq!(paths(&reload.added), vec![ext.as_path()]);
    assert_eq!(reload.added[0].origin, Origin::External);
    assert!(reload.removed.is_empty());
}

#[test]
fn import_removed_unloads_unused_ontology() {
    let s = Setup::new();
    let ext = s.outside.write("ext.ttl", &ontology("http://e/ext", &[]));
    let iri = resolver::file_iri(&ext);
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[&iri]));
    let project = s.open();
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let reload = s.reload(&project, &[&a]);
    assert_eq!(reload.removed, vec![ext]);
    assert!(reload.imports.is_empty());
}

#[test]
fn shared_import_stays_while_used() {
    let s = Setup::new();
    let ext = s.outside.write("ext.ttl", &ontology("http://e/ext", &[]));
    let iri = resolver::file_iri(&ext);
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[&iri]));
    s.project.write("b.ttl", &ontology("http://e/b", &[&iri]));
    let project = s.open();
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let reload = s.reload(&project, &[&a]);
    assert!(reload.removed.is_empty(), "b still imports it");
    assert_eq!(reload.imports.len(), 1);
}

fn catalog(target: &Utf8Path) -> String {
    format!(
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n  <uri name=\"http://e/x\" uri=\"{}\"/>\n</catalog>\n",
        resolver::file_iri(target)
    )
}

#[test]
fn shadow_diagnostics_follow_resolution_when_next_catalog_comes_first() {
    let s = Setup::new();
    s.project
        .write("a.ttl", &ontology("http://e/a", &["http://e/x"]));
    let target = s.outside.write("x.ttl", &ontology("http://e/x", &[]));
    let child = s.outside.write("child.xml", &catalog(&target));
    let root = s.project.write(
        resolver::CATALOG_FILE,
        &catalog(&target).replace(
            "<uri ",
            &format!(
                "<nextCatalog catalog=\"{}\"/>\n  <uri ",
                resolver::file_iri(&child)
            ),
        ),
    );
    let project = s.open();
    assert!(matches!(
        &project.imports[0].resolution,
        resolver::Resolution::Catalog { catalog, .. } if catalog == &root
    ));
    assert!(
        !project.problems.iter().any(|problem| {
            problem.file == root && matches!(problem.kind, ProblemKind::CatalogShadowed { .. })
        }),
        "the winning catalog entry must not be reported as shadowed"
    );
}

#[test]
fn removing_next_catalog_drops_its_external_diagnostics() {
    let s = Setup::new();
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let child = s.outside.write("child.xml", "<catalog");
    let file = s.project.write(
        resolver::CATALOG_FILE,
        &format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><nextCatalog catalog=\"{}\"/></catalog>",
            resolver::file_iri(&child)
        ),
    );
    let before = s.open();
    assert!(before.problems.iter().any(|problem| problem.file == child));
    s.project.write(
        resolver::CATALOG_FILE,
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"/>",
    );
    assert!(s.open().problems.is_empty());
    let after = s.reload(&before, &[&file]);
    assert!(
        !after.problems.iter().any(|problem| problem.file == child),
        "a detached catalog must leave the reload result"
    );
}

#[test]
fn catalog_change_reresolves_only_changed_imports() {
    let s = Setup::new();
    let one = s.outside.write("one.ttl", &ontology("http://e/x", &[]));
    let two = s.outside.write("two.ttl", &ontology("http://e/x", &[]));
    let cat = s.project.write(resolver::CATALOG_FILE, &catalog(&one));
    s.project
        .write("a.ttl", &ontology("http://e/a", &["http://e/x"]));
    let project = s.open();
    s.project.write(resolver::CATALOG_FILE, &catalog(&two));
    let reload = s.reload(&project, &[&cat]);
    assert!(reload.changed.is_empty(), "a is not read again");
    assert_eq!(paths(&reload.added), vec![two.as_path()]);
    assert_eq!(reload.removed, vec![one]);
    assert_eq!(reload.catalogs.len(), 1);
    assert!(
        reload.catalogs[0].text.contains("two.ttl"),
        "the catalog is read again"
    );
}

#[test]
fn new_and_deleted_project_files() {
    let s = Setup::new();
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let b = s.project.write("b.ttl", &ontology("http://e/b", &[]));
    let project = s.open();
    std::fs::remove_file(&b).unwrap_or_else(|e| panic!("{e}"));
    let c = s.project.write("sub/c.ttl", &ontology("http://e/c", &[]));
    let ignored = s.project.write("notes.txt", "not an ontology");
    let reload = s.reload(&project, &[&b, &c, &ignored]);
    assert_eq!(paths(&reload.added), vec![c.as_path()]);
    assert_eq!(reload.added[0].origin, Origin::Project);
    assert_eq!(reload.removed, vec![b]);
}

#[test]
fn a_change_in_a_cache_inside_the_project_adds_no_project_file() {
    let s = Setup::new();
    let cache = s.project.path.join(".cache");
    let iri = "http://e/web";
    resolver::Cache::new(cache.clone())
        .store(
            &resolver::Response {
                requested: iri,
                iri,
                bytes: ontology(iri, &[]).as_str().into(),
                content_type: Some("text/turtle".to_owned()),
                ..resolver::Response::default()
            },
            std::time::SystemTime::now(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    s.project.write("a.ttl", &ontology("http://e/a", &[iri]));
    let group = s.tasks.group("Open", tasks::TaskKind::Load, true);
    let project = open(&s.project.path, &options(&cache), &group).unwrap_or_else(|e| panic!("{e}"));
    let web = project
        .documents
        .iter()
        .find(|d| matches!(d.origin, Origin::Web(_)))
        .unwrap_or_else(|| panic!("the web import loads from the cache"));
    let file = web.path.clone();
    std::fs::write(&file, two_classes(iri, &[])).unwrap_or_else(|e| panic!("{e}"));
    let group = s.tasks.group("Reload", tasks::TaskKind::Load, true);
    let changed: BTreeSet<Utf8PathBuf> = [cache.clone(), file.clone()].into();
    let reload = reload(previous(&project), &changed, &options(&cache), &group)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(reload.added.is_empty(), "{:?}", paths(&reload.added));
    assert!(reload.moved.is_empty(), "{:?}", reload.moved);
    assert!(
        reload
            .changed
            .iter()
            .all(|d| d.path != file || matches!(d.origin, Origin::Web(_))),
        "the cache file stays the web's copy"
    );
    assert_eq!(reload.imports.len(), 1);
    assert!(matches!(
        reload.imports[0].resolution,
        resolver::Resolution::Web { .. }
    ));
}

#[test]
fn a_folder_event_reports_a_broken_catalog_without_imports() {
    let s = Setup::new();
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let before = s.open();
    let file = s.project.write(
        resolver::CATALOG_FILE,
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri\n",
    );
    let reported = |problems: &[resolver::Problem]| {
        problems.iter().any(|problem| {
            problem.file == file && matches!(problem.kind, ProblemKind::CatalogUnreadable { .. })
        })
    };
    assert!(reported(&s.open().problems));
    assert!(reported(&s.reload(&before, &[&file]).problems));
    assert!(
        reported(&s.reload(&before, &[&s.project.path]).problems),
        "a folder reload must report the unused broken catalog"
    );
}

#[test]
fn a_folder_event_discovers_its_new_catalog_like_a_fresh_open() {
    let s = Setup::new();
    let target = s.outside.write("x.ttl", &ontology("http://e/x", &[]));
    s.project
        .write("a.ttl", &ontology("http://e/a", &["http://e/x"]));
    let before = s.open();
    assert!(before.catalogs.is_empty());
    let file = s.project.write(resolver::CATALOG_FILE, &catalog(&target));
    let fresh = s.open();
    assert_eq!(fresh.catalogs.len(), 1);
    let direct = s.reload(&before, &[&file]);
    assert_eq!(paths(&direct.added), [target.as_path()]);
    let folder = s.reload(&before, &[&s.project.path]);
    assert_eq!(
        paths(&folder.added),
        paths(&direct.added),
        "a folder reload must discover the new catalog"
    );
}

/// After each change of the catalogs, reloading finds what opening anew finds: winners, catalogs and problems.
#[test]
fn catalog_changes_reload_like_a_fresh_open() {
    let s = Setup::new();
    let entry = |target: &Utf8Path| {
        format!(
            "<uri name=\"http://e/x\" uri=\"{}\"/>\n",
            resolver::file_iri(target)
        )
    };
    let next = |catalog: &Utf8Path| {
        format!(
            "<nextCatalog catalog=\"{}\"/>\n",
            resolver::file_iri(catalog)
        )
    };
    let text = |entries: &[String]| {
        format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{}</catalog>\n",
            entries.concat()
        )
    };
    let one = s.outside.write("one.ttl", &ontology("http://e/x", &[]));
    let two = s.outside.write("two.ttl", &ontology("http://e/x", &[]));
    for file in ["a.ttl", "sub/b.ttl"] {
        s.project.write(
            file,
            &ontology(&format!("http://e/{file}"), &["http://e/x"]),
        );
    }
    let linked = s.outside.write("linked.xml", &text(&[entry(&one)]));
    let root = s.project.path.join(resolver::CATALOG_FILE);
    let sub = s.project.path.join("sub").join(resolver::CATALOG_FILE);
    let broken = s.project.path.join("unused").join(resolver::CATALOG_FILE);
    let steps: Vec<(&Utf8PathBuf, Option<String>)> = vec![
        (&root, Some(text(&[entry(&one), entry(&two)]))),
        (&root, Some(text(&[entry(&two), entry(&one)]))),
        (&root, Some(text(&[next(&linked), entry(&one), next(&sub)]))),
        // Shadowed from the root on, but the one `sub/b.ttl` uses.
        (&sub, Some(text(&[entry(&one)]))),
        (&broken, Some("<catalog".to_owned())),
        (&linked, Some("<catalog".to_owned())),
        (&root, Some(text(&[next(&linked)]))),
        (&root, Some(text(&[]))),
        (&broken, None),
        (&sub, None),
        (&root, None),
    ];
    for by_folder in [false, true] {
        let mut project = s.open();
        for (step, (file, content)) in steps.iter().enumerate() {
            match content {
                Some(content) => {
                    if let Some(folder) = file.parent() {
                        std::fs::create_dir_all(folder).unwrap_or_else(|e| panic!("{e}"));
                    }
                    std::fs::write(file, content).unwrap_or_else(|e| panic!("{e}"));
                }
                None => std::fs::remove_file(file).unwrap_or_else(|e| panic!("{e}")),
            }
            let changed = if by_folder && file.starts_with(&s.project.path) {
                &s.project.path
            } else {
                *file
            };
            let reload = s.reload(&project, &[changed]);
            let fresh = s.open();
            let shown = format!("step {step}, by folder {by_folder}");
            let sorted = |imports: &[resolver::Import]| {
                let mut imports = imports.to_vec();
                imports.sort_by(|a, b| (&a.from, &a.iri).cmp(&(&b.from, &b.iri)));
                imports
            };
            assert_eq!(sorted(&reload.imports), sorted(&fresh.imports), "{shown}");
            assert_eq!(reload.problems, fresh.problems, "{shown}");
            let files = |catalogs: &[resolver::CatalogFile]| {
                catalogs
                    .iter()
                    .map(|c| (c.path.clone(), c.text.clone()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(files(&reload.catalogs), files(&fresh.catalogs), "{shown}");
            if *file == &sub && content.is_some() {
                assert!(
                    !fresh
                        .problems
                        .iter()
                        .any(|p| matches!(p.kind, ProblemKind::CatalogShadowed { .. })
                            && p.file == sub),
                    "`sub/b.ttl` uses the entry"
                );
            }
            project = fresh;
        }
        s.project.write(resolver::CATALOG_FILE, &text(&[]));
        std::fs::write(&linked, text(&[entry(&one)])).unwrap_or_else(|e| panic!("{e}"));
        std::fs::remove_file(&root).unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn new_folder_brings_its_files() {
    let s = Setup::new();
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let project = s.open();
    let c = s.project.write("sub/c.ttl", &ontology("http://e/c", &[]));
    let reload = s.reload(&project, &[&s.project.path.join("sub")]);
    assert_eq!(paths(&reload.added), vec![c.as_path()]);
}

#[test]
fn rename_with_same_hash_is_a_move() {
    let s = Setup::new();
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let project = s.open();
    let renamed = s.project.path.join("renamed.ttl");
    std::fs::rename(&a, &renamed).unwrap_or_else(|e| panic!("{e}"));
    let reload = s.reload(&project, &[&a, &renamed]);
    assert_eq!(
        reload.moved,
        vec![resolver::Moved {
            from: a,
            to: renamed,
            origin: Origin::Project,
            editable: model::Editable::default(),
        }]
    );
    assert!(reload.added.is_empty() && reload.removed.is_empty() && reload.changed.is_empty());
}

#[test]
fn a_rename_reported_under_the_new_name_alone_is_a_move() {
    let s = Setup::new();
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let copied = s.project.write("b.ttl", &ontology("http://e/b", &[]));
    let project = s.open();
    let renamed = s.project.path.join("renamed.ttl");
    std::fs::rename(&a, &renamed).unwrap_or_else(|e| panic!("{e}"));
    let copy = s.project.write("copy.ttl", &ontology("http://e/b", &[]));
    let reload = s.reload(&project, &[&renamed, &copy]);
    let moved: Vec<_> = reload.moved.iter().map(|m| (&m.from, &m.to)).collect();
    assert_eq!(moved, vec![(&a, &renamed)]);
    // The file of a copy is still there.
    assert!(copied.is_file());
    assert_eq!(paths(&reload.added), vec![copy.as_path()]);
    assert!(reload.removed.is_empty() && reload.changed.is_empty());
}

#[test]
fn a_file_that_is_gone_and_not_reported_stays_without_a_new_one_of_its_bytes() {
    let s = Setup::new();
    let a = s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let project = s.open();
    std::fs::remove_file(&a).unwrap_or_else(|e| panic!("{e}"));
    let other = s.project.write("b.ttl", &ontology("http://e/b", &[]));
    let reload = s.reload(&project, &[&other]);
    assert!(reload.removed.is_empty() && reload.moved.is_empty());
    assert_eq!(paths(&reload.added), vec![other.as_path()]);
}

#[test]
fn file_that_no_longer_loads_keeps_its_document() {
    let s = Setup::new();
    let a = s.project.write("a.owl", "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/>\n");
    let project = s.open();
    s.project
        .write("a.owl", "<?xml version=\"1.0\"?>\n<rdf:RDF");
    let reload = s.reload(&project, &[&a]);
    assert!(reload.changed.is_empty() && reload.removed.is_empty());
    assert!(
        reload
            .problems
            .iter()
            .any(|p| p.file == a && matches!(p.kind, ProblemKind::LoadFailed { .. })),
        "{:?}",
        reload.problems
    );
}

#[test]
fn file_that_failed_loads_once_fixed() {
    let s = Setup::new();
    let a = s
        .project
        .write("a.owl", "<?xml version=\"1.0\"?>\n<rdf:RDF");
    let project = s.open();
    assert!(project.documents.is_empty());
    s.project.write("a.owl", "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/>\n");
    let reload = s.reload(&project, &[&a]);
    assert_eq!(paths(&reload.added), vec![a.as_path()]);
    assert!(reload.problems.is_empty(), "{:?}", reload.problems);
}

#[test]
fn reload_skips_files_in_a_reported_skipped_folder() {
    let s = Setup::new();
    s.project.write("a.ttl", &ontology("http://e/a", &[]));
    let project = s.open();
    for folder in [".noesis", ".git", "target", "sub/target"] {
        s.project.write(
            &format!("{folder}/hidden.ttl"),
            &ontology(&format!("http://e/{folder}"), &[]),
        );
        let reload = s.reload(&project, &[&s.project.path.join(folder)]);
        assert!(
            reload.added.is_empty(),
            "{folder}: {:?}",
            paths(&reload.added)
        );
    }
    let shown = s
        .project
        .write("sub/shown.ttl", &ontology("http://e/shown", &[]));
    let reload = s.reload(&project, &[&s.project.path.join("sub")]);
    assert_eq!(paths(&reload.added), vec![shown.as_path()]);
}

#[test]
fn moving_an_external_file_into_the_project_makes_it_a_project_file() {
    let s = Setup::new();
    let ext = s.outside.write("ext.ttl", &ontology("http://e/ext", &[]));
    let iri = resolver::file_iri(&ext);
    s.project.write("a.ttl", &ontology("http://e/a", &[&iri]));
    let project = s.open();
    assert!(
        project
            .documents
            .iter()
            .any(|d| d.path == ext && d.origin == Origin::External)
    );
    let moved = s.project.path.join("moved.ttl");
    std::fs::rename(&ext, &moved).unwrap_or_else(|e| panic!("{e}"));
    let reload = s.reload(&project, &[&ext, &moved]);
    assert_eq!(
        reload.moved,
        vec![resolver::Moved {
            from: ext,
            to: moved,
            origin: Origin::Project,
            editable: model::Editable::default(),
        }]
    );
    assert!(reload.removed.is_empty(), "{:?}", reload.removed);
    assert!(reload.added.is_empty(), "{:?}", paths(&reload.added));
}

#[test]
fn excluding_an_imported_project_file_makes_it_external_in_place() {
    let s = Setup::new();
    let b = s.project.write("b.ttl", &ontology("http://e/b", &[]));
    // By its file: an excluded file is no project file an ontology IRI resolves to.
    let iri = resolver::file_iri(&b);
    s.project.write("a.ttl", &ontology("http://e/a", &[&iri]));
    let project = s.open();
    let mut excluding = options(&s.cache.path);
    excluding.excluded.insert(b.clone());
    let group = s.tasks.group("Reload", tasks::TaskKind::Load, true);
    let changed = BTreeSet::from([s.project.path.clone()]);
    let reload = reload(previous(&project), &changed, &excluding, &group)
        .unwrap_or_else(|e| panic!("reload: {e}"));
    let mut outside = model::Editable::default();
    outside.insert(model::ReadOnlyReason::OutsideProject);
    assert_eq!(
        reload.moved,
        vec![resolver::Moved {
            from: b.clone(),
            to: b,
            origin: Origin::External,
            editable: outside,
        }]
    );
    assert!(reload.removed.is_empty(), "{:?}", reload.removed);
}

/// Whether its file changed or not, and whether its content is kept or read again.
#[test]
fn a_held_document_stays_in_the_project_that_excludes_it() {
    let s = Setup::new();
    let b = s.project.write("b.ttl", &ontology("http://e/b", &[]));
    let iri = resolver::file_iri(&b);
    s.project.write("a.ttl", &ontology("http://e/a", &[&iri]));
    let project = s.open();
    let mut excluding = options(&s.cache.path);
    excluding.excluded.insert(b.clone());
    for (changed_too, keep) in [(false, false), (true, false), (true, true)] {
        if changed_too {
            s.project.write("b.ttl", &ontology("http://e/b2", &[]));
        }
        let mut before = previous(&project);
        before.held.insert(b.clone());
        if keep {
            before.keep.insert(b.clone());
        }
        let group = s.tasks.group("Reload", tasks::TaskKind::Load, true);
        let changed = BTreeSet::from([s.project.path.clone()]);
        let reload =
            reload(before, &changed, &excluding, &group).unwrap_or_else(|e| panic!("reload: {e}"));
        assert!(reload.moved.is_empty(), "{:?}", reload.moved);
        assert!(reload.removed.is_empty(), "{:?}", reload.removed);
        assert_eq!(reload.changed.len(), usize::from(changed_too && !keep));
    }
}

#[test]
fn a_single_file_that_failed_loads_once_fixed() {
    let s = Setup::new();
    // A name the folder rule would not take; it failed to load before and is fine now.
    let file = s
        .project
        .write("ontology.txt", &ontology("http://e/a", &[]));
    let before = Previous {
        root: s.project.path.clone(),
        single_file: Some(file.clone()),
        known: Vec::new(),
        imports: Vec::new(),
        refreshed: BTreeMap::new(),
        catalogs: Vec::new(),
        failed: vec![file.clone()],
        reread: BTreeSet::new(),
        keep: BTreeSet::new(),
        held: BTreeSet::new(),
        open: BTreeSet::new(),
    };
    let group = s.tasks.group("Reload", tasks::TaskKind::Load, true);
    let reload = reload(
        before,
        &BTreeSet::from([file.clone()]),
        &options(&s.cache.path),
        &group,
    )
    .unwrap_or_else(|e| panic!("reload: {e}"));
    assert_eq!(
        paths(&reload.added),
        vec![file.as_path()],
        "{:?}",
        reload.problems
    );
}

#[test]
fn reload_does_not_fetch_a_catalog_redirected_import_again() {
    let s = Setup::new();
    // The catalog sends `http://e/x` to the server, which redirects once: the address fetched, the address the
    // content came from and the imported IRI all differ.
    let server = testkit::http::Server::start(|request| match request.path.as_str() {
        "/old" => testkit::http::Reply::status(301).header("Location", "/new"),
        _ => testkit::http::Reply::ok("text/turtle", &ontology("http://e/x", &[])),
    });
    let cat = format!(
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n  <uri name=\"http://e/x\" uri=\"{}\"/>\n</catalog>\n",
        server.url("/old")
    );
    s.project.write(resolver::CATALOG_FILE, &cat);
    let a = s
        .project
        .write("a.ttl", &ontology("http://e/a", &["http://e/x"]));
    // Every cache entry is stale: fetching the import again would ask the server.
    let online = ProjectOptions {
        web: WebOptions {
            offline: false,
            max_age: Duration::ZERO,
            ..options(&s.cache.path).web
        },
        ..options(&s.cache.path)
    };
    let group = s.tasks.group("Open", tasks::TaskKind::Load, true);
    let project = open(&s.project.path, &online, &group).unwrap_or_else(|e| panic!("open: {e}"));
    let asked = server.requests().len();
    assert!(asked > 0, "the import was fetched");
    // Also an import of the address the redirect ends at, which nothing imported before.
    let target = server.url("/new");
    s.project.write(
        "a.ttl",
        &two_classes("http://e/a", &["http://e/x", &target]),
    );
    let changed: BTreeSet<Utf8PathBuf> = [a].into_iter().collect();
    let group = s.tasks.group("Reload", tasks::TaskKind::Load, true);
    let reloaded =
        reload(previous(&project), &changed, &online, &group).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(server.requests().len(), asked, "{:?}", server.requests());
    assert!(reloaded.removed.is_empty(), "the web import stays");
    let fetched = |iri: &str| {
        reloaded
            .imports
            .iter()
            .find(|i| i.iri == iri)
            .and_then(|i| match &i.resolution {
                resolver::Resolution::Web { fetch, .. } => Some(fetch.clone()),
                _ => None,
            })
    };
    assert_eq!(fetched("http://e/x"), Some(server.url("/old")));
    assert!(fetched(&target).is_some(), "{:?}", reloaded.imports);
}

#[test]
fn a_file_that_is_gone_says_nothing_about_its_rights() {
    let folder = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let path = Utf8PathBuf::from_path_buf(folder.path().join("gone.ttl"))
        .unwrap_or_else(|p| panic!("{}", p.display()));
    assert!(resolver::editable(&path, &resolver::Origin::Project).is_err());
    std::fs::write(&path, "").unwrap_or_else(|e| panic!("{e}"));
    let rights = resolver::editable(&path, &resolver::Origin::Project);
    assert!(rights.is_ok_and(|rights| rights == model::Editable::default()));
}

/// A volume that ignores case still finds a file by its old name; the folders say how it is spelt now.
#[test]
fn a_name_changed_in_case_alone_is_a_move() {
    for (from, to, old, new) in [
        ("sub", "Sub", "sub/a.ttl", "Sub/a.ttl"),
        ("sub/a.ttl", "sub/A.ttl", "sub/a.ttl", "sub/A.ttl"),
    ] {
        for reported in [&[to][..], &[from, to]] {
            let setup = Setup::new();
            let path = |name: &str| setup.project.path.join(name);
            std::fs::create_dir_all(path("sub")).unwrap_or_else(|e| panic!("{e}"));
            let file = setup.project.write(old, &ontology("http://e/a", &[]));
            let project = setup.open();
            std::fs::rename(path(from), path(to)).unwrap_or_else(|e| panic!("{e}"));
            let changed: Vec<Utf8PathBuf> = reported.iter().map(|name| path(name)).collect();
            let changed: Vec<&Utf8Path> = changed.iter().map(Utf8PathBuf::as_path).collect();
            let found = setup.reload(&project, &changed);
            let moved: Vec<_> = found.moved.iter().map(|m| (&m.from, &m.to)).collect();
            assert_eq!(moved, [(&file, &path(new))], "{from} to {to}");
            assert!(found.added.is_empty() && found.removed.is_empty() && found.changed.is_empty());
        }
    }
}

/// Whether the volume of `folder` finds a file by its name in another letter case.
fn ignores_case(folder: &Folder) -> bool {
    folder.write("probe", "");
    let ignores = folder.path.join("PROBE").exists();
    std::fs::remove_file(folder.path.join("probe")).unwrap_or_else(|e| panic!("{e}"));
    ignores
}

/// The project with `from`, loaded, renamed to `to` and given other bytes.
fn renamed_and_changed(from: &str, to: &str) -> (Setup, Project, Utf8PathBuf, Utf8PathBuf) {
    let setup = Setup::new();
    let old = setup.project.write(from, &ontology("http://e/a", &[]));
    let project = setup.open();
    let new = setup.project.path.join(to);
    std::fs::rename(&old, &new).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(&new, ontology("http://e/b", &[])).unwrap_or_else(|e| panic!("{e}"));
    (setup, project, old, new)
}

fn reload_from(setup: &Setup, before: Previous, changed: &[&Utf8PathBuf]) -> Reload {
    let changed = changed.iter().map(|path| (*path).clone()).collect();
    let group = setup.tasks.group("Reload", tasks::TaskKind::Load, true);
    reload(before, &changed, &options(&setup.cache.path), &group)
        .unwrap_or_else(|e| panic!("reload: {e}"))
}

fn moves(found: &Reload) -> Vec<(&Utf8Path, &Utf8Path)> {
    let moved = found.moved.iter();
    moved.map(|m| (m.from.as_path(), m.to.as_path())).collect()
}

/// With other bytes as well it is the same file where the volume ignores case, moved and read again; elsewhere one file
/// is gone and another is new.
#[test]
fn a_file_changed_with_the_case_of_its_name_is_read_once() {
    for failed_before in [false, true] {
        let (setup, project, old, new) = renamed_and_changed("a.ttl", "A.ttl");
        let mut before = previous(&project);
        if failed_before {
            before.failed.push(new.clone());
        }
        let reported = [&old, &new];
        let reported = &reported[..if failed_before { 1 } else { 2 }];
        let found = reload_from(&setup, before, reported);
        if ignores_case(&setup.project) {
            assert_eq!(moves(&found), [(old.as_path(), new.as_path())]);
            assert_eq!(paths(&found.changed), [&new]);
            assert!(found.added.is_empty() && found.removed.is_empty());
        } else {
            assert_eq!(paths(&found.added), [&new], "failed: {failed_before}");
            assert_eq!(found.removed, [old]);
            assert!(found.changed.is_empty() && found.moved.is_empty());
        }
    }
}

/// A document kept for its unsaved changes takes the name its file has now, without being read again; elsewhere the file
/// by the other name is a second one.
#[test]
fn a_kept_file_changed_with_the_case_of_its_name_is_there_once() {
    let (setup, project, old, new) = renamed_and_changed("a.ttl", "A.ttl");
    let mut before = previous(&project);
    before.keep.insert(old.clone());
    let found = reload_from(&setup, before, &[&old, &new]);
    if ignores_case(&setup.project) {
        assert_eq!(moves(&found), [(old.as_path(), new.as_path())]);
        assert!(found.added.is_empty());
    } else {
        assert_eq!(paths(&found.added), [&new]);
        assert!(found.moved.is_empty());
    }
    assert!(found.changed.is_empty() && found.removed.is_empty());
}

/// Only the name a file has now is reported from then on, also to a document that still has the one before.
#[test]
fn a_document_by_a_name_in_another_case_follows_its_file() {
    for (from, to) in [("a.ttl", "A.ttl"), ("sub/a.ttl", "Sub/a.ttl")] {
        let setup = Setup::new();
        std::fs::create_dir_all(setup.project.path.join("sub")).unwrap_or_else(|e| panic!("{e}"));
        if !ignores_case(&setup.project) {
            return;
        }
        let old = setup.project.write(from, &ontology("http://e/a", &[]));
        let project = setup.open();
        let path = |name: &str| setup.project.path.join(name);
        match from.split_once('/') {
            Some((folder, _)) => std::fs::rename(path(folder), path("Sub")),
            None => std::fs::rename(&old, path(to)),
        }
        .unwrap_or_else(|e| panic!("{e}"));
        let new = path(to);
        std::fs::write(&new, two_classes("http://e/a", &[])).unwrap_or_else(|e| panic!("{e}"));
        let found = setup.reload(&project, &[&new]);
        assert_eq!(moves(&found), [(old.as_path(), new.as_path())]);
        assert_eq!(paths(&found.changed), [&new]);
        assert_eq!(classes(&found.changed[0]), 2);
        assert!(found.added.is_empty() && found.removed.is_empty());
    }
}

/// A catalog that spells a file otherwise than its folder: where the volume ignores case, both names are loaded and stay
/// so, and both follow the file.
#[test]
fn a_file_loaded_by_two_spellings_stays_loaded_by_both() {
    let setup = Setup::new();
    let named = setup.project.path.join("B.ttl");
    setup
        .project
        .write(resolver::CATALOG_FILE, &catalog(&named));
    setup
        .project
        .write("a.ttl", &ontology("http://e/a", &["http://e/x"]));
    let b = setup.project.write("b.ttl", &ontology("http://e/x", &[]));
    let c = setup.project.write("c.ttl", &ontology("http://e/c", &[]));
    let project = setup.open();
    let twice = ignores_case(&setup.project);
    assert_eq!(project.documents.len(), if twice { 4 } else { 3 });
    setup
        .project
        .write("c.ttl", &two_classes("http://e/c", &[]));
    // The folder too, as after lost events.
    for reported in [&c, &setup.project.path] {
        let found = setup.reload(&project, &[reported]);
        assert_eq!(paths(&found.changed), [&c], "{reported}");
        assert!(found.added.is_empty(), "{:?}", paths(&found.added));
        assert!(found.removed.is_empty(), "{:?}", found.removed);
        assert!(found.moved.is_empty(), "{:?}", found.moved);
    }
    setup
        .project
        .write("b.ttl", &two_classes("http://e/x", &[]));
    let found = setup.reload(&project, &[&b]);
    let changed: &[&Utf8PathBuf] = if twice { &[&named, &b] } else { &[&b] };
    assert_eq!(paths(&found.changed), changed);
    assert!(found.added.is_empty() && found.removed.is_empty() && found.moved.is_empty());
}

/// The file of two documents is one: deleted, both are gone, whichever name is reported.
#[test]
fn a_file_loaded_by_two_spellings_goes_from_both_when_it_is_deleted() {
    for reported in ["b.ttl", "B.ttl"] {
        let setup = Setup::new();
        let named = setup.project.path.join("B.ttl");
        setup
            .project
            .write(resolver::CATALOG_FILE, &catalog(&named));
        setup
            .project
            .write("a.ttl", &ontology("http://e/a", &["http://e/x"]));
        let b = setup.project.write("b.ttl", &ontology("http://e/x", &[]));
        let project = setup.open();
        if !ignores_case(&setup.project) {
            return;
        }
        std::fs::remove_file(&b).unwrap_or_else(|e| panic!("{e}"));
        let found = setup.reload(&project, &[&setup.project.path.join(reported)]);
        assert_eq!(found.removed, [named, b], "{reported}");
        assert!(found.moved.is_empty() && found.added.is_empty() && found.changed.is_empty());
    }
}

/// Of files with the same bytes, one that kept its name takes that before another takes what is left.
#[test]
fn a_file_that_kept_its_name_is_matched_before_one_that_did_not() {
    for (old, new, expected) in [
        (
            ["sub/a.ttl", "sub/b.ttl"],
            &["other/b.ttl"][..],
            &[("sub/b.ttl", "other/b.ttl")][..],
        ),
        (
            ["x/a.ttl", "x/b.ttl"],
            &["y/b.ttl", "y/c.ttl"],
            &[("x/a.ttl", "y/c.ttl"), ("x/b.ttl", "y/b.ttl")],
        ),
    ] {
        let setup = Setup::new();
        let path = |name: &str| setup.project.path.join(name);
        for folder in ["sub", "other", "x", "y"] {
            std::fs::create_dir_all(path(folder)).unwrap_or_else(|e| panic!("{e}"));
        }
        let text = ontology("http://e/a", &[]);
        let before = old.map(|name| setup.project.write(name, &text));
        let project = setup.open();
        for file in &before {
            std::fs::remove_file(file).unwrap_or_else(|e| panic!("{e}"));
        }
        let after: Vec<_> = new
            .iter()
            .map(|name| setup.project.write(name, &text))
            .collect();
        let changed: Vec<_> = before.iter().chain(&after).collect();
        let found = reload_from(&setup, previous(&project), &changed);
        let expected: Vec<_> = expected
            .iter()
            .map(|(from, to)| (path(from), path(to)))
            .collect();
        let moved: Vec<_> = found
            .moved
            .iter()
            .map(|m| (m.from.clone(), m.to.clone()))
            .collect();
        assert_eq!(moved, expected);
        assert_eq!(found.removed.len(), old.len() - expected.len());
        assert!(found.added.is_empty() && found.changed.is_empty());
    }
}

/// Of files with the same bytes and name, the one whose folders come closest to those of the file found has moved.
#[test]
fn a_file_alike_goes_to_the_place_with_the_same_folders() {
    let setup = Setup::new();
    let path = |name: &str| setup.project.path.join(name);
    let text = ontology("http://e/c", &[]);
    let old = ["x/a/c.ttl", "x/b/c.ttl"].map(|name| {
        std::fs::create_dir_all(path(name).parent().unwrap_or(&path("")))
            .unwrap_or_else(|e| panic!("{e}"));
        setup.project.write(name, &text)
    });
    let project = setup.open();
    for file in &old {
        std::fs::remove_file(file).unwrap_or_else(|e| panic!("{e}"));
    }
    std::fs::create_dir_all(path("y/b")).unwrap_or_else(|e| panic!("{e}"));
    let new = setup.project.write("y/b/c.ttl", &text);
    let found = reload_from(&setup, previous(&project), &[&path("x"), &path("y")]);
    let moved: Vec<_> = found.moved.iter().map(|m| (&m.from, &m.to)).collect();
    assert_eq!(moved, [(&old[1], &new)]);
    assert_eq!(found.removed, [old[0].clone()]);
}

/// Files with the same bytes go each to its own new name.
#[test]
fn files_alike_in_a_renamed_folder_all_move() {
    for to in ["Sub", "other"] {
        for reported in [&[to][..], &["sub", to]] {
            let setup = Setup::new();
            let path = |name: &str| setup.project.path.join(name);
            std::fs::create_dir_all(path("sub")).unwrap_or_else(|e| panic!("{e}"));
            let text = ontology("http://e/a", &[]);
            let names = ["a.ttl", "b.ttl", "c.ttl"];
            let old = names.map(|name| setup.project.write(&format!("sub/{name}"), &text));
            let project = setup.open();
            std::fs::rename(path("sub"), path(to)).unwrap_or_else(|e| panic!("{e}"));
            let new = names.map(|name| path(to).join(name));
            let changed: Vec<Utf8PathBuf> = reported.iter().map(|name| path(name)).collect();
            let found = reload_from(
                &setup,
                previous(&project),
                &changed.iter().collect::<Vec<_>>(),
            );
            let expected: Vec<_> = old.iter().zip(&new).collect();
            let moved: Vec<_> = found.moved.iter().map(|m| (&m.from, &m.to)).collect();
            assert_eq!(moved, expected, "sub to {to}, {reported:?}");
            assert!(found.added.is_empty() && found.removed.is_empty() && found.changed.is_empty());
        }
    }
}
