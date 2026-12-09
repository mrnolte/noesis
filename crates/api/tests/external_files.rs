//! The roots „External Files“ and „Online Resources“ of the Project tool window show loaded files outside it.

use std::fs;
use std::io::{BufRead, BufReader, Write as _};

use api::{Core, OpenOptions};
use camino::Utf8PathBuf;

const CATALOG: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://e/lib" uri="../lib/lib.ttl"/>
</catalog>
"#;

const LIB_TTL: &str =
    "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/lib> a owl:Ontology .\n";

const WEB_TTL: &str =
    "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/web> a owl:Ontology .\n";

/// A web server on 127.0.0.1 that answers every request with `body`.
fn server(body: &'static str) -> String {
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("binds: {e}"));
    let port = listener
        .local_addr()
        .unwrap_or_else(|e| panic!("address: {e}"))
        .port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let mut out = &stream;
                let _ = write!(
                    out,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/turtle\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    format!("http://127.0.0.1:{port}/web")
}

#[test]
fn external_files_and_web() {
    let web = server(WEB_TTL);
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let base = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("{}", p.display()));
    let base = api::absolute_path(&base).unwrap_or_else(|e| panic!("{e}"));
    let main = format!(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/main> a owl:Ontology ;\n    \
         owl:imports <http://e/lib> , <{web}> .\n"
    );
    for (name, text) in [
        ("project/main.ttl", main.as_str()),
        ("project/catalog-v001.xml", CATALOG),
        ("lib/lib.ttl", LIB_TTL),
    ] {
        let file = base.join(name);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::write(&file, text).unwrap_or_else(|e| panic!("{e}"));
    }
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(
        &base.join("project"),
        &OpenOptions {
            cache: Some(base.join("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("open: {e}"));
    let external = core.project_external().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(external.files.len(), 1, "{external:#?}");
    let lib = &external.files[0];
    assert_eq!(lib.name, "lib.ttl");
    assert_eq!(lib.path, base.join("lib").join("lib.ttl").as_str());
    assert_eq!(lib.iri.as_deref(), Some("http://e/lib"));
    assert_eq!(lib.via.as_deref(), Some("catalog-v001.xml"));
    assert_eq!(lib.fetched, None);
    assert_eq!(external.web.len(), 1, "{external:#?}");
    let online = &external.web[0];
    assert_eq!(online.name, web);
    assert_eq!(online.iri.as_deref(), Some(web.as_str()));
    assert!(online.fetched.is_some_and(|t| t > 0));
    assert!(online.path.starts_with(base.join("cache").as_str()));
    // Without such files, both lists are empty: the roots do not show.
    let alone = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let alone_path = Utf8PathBuf::from_path_buf(alone.path().to_owned())
        .unwrap_or_else(|p| panic!("{}", p.display()));
    fs::write(alone_path.join("a.ttl"), LIB_TTL).unwrap_or_else(|e| panic!("{e}"));
    let other = Core::new().unwrap_or_else(|e| panic!("{e}"));
    other
        .open_project(
            &alone_path,
            &OpenOptions {
                offline: true,
                cache: Some(base.join("cache2")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("open: {e}"));
    let none = other.project_external().unwrap_or_else(|e| panic!("{e}"));
    assert!(none.files.is_empty() && none.web.is_empty(), "{none:#?}");
}
