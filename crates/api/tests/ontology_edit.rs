//! Ontology editing: annotations of ontology annotations,
//! empty literals, adding prefixes, the order of languages and the catalog of an unresolved import.

mod common;

use common::{Folder, folder};
use std::fs;

use api::edit::{FieldEditDto, FieldPart, FieldTarget, FieldValueDto, OntologyGroup};
use api::view::{ImportSource, OntologyView, Row, ValueTypeDto};
use api::{ApiError, Core, DocId, OpenOptions, ProjectInfo, SaveRequest};
use camino::Utf8PathBuf;

struct Open {
    core: Core,
    info: ProjectInfo,
    _cache: Folder,
}

fn open(target: &Utf8PathBuf, system_languages: &[&str]) -> Open {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let cache = folder();
    let info = core
        .open_project(
            target,
            &OpenOptions {
                offline: true,
                cache: Some(cache.path.join("cache")),
                system_languages: system_languages.iter().map(|s| (*s).to_owned()).collect(),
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

fn annotation(property: &str, value: &str, value_type: ValueTypeDto) -> FieldValueDto {
    FieldValueDto::Annotation {
        property: property.to_owned(),
        value: value.to_owned(),
        value_type,
    }
}

fn edit(
    open: &Open,
    view: &OntologyView,
    target: FieldTarget,
    value: FieldValueDto,
) -> Result<(), ApiError> {
    open.core
        .edit_field(FieldEditDto {
            target,
            value,
            expected: view.revision,
        })
        .map(drop)
}

fn comment_row(view: &OntologyView) -> &Row {
    view.header
        .annotations
        .iter()
        .find(|r| {
            r.annotation
                .as_ref()
                .is_some_and(|a| a.value.text == "About the ontology.")
        })
        .unwrap_or_else(|| panic!("no comment: {:#?}", view.header.annotations))
}

const TURTLE: &str = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/o> a owl:Ontology ;
    rdfs:comment "About the ontology." .
"#;

const RDF_XML: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
         xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#"
         xmlns:owl="http://www.w3.org/2002/07/owl#">
    <owl:Ontology rdf:about="http://example.org/o">
        <rdfs:comment>About the ontology.</rdfs:comment>
    </owl:Ontology>
</rdf:RDF>
"#;

const OWL_XML: &str = r#"<?xml version="1.0"?>
<Ontology xmlns="http://www.w3.org/2002/07/owl#" ontologyIRI="http://example.org/o">
    <Prefix name="rdfs" IRI="http://www.w3.org/2000/01/rdf-schema#"/>
    <Annotation>
        <AnnotationProperty abbreviatedIRI="rdfs:comment"/>
        <Literal>About the ontology.</Literal>
    </Annotation>
</Ontology>
"#;

const MANCHESTER: &str = r#"Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>

Ontology: <http://example.org/o>

Annotations:
    rdfs:comment "About the ontology."
"#;

const FUNCTIONAL: &str = r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)

Ontology(<http://example.org/o>
    Annotation(rdfs:comment "About the ontology.")
)
"#;

#[test]
fn ontology_annotation_nested_annotations_roundtrip() {
    // Ontology annotations carry their annotations inside the annotation, including in our OWL/XML variant.
    for (file, text) in [
        ("o.ttl", TURTLE),
        ("o.owl", RDF_XML),
        ("o.omn", MANCHESTER),
        ("o.ofn", FUNCTIONAL),
        ("o.owx", OWL_XML),
    ] {
        let dir = folder();
        let path = dir.path.join(file);
        fs::write(&path, text).unwrap_or_else(|e| panic!("{path}: {e}"));
        let project = open(&dir.path, &[]);
        let o = doc(&project, file);
        let before = view(&project, o);
        let row = comment_row(&before);
        edit(
            &project,
            &before,
            FieldTarget::AddAnnotation {
                id: row.id,
                path: Vec::new(),
            },
            annotation("rdfs:label", "Why", ValueTypeDto::Plain),
        )
        .unwrap_or_else(|e| panic!("{file}: {e}"));
        let after = view(&project, o);
        let nested = &comment_row(&after).annotations;
        assert_eq!(nested.len(), 1, "{file}: {nested:#?}");
        assert_eq!(nested[0].cell.value.text, "Why", "{file}");
        let report = project
            .core
            .save(
                &[o],
                &SaveRequest {
                    allow_rewrite: true,
                },
            )
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(report.failed.is_empty(), "{file}: {:?}", report.failed);
        drop(project);
        let again = open(&dir.path, &[]);
        let reread = view(&again, doc(&again, file));
        let nested = &comment_row(&reread).annotations;
        assert_eq!(
            nested.len(),
            1,
            "{file} after saving:\n{}",
            fs::read_to_string(&path).unwrap_or_default()
        );
        assert_eq!(nested[0].cell.value.text, "Why", "{file}");
    }
}

fn turtle_project() -> (Folder, Open, DocId) {
    let dir = folder();
    fs::write(dir.path.join("o.ttl"), TURTLE).unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path, &["de-DE", "en-US"]);
    let o = doc(&project, "o.ttl");
    (dir, project, o)
}

#[test]
fn empty_annotation_value_is_empty_literal() {
    let (_dir, project, o) = turtle_project();
    let before = view(&project, o);
    edit(
        &project,
        &before,
        FieldTarget::AddToOntology {
            doc: o.into(),
            group: OntologyGroup::Annotations,
        },
        annotation("rdfs:label", "", ValueTypeDto::Plain),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let after = view(&project, o);
    assert!(
        after.header.annotations.iter().any(|r| r
            .annotation
            .as_ref()
            .is_some_and(|a| a.value.text.is_empty())),
        "{:#?}",
        after.header.annotations
    );
}

#[test]
fn any_uri_annotation_is_a_link() {
    let (_dir, project, o) = turtle_project();
    let before = view(&project, o);
    let url = "https://example.org/resource";
    edit(
        &project,
        &before,
        FieldTarget::AddToOntology {
            doc: o.into(),
            group: OntologyGroup::Annotations,
        },
        annotation(
            "rdfs:seeAlso",
            url,
            ValueTypeDto::Datatype {
                iri: "http://www.w3.org/2001/XMLSchema#anyURI".to_owned(),
            },
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let after = view(&project, o);
    let cell = after
        .header
        .annotations
        .iter()
        .filter_map(|r| r.annotation.as_ref())
        .find(|a| a.value.text == url)
        .unwrap_or_else(|| panic!("annotation missing"));
    assert!(
        matches!(&cell.value.display.blocks[..], [api::literal::TextBlock::Paragraph { runs, .. }]
        if matches!(&runs[..], [api::literal::TextRun::Link { href, text }] if href == url && text == url))
    );
}

#[test]
fn empty_iri_value_is_error() {
    let (_dir, project, o) = turtle_project();
    let before = view(&project, o);
    let error = edit(
        &project,
        &before,
        FieldTarget::AddToOntology {
            doc: o.into(),
            group: OntologyGroup::Annotations,
        },
        annotation("rdfs:seeAlso", "", ValueTypeDto::Iri),
    )
    .err()
    .unwrap_or_else(|| panic!("no error"));
    assert!(
        matches!(&error, ApiError::Field(f) if f.part == FieldPart::Text),
        "{error:?}"
    );
}

#[test]
fn add_general_class_axiom() {
    let (_dir, project, o) = turtle_project();
    let before = view(&project, o);
    edit(&project, &before, FieldTarget::AddToOntology { doc: o.into(), group: OntologyGroup::GeneralClassAxioms },
        FieldValueDto::Text { text: "<http://example.org/A> and <http://example.org/B> SubClassOf <http://example.org/C>".to_owned() })
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(view(&project, o).general_class_axiom_ids.len(), 1);
}

fn add_prefix(open: &Open, o: DocId, name: &str) -> Result<(), ApiError> {
    let before = view(open, o);
    edit(
        open,
        &before,
        FieldTarget::Prefix {
            doc: o.into(),
            name: None,
        },
        FieldValueDto::Prefix {
            name: name.to_owned(),
            namespace: "http://bla.example/".to_owned(),
        },
    )
}

#[test]
fn prefix_add_needs_name() {
    let (_dir, project, o) = turtle_project();
    let error = add_prefix(&project, o, "")
        .err()
        .unwrap_or_else(|| panic!("no error"));
    assert!(
        matches!(&error, ApiError::Field(f) if f.part == FieldPart::Name && f.message == "Type a prefix name"),
        "{error:?}"
    );
    add_prefix(&project, o, "bla").unwrap_or_else(|e| panic!("{e}"));
    assert!(view(&project, o).prefixes.iter().any(|p| p.name == "bla"));
}

#[test]
fn prefix_add_existing_name_is_error() {
    let (_dir, project, o) = turtle_project();
    let error = add_prefix(&project, o, "rdfs")
        .err()
        .unwrap_or_else(|| panic!("no error"));
    assert!(
        matches!(&error, ApiError::Field(f) if f.part == FieldPart::Name && f.message.contains("already exists")),
        "{error:?}"
    );
    let rdfs = view(&project, o)
        .prefixes
        .into_iter()
        .find(|p| p.name == "rdfs")
        .unwrap_or_else(|| panic!("rdfs"));
    assert_eq!(
        rdfs.namespace, "http://www.w3.org/2000/01/rdf-schema#",
        "kept"
    );
}

#[test]
fn languages_content_first() {
    // Without languages in the settings the system's are the content languages: `de` and
    // `en` come first, in that order, before `fr`, which is used more.
    let dir = folder();
    fs::write(
        dir.path.join("o.ttl"),
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://example.org/o> a owl:Ontology ;
    rdfs:label "Un"@fr , "Deux"@fr , "One"@en .
"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path, &["de-DE", "en-US"]);
    let types = project
        .core
        .value_types(doc(&project, "o.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(types.languages, ["de", "en", "fr"]);
}

#[test]
fn import_info_catalog_of_unresolved() {
    // A catalog maps the import to a file that is not there: the pill „Unresolved“ opens that catalog.
    let dir = folder();
    fs::write(
        dir.path.join("o.ttl"),
        r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://example.org/o> a owl:Ontology ;
    owl:imports <http://example.org/missing> , <http://example.org/nowhere> .
"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let catalog = dir.path.join("catalog-v001.xml");
    fs::write(
        &catalog,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/missing" uri="gone.ttl"/>
</catalog>
"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let project = open(&dir.path, &[]);
    let imports = view(&project, doc(&project, "o.ttl")).imports;
    let source = |iri: &str| {
        imports
            .iter()
            .find(|i| i.iri == iri)
            .map(|i| i.source.clone())
            .unwrap_or_else(|| panic!("{iri}: {imports:#?}"))
    };
    let ImportSource::Unresolved {
        catalog: Some(found),
    } = source("http://example.org/missing")
    else {
        panic!("a catalog names the missing file")
    };
    assert_eq!(found.path(), catalog);
    assert_eq!(
        source("http://example.org/nowhere"),
        ImportSource::Unresolved { catalog: None }
    );
}

fn server(body: std::sync::Arc<std::sync::Mutex<String>>) -> String {
    responding(move || {
        let body = body
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/turtle\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    })
}

fn responding(reply: impl Fn() -> String + Send + 'static) -> String {
    use std::io::{BufRead, BufReader, Write as _};
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("binds: {e}"));
    let port = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("address: {e}"))
        .port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let response = reply();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let mut out = &stream;
                let _ = out.write_all(response.as_bytes());
            });
        }
    });
    format!("http://127.0.0.1:{port}/b")
}

fn web_ontology(label: &str) -> String {
    format!(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         <http://example.org/b> a owl:Ontology ;\n    rdfs:label \"{label}\" .\n"
    )
}

#[test]
fn offline_refresh_of_a_catalog_import_contacts_neither_server() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let endpoint = || {
        let count = Arc::clone(&calls);
        responding(move || {
            count.fetch_add(1, Ordering::SeqCst);
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
        })
    };
    let iri = endpoint();
    let target = endpoint();
    let dir = folder();
    let cache = folder();
    resolver::Cache::new(cache.path.join("cache"))
        .store(
            &resolver::Response {
                requested: &target,
                iri: &target,
                bytes: web_ontology("Cached").as_bytes(),
                content_type: Some("text/turtle".into()),
                ..Default::default()
            },
            std::time::SystemTime::now(),
        )
        .expect("seed cache");
    let project = open_import(&dir, &iri, Some(&target), Some(cache));
    let title = || {
        view(&project, doc(&project, "o.ttl")).imports[0]
            .info
            .title
            .clone()
    };
    assert_eq!(title().as_deref(), Some("Cached"));
    assert!(project.core.refresh_import(&iri).is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(title().as_deref(), Some("Cached"));
}

fn open_import(
    dir: &Folder,
    iri: &str,
    target: Option<&str>,
    offline_cache: Option<Folder>,
) -> Open {
    if let Some(target) = target {
        fs::write(
            dir.path.join("catalog-v001.xml"),
            format!(r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"><uri name="{iri}" uri="{target}"/></catalog>"#),
        )
        .unwrap_or_else(|e| panic!("catalog: {e:?}"));
    }
    fs::write(
        dir.path.join("o.ttl"),
        format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://example.org/o> a owl:Ontology ;\n    owl:imports <{iri}> .\n"
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let offline = offline_cache.is_some();
    let cache = offline_cache.unwrap_or_else(folder);
    let info = core
        .open_project(
            &dir.path,
            &OpenOptions {
                offline,
                cache: Some(cache.path.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    Open {
        core,
        info,
        _cache: cache,
    }
}

#[test]
#[should_panic(expected = "refresh contacted the original IRI")]
fn refresh_uses_the_catalog_target() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    let iri = responding(move || {
        count.fetch_add(1, Ordering::SeqCst);
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
    });
    let body = Arc::new(std::sync::Mutex::new(web_ontology("One")));
    let target = server(Arc::clone(&body));
    let dir = folder();
    let project = open_import(&dir, &iri, Some(&target), None);
    let title = || {
        view(&project, doc(&project, "o.ttl")).imports[0]
            .info
            .title
            .clone()
    };
    assert_eq!(title().as_deref(), Some("One"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    *body.lock().expect("lock") = web_ontology("Two");
    let result = project.core.refresh_import(&iri);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "refresh contacted the original IRI"
    );
    result.expect("refresh");
    assert_eq!(title().as_deref(), Some("Two"));
}

#[test]
#[should_panic(expected = "model kept the previous redirect target")]
fn refresh_follows_a_changed_redirect_in_the_model() {
    use std::sync::{Arc, Mutex};
    let first = server(Arc::new(Mutex::new(web_ontology("One"))));
    let second = server(Arc::new(Mutex::new(web_ontology("Two"))));
    let target = Arc::new(Mutex::new(first));
    let location = Arc::clone(&target);
    let iri = responding(move || {
        let url = location.lock().expect("lock");
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    });
    let dir = folder();
    let project = open_import(&dir, &iri, None, None);
    let title = || {
        view(&project, doc(&project, "o.ttl")).imports[0]
            .info
            .title
            .clone()
    };
    assert_eq!(title().as_deref(), Some("One"));
    *target.lock().expect("lock") = second.clone();
    project.core.refresh_import(&iri).expect("refresh");
    let cache = resolver::Cache::new(project._cache.path.join("cache"));
    assert_eq!(cache.lookup(&iri).expect("cached").iri, second);
    assert_eq!(
        title().as_deref(),
        Some("Two"),
        "model kept the previous redirect target"
    );
}

#[test]
fn refresh_import() {
    // „Refresh“ asks the server again although the cache entry is fresh, and the import shows the new content.
    let body = std::sync::Arc::new(std::sync::Mutex::new(web_ontology("One")));
    let iri = server(std::sync::Arc::clone(&body));
    let dir = folder();
    let project = open_import(&dir, &iri, None, None);
    let o = doc(&project, "o.ttl");
    let title = |project: &Open| {
        view(project, o)
            .imports
            .into_iter()
            .find(|i| i.iri == iri)
            .and_then(|i| i.info.title)
    };
    assert_eq!(title(&project).as_deref(), Some("One"));
    *body
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = web_ontology("Two");
    project
        .core
        .refresh_import(&iri)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(title(&project).as_deref(), Some("Two"));
}

#[test]
fn revalidation_updates_displayed_cache_time() {
    use std::io::{BufRead, BufReader, Write as _};
    use std::time::{Duration, SystemTime};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let iri = format!(
        "http://{}/b",
        listener.local_addr().unwrap_or_else(|e| panic!("{e}"))
    );
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            let mut conditional = false;
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                conditional |= line.to_ascii_lowercase().starts_with("if-none-match:");
                line.clear();
            }
            let mut out = &stream;
            if conditional {
                let _ = write!(
                    out,
                    "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n"
                );
            } else {
                let body = web_ontology("One");
                let _ = write!(
                    out,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/turtle\r\nETag: \"one\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        }
    });
    let dir = folder();
    let cache = folder();
    fs::write(dir.path.join("o.ttl"), format!("@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://example.org/o> a owl:Ontology ; owl:imports <{iri}> .\n")).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    let cache_path = cache.path.join("cache");
    let info = core
        .open_project(
            &dir.path,
            &OpenOptions {
                offline: false,
                cache: Some(cache_path.clone()),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let project = Open {
        core,
        info,
        _cache: cache,
    };
    let cache = resolver::Cache::new(cache_path);
    let entry = cache
        .lookup(&iri)
        .unwrap_or_else(|| panic!("cache missing"));
    cache
        .touch(&entry, SystemTime::now() - Duration::from_secs(3600))
        .unwrap_or_else(|e| panic!("{e}"));
    let doc = doc(&project, "o.ttl");
    let cached = || {
        view(&project, doc)
            .imports
            .into_iter()
            .find(|i| i.iri == iri)
            .and_then(|i| i.info.cached_ms)
            .unwrap_or_default()
    };
    let before = cached();
    project
        .core
        .refresh_import(&iri)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(cached() > before + 3_000_000);
}
