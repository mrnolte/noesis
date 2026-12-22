//! Opening projects: project files, import closure, catalogs, web imports.

mod common;

use std::fmt::Write as _;
use std::time::{Duration, SystemTime};

use camino::{Utf8Path, Utf8PathBuf};
use common::{Folder, ontology};
use resolver::{
    Attempt, Origin, Problem, ProblemKind, Project, ProjectOptions, Resolution, WebOptions, open,
};
use tasks::TaskManager;
use testkit::Group;
use testkit::http::{Reply, Server};

fn options(cache: &Utf8Path, offline: bool) -> ProjectOptions {
    ProjectOptions {
        excluded: Default::default(),
        web: WebOptions {
            offline,
            timeout: Duration::from_secs(5),
            ..WebOptions::default()
        },
        cache: Some(cache.to_owned()),
    }
}

fn open_with(target: &Utf8Path, options: &ProjectOptions) -> Project {
    let tasks = TaskManager::new().unwrap_or_else(|e| panic!("task manager: {e}"));
    let group = tasks.group("Open", tasks::TaskKind::Load, true);
    open(target, options, &group).unwrap_or_else(|e| panic!("{target}: {e}"))
}

fn rel(root: &Utf8Path, path: &Utf8Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) => rel.as_str().replace('\\', "/"),
        Err(_) => format!("<outside>/{}", path.file_name().unwrap_or_default()),
    }
}

fn describe_problem(root: &Utf8Path, p: &Problem) -> String {
    let kind = match &p.kind {
        ProblemKind::ImportUnresolved { iri, attempts } => {
            let attempts: Vec<String> = attempts
                .iter()
                .map(|a| match a {
                    Attempt::CatalogTargetMissing {
                        catalog,
                        line,
                        target,
                    } => format!(
                        "catalog {}:{line} → missing {}",
                        rel(root, catalog),
                        rel(root, target)
                    ),
                    other => format!("{other:?}"),
                })
                .collect();
            format!("import.unresolved {iri} [{}]", attempts.join("; "))
        }
        ProblemKind::CatalogTargetMissing { name, target } => {
            format!("catalog.target-missing {name:?} → {}", rel(root, target))
        }
        ProblemKind::CatalogRewriteTargetMissing { start, folder } => {
            format!(
                "catalog.rewrite-target-missing {start} → {}",
                rel(root, folder)
            )
        }
        ProblemKind::CatalogShadowed { iri, by, by_line } => {
            format!("catalog.shadowed {iri} by {}:{by_line}", rel(root, by))
        }
        ProblemKind::NoLocalCopy { iri, importers, .. } => {
            let importers: Vec<String> = importers.iter().map(|i| rel(root, i)).collect();
            format!("catalog.no-local-copy {iri} for {}", importers.join(", "))
        }
        other => format!("{other:?}"),
    };
    let line = p.line.map_or("-".to_owned(), |l| l.to_string());
    format!("{}:{line} {kind}", rel(root, &p.file))
}

fn describe(project: &Project) -> String {
    let root = &project.root;
    let mut out = String::from("documents:\n");
    for doc in &project.documents {
        let source = if doc.source.is_some() {
            "source"
        } else {
            "no source"
        };
        let _ = writeln!(
            out,
            "  {} {:?} {} components, {source}, editable {}",
            rel(root, &doc.path),
            doc.origin,
            doc.parsed.components.len(),
            doc.editable.is_editable()
        );
    }
    out.push_str("imports:\n");
    for import in &project.imports {
        let how = match &import.resolution {
            Resolution::Catalog {
                file,
                catalog,
                line,
            } => {
                format!(
                    "{} (catalog {}:{line})",
                    rel(root, file),
                    rel(root, catalog)
                )
            }
            Resolution::ProjectFile { file } => format!("{} (project file)", rel(root, file)),
            Resolution::File { file } => format!("{} (file IRI)", rel(root, file)),
            Resolution::Web { source, .. } => format!("web {:?}", source.how),
            Resolution::Unresolved { .. } => "unresolved".to_owned(),
        };
        let _ = writeln!(out, "  {} {} → {how}", rel(root, &import.from), import.iri);
    }
    out.push_str("problems:\n");
    for problem in &project.problems {
        let _ = writeln!(out, "  {}", describe_problem(root, problem));
    }
    out
}

/// The acme-mfg project offline with an empty cache: local imports through the catalogs, web imports unresolved,
/// the catalog problems of `expected-problems.tsv`.
#[test]
fn acme_mfg_offline() {
    let entries: Vec<_> = testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|e| e.path.starts_with("acme-mfg/"))
        .collect();
    testkit::require_present(&entries);
    let cache = Folder::new();
    let root = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("acme-mfg")).expect("UTF-8");
    let project = open_with(&root, &options(&cache.path, true));
    insta::assert_snapshot!(describe(&project));
    let mfg = project
        .documents
        .iter()
        .find(|d| d.path.ends_with("ontologies/mfg.ttl"))
        .expect("mfg.ttl loaded");
    // Read with BFO in its closure, everything maps, the annotated ontology annotations too (horned-owl#330, fixed
    // in our Horned-OWL variant).
    assert_eq!(mfg.parsed.unmapped, model::Unmapped::default());
}

#[test]
fn import_without_catalog_resolves_to_project_file() {
    let f = Folder::new();
    f.write("a.ttl", &ontology("http://e/a", &["http://e/b/1.0"]));
    f.write(
        "lib/b.ttl",
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         <http://e/b> a owl:Ontology ; owl:versionIRI <http://e/b/1.0> .\n",
    );
    let project = open_with(&f.path, &options(&f.path.join(".cache"), true));
    insta::assert_snapshot!(describe(&project), @r"
    documents:
      a.ttl Project 3 components, source, editable true
      lib/b.ttl Project 1 components, source, editable true
    imports:
      a.ttl http://e/b/1.0 → lib/b.ttl (project file)
    problems:
    ");
}

/// A restriction on a property declared only in the import maps once the import is loaded first.
#[test]
fn rdf_reads_with_its_closure() {
    let f = Folder::new();
    f.write(
        "a.ttl",
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         <http://e/a> a owl:Ontology ; owl:imports <http://e/b> .\n\
         <http://e/a#C> a owl:Class ; rdfs:subClassOf [ a owl:Restriction ; owl:onProperty <http://e/b#p> ; \
         owl:someValuesFrom <http://e/a#C> ] .\n",
    );
    f.write(
        "b.ttl",
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         <http://e/b> a owl:Ontology .\n<http://e/b#p> a owl:ObjectProperty .\n",
    );
    let project = open_with(&f.path, &options(&f.path.join(".cache"), true));
    let a = project
        .documents
        .iter()
        .find(|d| d.path.ends_with("a.ttl"))
        .expect("a.ttl");
    assert!(a.parsed.unmapped.is_empty(), "{:?}", a.parsed.unmapped);
    assert_eq!(
        a.parsed.components.len(),
        4,
        "ontology, import, declaration, subclass"
    );
}

#[test]
fn import_cycle_loads_each_file_once() {
    let f = Folder::new();
    f.write("a.ttl", &ontology("http://e/a", &["http://e/b"]));
    f.write("b.ttl", &ontology("http://e/b", &["http://e/a"]));
    let project = open_with(&f.path, &options(&f.path.join(".cache"), true));
    assert_eq!(project.documents.len(), 2);
    assert!(project.problems.is_empty(), "{:?}", project.problems);
}

#[test]
fn web_import_through_the_cache() {
    let server = Server::start(|request| match request.path.as_str() {
        "/time" => Reply::ok("text/turtle", &ontology("http://e/time", &[])),
        _ => Reply::status(404),
    });
    let f = Folder::new();
    let time = server.url("/time");
    let gone = server.url("/gone");
    f.write("a.ttl", &ontology("http://e/a", &[&time, &gone]));
    let cache = Folder::new();
    let project = open_with(&f.path, &options(&cache.path, false));
    let web = project
        .documents
        .iter()
        .find(|d| matches!(d.origin, Origin::Web(_)))
        .expect("the web import is loaded");
    assert!(web.path.starts_with(&cache.path));
    assert!(!web.editable.is_editable());
    let problems: Vec<String> = project
        .problems
        .iter()
        .map(|p| describe_problem(&f.path, p))
        .collect();
    assert_eq!(
        problems,
        vec![
            format!("a.ttl:- import.unresolved {gone} [Http {{ status: 404 }}]"),
            format!("a.ttl:- catalog.no-local-copy {time} for a.ttl"),
        ]
    );

    // Offline the cache serves.
    let offline = open_with(&f.path, &options(&cache.path, true));
    assert_eq!(offline.documents.len(), 2);
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn broken_file_fails_with_line() {
    let f = Folder::new();
    f.write(
        "broken.rdf",
        "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  <rdf:Description>\n</rdf:RDF>\n",
    );
    let project = open_with(&f.path, &options(&f.path.join(".cache"), true));
    assert!(project.documents.is_empty());
    assert_eq!(project.problems.len(), 1);
    let problem = &project.problems[0];
    assert!(
        matches!(problem.kind, ProblemKind::LoadFailed { .. }),
        "{problem:?}"
    );
    assert_eq!(problem.line, Some(4));
}

#[test]
fn single_file_is_a_project_of_its_own() {
    let f = Folder::new();
    let a = f.write("a.ttl", &ontology("http://e/a", &[]));
    f.write("b.ttl", &ontology("http://e/b", &[]));
    let project = open_with(&a, &options(&f.path.join(".cache"), true));
    assert_eq!(project.root, f.path);
    assert_eq!(project.documents.len(), 1);
}

/// `a` with a restriction over `b`'s object property `p`: it reads as four components only with `b`'s declaration.
fn restricting(import: &str) -> String {
    format!(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         <http://e/a> a owl:Ontology ; owl:imports <{import}> .\n\
         <http://e/a#C> a owl:Class ; rdfs:subClassOf [ a owl:Restriction ; owl:onProperty <http://e/b#p> ; owl:someValuesFrom <http://e/a#C> ] .\n"
    )
}

const DECLARING_B: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/b> a owl:Ontology .\n<http://e/b#p> a owl:ObjectProperty .\n";

fn components_of(project: &Project, file: &str) -> usize {
    project
        .documents
        .iter()
        .find(|d| d.path.file_name() == Some(file))
        .map(|d| d.parsed.components.len())
        .unwrap_or_else(|| panic!("{file} not loaded"))
}

#[test]
fn acyclic_importer_of_a_cycle_reads_with_its_declarations() {
    let cache = Folder::new();
    // a → b → c → b, and a self-import; and two cycles b ↔ c and d ↔ e behind a.
    for (with_self, second) in [(false, false), (true, false), (false, true)] {
        let folder = Folder::new();
        let mut a = restricting("http://e/b");
        if with_self {
            a.push_str("<http://e/a> owl:imports <http://e/a> .\n");
        }
        if second {
            a.push_str("<http://e/a> owl:imports <http://e/d> .\n");
            folder.write("d.ttl", "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/d> a owl:Ontology ; owl:imports <http://e/e> .\n");
            folder.write("e.ttl", "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/e> a owl:Ontology ; owl:imports <http://e/d> .\n");
        }
        folder.write("a.ttl", &a);
        folder.write(
            "b.ttl",
            &format!("{DECLARING_B}<http://e/b> owl:imports <http://e/c> .\n"),
        );
        folder.write("c.ttl", "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/c> a owl:Ontology ; owl:imports <http://e/b> .\n");
        let project = open_with(&folder.path, &options(&cache.path, true));
        let expected = 4 + usize::from(with_self) + usize::from(second);
        assert_eq!(
            components_of(&project, "a.ttl"),
            expected,
            "self {with_self}, second cycle {second}"
        );
    }
}

#[test]
fn cache_inside_the_project_stays_read_only_on_reopen() {
    let server = Server::start(|_| Reply::ok("text/turtle", &ontology("http://e/b", &[])));
    let f = Folder::new();
    let iri = server.url("/b");
    f.write("a.ttl", &ontology("http://e/a", &[&iri]));
    // Named relative and with a detour: the cache is the same folder however it is written.
    let cache = f.path.join("sub").join("..").join(".cache");
    for offline in [false, true] {
        let project = open_with(&f.path, &options(&cache, offline));
        assert_eq!(
            server.requests().len(),
            1,
            "only the first open fetches, offline={offline}"
        );
        assert_eq!(
            project
                .documents
                .iter()
                .filter(|d| d.origin == Origin::Project)
                .count(),
            1,
            "the cache holds no project file, offline={offline}"
        );
        let cached = project
            .documents
            .iter()
            .find(|d| d.path.starts_with(f.path.join(".cache")))
            .expect("cached import");
        assert_eq!(
            (cached.editable.is_editable(), project.imports.len()),
            (false, 1),
            "cache state with offline={offline}"
        );
        assert!(matches!(cached.origin, Origin::Web(_)));
        assert!(matches!(
            project.imports[0].resolution,
            Resolution::Web { .. }
        ));
    }
}

#[test]
fn web_diagnostics_keep_each_importers_catalog_target() {
    let server = Server::start(|_| Reply::ok("text/turtle", &ontology("http://e/shared", &[])));
    let folder = Folder::new();
    let cache = Folder::new();
    let iri = server.url("/shared");
    for sub in ["one", "two"] {
        folder.write(
            &format!("{sub}/a.ttl"),
            &ontology(&format!("http://e/{sub}"), &[&iri]),
        );
        folder.write(&format!("{sub}/catalog-v001.xml"), &format!(
            r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"><uri name="{iri}" uri="{}"/></catalog>"#,
            server.url(&format!("/{sub}"))
        ));
    }
    let project = open_with(&folder.path, &options(&cache.path, false));
    assert_eq!(project.imports.len(), 2);
    assert_eq!(server.requests().len(), 2);
    let mut checked = 0;
    for problem in &project.problems {
        if let ProblemKind::NoLocalCopy {
            importers, source, ..
        } = &problem.kind
        {
            for path in importers {
                let edge = project
                    .imports
                    .iter()
                    .find(|i| i.from == *path && i.iri == iri)
                    .expect("edge");
                let Resolution::Web { source: actual, .. } = &edge.resolution else {
                    panic!("web import")
                };
                assert_eq!(
                    source.iri, actual.iri,
                    "web diagnostic assigned another catalog's source"
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 2);
}

#[test]
fn a_web_import_loads_the_version_the_cache_gave() {
    const IRI: &str = "http://e/web";
    let time = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    for media in ["text/turtle", "application/rdf+xml"] {
        let (project, cache) = (Folder::new(), Folder::new());
        project.write("a.ttl", &ontology("http://e/a", &[IRI]));
        let store = {
            let cache = resolver::Cache::new(cache.path.clone());
            move |body: &str, media: &str, now| {
                cache
                    .store(
                        &resolver::Response {
                            requested: IRI,
                            iri: IRI,
                            bytes: body.into(),
                            content_type: Some(media.to_owned()),
                            ..resolver::Response::default()
                        },
                        now,
                    )
                    .unwrap_or_else(|e| panic!("{e}"))
            }
        };
        let first = ontology(IRI, &[]);
        store(&first, "text/turtle", time(1));
        let answered = tasks::pause::hold("web.answered");
        let opening = std::thread::spawn({
            let (root, options) = (project.path.clone(), options(&cache.path, true));
            move || open_with(&root, &options)
        });
        assert!(answered.reached(Duration::from_secs(20)));
        // Another program replaces the version before the loader reads it.
        store("no ontology", media, time(2));
        answered.release();
        let opened = opening.join().unwrap_or_else(|_| panic!("opens"));
        let web = opened
            .documents
            .iter()
            .find(|d| matches!(d.origin, Origin::Web(_)))
            .unwrap_or_else(|| panic!("{media}: not loaded: {}", describe(&opened)));
        assert!(web.parsed.file.matches(first.as_bytes()), "{media}");
        assert!(
            matches!(&web.origin, Origin::Web(source) if source.fetched == time(1)),
            "{media}: {:?}",
            web.origin
        );
    }
}

#[test]
fn a_cached_file_a_catalog_names_loads_as_the_version_the_web_import_got() {
    const IRI: &str = "http://e/web";
    let (project, cache) = (Folder::new(), Folder::new());
    let web = resolver::Cache::new(cache.path.clone());
    let store = move |body: &str, seconds| {
        web.store(
            &resolver::Response {
                requested: IRI,
                iri: IRI,
                bytes: body.into(),
                content_type: Some("text/turtle".to_owned()),
                ..resolver::Response::default()
            },
            SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    let first = ontology(IRI, &[]);
    let entry = store(&first, 1);
    // One import reaches the cached file through the catalog, the other through the web, in the same step.
    project.write(
        resolver::CATALOG_FILE,
        &format!(
            r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"><uri name="http://e/x" uri="{}"/></catalog>"#,
            resolver::file_iri(&entry.content)
        ),
    );
    project.write("a.ttl", &ontology("http://e/a", &["http://e/x", IRI]));
    let answered = tasks::pause::hold("web.answered");
    let opening = std::thread::spawn({
        let (root, options) = (project.path.clone(), options(&cache.path, true));
        move || open_with(&root, &options)
    });
    assert!(answered.reached(Duration::from_secs(20)));
    store("no ontology", 2);
    answered.release();
    let opened = opening.join().unwrap_or_else(|_| panic!("opens"));
    let web = opened
        .documents
        .iter()
        .find(|d| matches!(d.origin, Origin::Web(_)))
        .unwrap_or_else(|| panic!("not loaded: {}", describe(&opened)));
    assert!(web.parsed.file.matches(first.as_bytes()));
}
